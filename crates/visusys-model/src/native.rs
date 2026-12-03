//! Native CODESYS XML interchange: `.export` files (`ExportFile` with one
//! `StructuredView` per object, or a project export with an `EntryList`)
//! and cts project-view files (one object entry per file).
//!
//! * [`Document::from_native`] loads every visualization object into pages
//!   and keeps the whole file, so [`Document::to_native`] rewrites only the
//!   entries that were edited (unedited files come back byte for byte).
//! * [`Document::export_pages_as_new`] writes pages as an `.export` that
//!   CODESYS imports as **new** objects: fresh object GUID (replaced
//!   wherever the page refers to itself), fresh element GUIDs (references
//!   remapped), fresh generated-code GUIDs (`GeneratedLMMDescriptions`),
//!   foreign `ParentObjects` property stripped, parent linkage set,
//!   `VisualElementId`s made unique, `UniqueIdGenerator` /
//!   `LastUsedIdForIdentifier` raised to cover all ids,
//!   `__StaticElementMember` recomputed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use visusys_archive::xml::XmlDocument;
use visusys_archive::{Guid, Node};
use visusys_schema::{Repository, Schema};

use crate::document::{Document, NativeSource};
use crate::element::{EditorMeta, Element};
use crate::error::{ModelError, Result};
use crate::ids::class;
use crate::page::{Page, PageId};
use crate::props;
use crate::tree::{self, Form, GuidGen, NodePath};

/// `true` if `n` is a visualization project-object entry.
pub fn is_visu_entry(n: &Node) -> bool {
    n.type_name() == Some(class::OBJECT_ENTRY)
        && n.at("MetaObject/TypeGuid")
            .and_then(Node::as_guid)
            .is_some_and(|g| g.to_string() == class::VISUALIZATION_GUID)
}

/// Paths of all visualization entries in a document.
pub fn find_visu_entries(root: &Node) -> Vec<NodePath> {
    let mut out = Vec::new();
    tree::walk_paths(root, &mut |n, p| {
        if is_visu_entry(n) {
            out.push(p.to_vec());
            return false;
        }
        // entries never live below element lists or scalars
        !matches!(n, Node::Scalar(_) | Node::Null(_))
    });
    out
}

/// Where new objects are attached in the target project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportOptions {
    /// `MetaObject/ParentGuid` and `ParentSVNodeGuid` (the Application);
    /// `None` keeps the page's own values.
    pub parent_guid: Option<Guid>,
    /// `Path` array (`Device`, `Plc Logic`, `Application`); `None` keeps.
    pub path: Option<Vec<String>>,
    /// Seed for the fresh GUIDs (`None` = random).
    pub seed: Option<u64>,
}

impl Document {
    /// Loads every visualization object of a native XML file (`.export` or
    /// project-view) into pages; the file is kept for [`Document::to_native`].
    pub fn from_native(bytes: &[u8], schema: Arc<Schema>) -> Result<Document> {
        let xml = XmlDocument::parse(bytes)?;
        let paths = find_visu_entries(&xml.root);
        let mut doc = Document::new(schema);
        for p in &paths {
            let node = tree::node_at(&xml.root, p)
                .ok_or_else(|| ModelError::invalid("entry path"))?
                .clone();
            let id = PageId(doc.alloc_id());
            let mut next = doc.next_id;
            let mut page = Page::from_entry(node, id, &mut next)?;
            doc.next_id = next;
            page.source_path = Some(p.clone());
            doc.push_page_raw(page);
        }
        doc.native = Some(NativeSource {
            doc: xml,
            page_paths: paths,
        });
        Ok(doc)
    }

    /// Writes the document back into its native source file: edited pages
    /// replace their entries, removed pages are dropped, new pages are
    /// appended to the file's `EntryList` (linked like the file's first
    /// visualization). Unedited entries keep their bytes, so a file CODESYS
    /// wrote comes back byte-identical. Element identities are healed (shared
    /// GUIDs / ids / names split, a no-op for CODESYS data). A file in the
    /// old VisuSYS shape (one `StructuredView` per object, which
    /// `import_native` ignores) is rewritten in the IDE's `EntryList` shape.
    pub fn to_native(&self) -> Result<Vec<u8>> {
        let src = self
            .native
            .as_ref()
            .ok_or_else(|| ModelError::invalid("document was not opened from a native file"))?;
        let repo = &self.schema().repository;
        let built_entry = |page: &Page| -> Node {
            let mut built = page.to_entry();
            // no-ops for CODESYS data; heal elements created before text
            // ids and unique identities were maintained
            crate::element::normalize_text_ids_tree(&mut built);
            let mut g = GuidGen::seeded(u64::from_le_bytes(
                page.guid().as_bytes()[..8].try_into().unwrap_or([0; 8]),
            ));
            heal_identities(&mut built, &mut g);
            built
        };
        let link = src
            .page_paths
            .first()
            .and_then(|p| tree::node_at(&src.doc.root, p))
            .map(parent_link);
        let new_entry = |page: &Page| -> Node {
            let mut entry = built_entry(page);
            entry.clear_layout();
            if let Some((g, path)) = &link {
                set_parent_link(&mut entry, *g, path);
            }
            strip_parent_objects(&mut entry);
            refresh_static_flags(repo, &mut entry);
            entry
        };
        let by_path: HashMap<&NodePath, &Page> = self
            .pages
            .iter()
            .filter_map(|p| p.source_path.as_ref().map(|sp| (sp, p)))
            .filter(|(sp, _)| src.page_paths.contains(sp))
            .collect();
        let new_pages: Vec<&Page> = self
            .pages
            .iter()
            .filter(|p| {
                p.source_path
                    .as_ref()
                    .is_none_or(|sp| !src.page_paths.contains(sp))
            })
            .collect();
        if is_per_object_export(&src.doc) {
            let mut entries = Vec::new();
            let mut view = None;
            if let Node::Element(ef) = &src.doc.root {
                for (i, sv) in ef.children.iter().enumerate() {
                    let Node::Element(sve) = sv else { continue };
                    if sve.tag != "StructuredView" {
                        continue;
                    }
                    if view.is_none() {
                        view = sve.attr("Guid").and_then(|g| Guid::parse(g).ok());
                    }
                    for (j, c) in sve.children.iter().enumerate() {
                        if matches!(c, Node::Element(_)) {
                            continue;
                        }
                        let path = vec![i, j];
                        if src.page_paths.contains(&path) {
                            if let Some(p) = by_path.get(&path) {
                                let mut e = built_entry(p);
                                e.clear_layout();
                                entries.push(e);
                            }
                        } else {
                            let mut e = c.clone();
                            e.clear_layout();
                            entries.push(e);
                        }
                    }
                }
            }
            for p in &new_pages {
                entries.push(new_entry(p));
            }
            let view = view.unwrap_or_else(|| {
                let mut used = HashSet::new();
                for e in &entries {
                    tree::collect_all_guids(e, &mut used);
                }
                GuidGen::seeded(0x5653_5953).next_unused(&mut used)
            });
            return Ok(ide_export(entries, view).to_bytes());
        }
        let mut out = src.doc.clone();
        let mut kept: HashSet<&NodePath> = HashSet::new();
        for (path, page) in &by_path {
            kept.insert(path);
            let built = built_entry(page);
            let slot = tree::node_at_mut(&mut out.root, path)
                .ok_or_else(|| ModelError::invalid("entry path"))?;
            if *slot != built {
                *slot = built;
            }
        }
        let mut removed: Vec<&NodePath> = src
            .page_paths
            .iter()
            .filter(|p| !kept.contains(p))
            .collect();
        removed.sort();
        for path in removed.into_iter().rev() {
            remove_entry(&mut out.root, path);
        }
        if !new_pages.is_empty() {
            let list = entry_list_mut(&mut out.root).ok_or_else(|| {
                ModelError::invalid("new pages can only be added to an .export file")
            })?;
            for p in new_pages {
                list.push(as_root_entry(new_entry(p)));
            }
        }
        Ok(out.to_bytes())
    }

    /// Writes pages as a new `.export` file that CODESYS imports as new
    /// visualization objects (see the module docs for what is renewed).
    pub fn export_pages_as_new(&self, pages: &[PageId], opts: &ExportOptions) -> Result<Vec<u8>> {
        let mut guidgen = match opts.seed {
            Some(s) => GuidGen::seeded(s),
            None => GuidGen::random(),
        };
        let mut views = Vec::new();
        for &pid in pages {
            let page = self.page_ref(pid)?;
            let mut entry = page.to_entry();
            crate::element::normalize_text_ids_tree(&mut entry);
            entry.clear_layout();
            let old = page.guid();
            let mut used = HashSet::new();
            tree::collect_all_guids(&entry, &mut used);
            let new = guidgen.next_unused(&mut used);
            if !old.is_nil() {
                tree::replace_guid(&mut entry, old, new);
            } else if let Some(m) = entry.at_mut("MetaObject") {
                tree::set_field_guid(m, "Guid", new);
            }
            renew_element_guids(&mut entry, &mut guidgen);
            renew_generated_guids(&mut entry, &mut guidgen);
            strip_parent_objects(&mut entry);
            if let Some(g) = opts.parent_guid {
                let path = opts.path.clone().unwrap_or_else(|| parent_link(&entry).1);
                set_parent_link(&mut entry, g, &path);
            } else if let Some(path) = &opts.path {
                let g = parent_link(&entry).0;
                set_parent_link(&mut entry, g, path);
            }
            fix_counters(&mut entry);
            refresh_static_flags(&self.schema().repository, &mut entry);
            views.push(entry);
        }
        let mut used = HashSet::new();
        for e in &views {
            tree::collect_all_guids(e, &mut used);
        }
        let view = guidgen.next_unused(&mut used);
        Ok(ide_export(views, view).to_bytes())
    }
}

fn remove_entry(root: &mut Node, path: &[usize]) {
    let Some((&last, parent_path)) = path.split_last() else {
        return;
    };
    // an entry alone in its StructuredView takes the view with it
    let parent_is_lone_view = tree::node_at(root, parent_path).is_some_and(|p| {
        matches!(p, Node::Element(e) if e.tag == "StructuredView")
            && p.children()
                .iter()
                .filter(|c| !matches!(c, Node::Element(_)))
                .count()
                == 1
    });
    if parent_is_lone_view && let Some((&pl, gp)) = parent_path.split_last() {
        if let Some(c) = tree::node_at_mut(root, gp).and_then(Node::children_mut)
            && pl < c.len()
        {
            c.remove(pl);
        }
        return;
    }
    if let Some(c) = tree::node_at_mut(root, parent_path).and_then(Node::children_mut)
        && last < c.len()
    {
        c.remove(last);
    }
}

/// `(ParentGuid, Path)` of an entry.
fn parent_link(entry: &Node) -> (Guid, Vec<String>) {
    let g = entry
        .at("MetaObject/ParentGuid")
        .and_then(Node::as_guid)
        .unwrap_or(Guid::NIL);
    let path = entry
        .field("Path")
        .map(|p| {
            p.children()
                .iter()
                .filter_map(|n| n.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    (g, path)
}

fn set_parent_link(entry: &mut Node, g: Guid, path: &[String]) {
    if let Some(m) = entry.field_mut("MetaObject") {
        tree::set_field_guid(m, "ParentGuid", g);
    }
    tree::set_field_guid(entry, "ParentSVNodeGuid", g);
    if let Some(p) = entry.field_mut("Path").and_then(Node::children_mut) {
        *p = path
            .iter()
            .map(|s| Node::string(None, s.as_str()))
            .collect();
    }
}

/// Removes the `ParentObjects` property (key `829a18f2…`), which points to a
/// structured-view node of the source project.
fn strip_parent_objects(entry: &mut Node) {
    if let Some(e) = entry
        .at_mut("MetaObject/Properties")
        .and_then(Node::entries_mut)
    {
        e.retain(|en| {
            !en.key
                .value()
                .is_some_and(|v| v.to_text().contains(class::PARENT_OBJECTS_GUID))
        });
    }
}

fn collect_element_guids(n: &Node, out: &mut Vec<Guid>) {
    n.walk(&mut |x| {
        if x.type_name() == Some(class::ELEMENT)
            && let Some(g) = x
                .field("VisualElementIdentification")
                .and_then(Node::as_guid)
        {
            out.push(g);
        }
    });
}

pub(crate) fn renew_element_guids(entry: &mut Node, guidgen: &mut GuidGen) {
    // shared GUIDs first get one GUID per element, so the one-to-one
    // remapping below cannot merge them again
    heal_identities(entry, guidgen);
    let mut gs = Vec::new();
    if let Some(list) = entry.at("Object/VisualElemList") {
        collect_element_guids(list, &mut gs);
    }
    let mut used = HashSet::new();
    tree::collect_all_guids(entry, &mut used);
    let mut map = HashMap::new();
    for g in gs {
        if !g.is_nil() {
            map.entry(g)
                .or_insert_with(|| guidgen.next_unused(&mut used));
        }
    }
    for (from, to) in map {
        tree::replace_guid(entry, from, to);
    }
}

pub(crate) fn renew_generated_guids(entry: &mut Node, guidgen: &mut GuidGen) {
    let mut used = HashSet::new();
    tree::collect_all_guids(entry, &mut used);
    let Some(g) = entry.at_mut("Object/GeneratedLMMDescriptions") else {
        return;
    };
    let mut gs = Vec::new();
    g.walk(&mut |x| {
        if let Some(v) = x.as_guid()
            && x.type_name() == Some("System.Guid")
            && !v.is_nil()
        {
            gs.push(v);
        }
    });
    let mut seen = HashSet::new();
    for from in gs {
        if seen.insert(from) {
            let to = guidgen.next_unused(&mut used);
            tree::replace_guid(g, from, to);
        }
    }
}

/// Makes `VisualElementId`s unique and raises the page counters.
fn fix_counters(entry: &mut Node) {
    let mut ids_seen = HashSet::new();
    let mut max_id = 0i64;
    let mut max_n = 0i64;
    let mut dup = 0usize;
    if let Some(list) = entry.at("Object/VisualElemList") {
        list.walk(&mut |x| {
            if x.type_name() == Some(class::ELEMENT) {
                let id = x
                    .field("VisualElementId")
                    .and_then(Node::as_i64)
                    .unwrap_or(0);
                if !ids_seen.insert(id) {
                    dup += 1;
                }
                max_id = max_id.max(id);
                if let Some(n) = x
                    .field("VisualElementIdentifier")
                    .and_then(Node::as_str)
                    .and_then(|s| s.strip_prefix("GenElemInst_"))
                    .and_then(|s| s.parse::<i64>().ok())
                {
                    max_n = max_n.max(n);
                }
            }
        });
    }
    if dup > 0 {
        let mut seen = HashSet::new();
        let mut next = max_id + 1;
        if let Some(list) = entry.at_mut("Object/VisualElemList") {
            renumber(list, &mut seen, &mut next);
        }
        max_id = next - 1;
    }
    if let Some(o) = entry.field_mut("Object") {
        let counter = o
            .field("UniqueIdGenerator")
            .and_then(Node::as_i64)
            .unwrap_or(0);
        if max_id > counter {
            tree::set_field_str(o, "UniqueIdGenerator", &max_id.to_string(), Form::Xml);
        }
        let last = o
            .field("LastUsedIdForIdentifier")
            .and_then(Node::as_i64)
            .unwrap_or(0);
        if max_n > last {
            tree::set_field_i64(o, "LastUsedIdForIdentifier", max_n, Form::Xml);
        }
    }
}

fn renumber(n: &mut Node, seen: &mut HashSet<i64>, next: &mut i64) {
    if n.type_name() == Some(class::ELEMENT) {
        let id = n
            .field("VisualElementId")
            .and_then(Node::as_i64)
            .unwrap_or(0);
        if !seen.insert(id) {
            tree::set_field_i64(n, "VisualElementId", *next, Form::Xml);
            seen.insert(*next);
            *next += 1;
        }
    }
    if let Some(c) = n.children_mut() {
        for x in c {
            renumber(x, seen, next);
        }
    }
}

/// Recomputes `__StaticElementMember` on every element of an entry.
fn refresh_static_flags(repo: &Repository, entry: &mut Node) {
    fn rec(repo: &Repository, n: &mut Node) {
        if n.type_name() == Some(class::ELEMENT) {
            let mut e = Element::from_parts(n.clone(), Form::Xml, EditorMeta::default());
            if props::refresh_static_flag(repo, &mut e) {
                *n = e.into_node();
            }
        }
        if let Some(c) = n.children_mut() {
            for x in c {
                rec(repo, x);
            }
        }
    }
    if let Some(list) = entry.at_mut("Object/VisualElemList") {
        rec(repo, list);
    }
}

/// Class id of the IDE's export container (`Profile`, `EntryList`,
/// `ProfileName`).
pub const EXPORT_CONTAINER: &str = "{3daac5e4-660e-42e4-9cea-3711b98bfb63}";

/// An `.export` document in the shape the IDE writes and `import_native`
/// accepts (CODESYS 3.5.22.30, verified live): `ExportFile` › one
/// `StructuredView` › `{3daac5e4}` container with `Profile` (null), `List2
/// EntryList` of object entries with `IsRoot = True`, `ProfileName` (null).
/// One `StructuredView` per object entry (`IsRoot` False or True) is
/// ignored by `import_native` (`no_changes`).
pub fn ide_export(entries: Vec<Node>, view: Guid) -> XmlDocument {
    let entries: Vec<Node> = entries.into_iter().map(as_root_entry).collect();
    let mut list = Node::list(Some("EntryList"), "", entries);
    if let Node::List(l) = &mut list {
        l.kind = visusys_archive::ListKind::List2;
        l.ty = None;
    }
    let container = Node::object(
        None,
        EXPORT_CONTAINER,
        vec![
            Node::null(Some("Profile")),
            list,
            Node::null(Some("ProfileName")),
        ],
    );
    XmlDocument::new_export(vec![(view, container)])
}

/// An entry as a root entry of an export container: `IsRoot = True`, no
/// per-object `xml:space` attribute.
fn as_root_entry(mut e: Node) -> Node {
    tree::set_field_bool(&mut e, "IsRoot", true, Form::Xml);
    if let Node::Object(o) = &mut e {
        o.extra_attrs.retain(|a| a.name != "xml:space");
    }
    e
}

/// The `EntryList` of an IDE-shaped export, if any.
fn entry_list_mut(root: &mut Node) -> Option<&mut Vec<Node>> {
    let Node::Element(ef) = root else { return None };
    for sv in ef.children.iter_mut() {
        if let Some(c) = sv.children_mut() {
            for x in c.iter_mut() {
                if x.type_name() == Some(EXPORT_CONTAINER) {
                    return x.field_mut("EntryList").and_then(Node::children_mut);
                }
            }
        }
    }
    None
}

/// `true` for an `ExportFile` with one `StructuredView` per object (the
/// shape VisuSYS wrote before; `import_native` ignores it).
fn is_per_object_export(doc: &XmlDocument) -> bool {
    match &doc.root {
        Node::Element(e) if e.tag == "ExportFile" => {
            e.child_elements()
                .filter(|sv| sv.tag == "StructuredView")
                .all(|sv| {
                    sv.children
                        .iter()
                        .all(|c| c.type_name() != Some(EXPORT_CONTAINER))
                })
                && e.child_elements().any(|sv| sv.tag == "StructuredView")
        }
        _ => false,
    }
}

/// Makes the element identities of a page entry unique: the first element
/// with a GUID / `VisualElementId` / `GenElemInst_N` keeps it, later
/// duplicates (and nil GUIDs or the page's own GUID) get fresh values, and
/// the page counters are raised to cover them. CODESYS rejects a page with
/// shared element GUIDs (C0000 "nicht eindeutige IDs", C0087). A no-op for
/// pages CODESYS wrote. Returns `true` if something changed.
pub(crate) fn heal_identities(entry: &mut Node, guidgen: &mut GuidGen) -> bool {
    let page_guid = entry.at("MetaObject/Guid").and_then(Node::as_guid);
    let mut used = HashSet::new();
    tree::collect_all_guids(entry, &mut used);
    let mut max_id = 0i64;
    let mut max_n = 0i64;
    if let Some(list) = entry.at("Object/VisualElemList") {
        list.walk(&mut |x| {
            if x.type_name() == Some(class::ELEMENT) {
                max_id = max_id.max(
                    x.field("VisualElementId")
                        .and_then(Node::as_i64)
                        .unwrap_or(0),
                );
                if let Some(n) = gen_number(x) {
                    max_n = max_n.max(n);
                }
            }
        });
    }
    let mut st = HealState {
        seen_guid: HashSet::new(),
        seen_id: HashSet::new(),
        seen_name: HashSet::new(),
        next_id: max_id + 1,
        next_n: max_n + 1,
        changed: false,
    };
    if let Some(list) = entry.at_mut("Object/VisualElemList") {
        heal_rec(list, page_guid, guidgen, &mut used, &mut st);
    }
    if st.changed
        && let Some(o) = entry.field_mut("Object")
    {
        let counter = o
            .field("UniqueIdGenerator")
            .and_then(Node::as_i64)
            .unwrap_or(0);
        if st.next_id - 1 > counter {
            tree::set_field_str(
                o,
                "UniqueIdGenerator",
                &(st.next_id - 1).to_string(),
                Form::Xml,
            );
        }
        let last = o
            .field("LastUsedIdForIdentifier")
            .and_then(Node::as_i64)
            .unwrap_or(0);
        if st.next_n - 1 > last {
            tree::set_field_i64(o, "LastUsedIdForIdentifier", st.next_n - 1, Form::Xml);
        }
    }
    st.changed
}

struct HealState {
    seen_guid: HashSet<Guid>,
    seen_id: HashSet<i64>,
    seen_name: HashSet<String>,
    next_id: i64,
    next_n: i64,
    changed: bool,
}

fn gen_number(x: &Node) -> Option<i64> {
    x.field("VisualElementIdentifier")
        .and_then(Node::as_str)
        .and_then(|s| s.strip_prefix("GenElemInst_"))
        .and_then(|s| s.parse::<i64>().ok())
}

fn heal_rec(
    n: &mut Node,
    page_guid: Option<Guid>,
    guidgen: &mut GuidGen,
    used: &mut HashSet<Guid>,
    st: &mut HealState,
) {
    if n.type_name() == Some(class::ELEMENT) {
        let g = n
            .field("VisualElementIdentification")
            .and_then(Node::as_guid);
        if let Some(g) = g
            && (g.is_nil() || Some(g) == page_guid || !st.seen_guid.insert(g))
        {
            let fresh = guidgen.next_unused(used);
            tree::set_field_guid(n, "VisualElementIdentification", fresh);
            st.seen_guid.insert(fresh);
            st.changed = true;
        }
        if let Some(id) = n.field("VisualElementId").and_then(Node::as_i64)
            && !st.seen_id.insert(id)
        {
            tree::set_field_i64(n, "VisualElementId", st.next_id, Form::Xml);
            st.seen_id.insert(st.next_id);
            st.next_id += 1;
            st.changed = true;
        }
        if let Some(name) = n
            .field("VisualElementIdentifier")
            .and_then(Node::as_str)
            .map(str::to_string)
            && !name.is_empty()
            && !st.seen_name.insert(name)
        {
            let fresh = format!("GenElemInst_{}", st.next_n);
            st.next_n += 1;
            tree::set_field_str(n, "VisualElementIdentifier", &fresh, Form::Xml);
            st.seen_name.insert(fresh);
            st.changed = true;
        }
    }
    if let Some(c) = n.children_mut() {
        for x in c {
            heal_rec(x, page_guid, guidgen, used, st);
        }
    }
}
