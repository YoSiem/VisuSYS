//! Compact serializable snapshots of a repository and of styles, and the
//! bundled (builtin) snapshot of profile 4.10.0.0.
//!
//! A snapshot carries type names, member paths, ids, IEC types, enumeration
//! member names, flags, categories, defaults and **English labels only** —
//! no descriptions, no other languages, no HTML5 controls. It is stored as
//! gzip-compressed JSON.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::SchemaError;
use crate::descriptor::LibraryInfo;
use crate::model::{
    CategoryInfo, ComplexInput, DefaultValue, ElementSource, ElementType, EventInfo, Localized,
    Member, MemberKind, MemberRole,
};
use crate::repository::{ProfileInfo, Repository};
use crate::styles::ResolvedStyle;
use crate::texts::{TextCatalog, TextEntry};

/// Snapshot format version.
pub const SNAPSHOT_FORMAT: u32 = 1;

/// The language kept in snapshots.
pub const SNAPSHOT_LANGUAGE: &str = "en";

/// A member in a snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapMember {
    /// Name.
    pub name: String,
    /// Path text (`[n]` for template placeholders).
    pub path: String,
    /// Property id.
    pub id: u32,
    /// Node class.
    pub kind: MemberKind,
    /// Role.
    pub role: MemberRole,
    /// IEC type.
    pub iec_type: String,
    /// Type class.
    pub type_class: String,
    /// Parent index.
    pub parent: Option<u32>,
    /// Label text id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Categories.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub category: Vec<String>,
    /// Accepts an expression.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expr: bool,
    /// Editor type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// Enumeration values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enum_values: Vec<String>,
    /// Enumeration label ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enum_labels: Vec<Option<String>>,
    /// Default value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<DefaultValue>,
    /// Visible.
    pub visible: bool,
    /// Flags.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flags: i64,
    /// Inside an array template.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_template: bool,
    /// Id equals CRC of path.
    pub crc: bool,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

/// An element type in a snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapElement {
    /// Type name.
    pub type_name: String,
    /// Toolbox name.
    pub name: String,
    /// Toolbox category.
    pub category: String,
    /// Geometry kind.
    pub geometry: String,
    /// Library.
    pub library: String,
    /// Sub types.
    pub sub_types: Vec<String>,
    /// Complex inputs.
    pub inputs: Vec<String>,
    /// Event names.
    pub events: Vec<String>,
    /// In toolbox.
    pub visible: bool,
    /// Members.
    pub members: Vec<SnapMember>,
}

/// A complex input in a snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapInput {
    /// Name.
    pub name: String,
    /// Signature.
    pub type_name: String,
    /// Library.
    pub library: String,
    /// Members.
    pub members: Vec<SnapMember>,
}

/// A repository snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// [`SNAPSHOT_FORMAT`].
    pub format: u32,
    /// Profile name and version.
    pub profile: ProfileInfo,
    /// Libraries.
    pub libraries: Vec<LibraryInfo>,
    /// Element index.
    pub element_index: Vec<String>,
    /// Category keys with default and English name.
    pub categories: Vec<(String, Option<String>, Option<String>)>,
    /// Element types (profile elements only).
    pub elements: Vec<SnapElement>,
    /// Complex inputs.
    pub complex_inputs: Vec<SnapInput>,
    /// English texts of every label id used.
    pub labels: BTreeMap<String, String>,
}

fn snap_members(
    members: &[Member],
    texts: &TextCatalog,
    labels: &mut BTreeMap<String, String>,
) -> Vec<SnapMember> {
    let mut keep = |id: &Option<String>| {
        if let Some(id) = id
            && let Some(t) = texts.get(id, SNAPSHOT_LANGUAGE)
        {
            labels.insert(id.clone(), t.to_string());
        }
    };
    members
        .iter()
        .map(|m| {
            keep(&m.label_id);
            for l in &m.enum_label_ids {
                keep(l);
            }
            for c in &m.category {
                keep(&Some(format!("TL_ElementProperties.{c}")));
            }
            SnapMember {
                name: m.name.clone(),
                path: m.path.to_string(),
                id: m.id,
                kind: m.kind,
                role: m.role,
                iec_type: m.iec_type.clone(),
                type_class: m.type_class.clone(),
                parent: m.parent.map(|p| p as u32),
                label: m.label_id.clone(),
                category: m.category.clone(),
                expr: m.accepts_expression,
                editor: m.editor_type.clone(),
                enum_values: m.enum_values.clone(),
                enum_labels: m.enum_label_ids.clone(),
                default: m.default.clone(),
                visible: m.visible,
                flags: m.flags,
                in_template: m.in_template,
                crc: m.crc_consistent,
            }
        })
        .collect()
}

fn unsnap_members(v: &[SnapMember]) -> (Vec<Member>, Vec<usize>) {
    let mut members: Vec<Member> = v
        .iter()
        .map(|s| Member {
            name: s.name.clone(),
            path: s.path.parse().unwrap_or_default(),
            id: s.id,
            node_number: 0,
            kind: s.kind,
            role: s.role,
            iec_type: s.iec_type.clone(),
            qualified_type: s.iec_type.clone(),
            type_class: s.type_class.clone(),
            parent: s.parent.map(|p| p as usize),
            children: Vec::new(),
            label_id: s.label.clone(),
            description_id: None,
            category: s.category.clone(),
            accepts_expression: s.expr,
            editor_type: s.editor.clone(),
            enum_values: s.enum_values.clone(),
            enum_label_ids: s.enum_labels.clone(),
            default: s.default.clone(),
            visible: s.visible,
            flags: s.flags,
            attributes: Vec::new(),
            library: None,
            in_template: s.in_template,
            crc_consistent: s.crc,
        })
        .collect();
    let mut roots = Vec::new();
    for i in 0..members.len() {
        match members[i].parent {
            Some(p) if p < members.len() => members[p].children.push(i),
            _ => roots.push(i),
        }
    }
    (members, roots)
}

impl Snapshot {
    /// Snapshots the profile elements of a repository (HTML5 controls are
    /// left out).
    pub fn from_repository(repo: &Repository) -> Snapshot {
        let mut labels = BTreeMap::new();
        let elements = repo
            .elements()
            .iter()
            .filter(|e| !matches!(e.source, ElementSource::Html5 { .. }))
            .map(|e| SnapElement {
                type_name: e.type_name.clone(),
                name: e.name.clone(),
                category: e.category.clone(),
                geometry: e.geometry.clone(),
                library: e.library.clone(),
                sub_types: e.sub_types.clone(),
                inputs: e.inputs.clone(),
                events: e.events.iter().map(|ev| ev.name.clone()).collect(),
                visible: e.visible,
                members: snap_members(&e.members, &repo.texts, &mut labels),
            })
            .collect();
        let complex_inputs = repo
            .complex_inputs
            .iter()
            .map(|c| SnapInput {
                name: c.name.clone(),
                type_name: c.type_name.clone(),
                library: c.library.clone(),
                members: snap_members(&c.members, &repo.texts, &mut labels),
            })
            .collect();
        Snapshot {
            format: SNAPSHOT_FORMAT,
            profile: ProfileInfo {
                path: PathBuf::new(),
                ..repo.profile.clone()
            },
            libraries: repo.libraries.clone(),
            element_index: repo.element_index.clone(),
            categories: repo
                .categories
                .iter()
                .map(|c| {
                    (
                        c.key.clone(),
                        c.default.clone(),
                        crate::model::localized(&c.localized, SNAPSHOT_LANGUAGE)
                            .map(str::to_string),
                    )
                })
                .collect(),
            elements,
            complex_inputs,
            labels,
        }
    }

    /// Builds a [`Repository`] from the snapshot. Every language falls back
    /// to the English labels.
    pub fn to_repository(&self) -> Repository {
        let mut texts = TextCatalog::new();
        for (id, t) in &self.labels {
            let mut languages = BTreeMap::new();
            languages.insert(SNAPSHOT_LANGUAGE.to_string(), t.clone());
            texts.insert(
                id.clone(),
                TextEntry {
                    default: Some(t.clone()),
                    languages,
                },
            );
        }
        let one = |s: &str| -> Localized {
            let mut m = Localized::new();
            m.insert(SNAPSHOT_LANGUAGE.to_string(), s.to_string());
            m
        };
        let elements = self
            .elements
            .iter()
            .map(|e| {
                let (members, roots) = unsnap_members(&e.members);
                let mut et = ElementType {
                    type_name: e.type_name.clone(),
                    name: e.name.clone(),
                    localized_name: one(&e.name),
                    category: e.category.clone(),
                    localized_category: one(&e.category),
                    geometry: e.geometry.clone(),
                    library: e.library.clone(),
                    sub_types: e.sub_types.clone(),
                    inputs: e.inputs.clone(),
                    events: e
                        .events
                        .iter()
                        .map(|n| EventInfo {
                            name: n.clone(),
                            method: String::new(),
                            category: None,
                            description: None,
                            localized_category: Localized::new(),
                            localized_description: Localized::new(),
                        })
                        .collect(),
                    visible: e.visible,
                    attributes: Vec::new(),
                    source: ElementSource::Builtin,
                    members,
                    roots,
                    by_id: HashMap::new(),
                    template_ids: OnceLock::new(),
                };
                et.index();
                et
            })
            .collect();
        let complex_inputs = self
            .complex_inputs
            .iter()
            .map(|c| ComplexInput {
                name: c.name.clone(),
                type_name: c.type_name.clone(),
                library: c.library.clone(),
                description: None,
                localized_name: one(&c.name),
                localized_description: Localized::new(),
                members: unsnap_members(&c.members).0,
            })
            .collect();
        let categories = self
            .categories
            .iter()
            .map(|(k, d, en)| CategoryInfo {
                key: k.clone(),
                localized: en.as_deref().map(one).unwrap_or_default(),
                default: d.clone(),
                library: None,
                localization_key: None,
            })
            .collect();
        Repository::assemble(
            self.profile.clone(),
            self.libraries.clone(),
            self.element_index.clone(),
            categories,
            complex_inputs,
            texts,
            elements,
        )
    }

    /// Serializes as gzip-compressed JSON.
    pub fn to_gzip_json(&self) -> Result<Vec<u8>, SchemaError> {
        gzip_json(self)
    }

    /// Deserializes gzip-compressed JSON.
    pub fn from_gzip_json(bytes: &[u8]) -> Result<Snapshot, SchemaError> {
        let s: Snapshot = gunzip_json(bytes)?;
        if s.format != SNAPSHOT_FORMAT {
            return Err(SchemaError::Snapshot(format!(
                "unsupported snapshot format {}",
                s.format
            )));
        }
        Ok(s)
    }
}

/// Styles snapshot: resolved colour and font tables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleSnapshot {
    /// [`SNAPSHOT_FORMAT`].
    pub format: u32,
    /// Resolved styles with only `colors` and `fonts` filled.
    pub styles: Vec<ResolvedStyle>,
}

impl StyleSnapshot {
    /// Keeps only the colour and font tables of `styles`.
    pub fn new(styles: &[ResolvedStyle]) -> Self {
        StyleSnapshot {
            format: SNAPSHOT_FORMAT,
            styles: styles
                .iter()
                .map(|s| ResolvedStyle {
                    images: BTreeMap::new(),
                    values: BTreeMap::new(),
                    strings: BTreeMap::new(),
                    ..s.clone()
                })
                .collect(),
        }
    }

    /// Serializes as gzip-compressed JSON.
    pub fn to_gzip_json(&self) -> Result<Vec<u8>, SchemaError> {
        gzip_json(self)
    }

    /// Deserializes gzip-compressed JSON.
    pub fn from_gzip_json(bytes: &[u8]) -> Result<Self, SchemaError> {
        gunzip_json(bytes)
    }
}

fn gzip_json<T: Serialize>(v: &T) -> Result<Vec<u8>, SchemaError> {
    let json = serde_json::to_vec(v).map_err(|e| SchemaError::Snapshot(e.to_string()))?;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&json)
        .map_err(|e| SchemaError::Snapshot(e.to_string()))?;
    enc.finish()
        .map_err(|e| SchemaError::Snapshot(e.to_string()))
}

fn gunzip_json<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, SchemaError> {
    let mut json = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(256 << 20)
        .read_to_end(&mut json)
        .map_err(|e| SchemaError::Snapshot(e.to_string()))?;
    serde_json::from_slice(&json).map_err(|e| SchemaError::Snapshot(e.to_string()))
}

/// The bundled snapshot of profile 4.10.0.0 (gzip JSON).
pub const BUILTIN_PROFILE: &[u8] = include_bytes!("../data/profile-4.10.0.0.json.gz");
/// The bundled Flat style / Default style colour and font tables (gzip JSON).
pub const BUILTIN_STYLES: &[u8] = include_bytes!("../data/styles-4.10.0.0.json.gz");

/// Decodes [`BUILTIN_PROFILE`].
pub fn builtin_snapshot() -> Result<Snapshot, SchemaError> {
    Snapshot::from_gzip_json(BUILTIN_PROFILE)
}

/// Decodes [`BUILTIN_STYLES`].
pub fn builtin_styles() -> Result<StyleSnapshot, SchemaError> {
    StyleSnapshot::from_gzip_json(BUILTIN_STYLES)
}
