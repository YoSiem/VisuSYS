//! Frame / tab-control references: writing the referenced visualizations
//! and their interface parameters exactly as CODESYS stores them.
//!
//! Shapes (verified on the 3.5.22.30 frame capture and ~3,400 references in
//! the WAGO corpus):
//!
//! * member `m_References` (363316305): `StructuredTypeNode` with a
//!   `DynamicArrayNode` `pReferences` (counter node `iCount` = n, a
//!   `ChildTemplate` VisualizationNode, instantiated `[k]` nodes) and a
//!   sibling `iCount` basic node (= n);
//! * member `m_References.pReferences.[k]` (crc32 of that path) per reference:
//!   the same VisualizationNode `{f8db32ff}` as `[k]` in the tree (the tree
//!   copy without parameter values) —
//!   `VisNodeRefs33` = visualization name, `TypeNodeName` `[k]`,
//!   `TypeNodeIdLong` crc32(path), children = the target's interface
//!   members (tab controls: first the `[k]` `VisuStructTab` node);
//! * one `BasicTypeNode` per interface member: `Flags` 1 = `VAR_INPUT`,
//!   2 = `VAR_IN_OUT`; `TypeClass` `Reference` for `VAR_IN_OUT`, else the
//!   class of the type (`Bool`, `Int`, `String`, `Userdef` …);
//!   `QualifiedName` = `Name` = the declared type text; `TypeNodeId`
//!   255, 256, …; `TypeNodeIdLong` = crc32(`m_References.pReferences.[k].<name>`);
//!   `BasicTypeNodeValue` = the assigned expression (string) or null;
//!   3.5.22 adds the attribute `Editor_TypeMatchVariable = true`;
//! * the assigned expression also as flat member with that id (string);
//!   unassigned parameters have no flat member;
//! * `VisualElementFrameInformation/ContainedVisualizations33` = the
//!   referenced names in order.
//!
//! `VAR_OUTPUT` members were never observed as frame parameters; they are
//! written with `Flags` 4 (ASSUMED) only if the caller passes them.

use std::collections::HashMap;

use visusys_archive::{Entry, Node};
use visusys_schema::property_id;

use crate::document::{ChangeReport, Document, Tx};
use crate::element::Element;
use crate::error::{ModelError, Result};
use crate::ids::{self, class};
use crate::page::{ElemId, PageId};
use crate::props;
use crate::templates::TemplateStore;
use crate::tree::{self, Form};

/// Class id of a VisualizationNode.
pub const VISUALIZATION_NODE: &str = "{f8db32ff-bdd5-49e9-9014-6d9a6dea5d8c}";
const TYPE_NODE_TYPE: &str = "{b12a9636-e818-4598-ae0d-fb6a2446102c}";
const TYPE_CLASS: &str = "{16f7aa24-038f-444e-9d81-b001bc091d35}";
const ATTRS: &str = "{c1464dbe-c10d-4717-be8f-63efe8638434}";
const ATTRS_DATA: &str = "{02a85e84-ef2d-46fc-93f2-acb0bbff3eda}";
const FRAME_INFO: &str = "{7fd6515d-f891-4717-b53f-b14197c6706c}";
/// `m_References.iCount` / `m_References.pReferences` counter.
const ICOUNT: u32 = 87295452;

/// Scope of an interface member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamScope {
    /// `VAR_INPUT` (Flags 1).
    VarInput,
    /// `VAR_IN_OUT` (Flags 2, TypeClass `Reference`).
    VarInOut,
    /// `VAR_OUTPUT` (Flags 4, ASSUMED — never observed in frames).
    VarOutput,
}

impl ParamScope {
    /// The `Flags` value of the parameter type node.
    pub fn flags(self) -> i64 {
        match self {
            ParamScope::VarInput => 1,
            ParamScope::VarInOut => 2,
            ParamScope::VarOutput => 4,
        }
    }

    /// From a stored `Flags` value.
    pub fn from_flags(f: i64) -> Option<ParamScope> {
        match f {
            1 => Some(ParamScope::VarInput),
            2 => Some(ParamScope::VarInOut),
            4 => Some(ParamScope::VarOutput),
            _ => None,
        }
    }
}

/// One interface parameter of a referenced visualization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameParameter {
    /// Interface variable name.
    pub name: String,
    /// Declared type text (`REAL`, `STRING(80)`, `Lib.FbX`).
    pub iec_type: String,
    /// Scope.
    pub scope: ParamScope,
    /// Assigned expression; `None` (or empty) = unassigned.
    pub value_expression: Option<String>,
}

/// One referenced visualization with its parameters (interface order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameReference {
    /// Visualization name (`VisNodeRefs33`).
    pub visu_name: String,
    /// Parameters.
    pub parameters: Vec<FrameParameter>,
}

/// How CODESYS stores a parameter: a `REFERENCE TO T` member (in any
/// scope) is stored like `VAR_IN_OUT` — `Flags` 2, `TypeClass`
/// `Reference`, type text `T` (verified on the WAGO corpus).
pub fn stored_form(p: &FrameParameter) -> (ParamScope, String) {
    let t = p.iec_type.trim();
    let upper = t.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("REFERENCE TO ") {
        let n = t.len() - rest.len();
        return (ParamScope::VarInOut, t[n..].trim().to_string());
    }
    (p.scope, t.to_string())
}

/// The `TypeClass` CODESYS stores for a parameter.
pub fn type_class(iec_type: &str, scope: ParamScope) -> String {
    if scope == ParamScope::VarInOut {
        return "Reference".into();
    }
    let t = iec_type.trim().to_ascii_uppercase();
    let base = t.split('(').next().unwrap_or("").trim().to_string();
    let base = base.split('[').next().unwrap_or("").trim();
    match base {
        "BOOL" => "Bool",
        "BYTE" => "Byte",
        "WORD" => "Word",
        "DWORD" => "DWord",
        "LWORD" => "LWord",
        "SINT" => "SInt",
        "USINT" => "USInt",
        "INT" => "Int",
        "UINT" => "UInt",
        "DINT" => "DInt",
        "UDINT" => "UDInt",
        "LINT" => "LInt",
        "ULINT" => "ULInt",
        "REAL" => "Real",
        "LREAL" => "LReal",
        "STRING" => "String",
        "WSTRING" => "WString",
        "TIME" => "Time",
        "LTIME" => "LTime",
        "DATE" => "Date",
        "DT" | "DATE_AND_TIME" => "DateAndTime",
        "TOD" | "TIME_OF_DAY" => "TimeOfDay",
        _ if t.starts_with("POINTER") => "Pointer",
        _ if t.starts_with("REFERENCE") => "Reference",
        _ if t.starts_with("ARRAY") => "Array",
        _ => "Userdef",
    }
    .to_string()
}

/// Fallback interface reader: extracts `VAR_INPUT`, `VAR_IN_OUT` (also
/// `VAR_IN_OUT CONSTANT`) and `VAR_OUTPUT` `name : type` pairs, in
/// declaration order, from an interface declaration text. Comments,
/// pragmas and initial values are skipped; anything it does not understand
/// is ignored. `REFERENCE TO T` members come back as `VAR_IN_OUT` of `T`
/// (see [`stored_form`]). Callers with a real symbol model (visusys-symbols) should
/// pass their own data instead.
pub fn parse_interface(text: &str) -> Vec<FrameParameter> {
    let cleaned = strip_comments(text);
    let mut out = Vec::new();
    let mut scope: Option<ParamScope> = None;
    let mut pending = String::new();
    let flush = |pending: &mut String, scope: Option<ParamScope>, out: &mut Vec<FrameParameter>| {
        let decl = std::mem::take(pending);
        let Some(sc) = scope else { return };
        let Some((names, ty)) = decl.split_once(':') else {
            return;
        };
        let ty = ty.split(":=").next().unwrap_or("").trim().to_string();
        if ty.is_empty() {
            return;
        }
        for n in names.split(',') {
            let n = n.split_whitespace().next().unwrap_or("");
            if !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_') {
                let p = FrameParameter {
                    name: n.to_string(),
                    iec_type: ty.clone(),
                    scope: sc,
                    value_expression: None,
                };
                let (scope, iec_type) = stored_form(&p);
                out.push(FrameParameter {
                    scope,
                    iec_type,
                    ..p
                });
            }
        }
    };
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let up = word.to_ascii_uppercase();
            let at_start = pending.trim().is_empty();
            if up == "END_VAR" {
                // a last declaration without ';' is accepted by CODESYS
                if pending.contains(':') {
                    flush(&mut pending, scope, &mut out);
                }
                pending.clear();
                scope = None;
            } else if up == "VAR" || up.starts_with("VAR_") {
                pending.clear();
                scope = match up.as_str() {
                    "VAR_INPUT" => Some(ParamScope::VarInput),
                    "VAR_IN_OUT" => Some(ParamScope::VarInOut),
                    "VAR_OUTPUT" => Some(ParamScope::VarOutput),
                    _ => None,
                };
            } else if at_start && matches!(up.as_str(), "CONSTANT" | "RETAIN" | "PERSISTENT") {
                // block qualifiers
            } else {
                pending.push_str(&word);
            }
            continue;
        }
        if c == ';' {
            flush(&mut pending, scope, &mut out);
        } else {
            pending.push(c);
        }
        i += 1;
    }
    out
}

/// The frame parameters of a visualization interface: [`parse_interface`]
/// without `VAR_OUTPUT` members (never observed as frame parameters).
pub fn interface_frame_parameters(text: &str) -> Vec<FrameParameter> {
    parse_interface(text)
        .into_iter()
        .filter(|p| p.scope != ParamScope::VarOutput)
        .collect()
}

fn strip_comments(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut depth = 0usize;
    let mut in_str: Option<char> = None;
    while i < b.len() {
        let c = b[i];
        let n = b.get(i + 1).copied();
        if depth > 0 {
            if c == '(' && n == Some('*') {
                depth += 1;
                i += 2;
            } else if c == '*' && n == Some(')') {
                depth -= 1;
                i += 2;
            } else {
                if c == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            continue;
        }
        if let Some(q) = in_str {
            out.push(c);
            if c == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        match (c, n) {
            ('(', Some('*')) => {
                depth = 1;
                i += 2;
            }
            ('/', Some('/')) => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            }
            ('{', _) => {
                while i < b.len() && b[i] != '}' {
                    i += 1;
                }
                i += 1;
            }
            ('\'', _) | ('"', _) => {
                in_str = Some(c);
                out.push(c);
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn reference_path(k: usize) -> String {
    format!("m_References.pReferences.[{k}]")
}

/// Id of the VisualizationNode member of reference `k`.
pub fn reference_id(k: usize) -> u32 {
    property_id(&reference_path(k))
}

/// Id of parameter `name` of reference `k` (same as
/// `visusys_schema::Repository::frame_parameter_id`).
pub fn parameter_id(k: usize, name: &str) -> u32 {
    property_id(&format!("{}.{name}", reference_path(k)))
}

fn empty_attrs(flags: u64, entries: Vec<(&str, &str)>) -> Node {
    Node::object(
        Some("TypeNodeAttributes"),
        ATTRS,
        vec![
            Node::scalar(Some("AttrFlags"), "ulong", flags.to_string()),
            Node::dictionary(
                Some("TypeNodeAttributesData"),
                ATTRS_DATA,
                entries
                    .into_iter()
                    .map(|(k, v)| Entry::new(Node::string(None, k), Node::string(None, v)))
                    .collect(),
            ),
            Node::bool(Some("ConvDone"), true),
        ],
    )
}

/// The `BasicTypeNode` of a parameter (XML form).
pub fn parameter_node(k: usize, ordinal: usize, p: &FrameParameter) -> Node {
    let value = match p.value_expression.as_deref().filter(|v| !v.is_empty()) {
        Some(v) => Node::string(Some("BasicTypeNodeValue"), v),
        None => Node::null(Some("BasicTypeNodeValue")),
    };
    let (scope, ty) = stored_form(p);
    let ty = ty.as_str();
    Node::object(
        None,
        class::BASIC_TYPE_NODE,
        vec![
            Node::long(Some("Flags"), scope.flags()),
            value,
            Node::bool(Some("BasicTypeNodeAcceptsExpression"), true),
            Node::null(Some("BasicTypeNodeFastAccess")),
            Node::array(Some("BasicTypeNodeEnumValues"), "string", Vec::new()),
            Node::null(Some("EnumValueDisplayTextIds")),
            Node::null(Some("EnumValueVisibilityAttributeValues")),
            Node::null(Some("EnumValueLibraryId")),
            Node::null(Some("DynamicEnumMemberVisibilityCheckerTypeGuid")),
            Node::null(Some("EnumValueDisplayName")),
            Node::list(
                Some("TypeNodeChildren"),
                "System.Collections.ArrayList",
                Vec::new(),
            ),
            Node::object(
                Some("TypeNodeType"),
                TYPE_NODE_TYPE,
                vec![
                    Node::scalar(Some("TypeClass"), TYPE_CLASS, type_class(ty, scope)),
                    Node::string(Some("QualifiedName"), ty),
                    Node::string(Some("Name"), ty),
                ],
            ),
            Node::string(Some("TypeNodeName"), p.name.as_str()),
            empty_attrs(0, vec![("Editor_TypeMatchVariable", "true")]),
            Node::short(
                Some("TypeNodeId"),
                (255 + ordinal).min(i16::MAX as usize) as i16,
            ),
            Node::long(Some("TypeNodeIdLong"), i64::from(parameter_id(k, &p.name))),
            Node::null(Some("LibraryId")),
            Node::null(Some("ElementId")),
            Node::null(Some("DisplayTextId")),
            Node::null(Some("DescriptionTextID")),
            Node::bool(Some("DescriptionUseParent"), false),
        ],
    )
}

/// The VisualizationNode of reference `k`, built from the element's
/// `ChildTemplate` (XML form). `tab` is the tab-control `[k]` struct child.
pub fn reference_node(template: &Node, k: usize, r: &FrameReference, tab: Option<Node>) -> Node {
    let mut n = template.clone();
    n.set_name(None);
    if let Some(f) = n.field_mut("VisNodeRefs33") {
        *f = Node::string(Some("VisNodeRefs33"), r.visu_name.as_str());
    }
    if let Some(f) = n.field_mut("TypeNodeName") {
        let _ = f.set_str(format!("[{k}]"));
    }
    if let Some(f) = n.field_mut("TypeNodeIdLong") {
        let _ = f.set_i64(i64::from(reference_id(k)));
    }
    let mut kids: Vec<Node> = tab.into_iter().collect();
    kids.extend(
        r.parameters
            .iter()
            .enumerate()
            .map(|(i, p)| parameter_node(k, i, p)),
    );
    if let Some(c) = n.field_mut("TypeNodeChildren").and_then(Node::children_mut) {
        *c = kids;
    }
    n
}

fn is_tab_control(e: &Element) -> bool {
    e.type_name().eq_ignore_ascii_case("VisuFbTabControl")
}

/// `true` for element types that carry `m_References`.
pub fn has_references(e: &Element) -> bool {
    e.has_member(ids::REFERENCES)
        || matches!(
            e.type_name().to_ascii_lowercase().as_str(),
            "visufbframe" | "visufbtabcontrol"
        )
}

fn template_references(e: &Element) -> Option<Node> {
    let t = TemplateStore::builtin().find(e.type_name(), None)?;
    let te = t.element().ok()?.to_form(Form::Xml).ok()?;
    te.member(ids::REFERENCES).cloned()
}

/// The tab struct (`Tabs.Tabs.[k]`) of a tab control, renamed for use as
/// the first child of reference `k`.
fn tab_child(e: &Element, k: usize) -> Option<Node> {
    let tabs = e.member(property_id("Tabs"))?;
    let arr = tabs
        .field("TypeNodeChildren")?
        .children()
        .iter()
        .find(|c| c.type_name() == Some(class::DYNAMIC_ARRAY_NODE))?;
    let mut n = arr.field("TypeNodeChildren")?.children().get(k)?.clone();
    if let Some(f) = n.field_mut("TypeNodeIdLong") {
        let _ = f.set_i64(i64::from(property_id(&format!(
            "{}.[{k}]",
            reference_path(k)
        ))));
    }
    Some(Form::Xml.convert(&n).unwrap_or(n))
}

/// Writes the references of a frame / tab-control element: the
/// `m_References` tree, one VisualizationNode member per reference, the flat
/// parameter members (assigned ones only; stale ones removed) and
/// `ContainedVisualizations33`. Returns `true` if the element changed.
pub fn set_frame_references(e: &mut Element, refs: &[FrameReference]) -> Result<bool> {
    if !has_references(e) {
        return Err(ModelError::invalid(format!(
            "{} has no frame references",
            e.type_name()
        )));
    }
    let form = e.form();
    let before = e.clone();
    // the type tree (XML form while editing)
    let tree_node = match e.member(ids::REFERENCES) {
        Some(n) => Form::Xml.convert(n)?,
        None => {
            template_references(e).ok_or_else(|| ModelError::not_found("m_References template"))?
        }
    };
    let mut tree_node = tree_node;
    let n = refs.len();
    let mut template = None;
    if let Some(children) = tree_node
        .field_mut("TypeNodeChildren")
        .and_then(Node::children_mut)
    {
        for c in children.iter_mut() {
            if c.type_name() == Some(class::DYNAMIC_ARRAY_NODE) {
                template = c.field("ChildTemplate").cloned();
            }
        }
    }
    let template =
        template.ok_or_else(|| ModelError::invalid("m_References without ChildTemplate"))?;
    let tab = is_tab_control(e);
    let nodes: Vec<Node> = refs
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let t = if tab { tab_child(e, k) } else { None };
            reference_node(&template, k, r, t)
        })
        .collect();
    // the copy inside the type tree carries no values (as CODESYS writes it:
    // 4,907 of 5,369 corpus parameters); the values live in the reference
    // members and the flat parameter members
    let tree_nodes: Vec<Node> = refs
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let t = if tab { tab_child(e, k) } else { None };
            let blank = FrameReference {
                visu_name: r.visu_name.clone(),
                parameters: r
                    .parameters
                    .iter()
                    .map(|p| FrameParameter {
                        value_expression: None,
                        ..p.clone()
                    })
                    .collect(),
            };
            reference_node(&template, k, &blank, t)
        })
        .collect();
    if let Some(children) = tree_node
        .field_mut("TypeNodeChildren")
        .and_then(Node::children_mut)
    {
        for c in children.iter_mut() {
            if c.type_name() == Some(class::DYNAMIC_ARRAY_NODE) {
                if let Some(v) = c.at_mut("DynamicArrayNodeCounterNode/BasicTypeNodeValue") {
                    let _ = v.set_i64(n as i64);
                }
                if let Some(items) = c.field_mut("TypeNodeChildren").and_then(Node::children_mut) {
                    *items = tree_nodes.clone();
                }
            } else if c
                .field("TypeNodeIdLong")
                .and_then(Node::as_i64)
                .is_some_and(|v| v == i64::from(ICOUNT))
                && let Some(v) = c.field_mut("BasicTypeNodeValue")
            {
                let _ = v.set_i64(n as i64);
            }
        }
    }
    let mut t = form.convert(&tree_node)?;
    t.set_name(Some("Value"));
    e.set_member(ids::REFERENCES, t);
    // old reference members and their parameters
    let old = crate::access::frame_references(&before);
    let mut stale: Vec<u32> = Vec::new();
    for r in &old {
        stale.push(reference_id(r.index));
        stale.extend(r.parameters.iter().map(|p| p.id));
    }
    let mut keep: Vec<u32> = Vec::new();
    for (k, (r, node)) in refs.iter().zip(&nodes).enumerate() {
        let mut v = form.convert(node)?;
        v.set_name(Some("Value"));
        e.set_member(reference_id(k), v);
        keep.push(reference_id(k));
        for p in &r.parameters {
            let id = parameter_id(k, &p.name);
            match p.value_expression.as_deref().filter(|v| !v.is_empty()) {
                Some(v) => {
                    e.set_member_str(id, v);
                    keep.push(id);
                }
                None => {
                    e.remove_member(id);
                }
            }
        }
    }
    for id in stale {
        if !keep.contains(&id) {
            e.remove_member(id);
        }
    }
    // frame information
    let names: Vec<Node> = refs
        .iter()
        .map(|r| tree::scalar(form, None, "string", r.visu_name.as_str()))
        .collect();
    let fi_ok = matches!(
        e.node().field("VisualElementFrameInformation"),
        Some(Node::Object(_))
    );
    if !fi_ok && let Some(f) = e.node_mut().field_mut("VisualElementFrameInformation") {
        *f = form.adapt(Node::object(
            Some("VisualElementFrameInformation"),
            FRAME_INFO,
            vec![
                Node::list(
                    Some("ContainedGuids"),
                    "System.Collections.ArrayList",
                    Vec::new(),
                ),
                Node::list(
                    Some("ContainedVisualizations"),
                    "System.Collections.ArrayList",
                    Vec::new(),
                ),
                Node::array(Some("ContainedVisualizations33"), "string", Vec::new()),
            ],
        ));
    }
    if let Some(c) = e
        .node_mut()
        .at_mut("VisualElementFrameInformation/ContainedVisualizations33")
        .and_then(Node::children_mut)
    {
        *c = names;
    }
    Ok(*e != before)
}

/// Reads the references of an element in the [`FrameReference`] form.
pub fn frame_references(e: &Element) -> Vec<FrameReference> {
    crate::access::frame_references(e)
        .into_iter()
        .map(|r| r.to_spec())
        .collect()
}

/// Recomputes the parameters of `refs` from interfaces (`interface_of`
/// returns the parameters of a visualization by name, `None` if unknown),
/// keeping assigned expressions by parameter name. References to unknown
/// visualizations are kept as they are.
pub fn refresh_parameters(
    refs: &[FrameReference],
    interface_of: &dyn Fn(&str) -> Option<Vec<FrameParameter>>,
) -> Vec<FrameReference> {
    refs.iter()
        .map(|r| match interface_of(&r.visu_name) {
            Some(params) => {
                let old: HashMap<&str, &FrameParameter> =
                    r.parameters.iter().map(|p| (p.name.as_str(), p)).collect();
                FrameReference {
                    visu_name: r.visu_name.clone(),
                    parameters: params
                        .into_iter()
                        .map(|mut p| {
                            if let Some(o) = old.get(p.name.as_str()) {
                                p.value_expression = o.value_expression.clone();
                            }
                            p
                        })
                        .collect(),
                }
            }
            None => r.clone(),
        })
        .collect()
}

impl Tx<'_> {
    /// Sets the references of a frame / tab-control element (see
    /// [`set_frame_references`]).
    pub fn set_frame_references(
        &mut self,
        page: PageId,
        id: ElemId,
        refs: &[FrameReference],
    ) -> Result<()> {
        let repo = self.doc.schema_arc();
        self.edit_element(page, id, |e| {
            set_frame_references(e, refs)?;
            props::apply_invariants(&repo.repository, e, &[]);
            Ok(())
        })
    }
}

impl Document {
    /// Sets the references of a frame / tab-control element as one undoable
    /// step.
    pub fn set_frame_references(
        &mut self,
        page: PageId,
        id: ElemId,
        refs: &[FrameReference],
    ) -> Result<ChangeReport> {
        Ok(self
            .transaction("Frame references", None, |tx| {
                tx.set_frame_references(page, id, refs)
            })?
            .1)
    }

    /// Updates the parameter nodes of every frame / tab control (on `page`,
    /// or on all pages) that references a page of this document, from that
    /// page's interface (parsed with [`interface_frame_parameters`]), keeping assigned
    /// expressions by parameter name. One undoable step.
    pub fn sync_frame_references(&mut self, page: Option<PageId>) -> Result<ChangeReport> {
        let interfaces: HashMap<String, Vec<FrameParameter>> = self
            .pages()
            .iter()
            .map(|p| {
                (
                    p.name().to_string(),
                    interface_frame_parameters(p.interface()),
                )
            })
            .collect();
        let mut targets: Vec<(PageId, ElemId, Vec<FrameReference>)> = Vec::new();
        for p in self.pages() {
            if page.is_some_and(|x| x != p.id()) {
                continue;
            }
            for id in p.all_ids() {
                let Some(e) = p.element(id) else { continue };
                if !has_references(e) {
                    continue;
                }
                let cur = frame_references(e);
                let new = refresh_parameters(&cur, &|n| interfaces.get(n).cloned());
                if new != cur {
                    targets.push((p.id(), id, new));
                }
            }
        }
        Ok(self
            .transaction("Update frame parameters", None, |tx| {
                for (p, id, refs) in &targets {
                    tx.set_frame_references(*p, *id, refs)?;
                }
                Ok(())
            })?
            .1)
    }
}
