//! Image-pool **preview** mapping: image ids (`Pool.Id`) used by elements
//! are mapped to local image files (or found in a folder by file name) so
//! the canvas can show them. Nothing is transferred to CODESYS; the mapping
//! is stored in the project file (`settings.extra`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use visusys_model::{Document, PropValue};

use crate::app::AppState;

const MAP_KEY: &str = "visusys_image_map";
const FOLDER_KEY: &str = "visusys_image_folder";

/// Explicit id → file mapping of the project.
pub fn image_map(doc: &Document) -> BTreeMap<String, PathBuf> {
    doc.settings
        .extra
        .get(MAP_KEY)
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), PathBuf::from(s))))
                .collect()
        })
        .unwrap_or_default()
}

/// Folder searched for `<Id>.png|bmp|jpg|jpeg|svg` (also `<Pool.Id>.*`).
pub fn image_folder(doc: &Document) -> Option<PathBuf> {
    doc.settings
        .extra
        .get(FOLDER_KEY)
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
}

/// Image ids used by the elements of the document (sorted, unique).
pub fn known_ids(doc: &Document) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for pg in doc.pages() {
        for id in pg.all_ids() {
            let Some(e) = pg.element(id) else { continue };
            for m in visusys_edit::find::image_members(doc, e) {
                if let PropValue::Text(s) = visusys_model::props::get(doc.repo(), e, m)
                    && !s.trim().is_empty()
                {
                    out.insert(s.trim().to_string());
                }
            }
        }
    }
    out.extend(image_map(doc).into_keys());
    out.into_iter().collect()
}

const EXTS: [&str; 5] = ["png", "bmp", "jpg", "jpeg", "svg"];

/// The file an id resolves to (explicit mapping first, then the folder).
pub fn resolve(doc: &Document, id: &str) -> Option<PathBuf> {
    if let Some(p) = image_map(doc).get(id) {
        return Some(p.clone());
    }
    let folder = image_folder(doc)?;
    let short = id.rsplit('.').next().unwrap_or(id);
    for name in [id, short] {
        for ext in EXTS {
            let p = folder.join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Stores the mapping in the project (marks it unsaved) and feeds the canvas.
pub fn set_image_map(state: &mut AppState, map: &BTreeMap<String, PathBuf>, folder: Option<&Path>) {
    let Some(p) = state.project.as_mut() else {
        return;
    };
    let obj: serde_json::Map<String, serde_json::Value> = map
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                serde_json::Value::String(v.to_string_lossy().to_string()),
            )
        })
        .collect();
    p.doc
        .settings
        .extra
        .insert(MAP_KEY.into(), serde_json::Value::Object(obj));
    match folder {
        Some(f) => {
            p.doc.settings.extra.insert(
                FOLDER_KEY.into(),
                serde_json::Value::String(f.to_string_lossy().to_string()),
            );
        }
        None => {
            p.doc.settings.extra.remove(FOLDER_KEY);
        }
    }
    // settings are not undoable: mark the project as changed
    p.saved_revision = u64::MAX;
    apply(state);
}

/// Decodes every resolvable id and hands the pixels to the canvas backend.
pub fn apply(state: &mut AppState) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    let mut imgs = Vec::new();
    for id in known_ids(&p.doc) {
        if let Some(path) = resolve(&p.doc, &id)
            && let Some(img) = decode(&path)
        {
            imgs.push((id, img.0, img.1, img.2));
        }
    }
    if let Some(b) = state.backend.as_mut() {
        b.set_pool_images(imgs);
    }
    if let Some(pid) = state.active_page() {
        state.dirty.insert(pid, None);
    }
}

/// Decodes an image file to straight RGBA (`width, height, pixels`).
pub fn decode(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    #[cfg(feature = "gdi-render")]
    {
        let i = visusys_render::images::StyleImageProvider::decode_file(path, (256, 256))?;
        Some((i.width, i.height, i.pixels))
    }
    #[cfg(not(feature = "gdi-render"))]
    {
        let i = image::open(path).ok()?.to_rgba8();
        Some((i.width(), i.height(), i.into_raw()))
    }
}
