//! Reading and writing the supported files: native XML (`.export`,
//! project-view), `.visusys` projects, clipboard payloads (`.bin`) and
//! clipboard dump folders.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use visusys_archive::{Guid, binary, clipboard as aclip};
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::native::ExportOptions;
use visusys_model::{Document, Element, PageId, geometry};
use visusys_schema::Schema;

use crate::errors;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Native XML: `.export` or cts project-view file.
    Native,
    /// `.visusys` project (JSON).
    Project,
    /// Clipboard payload (`System.Byte[]` content).
    Payload,
    /// Folder written by `clipboard dump`.
    DumpFolder,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Native => "native XML (.export / project-view)",
            Kind::Project => ".visusys project",
            Kind::Payload => "clipboard payload (.bin)",
            Kind::DumpFolder => "clipboard dump folder",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Native => "native",
            Kind::Project => "visusys",
            Kind::Payload => "payload",
            Kind::DumpFolder => "dump",
        }
    }
}

/// A loaded file.
pub struct Loaded {
    pub path: PathBuf,
    pub kind: Kind,
    pub body: Body,
}

// One value per run; boxing the document buys nothing.
#[allow(clippy::large_enum_variant)]
pub enum Body {
    Doc(Document),
    Payload {
        /// The payload bytes as read.
        bytes: Vec<u8>,
        /// Detached elements (children inside groups).
        elements: Vec<Element>,
    },
}

const HINT_FORMATS: &str = "supported inputs: .export / project-view XML, .visusys, a clipboard \
     payload .bin, or a folder written by `visusys-cli clipboard dump`";

fn head_hex(b: &[u8]) -> String {
    b.iter()
        .take(16)
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sniffs the kind of `bytes`.
pub fn sniff(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(&aclip::DOTNET_MARKER) || bytes.starts_with(&binary::MAGIC) {
        return Some(Kind::Payload);
    }
    let t = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match t.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'{') => Some(Kind::Project),
        Some(b'<') => Some(Kind::Native),
        _ => None,
    }
}

/// The payload file of a dump folder.
pub fn dump_payload(dir: &Path) -> anyhow::Result<Vec<u8>> {
    let mp = dir.join("manifest.json");
    let text = std::fs::read(&mp).with_context(|| format!("cannot read {}", mp.display()))?;
    let m: visusys_platform_manifest::Manifest = serde_json::from_slice(&text)
        .with_context(|| format!("{} is not a clipboard dump manifest", mp.display()))?;
    let entry = m
        .formats
        .iter()
        .find(|f| f.name == aclip::FORMAT_NAME && f.file.is_some())
        .ok_or_else(|| {
            errors::input_hint(
                format!(
                    "the dump in {} has no {} format (formats: {})",
                    dir.display(),
                    aclip::FORMAT_NAME,
                    m.formats
                        .iter()
                        .map(|f| f.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "the clipboard held no CODESYS visualization elements when it was dumped; copy \
                 elements in the CODESYS visualization editor and dump again",
            )
        })?;
    let fp = dir.join(entry.file.as_deref().unwrap_or_default());
    std::fs::read(&fp).with_context(|| format!("cannot read {}", fp.display()))
}

/// A minimal copy of the dump manifest schema (the platform type is only
/// compiled on Windows).
mod visusys_platform_manifest {
    #[derive(serde::Deserialize)]
    pub struct Manifest {
        pub formats: Vec<Entry>,
    }
    #[derive(serde::Deserialize)]
    pub struct Entry {
        pub name: String,
        #[serde(default)]
        pub file: Option<String>,
    }
}

/// Decodes a payload into elements with a helpful error.
pub fn decode_payload(bytes: &[u8], what: &str) -> anyhow::Result<Vec<Element>> {
    mclip::payload_to_elements(bytes).map_err(|e| {
        errors::input_hint(
            format!("{what}: not a valid CODESYS clipboard payload: {e}"),
            format!(
                "size {} bytes, starts with {}; run `visusys-cli inspect --raw` on it or attach \
                 it to a bug report",
                bytes.len(),
                head_hex(bytes)
            ),
        )
    })
}

/// Loads any supported input.
pub fn load(path: &Path, schema: &Arc<Schema>) -> anyhow::Result<Loaded> {
    let t = std::time::Instant::now();
    if path.is_dir() {
        let bytes = dump_payload(path)?;
        let elements = decode_payload(&bytes, &path.display().to_string())?;
        return Ok(Loaded {
            path: path.to_path_buf(),
            kind: Kind::DumpFolder,
            body: Body::Payload { bytes, elements },
        });
    }
    let bytes = std::fs::read(path).map_err(|e| {
        errors::input_hint(
            format!("cannot read {}: {e}", path.display()),
            "check the path; folders are read as clipboard dumps",
        )
    })?;
    let kind = sniff(&bytes).ok_or_else(|| {
        errors::input_hint(
            format!(
                "{}: unrecognised file format (starts with {})",
                path.display(),
                head_hex(&bytes)
            ),
            HINT_FORMATS,
        )
    })?;
    let body = match kind {
        Kind::Payload => {
            let elements = decode_payload(&bytes, &path.display().to_string())?;
            Body::Payload { bytes, elements }
        }
        Kind::Native => Body::Doc(Document::from_native(&bytes, schema.clone()).map_err(|e| {
            errors::input_hint(
                format!("{}: cannot read as native XML: {e}", path.display()),
                "the file must be a CODESYS .export or a cts project-view file",
            )
        })?),
        Kind::Project => {
            let text = String::from_utf8(bytes).map_err(|e| {
                errors::input(format!(
                    "{}: not UTF-8 at byte {}",
                    path.display(),
                    e.utf8_error().valid_up_to()
                ))
            })?;
            Body::Doc(
                Document::from_project_json(&text, schema.clone()).map_err(|e| {
                    errors::input_hint(
                        format!("{}: cannot read as .visusys project: {e}", path.display()),
                        "the file must be a VisuSYS project (\"format\": \"visusys/1\")",
                    )
                })?,
            )
        }
        Kind::DumpFolder => unreachable!("files are never dump folders"),
    };
    tracing::debug!(
        path = %path.display(),
        kind = kind.key(),
        ms = t.elapsed().as_millis() as u64,
        "loaded"
    );
    Ok(Loaded {
        path: path.to_path_buf(),
        kind,
        body,
    })
}

/// Output format chosen by the file extension.
pub fn kind_for_output(path: &Path) -> anyhow::Result<Kind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "export" | "xml" => Ok(Kind::Native),
        "visusys" | "json" => Ok(Kind::Project),
        "bin" => Ok(Kind::Payload),
        _ => Err(errors::input_hint(
            format!("{}: unknown output format", path.display()),
            "use the extension .export (or .xml), .visusys (or .json) or .bin",
        )),
    }
}

/// Parses `WxH`.
pub fn parse_size(s: &str) -> anyhow::Result<(i32, i32)> {
    let (w, h) = s
        .split_once(['x', 'X', '*'])
        .ok_or_else(|| errors::input(format!("size {s:?}: expected WxH, e.g. 150x30")))?;
    let w: i32 = w
        .trim()
        .parse()
        .map_err(|_| errors::input(format!("size {s:?}: bad width")))?;
    let h: i32 = h
        .trim()
        .parse()
        .map_err(|_| errors::input(format!("size {s:?}: bad height")))?;
    if w <= 0 || h <= 0 {
        return Err(errors::input(format!("size {s:?}: must be positive")));
    }
    Ok((w, h))
}

/// Parses `X,Y`.
pub fn parse_point(s: &str) -> anyhow::Result<visusys_model::Point> {
    let (x, y) = s
        .split_once([',', ';'])
        .ok_or_else(|| errors::input(format!("point {s:?}: expected X,Y, e.g. 100,40")))?;
    let x: i32 = x
        .trim()
        .parse()
        .map_err(|_| errors::input(format!("point {s:?}: bad X")))?;
    let y: i32 = y
        .trim()
        .parse()
        .map_err(|_| errors::input(format!("point {s:?}: bad Y")))?;
    Ok(visusys_model::Point::new(x, y))
}

/// A page size that holds `elems` (at least 1024x768).
pub fn fitting_size(elems: &[Element]) -> (i32, i32) {
    let mut w = 1024;
    let mut h = 768;
    for e in elems {
        let f = geometry::frame(e);
        w = w.max(f.x + f.w + 10);
        h = h.max(f.y + f.h + 10);
    }
    (w, h)
}

/// A new document holding `elems` (pasted, so identities are fresh) on one
/// page.
pub fn doc_from_elements(
    schema: &Arc<Schema>,
    elems: Vec<Element>,
    page_name: &str,
    size: Option<(i32, i32)>,
    seed: Option<u64>,
) -> anyhow::Result<(Document, PageId)> {
    let mut doc = Document::new(schema.clone());
    if let Some(s) = seed {
        doc.set_guid_generator(visusys_model::GuidGen::seeded(s));
    }
    let size = size.unwrap_or_else(|| fitting_size(&elems));
    let (page, _) = doc
        .add_page(page_name, size)
        .map_err(|e| errors::input(format!("page {page_name:?}: {e}")))?;
    if !elems.is_empty() {
        doc.paste(page, elems, None, None)
            .context("inserting the elements into a page")?;
    }
    doc.clear_history();
    Ok((doc, page))
}

/// The `EditorGuid` shared by all archives of a payload, if any.
pub fn payload_editor(bytes: &[u8]) -> Option<Guid> {
    let g = mclip::payload_editor_guids(bytes).ok()?;
    let first = *g.first()?;
    g.iter().all(|x| *x == first).then_some(first)
}

/// Encodes detached elements as a payload.
pub fn encode_elements(
    elems: &[Element],
    editor: Option<Guid>,
    keep_identity: bool,
    seed: Option<u64>,
) -> anyhow::Result<Vec<u8>> {
    let mut opts = if keep_identity {
        PayloadOptions::keep_identity()
    } else {
        PayloadOptions::default()
    };
    opts.seed = seed;
    Ok(mclip::elements_to_payload(elems, editor, &opts)?)
}

/// Serialises a document in `kind` (Native / Project). `pages` restricts
/// the export; `as_new` forces a fresh `.export`.
pub fn write_doc(
    doc: &Document,
    kind: Kind,
    pages: Option<&[PageId]>,
    as_new: bool,
    seed: Option<u64>,
) -> anyhow::Result<Vec<u8>> {
    match kind {
        Kind::Native => {
            let all: Vec<PageId> = doc.pages().iter().map(|p| p.id()).collect();
            let subset = pages.is_some_and(|p| p.len() != all.len());
            if doc.native_source().is_some() && !as_new && !subset {
                Ok(doc.to_native()?)
            } else {
                let sel = pages.map_or(all, <[PageId]>::to_vec);
                Ok(doc.export_pages_as_new(
                    &sel,
                    &ExportOptions {
                        seed,
                        ..Default::default()
                    },
                )?)
            }
        }
        Kind::Project => {
            if let Some(sel) = pages {
                let mut d = doc.clone();
                let drop: Vec<PageId> = d
                    .pages()
                    .iter()
                    .map(|p| p.id())
                    .filter(|id| !sel.contains(id))
                    .collect();
                for id in drop {
                    d.remove_page(id)?;
                }
                Ok(d.to_project_json()?.into_bytes())
            } else {
                Ok(doc.to_project_json()?.into_bytes())
            }
        }
        _ => Err(errors::input("internal: write_doc called for a payload")),
    }
}

/// Writes `bytes` to `path`, creating parent folders.
pub fn write_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(p) = path.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p).with_context(|| format!("cannot create {}", p.display()))?;
    }
    std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))
}

/// `true` if both paths name the same existing file.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}
