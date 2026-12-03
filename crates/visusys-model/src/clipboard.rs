//! Clipboard interchange with the CODESYS visualization editor
//! (`System.Byte[]` format: one binary archive per top-level element).
//!
//! * [`selection_to_payload`] — what CODESYS pastes natively with Ctrl+V.
//!   Groups travel with their children (group-relative coordinates);
//!   elements copied out of a group get page-absolute coordinates.
//!   Coordinates are exact: CODESYS's own paste offset ((n−1)·10 px for the
//!   n-th paste since the last IDE copy) is applied by the IDE, not here.
//! * [`payload_to_elements`] — elements copied in CODESYS, detached (with
//!   children), in binary form; [`crate::Document::paste`] inserts them.
//!
//! CODESYS regenerates every identity on paste (element GUID, id,
//! `GenElemInst_N`, owner, text ids) and recomputes
//! `__StaticElementMember`, so the payload's values only need to be
//! well-formed. With [`PayloadOptions::fresh_identity`] the element GUIDs
//! are replaced by fresh ones (references remapped); without, everything
//! is kept, which makes decode → encode byte-identical.

use visusys_archive::clipboard::{self, ClipboardPayload};
use visusys_archive::{Guid, Node};

use crate::element::{EditorMeta, Element};
use crate::error::{ModelError, Result};
use crate::geometry;
use crate::ids;
use crate::page::{ElemId, Page};
use crate::tree::{self, Form, GuidGen};

/// Options for building a payload.
#[derive(Clone, Debug)]
pub struct PayloadOptions {
    /// Replace element GUIDs with fresh ones (default `true`).
    pub fresh_identity: bool,
    /// GUID generator seed (`None` = random).
    pub seed: Option<u64>,
}

impl Default for PayloadOptions {
    fn default() -> Self {
        PayloadOptions {
            fresh_identity: true,
            seed: None,
        }
    }
}

impl PayloadOptions {
    /// Keep every identity field (lossless round trips).
    pub fn keep_identity() -> Self {
        PayloadOptions {
            fresh_identity: false,
            seed: None,
        }
    }
}

/// Detached elements of a selection as they go to the clipboard: top-level
/// members of the selection in z-order, children included, elements from
/// inside a group translated to page coordinates.
pub fn selection_elements(page: &Page, ids: &[ElemId]) -> Result<Vec<Element>> {
    let mut out = Vec::new();
    for id in page.top_level_of(ids) {
        let mut e = page.extract(id)?;
        let off = page.offset_of(id);
        if off.x != 0.0 || off.y != 0.0 {
            geometry::translate(&mut e, off.x as i32, off.y as i32);
        }
        out.push(e);
    }
    Ok(out)
}

/// Encodes a selection of a page as a clipboard payload.
pub fn selection_to_payload(page: &Page, ids: &[ElemId], opts: &PayloadOptions) -> Result<Vec<u8>> {
    let elems = selection_elements(page, ids)?;
    if elems.is_empty() {
        return Err(ModelError::invalid("empty selection"));
    }
    elements_to_payload(&elems, Some(page.guid()), opts)
}

/// Encodes detached elements as a clipboard payload. `editor` is written as
/// the root's `EditorGuid` (CODESYS ignores it); `None` uses each element's
/// owner GUID, as CODESYS does when copying.
pub fn elements_to_payload(
    elems: &[Element],
    editor: Option<Guid>,
    opts: &PayloadOptions,
) -> Result<Vec<u8>> {
    let mut guidgen = match opts.seed {
        Some(s) => GuidGen::seeded(s),
        None => GuidGen::random(),
    };
    let mut roots = Vec::with_capacity(elems.len());
    let mut map = std::collections::HashMap::new();
    let mut split = None;
    if opts.fresh_identity {
        // New GUIDs must not repeat any GUID already in the payload: with the
        // same seed as the document, the generator replays the page GUID
        // first, and the element would become its own owner/editor
        // (Identification == OwningObjectGuid == EditorGuid), a payload
        // CODESYS silently refuses to paste.
        let mut used = std::collections::HashSet::new();
        for e in elems {
            tree::collect_all_guids(e.node(), &mut used);
        }
        if let Some(g) = editor {
            used.insert(g);
        }
        // GUIDs shared by several elements (stamped from one template) get
        // one fresh GUID per element; unique ones are remapped consistently
        let mut count = std::collections::HashMap::new();
        for e in elems {
            crate::page::count_guids(e.node(), &mut count);
        }
        let mut keys: Vec<Guid> = count
            .iter()
            .filter(|(g, n)| **n == 1 && !g.is_nil())
            .map(|(g, _)| *g)
            .collect();
        keys.sort();
        for g in keys {
            map.insert(g, guidgen.next_unused(&mut used));
        }
        split = Some((count, used));
    }
    for e in elems {
        let mut node = Form::Binary.convert(e.node())?;
        if let Some((count, used)) = split.as_mut() {
            crate::page::split_shared(&mut node, count, &mut guidgen, used);
        }
        // CODESYS drops a pasted element whose text lacks its text id
        crate::element::normalize_text_ids_node(&mut node);
        for (from, to) in &map {
            tree::replace_guid(&mut node, *from, *to);
        }
        let ed = editor.or_else(|| e.owner_guid()).unwrap_or(Guid::NIL);
        roots.push(clipboard::element_root(node, ed));
    }
    Ok(clipboard::encode_clipboard(&roots)?)
}

/// Decodes a clipboard payload into detached elements (binary form). Roots
/// that are not visual elements are rejected.
pub fn payload_to_elements(bytes: &[u8]) -> Result<Vec<Element>> {
    let p = ClipboardPayload::parse(bytes)?;
    let mut out = Vec::with_capacity(p.archives.len());
    for a in p.archives {
        if a.root.type_name() != Some(clipboard::ROOT_TYPE) {
            return Err(ModelError::invalid(
                "clipboard archive is not a visual element root",
            ));
        }
        let mut elem = clipboard::element_of(&a.root)
            .ok_or_else(|| ModelError::invalid("clipboard root without Elem"))?
            .clone();
        elem.set_name(None);
        let e = Element::from_node(elem)?;
        out.push(Element::from_parts(
            e.into_node(),
            Form::Binary,
            EditorMeta::default(),
        ));
    }
    Ok(out)
}

/// The `EditorGuid` of every archive of a payload.
pub fn payload_editor_guids(bytes: &[u8]) -> Result<Vec<Guid>> {
    Ok(clipboard::decode_clipboard(bytes)?
        .iter()
        .map(|r| {
            r.field("EditorGuid")
                .and_then(Node::as_guid)
                .unwrap_or(Guid::NIL)
        })
        .collect())
}

/// A plain-text description of elements for `CF_UNICODETEXT` (one line per
/// element, children indented).
pub fn payload_summary(elems: &[Element]) -> String {
    fn line(e: &Element, depth: usize, out: &mut String) {
        let f = geometry::frame(e);
        let text = e.member_str(ids::TEXT).unwrap_or("");
        out.push_str(&"  ".repeat(depth));
        out.push_str(&format!(
            "{} {} ({}) at {},{} size {}x{}",
            e.element_name(),
            e.identifier(),
            e.type_name(),
            f.x,
            f.y,
            f.w,
            f.h
        ));
        if !text.is_empty() {
            out.push_str(&format!(" text {text:?}"));
        }
        out.push_str("\r\n");
        for c in e.children() {
            line(&c, depth + 1, out);
        }
    }
    let mut s = format!("VisuSYS: {} visual element(s)\r\n", elems.len());
    for e in elems {
        line(e, 0, &mut s);
    }
    s
}
