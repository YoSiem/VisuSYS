//! The template store: IDE-default elements for every toolbox entry,
//! embedded from `data/templates/` (clipboard payloads captured from
//! CODESYS 3.5.22.30 by drag-and-drop with untouched defaults; identity
//! fields normalised by `examples/import_templates.rs`), plus the page-level
//! template `data/page_template.xml`.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use visusys_archive::clipboard;
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Node, Value};
use visusys_schema::Repository;

use crate::element::{Element, member_id};
use crate::error::{ModelError, Result};
use crate::ids;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/templates_embedded.rs"));
}

/// One record of `data/templates/index.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateRecord {
    /// Stable key (`Basis/Rechteck`).
    pub key: String,
    /// Payload file relative to `data/templates`.
    pub file: String,
    /// Toolbox category key as captured (German IDE folder name).
    pub category: String,
    /// English category name.
    pub category_en: String,
    /// German toolbox entry name.
    pub entry_de: String,
    /// English toolbox entry name.
    pub entry_en: String,
    /// `VisualElementTypeName`.
    pub type_name: String,
    /// Shape variant (`VISU_ST_ROUNDRECT`) for types with several entries.
    #[serde(default)]
    pub variant: Option<String>,
    /// Default width.
    pub width: i32,
    /// Default height.
    pub height: i32,
    /// `false` for internal templates (the group shell).
    #[serde(default = "yes")]
    pub toolbox: bool,
}

fn yes() -> bool {
    true
}

/// The index file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TemplateIndex {
    /// Format tag (`visusys-templates/1`).
    pub format: String,
    /// Provenance note.
    #[serde(default)]
    pub source: String,
    /// Entries in toolbox order.
    pub entries: Vec<TemplateRecord>,
}

/// A toolbox entry with its payload.
#[derive(Clone, Debug)]
pub struct TemplateEntry {
    /// The index record.
    pub record: TemplateRecord,
    payload: &'static [u8],
}

/// English entry names for the shape variants sharing one element type.
fn variant_name_en(variant: &str) -> Option<&'static str> {
    Some(match variant {
        "VISU_ST_RECTANGLE" => "Rectangle",
        "VISU_ST_ROUNDRECT" => "Rounded rectangle",
        "VISU_ST_CIRCLE" => "Ellipse",
        "VISU_PT_POLYGON" => "Polygon",
        "VISU_PT_POLYLINE" => "Polyline",
        "VISU_PT_POLYBEZIERS" => "Bezier curve",
        _ => return None,
    })
}

impl TemplateEntry {
    /// The raw clipboard payload.
    pub fn payload(&self) -> &'static [u8] {
        self.payload
    }

    /// Icon key: type name plus variant (`VisuFbElemSimple/VISU_ST_CIRCLE`).
    pub fn icon_key(&self) -> String {
        match &self.record.variant {
            Some(v) if self.has_variants() => format!("{}/{v}", self.record.type_name),
            _ => self.record.type_name.clone(),
        }
    }

    fn has_variants(&self) -> bool {
        matches!(
            self.record.type_name.as_str(),
            "VisuFbElemSimple" | "VisuFbElemPolygon"
        )
    }

    /// Display name in `lang` (German from the capture, English and other
    /// languages from the schema's localized toolbox names, variants from a
    /// fixed table).
    pub fn display_name(&self, repo: &Repository, lang: &str) -> String {
        if lang.starts_with("de") {
            return self.record.entry_de.clone();
        }
        if self.has_variants()
            && let Some(n) = self.record.variant.as_deref().and_then(variant_name_en)
        {
            return n.to_string();
        }
        if self.record.entry_en != self.record.type_name
            && !self.record.entry_en.is_empty()
            && lang.starts_with("en")
        {
            return self.record.entry_en.clone();
        }
        repo.element(&self.record.type_name)
            .and_then(|t| visusys_schema::localized(&t.localized_name, lang).map(str::to_string))
            .unwrap_or_else(|| self.record.entry_en.clone())
    }

    /// Category display name in `lang`.
    pub fn category_name(&self, lang: &str) -> String {
        if lang.starts_with("de") {
            self.record.category.replace('_', " ")
        } else {
            self.record.category_en.clone()
        }
    }

    /// Decodes the template element (binary form, identity normalised).
    pub fn element(&self) -> Result<Element> {
        let roots = clipboard::decode_clipboard(self.payload)?;
        let root = roots
            .first()
            .ok_or_else(|| ModelError::invalid("empty template payload"))?;
        let elem = clipboard::element_of(root)
            .ok_or_else(|| ModelError::invalid("template without Elem"))?
            .clone();
        Element::from_node(elem)
    }
}

/// The embedded templates with derived lookup tables.
#[derive(Debug, Default)]
pub struct TemplateStore {
    entries: Vec<TemplateEntry>,
    elements: Vec<Option<Element>>,
    observed: HashMap<u32, &'static str>,
}

fn static_type(t: &str) -> Option<&'static str> {
    Some(match t {
        "bool" => "bool",
        "sbyte" => "sbyte",
        "byte" => "byte",
        "short" => "short",
        "ushort" => "ushort",
        "int" => "int",
        "uint" => "uint",
        "long" => "long",
        "ulong" => "ulong",
        "float" => "float",
        "double" => "double",
        "string" | "System.String" => "string",
        _ => return None,
    })
}

impl TemplateStore {
    /// The embedded store (decoded once).
    pub fn builtin() -> &'static TemplateStore {
        static STORE: OnceLock<TemplateStore> = OnceLock::new();
        STORE.get_or_init(|| {
            let index: TemplateIndex = embedded::TEMPLATE_INDEX
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            let files: HashMap<&str, &'static [u8]> =
                embedded::TEMPLATE_FILES.iter().copied().collect();
            let entries: Vec<TemplateEntry> = index
                .entries
                .into_iter()
                .filter_map(|record| {
                    let payload = *files.get(record.file.as_str())?;
                    Some(TemplateEntry { record, payload })
                })
                .collect();
            TemplateStore::from_entries(entries)
        })
    }

    fn from_entries(entries: Vec<TemplateEntry>) -> TemplateStore {
        let elements: Vec<Option<Element>> = entries.iter().map(|e| e.element().ok()).collect();
        let mut observed = HashMap::new();
        for e in elements.iter().flatten() {
            collect_types(e.node(), &mut observed);
        }
        TemplateStore {
            entries,
            elements,
            observed,
        }
    }

    /// All entries (toolbox order, internal ones included).
    pub fn entries(&self) -> &[TemplateEntry] {
        &self.entries
    }

    /// Toolbox entries grouped by category (category order of first
    /// appearance in the IDE capture).
    pub fn toolbox(&self) -> Vec<(String, Vec<&TemplateEntry>)> {
        let mut out: Vec<(String, Vec<&TemplateEntry>)> = Vec::new();
        for e in self.entries.iter().filter(|e| e.record.toolbox) {
            match out.iter_mut().find(|(c, _)| *c == e.record.category) {
                Some((_, v)) => v.push(e),
                None => out.push((e.record.category.clone(), vec![e])),
            }
        }
        out
    }

    /// Entry by key (`Basis/Rechteck`).
    pub fn get(&self, key: &str) -> Option<&TemplateEntry> {
        self.entries.iter().find(|e| e.record.key == key)
    }

    /// The first entry of a type (and variant, if given).
    pub fn find(&self, type_name: &str, variant: Option<&str>) -> Option<&TemplateEntry> {
        self.position(type_name, variant).map(|i| &self.entries[i])
    }

    fn position(&self, type_name: &str, variant: Option<&str>) -> Option<usize> {
        let matches_type = |e: &TemplateEntry| e.record.type_name.eq_ignore_ascii_case(type_name);
        self.entries
            .iter()
            .position(|e| {
                matches_type(e) && variant.is_some() && e.record.variant.as_deref() == variant
            })
            .or_else(|| self.entries.iter().position(matches_type))
    }

    /// The decoded template element for a type/variant.
    pub fn template_element(&self, type_name: &str, variant: Option<&str>) -> Option<&Element> {
        self.position(type_name, variant)
            .and_then(|i| self.elements.get(i))
            .and_then(Option::as_ref)
    }

    /// The template's `Value` node of member `id` (the IDE default).
    pub fn default_member(&self, type_name: &str, variant: Option<&str>, id: u32) -> Option<&Node> {
        self.template_element(type_name, variant)?.member(id)
    }

    /// The archive type (`int`, `uint`, `short`, `string` …) observed for a
    /// scalar member id in any template.
    pub fn observed_type(&self, id: u32) -> Option<&'static str> {
        self.observed.get(&id).copied()
    }

    /// The page-level template: a complete visualization object entry
    /// (`{6198ad31…}` with MetaObject and Object) without elements, in XML
    /// form.
    pub fn page_template(&self) -> Result<XmlDocument> {
        let bytes = embedded::PAGE_TEMPLATE
            .ok_or_else(|| ModelError::not_found("embedded page template"))?;
        Ok(XmlDocument::parse(bytes)?)
    }
}

fn collect_types(n: &Node, out: &mut HashMap<u32, &'static str>) {
    if n.type_name() == Some(ids::class::MEMBER)
        && let (Some(id), Some(Node::Scalar(s))) = (member_id(n), n.field("Value"))
        && let Some(t) = static_type(&s.ty)
        && !matches!(s.value, Value::NullRef)
    {
        out.entry(id).or_insert(t);
    }
    for c in n.children() {
        collect_types(c, out);
    }
}
