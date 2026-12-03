//! [`Element`]: one CODESYS visual element, owned losslessly as its archive
//! object (`{f86c2928…}`: member list + trailer).

use serde::{Deserialize, Serialize};
use visusys_archive::{Guid, Node};

use crate::error::{ModelError, Result};
use crate::ids::{self, class};
use crate::tree::{self, Form};

/// Editor-only per-element data (never written to CODESYS formats; kept in
/// the `.visusys` project file).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditorMeta {
    /// Locked against selection/moving in the canvas.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Hidden in the editor canvas.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Free text note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Unknown keys from newer project files (preserved).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// One visual element.
///
/// The archive object is the source of truth: every typed accessor reads and
/// writes this tree, unknown members and trailer fields are carried along
/// untouched. A *detached* element (clipboard, factory, `extract`) holds its
/// group children in its `Elements` list; inside a [`crate::Page`] the
/// children live in the page tree and the list is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    node: Node,
    form: Form,
    /// Editor-only data.
    pub editor: EditorMeta,
}

/// Reads a member `Id` as u32 (ids are CRC-32 values stored as `long`).
pub(crate) fn member_id(member: &Node) -> Option<u32> {
    member
        .field("Id")
        .and_then(Node::as_i64)
        .and_then(|v| u32::try_from(v).ok())
}

impl Element {
    /// Wraps an element object (`{f86c2928…}`), detecting its form.
    pub fn from_node(node: Node) -> Result<Element> {
        if node.type_name() != Some(class::ELEMENT) {
            return Err(ModelError::invalid(format!(
                "not a visual element object: {:?}",
                node.type_name()
            )));
        }
        let form = Form::detect(&node);
        Ok(Element {
            node,
            form,
            editor: EditorMeta::default(),
        })
    }

    /// Wraps an element object known to be in `form`.
    pub(crate) fn from_parts(node: Node, form: Form, editor: EditorMeta) -> Element {
        Element { node, form, editor }
    }

    /// The archive object.
    pub fn node(&self) -> &Node {
        &self.node
    }

    /// Mutable archive object. Changing it directly bypasses the model's
    /// invariants; prefer the typed setters.
    pub fn node_mut(&mut self) -> &mut Node {
        &mut self.node
    }

    /// Consumes the element and returns its archive object.
    pub fn into_node(self) -> Node {
        self.node
    }

    /// The form of the archive object.
    pub fn form(&self) -> Form {
        self.form
    }

    /// Converts the element (and its detached children) to `form`.
    pub fn to_form(&self, form: Form) -> Result<Element> {
        if form == self.form {
            return Ok(self.clone());
        }
        let mut node = form.convert(&self.node)?;
        node.set_name(self.node.name());
        Ok(Element {
            node,
            form,
            editor: self.editor.clone(),
        })
    }

    // ------------------------------------------------------------ trailer

    /// `VisualElementTypeName` (`VisuFbElemSimple`).
    pub fn type_name(&self) -> &str {
        tree::field_str(&self.node, "VisualElementTypeName").unwrap_or("")
    }

    /// `VisualElementName` (toolbox name, `Rectangle`).
    pub fn element_name(&self) -> &str {
        tree::field_str(&self.node, "VisualElementName").unwrap_or("")
    }

    /// `VisualElementIdentifier` (`GenElemInst_7`) — the instance name shown
    /// as "Element name" in the IDE.
    pub fn identifier(&self) -> &str {
        tree::field_str(&self.node, "VisualElementIdentifier").unwrap_or("")
    }

    /// Sets `VisualElementIdentifier`.
    pub fn set_identifier(&mut self, s: &str) -> bool {
        tree::set_field_str(&mut self.node, "VisualElementIdentifier", s, self.form)
    }

    /// The number N of a `GenElemInst_N` identifier.
    pub fn identifier_number(&self) -> Option<i64> {
        self.identifier()
            .strip_prefix("GenElemInst_")
            .and_then(|n| n.parse().ok())
    }

    /// `VisualElementIdentification` (element GUID).
    pub fn guid(&self) -> Option<Guid> {
        self.node
            .field("VisualElementIdentification")
            .and_then(Node::as_guid)
    }

    /// Sets the element GUID.
    pub fn set_guid(&mut self, g: Guid) -> bool {
        tree::set_field_guid(&mut self.node, "VisualElementIdentification", g)
    }

    /// `VisualElementOwningObjectGuid`.
    pub fn owner_guid(&self) -> Option<Guid> {
        self.node
            .field("VisualElementOwningObjectGuid")
            .and_then(Node::as_guid)
    }

    /// Sets the owning object GUID (this element only).
    pub fn set_owner_guid(&mut self, g: Guid) -> bool {
        tree::set_field_guid(&mut self.node, "VisualElementOwningObjectGuid", g)
    }

    /// `VisualElementId` (unique per page).
    pub fn element_id(&self) -> Option<i64> {
        self.node.field("VisualElementId").and_then(Node::as_i64)
    }

    /// Sets `VisualElementId`.
    pub fn set_element_id(&mut self, id: i64) -> bool {
        tree::set_field_i64(&mut self.node, "VisualElementId", id, self.form)
    }

    /// `ElementVersion` (1 for elements written by 3.5.22).
    pub fn element_version(&self) -> Option<i64> {
        self.node.field("ElementVersion").and_then(Node::as_i64)
    }

    /// `VisualElementIsRectangle`.
    pub fn is_rectangle_flag(&self) -> Option<bool> {
        self.node
            .field("VisualElementIsRectangle")
            .and_then(Node::as_bool)
    }

    /// Sets `VisualElementIsRectangle`.
    pub(crate) fn set_rectangle_flag(&mut self, v: bool) -> bool {
        tree::set_field_bool(&mut self.node, "VisualElementIsRectangle", v, self.form)
    }

    /// `true` for `VisuFbGroup`.
    pub fn is_group(&self) -> bool {
        self.type_name().eq_ignore_ascii_case("VisuFbGroup")
    }

    // ------------------------------------------------------------ members

    fn member_list(&self) -> Option<&Node> {
        self.node.at("VisualElemMemberList/VisualElemMemberList")
    }

    fn member_list_mut(&mut self) -> Option<&mut Vec<Node>> {
        self.node
            .at_mut("VisualElemMemberList/VisualElemMemberList")
            .and_then(Node::children_mut)
    }

    /// The member objects (`{c694e3a2…}` with `Id` and `Value`) in stored
    /// order.
    pub fn members(&self) -> &[Node] {
        self.member_list().map(Node::children).unwrap_or(&[])
    }

    /// The ids of all members in stored order.
    pub fn member_ids(&self) -> Vec<u32> {
        self.members().iter().filter_map(member_id).collect()
    }

    /// `true` if member `id` is present.
    pub fn has_member(&self, id: u32) -> bool {
        self.members().iter().any(|m| member_id(m) == Some(id))
    }

    /// The `Value` node of member `id`.
    pub fn member(&self, id: u32) -> Option<&Node> {
        self.members()
            .iter()
            .find(|m| member_id(m) == Some(id))
            .and_then(|m| m.field("Value"))
    }

    /// Mutable `Value` node of member `id`.
    pub fn member_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.member_list_mut()?
            .iter_mut()
            .find(|m| member_id(m) == Some(id))
            .and_then(|m| m.field_mut("Value"))
    }

    /// Sets the `Value` node of member `id` (renamed to `Value`), inserting
    /// the member if missing. New members are appended, except in XML-form
    /// lists that are sorted the way the IDE export sorts them (by the
    /// decimal text of the id), where the sort position is kept. Returns
    /// `true` if the tree changed.
    pub fn set_member(&mut self, id: u32, mut value: Node) -> bool {
        value.set_name(Some("Value"));
        if let Some(v) = self.member_mut(id) {
            if *v == value {
                return false;
            }
            *v = value;
            return true;
        }
        let form = self.form;
        if self.member_list().is_none() {
            self.ensure_member_list();
        }
        let Some(list) = self.member_list_mut() else {
            return false;
        };
        let member = Node::object(
            None,
            class::MEMBER,
            vec![
                tree::scalar(form, Some("Id"), "long", id.to_string()),
                value,
            ],
        );
        let key = id.to_string();
        let sorted = form == Form::Xml
            && list.len() > 1
            && list
                .windows(2)
                .all(|w| match (member_id(&w[0]), member_id(&w[1])) {
                    (Some(a), Some(b)) => a.to_string() <= b.to_string(),
                    _ => false,
                });
        let pos = if sorted {
            list.iter()
                .position(|m| member_id(m).is_some_and(|i| i.to_string() > key))
                .unwrap_or(list.len())
        } else {
            list.len()
        };
        list.insert(pos, member);
        true
    }

    fn ensure_member_list(&mut self) {
        let form = self.form;
        let Some(fields) = self.node.children_mut() else {
            return;
        };
        let list = Node::list(Some("VisualElemMemberList"), class::MEMBER_LIST, Vec::new());
        let wrapper = Node::object(
            Some("VisualElemMemberList"),
            class::MEMBER_LIST_WRAPPER,
            vec![list],
        );
        let wrapper = form.adapt(wrapper);
        if let Some(f) = fields
            .iter_mut()
            .find(|f| f.name() == Some("VisualElemMemberList"))
        {
            *f = wrapper;
        } else {
            let pos = fields
                .iter()
                .position(|f| f.name() == Some("VisualElementName"))
                .unwrap_or(fields.len());
            fields.insert(pos, wrapper);
        }
    }

    /// Removes member `id`; returns its `Value` node.
    pub fn remove_member(&mut self, id: u32) -> Option<Node> {
        let list = self.member_list_mut()?;
        let pos = list.iter().position(|m| member_id(m) == Some(id))?;
        let m = list.remove(pos);
        m.field("Value").cloned()
    }

    // ------------------------------------------------------------ children

    /// The child element objects in the `Elements` list (detached form).
    pub fn child_nodes(&self) -> &[Node] {
        self.node
            .field("Elements")
            .map(Node::children)
            .unwrap_or(&[])
    }

    /// The detached children as elements (skipping anything that is not an
    /// element object).
    pub fn children(&self) -> Vec<Element> {
        self.child_nodes()
            .iter()
            .filter(|n| n.type_name() == Some(class::ELEMENT))
            .map(|n| Element::from_parts(n.clone(), self.form, EditorMeta::default()))
            .collect()
    }

    /// Takes the `Elements` list items out (leaving the list empty).
    pub(crate) fn take_child_nodes(&mut self) -> Vec<Node> {
        match self.node.field_mut("Elements").and_then(Node::children_mut) {
            Some(c) => std::mem::take(c),
            None => Vec::new(),
        }
    }

    /// Replaces the `Elements` list items.
    pub(crate) fn set_child_nodes(&mut self, nodes: Vec<Node>) {
        if let Some(c) = self.node.field_mut("Elements").and_then(Node::children_mut) {
            *c = nodes;
        } else if !nodes.is_empty()
            && let Some(fields) = self.node.children_mut()
        {
            let list = Node::list(Some("Elements"), "System.Collections.ArrayList", nodes);
            let pos = fields
                .iter()
                .position(|f| f.name() == Some("VisualElementDescription"))
                .unwrap_or(0);
            fields.insert(pos, list);
        }
    }

    // ------------------------------------------------------------ inputs

    /// The `VisualElementInputActions` dictionary node.
    pub fn input_actions_node(&self) -> Option<&Node> {
        self.node.field("VisualElementInputActions")
    }

    /// Mutable `VisualElementInputActions` dictionary node.
    pub fn input_actions_node_mut(&mut self) -> Option<&mut Node> {
        self.node.field_mut("VisualElementInputActions")
    }

    /// The `ConfiguredComplexInputs` array node.
    pub fn complex_inputs_node(&self) -> Option<&Node> {
        self.node.field("ConfiguredComplexInputs")
    }

    /// Mutable `ConfiguredComplexInputs` array node.
    pub fn complex_inputs_node_mut(&mut self) -> Option<&mut Node> {
        self.node.field_mut("ConfiguredComplexInputs")
    }

    // ------------------------------------------------------------ helpers

    /// Integer value of member `id` (any stored width, text or typed).
    pub fn member_i64(&self, id: u32) -> Option<i64> {
        self.member(id).and_then(Node::as_i64)
    }

    /// Text value of member `id` (string scalars only).
    pub fn member_str(&self, id: u32) -> Option<&str> {
        self.member(id).and_then(Node::as_str)
    }

    /// Sets an integer member keeping its stored type; a missing member is
    /// created with type `ty` (`int`, `short`, `uint` …). Out-of-range values
    /// for the stored type are clamped.
    pub(crate) fn set_member_i64(&mut self, id: u32, v: i64, ty: &str) -> bool {
        let form = self.form;
        if let Some(n) = self.member_mut(id) {
            if n.as_i64() == Some(v) {
                return false;
            }
            if n.set_i64(v).is_ok() {
                return true;
            }
            let t = n.type_name().unwrap_or(ty).to_string();
            let clamped = clamp_to_type(&t, v);
            if n.set_i64(clamped).is_ok() {
                return true;
            }
            *n = tree::scalar(form, Some("Value"), ty, v.to_string());
            return true;
        }
        let ty_ok = clamp_to_type(ty, v);
        self.set_member(id, tree::scalar(form, Some("Value"), ty, ty_ok.to_string()))
    }

    /// Sets a string member (creating it as `string`).
    pub(crate) fn set_member_str(&mut self, id: u32, s: &str) -> bool {
        let form = self.form;
        if let Some(n) = self.member_mut(id) {
            if n.as_str() == Some(s) {
                return false;
            }
            if matches!(n, Node::Scalar(_)) && n.value().is_some_and(|v| !v.is_primitive()) {
                let _ = n.set_str(s);
                return true;
            }
        }
        self.set_member(id, tree::scalar(form, Some("Value"), "string", s))
    }

    /// Recomputes `VisualElementIsRectangle` from the element type geometry
    /// (False for `Polygon`, `Pie` and `Line` geometries).
    pub(crate) fn fix_rectangle_flag(&mut self, geometry: Option<&str>) -> bool {
        let Some(g) = geometry else { return false };
        let want = !matches!(g, "Polygon" | "Pie" | "Line");
        if self.is_rectangle_flag().is_some() {
            self.set_rectangle_flag(want)
        } else {
            false
        }
    }

    /// Ids of the point members `<base>.pPoints.[k].iX/iY` for k = 0…
    pub fn point_id(base: &str, k: usize, y: bool) -> u32 {
        visusys_schema::property_id(&format!(
            "{base}.pPoints.[{k}].{}",
            if y { "iY" } else { "iX" }
        ))
    }

    /// Renews the GlobalTextList ids of the static text and tooltip after
    /// their text changed (or the element was duplicated): a non-empty text
    /// gets the id `''` — the unregistered state the IDE itself writes for a
    /// freshly inserted element; it assigns and registers a real id on
    /// paste/import — an empty text has no id member (as in every CODESYS
    /// file).
    pub(crate) fn clear_text_id(&mut self) -> bool {
        let mut c = false;
        for (text, id) in TEXT_ID_PAIRS {
            c |= self.renew_text_id(text, id);
        }
        c
    }

    /// The text ids of a copy (duplicate, array duplicate): a non-empty
    /// static text or tooltip gets the unregistered id `''` (the IDE
    /// registers a fresh one on paste/import), an empty one none. Detached
    /// children included. Returns `true` if changed.
    pub fn renew_text_ids(&mut self) -> bool {
        let mut c = self.clear_text_id();
        if !self.child_nodes().is_empty() {
            let form = self.form;
            let mut kids = self.take_child_nodes();
            for k in &mut kids {
                if k.type_name() == Some(class::ELEMENT) {
                    let mut e = Element::from_parts(k.clone(), form, EditorMeta::default());
                    if e.renew_text_ids() {
                        *k = e.into_node();
                        c = true;
                    }
                }
            }
            self.set_child_nodes(kids);
        }
        c
    }

    /// See [`Element::clear_text_id`], for one text/id pair.
    pub(crate) fn renew_text_id(&mut self, text: u32, id: u32) -> bool {
        if self.member_str(text).is_some_and(|t| !t.is_empty()) {
            self.set_member_str(id, "")
        } else {
            self.remove_member(id).is_some()
        }
    }

    /// Adds the missing GlobalTextList id members: CODESYS 3.5.22.30
    /// silently drops a pasted element whose static text (or tooltip) is
    /// non-empty but which lacks `_pstTextId` (`_pstTooltipId`) — verified
    /// live. A missing id is written as `''` (unregistered); existing ids are
    /// never touched, so CODESYS data stays byte-identical. Detached
    /// children (groups) are normalised too. Returns `true` if changed.
    pub fn normalize_text_ids(&mut self) -> bool {
        let mut c = false;
        for (text, id) in TEXT_ID_PAIRS {
            if self.member_str(text).is_some_and(|t| !t.is_empty()) && !self.has_member(id) {
                c |= self.set_member_str(id, "");
            }
        }
        if !self.child_nodes().is_empty() {
            let form = self.form;
            let mut kids = self.take_child_nodes();
            for k in &mut kids {
                if k.type_name() == Some(class::ELEMENT) {
                    let mut e = Element::from_parts(k.clone(), form, EditorMeta::default());
                    if e.normalize_text_ids() {
                        *k = e.into_node();
                        c = true;
                    }
                }
            }
            self.set_child_nodes(kids);
        }
        c
    }
}

/// `(text member, GlobalTextList id member)` pairs of every element:
/// `m_StaticTexts.pstText` / `_pstTextId`, `m_StaticTexts.pstToolTip` /
/// `_pstTooltipId` (corpus: all 6,253 non-empty texts and all 72 non-empty
/// tooltips carry their id; no empty one does).
pub const TEXT_ID_PAIRS: [(u32, u32); 2] =
    [(ids::TEXT, ids::TEXT_ID), (ids::TOOLTIP, ids::TOOLTIP_ID)];

/// [`Element::normalize_text_ids`] on every element below `root` (a page
/// entry, an element list …).
pub(crate) fn normalize_text_ids_tree(root: &mut Node) -> bool {
    if root.type_name() == Some(class::ELEMENT) {
        return normalize_text_ids_node(root);
    }
    let mut c = false;
    if let Some(kids) = root.children_mut() {
        for k in kids {
            c |= normalize_text_ids_tree(k);
        }
    }
    c
}

/// [`Element::normalize_text_ids`] on an element object in any form.
pub(crate) fn normalize_text_ids_node(node: &mut Node) -> bool {
    if node.type_name() != Some(class::ELEMENT) {
        return false;
    }
    let form = Form::detect(node);
    let mut e = Element::from_parts(node.clone(), form, EditorMeta::default());
    if e.normalize_text_ids() {
        let name = node.name().map(str::to_string);
        *node = e.into_node();
        node.set_name(name.as_deref());
        true
    } else {
        false
    }
}

/// Clamps `v` to the range of the .NET integer type `ty`.
pub(crate) fn clamp_to_type(ty: &str, v: i64) -> i64 {
    match ty {
        "sbyte" => v.clamp(i64::from(i8::MIN), i64::from(i8::MAX)),
        "byte" => v.clamp(0, i64::from(u8::MAX)),
        "short" => v.clamp(i64::from(i16::MIN), i64::from(i16::MAX)),
        "ushort" => v.clamp(0, i64::from(u16::MAX)),
        "int" => v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)),
        "uint" => v.clamp(0, i64::from(u32::MAX)),
        "ulong" => v.max(0),
        _ => v,
    }
}
