//! The element-type model.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::id::{MemberPath, Segment, property_id};

/// Language code → text.
pub type Localized = BTreeMap<String, String>;

/// Picks a text from a [`Localized`] map with the same fallbacks as
/// [`crate::TextEntry::get`].
pub fn localized<'a>(map: &'a Localized, lang: &str) -> Option<&'a str> {
    map.get(lang)
        .or_else(|| lang.split_once('-').and_then(|(b, _)| map.get(b)))
        .or_else(|| if lang == "en" { map.get("en-US") } else { None })
        .or_else(|| map.get("<Default>"))
        .map(String::as_str)
}

/// The class of a descriptor type node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MemberKind {
    /// `BasicTypeNode` — a leaf with a value.
    Leaf,
    /// `StructuredTypeNode`.
    Struct,
    /// `PointerTypeNode`; its single child is the dereference node.
    Pointer,
    /// `DynamicArrayNode` (element count + element template).
    DynamicArray,
    /// `ArrayTypeNode` (fixed-size array).
    Array,
    /// `VisualizationNode` (frame reference).
    Visualization,
    /// Any other class id.
    Other,
}

impl MemberKind {
    /// Maps a type-node class id.
    pub fn from_class(class: &str) -> MemberKind {
        match class {
            "{f7e1e748-ea0f-4fcb-b563-94837ee17e8d}" => MemberKind::Leaf,
            "{503c5b2e-e80e-4ee7-ae00-c5b93a62b1aa}" => MemberKind::Struct,
            "{aa028b23-5c08-40cd-8a4c-a7d7ec07c07d}" => MemberKind::Pointer,
            "{6c16f79c-dd98-4c29-b3ba-7042e3055542}" => MemberKind::DynamicArray,
            "{b39ad3ed-6bf4-4180-84f6-6072998a3dc1}" => MemberKind::Array,
            "{f8db32ff-bdd5-49e9-9014-6d9a6dea5d8c}" => MemberKind::Visualization,
            _ => MemberKind::Other,
        }
    }
}

/// The position of a member in the type-node tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MemberRole {
    /// An ordinary member.
    Normal,
    /// The dereference node below a pointer (empty name).
    Deref,
    /// The element template of a dynamic array (path segment `[n]`).
    ArrayTemplate,
    /// The element counter of a dynamic array.
    ArrayCounter,
}

/// A default value from the descriptor (`BasicTypeNodeValue`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DefaultValue {
    /// Boolean.
    Bool(bool),
    /// Signed integer.
    Int(i64),
    /// Unsigned integer.
    UInt(u64),
    /// Floating point.
    Float(f64),
    /// Text (strings, enum member names, expressions).
    Text(String),
}

/// One member (type node) of an element type, flattened depth-first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    /// IEC member name (`""` for dereference and template nodes).
    pub name: String,
    /// Full member path; template members contain `[n]`.
    pub path: MemberPath,
    /// The property id used in projects (`TypeNodeIdLong`).
    pub id: u32,
    /// Running node number inside the descriptor (`TypeNodeId`).
    pub node_number: i32,
    /// Node class.
    pub kind: MemberKind,
    /// Role in the tree.
    pub role: MemberRole,
    /// IEC type name (`INT`, `DWORD`, `VisuEnumHorizontalAlignment`, …).
    pub iec_type: String,
    /// Qualified IEC type name.
    pub qualified_type: String,
    /// Type class (`Int`, `DWord`, `Bool`, `String`, `Userdef`, `Pointer`, …).
    pub type_class: String,
    /// Index of the parent member.
    pub parent: Option<usize>,
    /// Indexes of the child members in descriptor order.
    pub children: Vec<usize>,
    /// Label text id (`TL_ElementProperties.XCoordinate`).
    pub label_id: Option<String>,
    /// Description text id.
    pub description_id: Option<String>,
    /// The `Category` attribute split at `|` (view modes and groups:
    /// `Simple`, `Standard`, `Expert`, `Animation`, `Colors`, …). Empty when
    /// the member has no own category.
    pub category: Vec<String>,
    /// `true` if the value is an IEC expression (strings like `TRUE`,
    /// `PLC_PRG.x`), `false` for typed literals.
    pub accepts_expression: bool,
    /// The `EditorType` attribute (e.g. `Color`).
    pub editor_type: Option<String>,
    /// Enumeration member names (the XML values) if the member is an enum.
    pub enum_values: Vec<String>,
    /// Label text ids parallel to `enum_values`.
    pub enum_label_ids: Vec<Option<String>>,
    /// Default value from the descriptor, if any.
    pub default: Option<DefaultValue>,
    /// `false` if the `Visible` attribute is `False` (hidden in the panel).
    pub visible: bool,
    /// The `Flags` field.
    pub flags: i64,
    /// All IEC attributes (pragmas) of the node.
    pub attributes: Vec<(String, String)>,
    /// Library id (`visuelembase, 4.10.0.0 (system)`).
    pub library: Option<String>,
    /// `true` for members inside a dynamic array's element template.
    pub in_template: bool,
    /// `true` if `id == CRC-32(path)` (for template members: of the path
    /// with an empty segment in place of `[n]`, which is how descriptors
    /// number them); `false` for the deliberate id re-uses.
    pub crc_consistent: bool,
}

impl Member {
    /// Value of IEC attribute `name` (case-insensitive).
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// `true` for enumeration members.
    pub fn is_enum(&self) -> bool {
        !self.enum_values.is_empty()
    }

    /// The concrete path and id of a template member for array index(es).
    pub fn instantiate(&self, indexes: &[u32]) -> Option<(MemberPath, u32)> {
        let p = self.path.instantiate(indexes)?;
        let id = p.id();
        Some((p, id))
    }
}

/// An event an element type supports (`OnMouseClick`, …).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventInfo {
    /// Event name (key in `VisualElementInputActions`).
    pub name: String,
    /// Implementing method.
    pub method: String,
    /// English category.
    pub category: Option<String>,
    /// English description.
    pub description: Option<String>,
    /// Localized categories.
    pub localized_category: Localized,
    /// Localized descriptions.
    pub localized_description: Localized,
}

/// Where an element type was loaded from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementSource {
    /// A standard element of a visualization profile.
    Profile {
        /// Directory name of the element.
        directory: String,
    },
    /// An HTML5 control.
    Html5 {
        /// Vendor directory.
        company: String,
        /// Control directory.
        control: String,
        /// Version directory.
        version: String,
    },
    /// Loaded from the bundled snapshot.
    Builtin,
}

/// An element type (one `description` file).
#[derive(Debug, Serialize)]
pub struct ElementType {
    /// Function block / XML `VisualElementTypeName` (`VisuFbElemButton`).
    pub type_name: String,
    /// Toolbox name / XML `VisualElementName` (`Button`).
    pub name: String,
    /// Localized toolbox names.
    pub localized_name: Localized,
    /// Toolbox category (English).
    pub category: String,
    /// Localized toolbox categories.
    pub localized_category: Localized,
    /// Geometry kind (`Rectangle`, `Polygon`, `Pie`, `Line`, …).
    pub geometry: String,
    /// Implementing library (`VisuElems, 4.10.0.0 (System)`).
    pub library: String,
    /// Sub types (shapes of the basic element, …).
    pub sub_types: Vec<String>,
    /// Supported complex inputs (`Tap`, `Toggle`).
    pub inputs: Vec<String>,
    /// Supported events.
    pub events: Vec<EventInfo>,
    /// Shown in the toolbox.
    pub visible: bool,
    /// Type-level attributes.
    pub attributes: Vec<(String, String)>,
    /// Origin.
    pub source: ElementSource,
    /// All members, depth-first in descriptor order.
    pub members: Vec<Member>,
    /// Indexes of the root members.
    pub roots: Vec<usize>,
    #[serde(skip)]
    pub(crate) by_id: HashMap<u32, Vec<usize>>,
    #[serde(skip)]
    pub(crate) template_ids: OnceLock<HashMap<u32, (usize, u32)>>,
}

impl Clone for ElementType {
    fn clone(&self) -> Self {
        ElementType {
            type_name: self.type_name.clone(),
            name: self.name.clone(),
            localized_name: self.localized_name.clone(),
            category: self.category.clone(),
            localized_category: self.localized_category.clone(),
            geometry: self.geometry.clone(),
            library: self.library.clone(),
            sub_types: self.sub_types.clone(),
            inputs: self.inputs.clone(),
            events: self.events.clone(),
            visible: self.visible,
            attributes: self.attributes.clone(),
            source: self.source.clone(),
            members: self.members.clone(),
            roots: self.roots.clone(),
            by_id: self.by_id.clone(),
            template_ids: OnceLock::new(),
        }
    }
}

/// How many elements of each dynamic array are indexed for id resolution.
pub const MAX_ARRAY_INDEX: u32 = 1024;

impl ElementType {
    /// Builds the id index; call after filling `members`.
    pub(crate) fn index(&mut self) {
        self.by_id.clear();
        for (i, m) in self.members.iter().enumerate() {
            if !m.in_template && m.role != MemberRole::ArrayTemplate {
                self.by_id.entry(m.id).or_default().push(i);
            }
        }
    }

    /// `true` if the element supports the `Tap` input.
    pub fn supports_tap(&self) -> bool {
        self.inputs.iter().any(|i| i == "Tap")
    }

    /// `true` if the element supports the `Toggle` input.
    pub fn supports_toggle(&self) -> bool {
        self.inputs.iter().any(|i| i == "Toggle")
    }

    /// Members whose descriptor id is `id` (normally one; several for the
    /// deliberate re-uses). Template members are not included.
    pub fn members_by_id(&self, id: u32) -> impl Iterator<Item = &Member> {
        self.by_id
            .get(&id)
            .into_iter()
            .flatten()
            .map(|&i| &self.members[i])
    }

    /// The member for `id`: the descriptor member (preferring one whose id
    /// equals the CRC of its path), else `None`.
    pub fn member_by_id(&self, id: u32) -> Option<&Member> {
        let v = self.by_id.get(&id)?;
        v.iter()
            .map(|&i| &self.members[i])
            .find(|m| m.crc_consistent)
            .or_else(|| v.first().map(|&i| &self.members[i]))
    }

    /// Member by path text (`m_StaticPosition.iX`, `m_pTextChanges..pVarText`,
    /// template paths with `[n]`).
    pub fn member_by_path(&self, path: &str) -> Option<&Member> {
        let p: MemberPath = path.parse().ok()?;
        self.members.iter().find(|m| m.path == p)
    }

    /// Resolves an id of a dynamic-array element member
    /// (`m_StaticPosition.pPoints.[3].iX`): returns the template member and
    /// the array index (indexes below [`MAX_ARRAY_INDEX`]).
    pub fn template_member_by_id(&self, id: u32) -> Option<(&Member, u32)> {
        let map = self.template_ids.get_or_init(|| {
            let mut map = HashMap::new();
            for (i, m) in self.members.iter().enumerate() {
                let n = m
                    .path
                    .segments()
                    .iter()
                    .filter(|s| **s == Segment::Index(None))
                    .count();
                if n != 1 {
                    continue; // nested templates are not indexed
                }
                for k in 0..MAX_ARRAY_INDEX {
                    if let Some(p) = m.path.instantiate(&[k]) {
                        map.entry(property_id(&p.to_string())).or_insert((i, k));
                    }
                }
            }
            map
        });
        map.get(&id).map(|&(i, k)| (&self.members[i], k))
    }

    /// The ancestors of member `idx`, outermost first (excluding itself).
    pub fn ancestors(&self, idx: usize) -> Vec<usize> {
        let mut v = Vec::new();
        let mut cur = self.members.get(idx).and_then(|m| m.parent);
        while let Some(p) = cur {
            v.push(p);
            cur = self.members[p].parent;
        }
        v.reverse();
        v
    }

    /// Index of a member reference obtained from this element type.
    pub fn index_of(&self, m: &Member) -> Option<usize> {
        self.members.iter().position(|x| std::ptr::eq(x, m))
    }
}

/// An enumeration used by element members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumDef {
    /// IEC type name (`VisuEnumHorizontalAlignment`).
    pub name: String,
    /// Member names in declaration order.
    pub values: Vec<String>,
    /// Label text ids parallel to `values`.
    pub label_ids: Vec<Option<String>>,
}

/// A complex input (`Tap`, `Toggle`) from the `inputs` file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComplexInput {
    /// Name (`Tap`).
    pub name: String,
    /// Signature (`Visu_TapInput`).
    pub type_name: String,
    /// Library.
    pub library: String,
    /// English description.
    pub description: Option<String>,
    /// Localized names.
    pub localized_name: Localized,
    /// Localized descriptions.
    pub localized_description: Localized,
    /// Members (ids as used in `ConfiguredComplexInputs`).
    pub members: Vec<Member>,
}

/// One entry of the repository's category map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryInfo {
    /// Key (`DefaultCategory`, `HotkeyRootCategory`, …).
    pub key: String,
    /// Localized names.
    pub localized: Localized,
    /// Default value (`Standard`, `Input|Simple|Standard`).
    pub default: Option<String>,
    /// Library path.
    pub library: Option<String>,
    /// Localization key(s).
    pub localization_key: Option<String>,
}
