//! Decoding of descriptor archives (`description`, `inputs`,
//! `repositoryinfo`, `profileinfo`) into the model.

use std::collections::HashMap;
use std::sync::OnceLock;

use visusys_archive::{Node, Value};

use crate::id::{MemberPath, Segment, property_id};
use crate::model::{
    CategoryInfo, ComplexInput, DefaultValue, ElementSource, ElementType, EventInfo, Localized,
    Member, MemberKind, MemberRole,
};

pub(crate) fn text(n: Option<&Node>) -> Option<String> {
    n.and_then(Node::as_str).map(str::to_string)
}

pub(crate) fn text_or_empty(n: Option<&Node>) -> String {
    text(n).unwrap_or_default()
}

/// A dictionary of strings → `Localized`.
pub(crate) fn localized(n: Option<&Node>) -> Localized {
    let mut m = Localized::new();
    if let Some(n) = n {
        for e in n.entries() {
            if let (Some(k), Some(v)) = (e.key.as_str(), e.value.as_str()) {
                m.insert(k.to_string(), v.to_string());
            }
        }
    }
    m
}

/// A dictionary of strings → ordered pairs (null values become "").
pub(crate) fn pairs(n: Option<&Node>) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if let Some(n) = n {
        for e in n.entries() {
            if let Some(k) = e.key.as_str() {
                v.push((k.to_string(), e.value.as_str().unwrap_or("").to_string()));
            }
        }
    }
    v
}

/// An array/list of string scalars.
pub(crate) fn strings(n: Option<&Node>) -> Vec<String> {
    n.map(|n| {
        n.children()
            .iter()
            .filter_map(|c| c.as_str().map(str::to_string))
            .collect()
    })
    .unwrap_or_default()
}

fn default_value(n: Option<&Node>) -> Option<DefaultValue> {
    let v = n?.value()?;
    Some(match v {
        Value::Bool(b) => DefaultValue::Bool(*b),
        Value::F32(f) => DefaultValue::Float(f64::from(*f)),
        Value::F64(f) => DefaultValue::Float(*f),
        Value::U64(u) => DefaultValue::UInt(*u),
        Value::U32(u) => DefaultValue::UInt(u64::from(*u)),
        Value::Text(t) => DefaultValue::Text(t.clone()),
        Value::NullRef => return None,
        other => DefaultValue::Int(other.as_i64()?),
    })
}

struct Ctx<'a> {
    out: &'a mut Vec<Member>,
}

impl Ctx<'_> {
    fn add(
        &mut self,
        node: &Node,
        parent: Option<usize>,
        parent_path: &MemberPath,
        role: MemberRole,
        in_template: bool,
    ) -> usize {
        let kind = MemberKind::from_class(node.type_name().unwrap_or(""));
        let name = text_or_empty(node.field("TypeNodeName"));
        let parent_kind = parent.map(|p| self.out[p].kind);
        let role = if role == MemberRole::Normal
            && name.is_empty()
            && parent_kind == Some(MemberKind::Pointer)
        {
            MemberRole::Deref
        } else {
            role
        };
        let mut path = parent_path.clone();
        match role {
            MemberRole::ArrayTemplate => path.push(Segment::Index(None)),
            MemberRole::Deref => path.push(Segment::Deref),
            MemberRole::ArrayCounter => {
                // the counter is a sibling of the array in the IEC structure
                // (VisuStructPolygon.iPointCount next to .pPoints)
                path.0.pop();
                path.push(Segment::Field(name.clone()));
            }
            MemberRole::Normal => {
                let seg: MemberPath = name.parse().unwrap_or_default();
                match seg.0.into_iter().next() {
                    Some(s) => path.push(s),
                    None => path.push(Segment::Deref),
                }
            }
        }
        let attrs = pairs(
            node.field("TypeNodeAttributes")
                .and_then(|a| a.field("TypeNodeAttributesData")),
        );
        let attr = |k: &str| {
            attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.clone())
        };
        let ty = node.field("TypeNodeType");
        let id = node
            .field("TypeNodeIdLong")
            .and_then(Node::as_i64)
            .map_or(0, |v| v as u32);
        let in_tpl = in_template || role == MemberRole::ArrayTemplate;
        // template members carry the id of the path with an empty segment in
        // place of the index
        let crc_consistent = id == property_id(&path.render(""));
        let enum_label_ids = node
            .field("EnumValueDisplayTextIds")
            .map(|n| {
                n.children()
                    .iter()
                    .map(|c| c.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let m = Member {
            name,
            id,
            node_number: node.field("TypeNodeId").and_then(Node::as_i64).unwrap_or(0) as i32,
            kind,
            role,
            iec_type: text_or_empty(ty.and_then(|t| t.field("Name"))),
            qualified_type: text_or_empty(ty.and_then(|t| t.field("QualifiedName"))),
            type_class: text_or_empty(ty.and_then(|t| t.field("TypeClass"))),
            parent,
            children: Vec::new(),
            label_id: text(node.field("DisplayTextId"))
                .or_else(|| attr("DisplayTextId"))
                .or_else(|| attr("DisplayNameId"))
                .filter(|s| !s.is_empty()),
            description_id: text(node.field("DescriptionTextID"))
                .or_else(|| attr("DescriptionTextId"))
                .filter(|s| !s.is_empty()),
            category: attr("Category")
                .map(|c| {
                    c.split('|')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            accepts_expression: node
                .field("BasicTypeNodeAcceptsExpression")
                .and_then(Node::as_bool)
                .unwrap_or(false),
            editor_type: attr("EditorType"),
            enum_values: strings(node.field("BasicTypeNodeEnumValues")),
            enum_label_ids,
            default: default_value(node.field("BasicTypeNodeValue")),
            visible: !attr("Visible").is_some_and(|v| v.eq_ignore_ascii_case("false")),
            flags: node.field("Flags").and_then(Node::as_i64).unwrap_or(0),
            attributes: attrs.clone(),
            library: text(node.field("LibraryId")),
            in_template: in_tpl,
            crc_consistent,
            path,
        };
        let idx = self.out.len();
        self.out.push(m);
        if let Some(p) = parent {
            self.out[p].children.push(idx);
        }
        let my_path = self.out[idx].path.clone();
        if let Some(children) = node.field("TypeNodeChildren") {
            for c in children.children() {
                self.add(c, Some(idx), &my_path, MemberRole::Normal, in_tpl);
            }
        }
        if let Some(counter) = node
            .field("DynamicArrayNodeCounterNode")
            .filter(|n| !n.is_null())
        {
            self.add(
                counter,
                Some(idx),
                &my_path,
                MemberRole::ArrayCounter,
                in_tpl,
            );
        }
        if let Some(t) = node.field("ChildTemplate").filter(|n| !n.is_null()) {
            self.add(t, Some(idx), &my_path, MemberRole::ArrayTemplate, in_tpl);
        }
        idx
    }
}

/// Flattens a `TypeNodeTree` object into members; returns (members, roots).
pub(crate) fn flatten_tree(tree: Option<&Node>) -> (Vec<Member>, Vec<usize>) {
    let mut out = Vec::new();
    let mut roots = Vec::new();
    if let Some(r) = tree.and_then(|t| t.field("TypeTreeRootNodes")) {
        let mut ctx = Ctx { out: &mut out };
        for n in r.children() {
            roots.push(ctx.add(n, None, &MemberPath::new(), MemberRole::Normal, false));
        }
    }
    (out, roots)
}

/// Decodes an element `description` root.
pub(crate) fn parse_element(root: &Node, source: ElementSource) -> ElementType {
    let (members, roots) = flatten_tree(root.field("TypeNodeTree"));
    let events = root
        .field("Events")
        .map(|e| {
            e.children()
                .iter()
                .map(|ev| EventInfo {
                    name: text_or_empty(ev.field("EventName")),
                    method: text_or_empty(ev.field("MethodName")),
                    category: text(ev.field("DefaultLangCategory")),
                    description: text(ev.field("DefaultDescription")),
                    localized_category: localized(ev.field("Lang2Category")),
                    localized_description: localized(ev.field("Lang2Description")),
                })
                .collect()
        })
        .unwrap_or_default();
    let mut e = ElementType {
        type_name: text_or_empty(root.field("TypeName")),
        name: text_or_empty(root.field("Name")),
        localized_name: localized(root.field("LocalizedName")),
        category: text_or_empty(root.field("Category")),
        localized_category: localized(root.field("LocalizedCategory")),
        geometry: text_or_empty(root.field("Type")),
        library: text_or_empty(root.field("LibName")),
        sub_types: strings(root.field("SubTypes")),
        inputs: strings(root.field("Inputs")),
        events,
        visible: root
            .field("Visible")
            .and_then(Node::as_bool)
            .unwrap_or(true),
        attributes: pairs(root.field("Attributes")),
        source,
        members,
        roots,
        by_id: HashMap::new(),
        template_ids: OnceLock::new(),
    };
    e.index();
    e
}

/// Decodes the `inputs` root.
pub(crate) fn parse_inputs(root: &Node) -> Vec<ComplexInput> {
    root.field("Inputs")
        .map(|l| {
            l.children()
                .iter()
                .map(|i| {
                    let (members, _) = flatten_tree(i.field("TypeNodeTree"));
                    ComplexInput {
                        name: text_or_empty(i.field("Name")),
                        type_name: text_or_empty(i.field("TypeName")),
                        library: text_or_empty(i.field("LibName")),
                        description: text(i.field("Desc")),
                        localized_name: localized(i.field("LocalizedName")),
                        localized_description: localized(i.field("LocalizedDesc")),
                        members,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Decodes `repositoryinfo`: (element index, categories).
pub(crate) fn parse_repository_info(root: &Node) -> (Vec<String>, Vec<CategoryInfo>) {
    let index = strings(root.at("ElementIndex/Types"));
    let defaults = pairs(root.field("CategoriesDefaults"));
    let libs = pairs(root.field("CategoriesLibPaths"));
    let keys = pairs(root.field("CategoriesLocalizationKeys"));
    let find =
        |v: &[(String, String)], k: &str| v.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
    let cats = root
        .field("CategoriesMap")
        .map(|m| {
            m.entries()
                .iter()
                .filter_map(|e| {
                    let key = e.key.as_str()?.to_string();
                    Some(CategoryInfo {
                        localized: localized(Some(&e.value)),
                        default: find(&defaults, &key),
                        library: find(&libs, &key),
                        localization_key: find(&keys, &key),
                        key,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (index, cats)
}

/// A library listed in `profileinfo`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryInfo {
    /// Title (`VisuElems`).
    pub title: String,
    /// Company (`System`).
    pub company: String,
    /// Version (`4.10.0.0`).
    pub version: String,
    /// Usage code.
    pub usage: i64,
}

/// Decodes `profileinfo`.
pub(crate) fn parse_profile_info(root: &Node) -> Vec<LibraryInfo> {
    root.at("Libraries/Libraries")
        .map(|l| {
            l.children()
                .iter()
                .map(|lib| LibraryInfo {
                    title: text_or_empty(lib.field("Title")),
                    company: text_or_empty(lib.field("Company")),
                    version: lib
                        .field("Version")
                        .map(|v| {
                            v.children()
                                .iter()
                                .filter_map(Node::as_i64)
                                .map(|x| x.to_string())
                                .collect::<Vec<_>>()
                                .join(".")
                        })
                        .unwrap_or_default(),
                    usage: lib.field("Usage").and_then(Node::as_i64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default()
}
