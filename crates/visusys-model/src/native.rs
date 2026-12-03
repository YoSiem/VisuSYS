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
    /// appended as new `StructuredView`s (export files only, linked like the
    /// file's first visualization). Unedited entries keep their bytes.
    pub fn to_native(&self) -> Result<Vec<u8>> {
        let src = self
            .native
            .as_ref()
            .ok_or_else(|| ModelError::invalid("document was not opened from a native file"))?;
        let mut out = src.doc.clone();
        let mut kept: HashSet<&NodePath> = HashSet::new();
        let mut new_pages = Vec::new();
        for page in &self.pages {
            match &page.source_path {
                Some(path) if src.page_paths.contains(path) => {
                    kept.insert(path);
                    let built = page.to_entry();
                    let slot = tree::node_at_mut(&mut out.root, path)
                        .ok_or_else(|| ModelError::invalid("entry path"))?;
                    if *slot != built {
                        *slot = built;
                    }
                }
                _ => new_pages.push(page),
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
            let is_export = matches!(&out.root, Node::Element(e) if e.tag == "ExportFile");
            if !is_export {
                return Err(ModelError::invalid(
                    "new pages can only be added to an .export file",
                ));
            }
            let link = src
                .page_paths
                .first()
                .and_then(|p| tree::node_at(&src.doc.root, p))
                .map(parent_link);
            for page in new_pages {
                let mut entry = page.to_entry();
                entry.clear_layout();
                if let Some((g, path)) = &link {
                    set_parent_link(&mut entry, *g, path);
                }
                strip_parent_objects(&mut entry);
                refresh_static_flags(&self.schema().repository, &mut entry);
                let view = XmlDocument::new_export(vec![(page.guid(), entry)]);
                if let (Node::Element(dst), Node::Element(v)) = (&mut out.root, view.root)
                    && let Some(sv) = v.children.into_iter().next()
                {
                    dst.children.push(sv);
                }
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
            views.push((new, entry));
        }
        Ok(XmlDocument::new_export(views).to_bytes())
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
