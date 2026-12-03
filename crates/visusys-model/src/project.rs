//! The `.visusys` project file: one deterministic, diff-friendly UTF-8 JSON
//! document.
//!
//! ```json
//! {
//!   "format": "visusys/1",
//!   "settings": { "style": "Flat style", "ui_language": "de", … },
//!   "pages": [
//!     { "editor": { "guides": [ … ] },
//!       "entry": <node>,              // page object, element list emptied
//!       "source_path": [0, 1],         // optional: entry location in native_source
//!       "elements": [ { "editor": { "locked": true }, "node": <node>, "children": [ … ] } ] }
//!   ],
//!   "native_source": { "xml": "…", "page_paths": [[…]] }   // optional
//! }
//! ```
//!
//! `<node>` is the lossless tree mapping of [`crate::jsontree`]. Elements are
//! stored without their `Elements` list content; children are nested under
//! `children` (group-relative coordinates, as in CODESYS).
//!
//! **Compatibility rule:** readers accept any `visusys/1.x`; keys they do
//! not know — at the top level, in `settings`, page `editor` and element
//! `editor` objects — are preserved and written back unchanged. A different
//! major version is rejected.

use std::sync::Arc;

use serde_json::{Map, Value as J, json};
use visusys_archive::xml::XmlDocument;
use visusys_schema::Schema;

use crate::document::{Document, NativeSource, ProjectSettings};
use crate::element::{EditorMeta, Element};
use crate::error::{ModelError, Result};
use crate::jsontree::{node_from_json, node_to_json};
use crate::page::{ElemId, Page, PageId, PageMeta, Subtree};
use crate::tree::Form;

/// Format tag written by this version.
pub const FORMAT: &str = "visusys/1";

const KNOWN_TOP: [&str; 4] = ["format", "settings", "pages", "native_source"];

fn element_json(page: &Page, id: ElemId) -> J {
    let Some(e) = page.element(id) else {
        return J::Null;
    };
    let mut m = Map::new();
    let ed = serde_json::to_value(&e.editor).unwrap_or(J::Null);
    if ed.as_object().is_some_and(|o| !o.is_empty()) {
        m.insert("editor".into(), ed);
    }
    m.insert("node".into(), node_to_json(e.node()));
    let kids: Vec<J> = page
        .children(id)
        .iter()
        .map(|&c| element_json(page, c))
        .collect();
    if !kids.is_empty() {
        m.insert("children".into(), J::Array(kids));
    }
    J::Object(m)
}

impl Document {
    /// Serializes the document as a `.visusys` project file (pretty JSON,
    /// stable key order, LF line endings).
    pub fn to_project_json(&self) -> Result<String> {
        let mut top = Map::new();
        top.insert("format".into(), J::String(FORMAT.into()));
        top.insert("settings".into(), serde_json::to_value(&self.settings)?);
        let mut pages = Vec::new();
        for p in &self.pages {
            let mut m = Map::new();
            let ed = serde_json::to_value(&p.editor)?;
            if ed.as_object().is_some_and(|o| !o.is_empty()) {
                m.insert("editor".into(), ed);
            }
            m.insert("entry".into(), node_to_json(&p.entry));
            if let Some(sp) = &p.source_path {
                m.insert("source_path".into(), json!(sp));
            }
            m.insert(
                "elements".into(),
                J::Array(p.roots().iter().map(|&r| element_json(p, r)).collect()),
            );
            pages.push(J::Object(m));
        }
        top.insert("pages".into(), J::Array(pages));
        if let Some(src) = &self.native {
            top.insert(
                "native_source".into(),
                json!({ "xml": src.doc.to_xml_string(), "page_paths": src.page_paths }),
            );
        }
        for (k, v) in &self.project_extra {
            if !KNOWN_TOP.contains(&k.as_str()) {
                top.insert(k.clone(), v.clone());
            }
        }
        let mut s = serde_json::to_string_pretty(&J::Object(top))?;
        s.push('\n');
        Ok(s)
    }

    /// Loads a `.visusys` project file.
    pub fn from_project_json(text: &str, schema: Arc<Schema>) -> Result<Document> {
        let v: J = serde_json::from_str(text)?;
        let top = v
            .as_object()
            .ok_or_else(|| ModelError::invalid("project file is not a JSON object"))?;
        let format = top
            .get("format")
            .and_then(J::as_str)
            .ok_or_else(|| ModelError::invalid("project file without format"))?;
        if format != FORMAT && !format.starts_with("visusys/1.") {
            return Err(ModelError::invalid(format!(
                "unsupported format {format:?}"
            )));
        }
        let mut doc = Document::new(schema);
        let settings: ProjectSettings = match top.get("settings") {
            Some(s) => serde_json::from_value(s.clone())?,
            None => ProjectSettings::default(),
        };
        let extra: Map<String, J> = top
            .iter()
            .filter(|(k, _)| !KNOWN_TOP.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        doc.settings = settings;
        doc.project_extra = extra;
        if let Some(ns) = top.get("native_source") {
            let xml = ns
                .get("xml")
                .and_then(J::as_str)
                .ok_or_else(|| ModelError::invalid("native_source without xml"))?;
            let page_paths: Vec<Vec<usize>> =
                serde_json::from_value(ns.get("page_paths").cloned().unwrap_or(J::Array(vec![])))?;
            doc.native = Some(NativeSource {
                doc: XmlDocument::parse(xml.as_bytes())?,
                page_paths,
            });
        }
        let pages = top
            .get("pages")
            .and_then(J::as_array)
            .ok_or_else(|| ModelError::invalid("project file without pages"))?;
        for pj in pages {
            let pm = pj
                .as_object()
                .ok_or_else(|| ModelError::invalid("page is not an object"))?;
            let entry = node_from_json(
                pm.get("entry")
                    .ok_or_else(|| ModelError::invalid("page without entry"))?,
            )?;
            let id = PageId(doc.alloc_id());
            let mut next = doc.next_id;
            let mut page = Page::from_entry(entry, id, &mut next)?;
            doc.next_id = next;
            if let Some(ed) = pm.get("editor") {
                page.editor = serde_json::from_value::<PageMeta>(ed.clone())?;
            }
            if let Some(sp) = pm.get("source_path") {
                page.source_path = Some(serde_json::from_value(sp.clone())?);
            }
            if let Some(els) = pm.get("elements").and_then(J::as_array) {
                for ej in els {
                    let st = subtree_from_json(ej, &mut doc, 0)?;
                    let idx = page.roots().len();
                    page.put_subtree(st, None, idx)?;
                }
            }
            doc.push_page_raw(page);
        }
        Ok(doc)
    }
}

fn subtree_from_json(j: &J, doc: &mut Document, depth: usize) -> Result<Subtree> {
    if depth > 256 {
        return Err(ModelError::invalid("element nesting too deep"));
    }
    let m = j
        .as_object()
        .ok_or_else(|| ModelError::invalid("element is not an object"))?;
    let node = node_from_json(
        m.get("node")
            .ok_or_else(|| ModelError::invalid("element without node"))?,
    )?;
    let form = Form::detect(&node);
    let mut elem = Element::from_node(node)?;
    elem = Element::from_parts(elem.into_node(), form, EditorMeta::default());
    if let Some(ed) = m.get("editor") {
        elem.editor = serde_json::from_value(ed.clone())?;
    }
    let mut children = Vec::new();
    if let Some(cs) = m.get("children").and_then(J::as_array) {
        for c in cs {
            children.push(subtree_from_json(c, doc, depth + 1)?);
        }
    }
    Ok(Subtree {
        id: ElemId(doc.alloc_id()),
        elem,
        children,
    })
}
