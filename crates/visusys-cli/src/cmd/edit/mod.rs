//! Commands on top of `visusys-edit` (feature `edit`): `lint`, `generate`,
//! `replace`, `arrange`, and the binding check of `symbols check`.

pub mod arrange;
pub mod generate;
pub mod lint;
pub mod replace;

use std::path::{Path, PathBuf};

use visusys_edit::EditError;
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::{Document, ElemId, PageId};

use crate::cli::EditOut;
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Body, Kind};
use crate::view;

/// Maps an edit error: a no-op is not an error for the caller (`None`).
pub fn edit_err(e: EditError) -> anyhow::Error {
    match e {
        EditError::Invalid(m) => errors::input(m),
        other => anyhow::anyhow!("{other}"),
    }
}

/// A file loaded for editing. Clipboard payloads are pasted into a page
/// (CODESYS-style fresh identities).
pub struct Work {
    pub doc: Document,
    pub kind: Kind,
    pub path: PathBuf,
}

pub fn load_work(ctx: &Ctx, path: &Path) -> anyhow::Result<Work> {
    let schema = ctx.schema()?;
    let l = input::load(path, &schema)?;
    let doc = match l.body {
        Body::Doc(d) => d,
        Body::Payload { elements, .. } => {
            input::doc_from_elements(&schema, elements, "Clipboard", None, None)?.0
        }
    };
    Ok(Work {
        doc,
        kind: l.kind,
        path: l.path,
    })
}

/// A page by name/number (default: the first).
pub fn page_of(doc: &Document, sel: Option<&str>) -> anyhow::Result<PageId> {
    let pages = view::build_doc(doc);
    view::one_page(&pages, sel)?
        .page_id
        .ok_or_else(|| errors::input("page not found"))
}

/// Elements of a page matching selectors.
pub fn select_ids(doc: &Document, page: PageId, raw: &[String]) -> anyhow::Result<Vec<ElemId>> {
    let pages = view::build_doc(doc);
    let vp = pages
        .iter()
        .find(|p| p.page_id == Some(page))
        .ok_or_else(|| errors::input("page not found"))?;
    let sels = view::parse_selectors(raw)?;
    Ok(view::select_some(vp, &sels, raw)?
        .iter()
        .filter_map(|v| v.id)
        .collect())
}

/// `ElemId` → z-order path text (`7.1`) for all pages.
pub fn paths(doc: &Document) -> std::collections::HashMap<ElemId, String> {
    let mut m = std::collections::HashMap::new();
    for p in view::build_doc(doc) {
        for v in p.flat() {
            if let Some(id) = v.id {
                m.insert(id, view::path_text(&v.path));
            }
        }
    }
    m
}

/// Where to write (`None` = dry run) and in which format.
pub fn target(w: &Work, out: &EditOut) -> anyhow::Result<Option<(PathBuf, Kind)>> {
    if out.dry_run {
        return Ok(None);
    }
    if out.in_place {
        if w.kind == Kind::DumpFolder {
            return Err(errors::input_hint(
                "a clipboard dump folder cannot be edited in place",
                "write the result with -o <file.bin|.export|.visusys>",
            ));
        }
        return Ok(Some((w.path.clone(), w.kind)));
    }
    let o = out
        .output
        .clone()
        .ok_or_else(|| errors::input("give --dry-run, -o <file> or --in-place"))?;
    if input::same_file(&w.path, &o) {
        return Err(errors::input_hint(
            "output is the input file",
            "use --in-place to overwrite the input",
        ));
    }
    let k = input::kind_for_output(&o)?;
    Ok(Some((o, k)))
}

/// Serialises the edited document in `kind` (payloads hold the first or the
/// given page's elements, identities kept).
pub fn serialize(doc: &Document, kind: Kind, page: Option<PageId>) -> anyhow::Result<Vec<u8>> {
    match kind {
        Kind::Payload | Kind::DumpFolder => {
            let pid = match page {
                Some(p) => p,
                None => page_of(doc, None)?,
            };
            let pg = doc
                .page(pid)
                .ok_or_else(|| errors::input("page not found"))?;
            if pg.roots().is_empty() {
                return Err(errors::input(
                    "the page has no elements to write as payload",
                ));
            }
            Ok(mclip::selection_to_payload(
                pg,
                pg.roots(),
                &PayloadOptions::keep_identity(),
            )?)
        }
        k => input::write_doc(doc, k, None, false, None),
    }
}

/// Writes the result if a target is given; returns the path written.
pub fn write_result(
    w: &Work,
    out: &EditOut,
    page: Option<PageId>,
) -> anyhow::Result<Option<PathBuf>> {
    match target(w, out)? {
        None => Ok(None),
        Some((p, k)) => {
            let bytes = serialize(&w.doc, k, page)?;
            input::write_file(&p, &bytes)?;
            Ok(Some(p))
        }
    }
}

/// Text measurement for the `text-overflow` rule through GDI+.
#[cfg(all(feature = "render", windows))]
pub mod measure {
    use visusys_edit::lint::TextMeasurer;
    use visusys_model::FontValue;
    use visusys_render::gdip::{Bitmap, Font, FontFamily, Gdip, Graphics, StringFormat};
    use visusys_render::geom::Rect;

    pub struct GdipMeasurer {
        g: Gdip,
    }

    impl GdipMeasurer {
        pub fn new() -> Option<Self> {
            Gdip::new().ok().map(|g| GdipMeasurer { g })
        }

        fn try_measure(&self, text: &str, font: &FontValue) -> Option<(f64, f64)> {
            let mut buf = vec![0u8; 4];
            let mut bmp = Bitmap::from_pargb(&self.g, &mut buf, 1, 1).ok()?;
            let mut gr = Graphics::new(&mut bmp).ok()?;
            let fam = FontFamily::from_name(&self.g, &font.family)
                .or_else(|_| FontFamily::from_name(&self.g, "Arial"))
                .ok()?;
            let f = Font::new(&fam, font.size.max(1) as f32, (font.style & 0xF) as i32).ok()?;
            let fmt = StringFormat::generic_typographic(&self.g).ok()?;
            let (r, _, _) = gr
                .measure_string(text, &f, &Rect::new(0.0, 0.0, 100_000.0, 100_000.0), &fmt)
                .ok()?;
            Some((r.w, r.h))
        }
    }

    impl TextMeasurer for GdipMeasurer {
        fn measure(&self, text: &str, font: &FontValue) -> (f64, f64) {
            self.try_measure(text, font).unwrap_or_else(|| {
                let s = f64::from(font.size.max(1));
                (s * 0.55 * text.chars().count() as f64, s * 1.2)
            })
        }
    }
}
