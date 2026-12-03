//! [`Page`]: one visualization object — its project-object entry kept
//! losslessly, plus the element tree in z-order with stable in-memory ids.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use visusys_archive::{Guid, Node};

use crate::element::{EditorMeta, Element};
use crate::error::{ModelError, Result};
use crate::geometry::{self, Point, PointF, Rect, RectF};
use crate::ids::class;
use crate::tree::{self, Form, GuidGen, NodePath};
use crate::value::{self, ColorValue};

/// Stable in-memory element id (unique within a document, never reused).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ElemId(pub u64);

/// Stable in-memory page id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PageId(pub u64);

/// A ruler guide (editor only).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    /// `true` for a vertical guide (constant x).
    pub vertical: bool,
    /// Position in pixels.
    pub pos: i32,
}

/// Editor-only page data.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageMeta {
    /// Ruler guides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Guide>,
    /// Free text note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Unknown keys from newer project files (preserved).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Page usage (`VisuUsageType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageType {
    /// 0 — visualization.
    Visualization,
    /// 1 — dialog.
    Dialog,
    /// 2 — numpad / keypad / dialog for input configuration.
    NumpadKeypad,
    /// 3 — login visualization.
    Login,
    /// Any other stored value.
    Other(i64),
}

impl UsageType {
    /// From the stored number.
    pub fn from_i64(v: i64) -> Self {
        match v {
            0 => UsageType::Visualization,
            1 => UsageType::Dialog,
            2 => UsageType::NumpadKeypad,
            3 => UsageType::Login,
            o => UsageType::Other(o),
        }
    }
    /// The stored number.
    pub fn to_i64(self) -> i64 {
        match self {
            UsageType::Visualization => 0,
            UsageType::Dialog => 1,
            UsageType::NumpadKeypad => 2,
            UsageType::Login => 3,
            UsageType::Other(o) => o,
        }
    }
}

/// The page background (`VisualElemList/Background`).
#[derive(Clone, Debug, PartialEq)]
pub struct Background {
    /// `BgColor` — use a colour.
    pub use_color: bool,
    /// The colour (`BgNamedColor` if set, else `BgUseColor`).
    pub color: ColorValue,
    /// `BgUseBmp` — use an image.
    pub use_image: bool,
    /// `BgBmpId` — image id.
    pub image: String,
    /// `BgUseGradient`.
    pub use_gradient: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slot {
    pub elem: Element,
    pub parent: Option<ElemId>,
    pub children: Vec<ElemId>,
}

/// An element subtree removed from a page, ids preserved (for undo).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Subtree {
    pub id: ElemId,
    pub elem: Element,
    pub children: Vec<Subtree>,
}

/// How [`Page::pick`] treats groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    /// A click selects the outermost group containing the hit element.
    Outermost,
    /// Enter-group mode: inside `group`, the direct child of that group
    /// containing the hit element is selected; outside, as `Outermost`.
    EnterGroup(ElemId),
    /// The innermost (leaf) element.
    Deepest,
}

/// One visualization page.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub(crate) id: PageId,
    /// The project-object entry (`{6198ad31…}`), XML form, with the element
    /// list emptied (elements live in `slots`).
    pub(crate) entry: Node,
    pub(crate) slots: BTreeMap<ElemId, Slot>,
    pub(crate) roots: Vec<ElemId>,
    /// Editor-only data.
    pub editor: PageMeta,
    /// Location of the entry in the native source document, if any.
    pub(crate) source_path: Option<NodePath>,
}

const LIST_PATH: &str = "Object/VisualElemList/VisualElementList";

fn props_dict_value(entry: &Node) -> Option<&Node> {
    entry
        .at("MetaObject/Properties")?
        .dict_get(class::VISU_PROPERTIES_GUID)
}

fn props_dict_value_mut(entry: &mut Node) -> Option<&mut Node> {
    entry
        .at_mut("MetaObject/Properties")?
        .dict_get_mut(class::VISU_PROPERTIES_GUID)
}

impl Page {
    /// Builds a page from a project-object entry (XML form); the elements
    /// get ids from `next_id`.
    pub(crate) fn from_entry(mut entry: Node, id: PageId, next_id: &mut u64) -> Result<Page> {
        if entry.type_name() != Some(class::OBJECT_ENTRY) {
            return Err(ModelError::invalid("not a project-object entry"));
        }
        let items = match entry.at_mut(LIST_PATH).and_then(Node::children_mut) {
            Some(c) => std::mem::take(c),
            None => {
                return Err(ModelError::invalid(
                    "visualization without VisualElementList",
                ));
            }
        };
        let mut page = Page {
            id,
            entry,
            slots: BTreeMap::new(),
            roots: Vec::new(),
            editor: PageMeta::default(),
            source_path: None,
        };
        for n in items {
            let elem = Element::from_parts(n, Form::Xml, EditorMeta::default());
            let st = Page::subtree_from_detached(elem, next_id);
            let idx = page.roots.len();
            page.put_subtree(st, None, idx)?;
        }
        Ok(page)
    }

    /// Splits a detached element into a subtree with fresh ids.
    pub(crate) fn subtree_from_detached(mut elem: Element, next_id: &mut u64) -> Subtree {
        let form = elem.form();
        let kids = elem.take_child_nodes();
        let id = ElemId(*next_id);
        *next_id += 1;
        let children = kids
            .into_iter()
            .filter(|n| n.type_name() == Some(class::ELEMENT))
            .map(|n| {
                Page::subtree_from_detached(
                    Element::from_parts(n, form, EditorMeta::default()),
                    next_id,
                )
            })
            .collect();
        Subtree { id, elem, children }
    }

    /// The page id.
    pub fn id(&self) -> PageId {
        self.id
    }

    /// The project-object entry without its elements.
    pub fn entry_node(&self) -> &Node {
        &self.entry
    }

    /// The complete project-object entry with all elements (XML form).
    pub fn to_entry(&self) -> Node {
        let mut e = self.entry.clone();
        let items: Vec<Node> = self
            .roots
            .iter()
            .filter_map(|&r| self.extract(r).ok())
            .map(Element::into_node)
            .collect();
        if let Some(c) = e.at_mut(LIST_PATH).and_then(Node::children_mut) {
            *c = items;
        }
        e
    }

    // ------------------------------------------------------------ page data

    /// Object name.
    pub fn name(&self) -> &str {
        self.entry
            .at("MetaObject/Name")
            .and_then(Node::as_str)
            .unwrap_or("")
    }

    pub(crate) fn set_name_raw(&mut self, name: &str) -> bool {
        match self.entry.field_mut("MetaObject") {
            Some(m) => tree::set_field_str(m, "Name", name, Form::Xml),
            None => false,
        }
    }

    /// Object GUID (`MetaObject/Guid`).
    pub fn guid(&self) -> Guid {
        self.entry
            .at("MetaObject/Guid")
            .and_then(Node::as_guid)
            .unwrap_or(Guid::NIL)
    }

    /// Page size (`SizeX`/`SizeY` of the visu properties).
    pub fn size(&self) -> Option<(i32, i32)> {
        let p = props_dict_value(&self.entry)?;
        Some((
            p.field("SizeX").and_then(Node::as_i32)?,
            p.field("SizeY").and_then(Node::as_i32)?,
        ))
    }

    pub(crate) fn set_size_raw(&mut self, w: i32, h: i32) -> bool {
        let Some(p) = props_dict_value_mut(&mut self.entry) else {
            return false;
        };
        let mut c = tree::set_field_i64(p, "SizeX", i64::from(w), Form::Xml);
        c |= tree::set_field_i64(p, "SizeY", i64::from(h), Form::Xml);
        c
    }

    /// Usage type.
    pub fn usage_type(&self) -> UsageType {
        UsageType::from_i64(
            props_dict_value(&self.entry)
                .and_then(|p| p.field("VisuUsageType"))
                .and_then(Node::as_i64)
                .unwrap_or(0),
        )
    }

    pub(crate) fn set_usage_type_raw(&mut self, u: UsageType) -> bool {
        match props_dict_value_mut(&mut self.entry) {
            Some(p) => tree::set_field_i64(p, "VisuUsageType", u.to_i64(), Form::Xml),
            None => false,
        }
    }

    /// The interface declaration text (`VAR_IN_OUT … END_VAR`).
    pub fn interface(&self) -> &str {
        self.entry
            .at("Object/TextDocument/TextBlobForSerialisation")
            .and_then(Node::as_str)
            .unwrap_or("")
    }

    pub(crate) fn set_interface_raw(&mut self, text: &str) -> bool {
        match self.entry.at_mut("Object/TextDocument") {
            Some(t) => tree::set_field_str(t, "TextBlobForSerialisation", text, Form::Xml),
            None => false,
        }
    }

    /// The background settings.
    pub fn background(&self) -> Option<Background> {
        let b = self.entry.at("Object/VisualElemList/Background")?;
        let color = b
            .field("BgNamedColor")
            .and_then(value::decode_color)
            .or_else(|| {
                b.field("BgUseColor")
                    .and_then(Node::as_i64)
                    .map(|v| ColorValue::Argb((v & 0xFFFF_FFFF) as u32))
            })
            .unwrap_or(ColorValue::Argb(0xFFFF_FFFF));
        Some(Background {
            use_color: b.field("BgColor").and_then(Node::as_bool).unwrap_or(false),
            color,
            use_image: b.field("BgUseBmp").and_then(Node::as_bool).unwrap_or(false),
            image: tree::field_str(b, "BgBmpId").unwrap_or("").to_string(),
            use_gradient: b
                .field("BgUseGradient")
                .and_then(Node::as_bool)
                .unwrap_or(false),
        })
    }

    pub(crate) fn set_background_raw(&mut self, bg: &Background) -> bool {
        let Some(b) = self.entry.at_mut("Object/VisualElemList/Background") else {
            return false;
        };
        let mut c = tree::set_field_bool(b, "BgColor", bg.use_color, Form::Xml);
        c |= tree::set_field_bool(b, "BgUseBmp", bg.use_image, Form::Xml);
        c |= tree::set_field_str(b, "BgBmpId", &bg.image, Form::Xml);
        c |= tree::set_field_bool(b, "BgUseGradient", bg.use_gradient, Form::Xml);
        match &bg.color {
            ColorValue::Named { name, cached } => {
                let obj = Node::object(
                    Some("BgNamedColor"),
                    class::NAMED_COLOR,
                    vec![
                        Node::int(Some("Color"), *cached as i32),
                        Node::string(Some("CanonicalName"), name.as_str()),
                    ],
                );
                if let Some(f) = b.field_mut("BgNamedColor")
                    && *f != obj
                {
                    *f = obj;
                    c = true;
                }
                c |= tree::set_field_i64(b, "BgUseColor", i64::from(*cached as i32), Form::Xml);
            }
            other => {
                let v = other.argb();
                if let Some(f) = b.field_mut("BgNamedColor")
                    && !f.is_null()
                {
                    *f = Node::null(Some("BgNamedColor"));
                    c = true;
                }
                c |= tree::set_field_i64(b, "BgUseColor", i64::from(v as i32), Form::Xml);
            }
        }
        c
    }

    /// `UniqueIdGenerator` (VisualElementId counter).
    pub fn unique_id_generator(&self) -> i64 {
        self.entry
            .at("Object/UniqueIdGenerator")
            .and_then(Node::as_i64)
            .unwrap_or(0)
    }

    /// `LastUsedIdForIdentifier` (GenElemInst_N counter).
    pub fn last_used_identifier(&self) -> i64 {
        self.entry
            .at("Object/LastUsedIdForIdentifier")
            .and_then(Node::as_i64)
            .unwrap_or(0)
    }

    // ------------------------------------------------------------ tree

    /// Top-level elements, back to front.
    pub fn roots(&self) -> &[ElemId] {
        &self.roots
    }

    /// Children of a group, back to front.
    pub fn children(&self, id: ElemId) -> &[ElemId] {
        self.slots
            .get(&id)
            .map(|s| s.children.as_slice())
            .unwrap_or(&[])
    }

    /// Parent group.
    pub fn parent(&self, id: ElemId) -> Option<ElemId> {
        self.slots.get(&id).and_then(|s| s.parent)
    }

    /// `true` if the element exists on this page.
    pub fn contains(&self, id: ElemId) -> bool {
        self.slots.contains_key(&id)
    }

    /// The element (inside the page its `Elements` list is empty; use
    /// [`Page::extract`] for the detached form with children).
    pub fn element(&self, id: ElemId) -> Option<&Element> {
        self.slots.get(&id).map(|s| &s.elem)
    }

    pub(crate) fn element_mut(&mut self, id: ElemId) -> Option<&mut Element> {
        self.slots.get_mut(&id).map(|s| &mut s.elem)
    }

    /// Number of elements (all levels).
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// `true` if the page has no elements.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// All element ids in pre-order, back to front.
    pub fn all_ids(&self) -> Vec<ElemId> {
        let mut out = Vec::with_capacity(self.slots.len());
        fn rec(p: &Page, ids: &[ElemId], out: &mut Vec<ElemId>) {
            for &i in ids {
                out.push(i);
                rec(p, p.children(i), out);
            }
        }
        rec(self, &self.roots, &mut out);
        out
    }

    /// The sibling list containing `id` and its index.
    pub fn position(&self, id: ElemId) -> Option<(Option<ElemId>, usize)> {
        let parent = self.slots.get(&id)?.parent;
        let list = match parent {
            Some(p) => &self.slots.get(&p)?.children,
            None => &self.roots,
        };
        Some((parent, list.iter().position(|&x| x == id)?))
    }

    /// Ancestors, innermost first.
    pub fn ancestors(&self, id: ElemId) -> Vec<ElemId> {
        let mut v = Vec::new();
        let mut cur = self.parent(id);
        while let Some(p) = cur {
            v.push(p);
            cur = self.parent(p);
        }
        v
    }

    /// Element and all descendants (pre-order).
    pub fn subtree_ids(&self, id: ElemId) -> Vec<ElemId> {
        let mut v = vec![id];
        let mut i = 0;
        while i < v.len() {
            v.extend_from_slice(self.children(v[i]));
            i += 1;
        }
        v
    }

    /// The detached element with its children reassembled in `Elements`.
    pub fn extract(&self, id: ElemId) -> Result<Element> {
        let s = self
            .slots
            .get(&id)
            .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
        let mut e = s.elem.clone();
        if !s.children.is_empty() {
            let kids: Vec<Node> = s
                .children
                .iter()
                .filter_map(|&c| self.extract(c).ok())
                .map(Element::into_node)
                .collect();
            e.set_child_nodes(kids);
        }
        Ok(e)
    }

    pub(crate) fn take_subtree(&mut self, id: ElemId) -> Result<(Option<ElemId>, usize, Subtree)> {
        let (parent, index) = self
            .position(id)
            .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
        match parent {
            Some(p) => {
                if let Some(s) = self.slots.get_mut(&p) {
                    s.children.remove(index);
                }
            }
            None => {
                self.roots.remove(index);
            }
        }
        Ok((parent, index, self.detach_rec(id)))
    }

    fn detach_rec(&mut self, id: ElemId) -> Subtree {
        let Some(slot) = self.slots.remove(&id) else {
            return Subtree {
                id,
                elem: Element::from_parts(Node::null(None), Form::Xml, EditorMeta::default()),
                children: Vec::new(),
            };
        };
        let children = slot.children.iter().map(|&c| self.detach_rec(c)).collect();
        Subtree {
            id,
            elem: slot.elem,
            children,
        }
    }

    pub(crate) fn put_subtree(
        &mut self,
        st: Subtree,
        parent: Option<ElemId>,
        index: usize,
    ) -> Result<ElemId> {
        let id = st.id;
        if self.slots.contains_key(&id) {
            return Err(ModelError::invalid(format!("duplicate element id {id:?}")));
        }
        {
            let list = match parent {
                Some(p) => {
                    &mut self
                        .slots
                        .get_mut(&p)
                        .ok_or_else(|| ModelError::not_found(format!("group {p:?}")))?
                        .children
                }
                None => &mut self.roots,
            };
            let index = index.min(list.len());
            list.insert(index, id);
        }
        self.put_rec(st, parent);
        Ok(id)
    }

    fn put_rec(&mut self, st: Subtree, parent: Option<ElemId>) {
        let ids: Vec<ElemId> = st.children.iter().map(|c| c.id).collect();
        let id = st.id;
        self.slots.insert(
            id,
            Slot {
                elem: st.elem,
                parent,
                children: ids,
            },
        );
        for c in st.children {
            self.put_rec(c, Some(id));
        }
    }

    pub(crate) fn reparent(
        &mut self,
        id: ElemId,
        parent: Option<ElemId>,
        index: usize,
    ) -> Result<()> {
        if let Some(p) = parent
            && (p == id || self.ancestors(p).contains(&id))
        {
            return Err(ModelError::invalid("cannot move a group into itself"));
        }
        let (old_parent, old_index) = self
            .position(id)
            .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
        match old_parent {
            Some(p) => {
                if let Some(s) = self.slots.get_mut(&p) {
                    s.children.remove(old_index);
                }
            }
            None => {
                self.roots.remove(old_index);
            }
        }
        let list = match parent {
            Some(p) => {
                &mut self
                    .slots
                    .get_mut(&p)
                    .ok_or_else(|| ModelError::not_found(format!("group {p:?}")))?
                    .children
            }
            None => &mut self.roots,
        };
        let index = index.min(list.len());
        list.insert(index, id);
        if let Some(s) = self.slots.get_mut(&id) {
            s.parent = parent;
        }
        Ok(())
    }

    // ------------------------------------------------------------ geometry

    /// Offset of the element's coordinate system: the sum of the positions
    /// of all enclosing groups (group children are stored relative to their
    /// immediate parent group, at every nesting level).
    pub fn offset_of(&self, id: ElemId) -> PointF {
        let mut x = 0.0;
        let mut y = 0.0;
        for a in self.ancestors(id) {
            if let Some(e) = self.element(a) {
                let r = geometry::frame(e);
                x += f64::from(r.x);
                y += f64::from(r.y);
            }
        }
        PointF::new(x, y)
    }

    /// The frame rectangle in page coordinates (not rotated).
    pub fn absolute_frame(&self, id: ElemId) -> Option<Rect> {
        let e = self.element(id)?;
        let o = self.offset_of(id);
        Some(geometry::frame(e).translated(o.x as i32, o.y as i32))
    }

    /// Rotation-aware page bounds of an element.
    pub fn absolute_bounds(&self, id: ElemId) -> Option<RectF> {
        let e = self.element(id)?;
        Some(geometry::bounds(e, self.offset_of(id)))
    }

    /// Bounds of a selection.
    pub fn selection_bounds(&self, ids: &[ElemId]) -> Option<RectF> {
        geometry::union_all(ids.iter().filter_map(|&i| self.absolute_bounds(i)))
    }

    fn hit(&self, id: ElemId, p: PointF, tol: f64) -> bool {
        let Some(e) = self.element(id) else {
            return false;
        };
        if e.editor.hidden {
            return false;
        }
        if e.is_group() {
            return self.children(id).iter().any(|&c| self.hit(c, p, tol));
        }
        geometry::hit_test(e, self.offset_of(id), p, tol)
    }

    fn deepest_hit(&self, list: &[ElemId], p: PointF, tol: f64) -> Option<ElemId> {
        for &id in list.iter().rev() {
            if !self.hit(id, p, tol) {
                continue;
            }
            if self.element(id).is_some_and(Element::is_group) {
                return self.deepest_hit(self.children(id), p, tol);
            }
            return Some(id);
        }
        None
    }

    /// The top-most element at page point `p` (tolerance `tol` pixels for
    /// lines and outlines), with group semantics per `mode`.
    pub fn pick(&self, p: PointF, tol: f64, mode: PickMode) -> Option<ElemId> {
        let leaf = self.deepest_hit(&self.roots, p, tol)?;
        match mode {
            PickMode::Deepest => Some(leaf),
            PickMode::Outermost => Some(*self.ancestors(leaf).last().unwrap_or(&leaf)),
            PickMode::EnterGroup(g) => {
                let chain = self.ancestors(leaf);
                match chain.iter().position(|&a| a == g) {
                    // leaf is directly in g
                    Some(0) => Some(leaf),
                    // the ancestor just below g
                    Some(k) => Some(chain[k - 1]),
                    None => Some(*chain.last().unwrap_or(&leaf)),
                }
            }
        }
    }

    /// Top-level (or, with `within`, direct children of a group) elements
    /// whose bounds intersect (or, with `contained`, lie inside) the marquee.
    pub fn marquee(&self, r: RectF, contained: bool, within: Option<ElemId>) -> Vec<ElemId> {
        let list = match within {
            Some(g) => self.children(g),
            None => &self.roots,
        };
        list.iter()
            .copied()
            .filter(|&id| {
                self.element(id)
                    .is_some_and(|e| !e.editor.hidden && !e.editor.locked)
                    && self.absolute_bounds(id).is_some_and(|b| {
                        if contained {
                            r.contains_rect(&b)
                        } else {
                            r.intersects(&b)
                        }
                    })
            })
            .collect()
    }

    /// Reduces a selection to its top-most members (drops elements whose
    /// ancestor is selected) in z-order.
    pub fn top_level_of(&self, ids: &[ElemId]) -> Vec<ElemId> {
        let set: std::collections::HashSet<ElemId> = ids.iter().copied().collect();
        self.all_ids()
            .into_iter()
            .filter(|i| set.contains(i) && !self.ancestors(*i).iter().any(|a| set.contains(a)))
            .collect()
    }

    // ------------------------------------------------------------ identity

    /// Max `VisualElementId` and max `GenElemInst_N` over all elements.
    pub(crate) fn max_identities(&self) -> (i64, i64) {
        let mut id = 0;
        let mut n = 0;
        for s in self.slots.values() {
            id = id.max(s.elem.element_id().unwrap_or(0));
            n = n.max(s.elem.identifier_number().unwrap_or(0));
        }
        (id, n)
    }

    /// The next free `VisualElementId` and `GenElemInst_N` number
    /// (`max(counter, max used) + 1` — the stored counters are not always
    /// above the ids in use).
    pub(crate) fn next_identity(&self) -> (i64, i64) {
        let (max_id, max_n) = self.max_identities();
        (
            self.unique_id_generator().max(max_id) + 1,
            self.last_used_identifier().max(max_n) + 1,
        )
    }

    /// A copy of the entry with the counters raised to cover
    /// `last_id` / `last_n` (never lowered).
    pub(crate) fn entry_with_counters(&self, last_id: i64, last_n: i64) -> Node {
        let mut e = self.entry.clone();
        if let Some(o) = e.field_mut("Object") {
            if last_id > self.unique_id_generator() {
                tree::set_field_str(o, "UniqueIdGenerator", &last_id.to_string(), Form::Xml);
            }
            if last_n > self.last_used_identifier() {
                tree::set_field_i64(o, "LastUsedIdForIdentifier", last_n, Form::Xml);
            }
        }
        e
    }

    /// Identifiers in use.
    pub fn identifiers(&self) -> Vec<String> {
        self.slots
            .values()
            .map(|s| s.elem.identifier().to_string())
            .collect()
    }
}

/// Gives detached element trees fresh identities: new element GUIDs
/// (references inside the trees remapped consistently), owner = `owner`,
/// `VisualElementId` and `GenElemInst_N` counted up from `next_id` /
/// `next_n`.
pub(crate) fn assign_identity(
    elems: &mut [Element],
    owner: Guid,
    taken: &HashSet<Guid>,
    guids: &mut GuidGen,
    next_id: &mut i64,
    next_n: &mut i64,
) {
    // every GUID already in use (the page, its elements, the new trees) is
    // off limits for the fresh ones
    let mut used: HashSet<Guid> = taken.clone();
    used.insert(owner);
    let mut count: HashMap<Guid, usize> = HashMap::new();
    for e in elems.iter() {
        e.node().walk(&mut |n| {
            if let Some(g) = n.as_guid() {
                used.insert(g);
            }
        });
        count_guids(e.node(), &mut count);
    }
    // a GUID shared by several new elements (all stamped from one template)
    // cannot be remapped one-to-one: each occurrence gets its own GUID and
    // references to it are left alone (they are ambiguous anyway)
    for e in elems.iter_mut() {
        split_shared(e.node_mut(), &count, guids, &mut used);
    }
    // unique GUIDs are remapped consistently (frame selections and other
    // references inside the new trees follow)
    let mut map: HashMap<Guid, Guid> = HashMap::new();
    for (g, n) in &count {
        if *n == 1 && !g.is_nil() {
            map.insert(*g, guids.next_unused(&mut used));
        }
    }
    let mut keys: Vec<&Guid> = map.keys().collect();
    keys.sort();
    let pairs: Vec<(Guid, Guid)> = keys.into_iter().map(|k| (*k, map[k])).collect();
    for e in elems.iter_mut() {
        assign_rec(e, owner, &pairs, next_id, next_n);
    }
}

/// Element GUID occurrences in a tree (element objects and their
/// `Elements` children).
pub(crate) fn count_guids(n: &Node, count: &mut HashMap<Guid, usize>) {
    if let Some(g) = n
        .field("VisualElementIdentification")
        .and_then(Node::as_guid)
    {
        *count.entry(g).or_default() += 1;
    }
    if let Some(kids) = n.field("Elements") {
        for k in kids.children() {
            count_guids(k, count);
        }
    }
}

pub(crate) fn split_shared(
    n: &mut Node,
    count: &HashMap<Guid, usize>,
    guids: &mut GuidGen,
    used: &mut HashSet<Guid>,
) {
    if let Some(g) = n
        .field("VisualElementIdentification")
        .and_then(Node::as_guid)
        && (g.is_nil() || count.get(&g).copied().unwrap_or(0) > 1)
    {
        let fresh = guids.next_unused(used);
        tree::set_field_guid(n, "VisualElementIdentification", fresh);
    }
    if let Some(kids) = n.field_mut("Elements").and_then(Node::children_mut) {
        for k in kids {
            split_shared(k, count, guids, used);
        }
    }
}

fn assign_rec(
    e: &mut Element,
    owner: Guid,
    map: &[(Guid, Guid)],
    next_id: &mut i64,
    next_n: &mut i64,
) {
    for (from, to) in map {
        tree::replace_guid(e.node_mut(), *from, *to);
    }
    e.set_owner_guid(owner);
    e.set_element_id(*next_id);
    *next_id += 1;
    e.set_identifier(&format!("GenElemInst_{next_n}"));
    *next_n += 1;
    // GUID references inside the children were remapped by the pass above
    assign_children(e, owner, next_id, next_n);
}

fn assign_children(e: &mut Element, owner: Guid, next_id: &mut i64, next_n: &mut i64) {
    let form = e.form();
    let mut kids: Vec<Element> = e
        .take_child_nodes()
        .into_iter()
        .map(|n| Element::from_parts(n, form, EditorMeta::default()))
        .collect();
    for k in &mut kids {
        k.set_owner_guid(owner);
        k.set_element_id(*next_id);
        *next_id += 1;
        k.set_identifier(&format!("GenElemInst_{next_n}"));
        *next_n += 1;
        assign_children(k, owner, next_id, next_n);
    }
    e.set_child_nodes(kids.into_iter().map(Element::into_node).collect());
}

/// Translates a detached element (its own coordinates only; children are
/// relative and move with it).
pub(crate) fn translate_detached(e: &mut Element, dx: i32, dy: i32) {
    geometry::translate(e, dx, dy);
}

/// The top-left of detached elements' frames.
pub(crate) fn detached_origin(elems: &[Element]) -> Option<Point> {
    let x = elems.iter().map(|e| geometry::frame(e).x).min()?;
    let y = elems.iter().map(|e| geometry::frame(e).y).min()?;
    Some(Point::new(x, y))
}
