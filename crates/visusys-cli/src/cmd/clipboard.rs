//! `clipboard dump|restore|show|copy|paste|watch`.

use crate::cli::ClipboardCmd;
use crate::ctx::Ctx;

#[cfg(not(windows))]
pub fn run(_ctx: &Ctx, _c: ClipboardCmd) -> anyhow::Result<()> {
    Err(crate::errors::unavailable(
        "the clipboard commands need Windows",
        "run visusys-cli on the Windows machine where CODESYS runs",
    ))
}

#[cfg(windows)]
pub use imp::run;

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::time::Duration;

    use serde_json::json;
    use visusys_archive::clipboard::ClipboardPayload;
    use visusys_model::clipboard as mclip;
    use visusys_model::{Element, geometry};
    use visusys_platform::clipboard::{
        self as pclip, ClipboardSession, ClipboardWatcher, DEFAULT_OPEN_TIMEOUT, RestoreOptions,
    };

    use super::*;
    use crate::cmd::inspect;
    use crate::errors;
    use crate::input::{self, Body, Kind, Loaded};
    use crate::output::{style, table};
    use crate::view::{self, ViewElem};

    pub fn run(ctx: &Ctx, c: ClipboardCmd) -> anyhow::Result<()> {
        match c {
            ClipboardCmd::Dump { folder } => dump(ctx, folder),
            ClipboardCmd::Restore {
                folder,
                with_ole,
                only,
            } => restore(ctx, folder, with_ole, only),
            ClipboardCmd::Show { props, raw } => show(ctx, props, raw),
            ClipboardCmd::Copy {
                file,
                page,
                elements,
                at,
                no_text,
                seed,
            } => copy(ctx, file, page, elements, at, no_text, seed),
            ClipboardCmd::Paste {
                output,
                page_name,
                page_size,
            } => paste(ctx, output, page_name, page_size),
            ClipboardCmd::Watch {
                count,
                all,
                save_dir,
            } => watch(ctx, count, all, save_dir),
        }
    }

    fn busy(e: visusys_platform::Error) -> anyhow::Error {
        match e {
            visusys_platform::Error::ClipboardBusy => errors::unavailable(
                "the clipboard is held open by another program",
                "try again in a moment (some clipboard managers keep it open)",
            ),
            other => anyhow::Error::new(other),
        }
    }

    fn format_names() -> Vec<String> {
        ClipboardSession::open(DEFAULT_OPEN_TIMEOUT)
            .map(|s| s.formats().into_iter().map(|f| f.name).collect())
            .unwrap_or_default()
    }

    /// The CODESYS payload on the clipboard, or exit 5.
    fn read_payload() -> anyhow::Result<Vec<u8>> {
        match pclip::read_codesys_payload().map_err(busy)? {
            Some(b) => Ok(b),
            None => {
                let f = format_names();
                Err(errors::unavailable(
                    format!(
                        "the clipboard holds no CODESYS visualization elements (formats: {})",
                        if f.is_empty() {
                            "none".to_string()
                        } else {
                            f.join(", ")
                        }
                    ),
                    "select elements in the CODESYS visualization editor and press Ctrl+C first",
                ))
            }
        }
    }

    /// Payload bytes without the HGLOBAL size padding.
    fn canonical_payload(raw: &[u8]) -> Vec<u8> {
        ClipboardPayload::parse(raw)
            .and_then(|p| p.to_bytes())
            .unwrap_or_else(|_| raw.to_vec())
    }

    fn summary_of(bytes: &[u8]) -> (usize, String) {
        match mclip::payload_to_elements(bytes) {
            Ok(el) => {
                let names: Vec<String> = el
                    .iter()
                    .map(|e| format!("{} {}", e.element_name(), e.identifier()))
                    .collect();
                (el.len(), names.join(", "))
            }
            Err(e) => (0, format!("undecodable: {e}")),
        }
    }

    fn dump(ctx: &Ctx, folder: PathBuf) -> anyhow::Result<()> {
        let m = pclip::dump(&folder).map_err(busy)?;
        let payload = m
            .formats
            .iter()
            .find(|f| f.name == pclip::CODESYS_VISU_FORMAT_NAME)
            .and_then(|f| f.file.as_ref())
            .and_then(|f| std::fs::read(folder.join(f)).ok());
        let decoded = payload.as_deref().map(summary_of);
        let v = json!({
            "folder": folder,
            "manifest": m,
            "codesys_payload": decoded.as_ref().map(|(n, s)| json!({ "elements": n, "summary": s })),
        });
        ctx.out.emit(&v, || {
            let rows: Vec<Vec<String>> = m
                .formats
                .iter()
                .map(|f| {
                    vec![
                        f.id.to_string(),
                        f.name.clone(),
                        f.kind.clone(),
                        f.size.map(|s| s.to_string()).unwrap_or_default(),
                        f.file.clone().unwrap_or_default(),
                    ]
                })
                .collect();
            let mut s = format!(
                "{} {} format(s) to {}\n",
                style::ok("dumped"),
                m.formats.len(),
                folder.display()
            );
            s.push_str(&table(&["id", "name", "kind", "bytes", "file"], &rows));
            match &decoded {
                Some((n, names)) => {
                    s.push_str(&format!("CODESYS payload: {n} element(s): {names}\n"))
                }
                None => s.push_str("no CODESYS payload (System.Byte[]) on the clipboard\n"),
            }
            s.push_str("Zip the folder and attach it to the bug report.\n");
            s
        });
        Ok(())
    }

    fn restore(
        ctx: &Ctx,
        folder: PathBuf,
        with_ole: bool,
        only: Vec<String>,
    ) -> anyhow::Result<()> {
        if !folder.join("manifest.json").is_file() {
            return Err(errors::input_hint(
                format!("{} has no manifest.json", folder.display()),
                "give a folder written by `visusys-cli clipboard dump`",
            ));
        }
        let opts = RestoreOptions {
            with_ole,
            only: (!only.is_empty()).then_some(only),
        };
        let r = pclip::restore(&folder, &opts).map_err(busy)?;
        let v = json!({ "folder": folder, "restored": r.restored, "skipped": r.skipped });
        ctx.out.emit(&v, || {
            let mut s = format!(
                "{} {} format(s): {}\n",
                style::ok("restored"),
                r.restored.len(),
                r.restored.join(", ")
            );
            for (n, why) in &r.skipped {
                s.push_str(&format!("  skipped {n}: {why}\n"));
            }
            s
        });
        Ok(())
    }

    fn show(ctx: &Ctx, props: bool, raw: bool) -> anyhow::Result<()> {
        let bytes = canonical_payload(&read_payload()?);
        let elements = input::decode_payload(&bytes, "clipboard")?;
        let l = Loaded {
            path: PathBuf::from("(clipboard)"),
            kind: Kind::Payload,
            body: Body::Payload { bytes, elements },
        };
        inspect::show(ctx, &l, None, &[], props, raw)
    }

    /// Top-level selected elements, detached, in page coordinates.
    fn selected_detached(page: &view::ViewPage, chosen: &[&ViewElem]) -> Vec<Element> {
        let paths: Vec<&Vec<usize>> = chosen.iter().map(|v| &v.path).collect();
        let mut out = Vec::new();
        for v in chosen {
            if paths
                .iter()
                .any(|p| p.len() < v.path.len() && v.path.starts_with(p))
            {
                continue;
            }
            // offset = sum of the ancestors' positions
            let (mut dx, mut dy) = (0, 0);
            let mut level = &page.roots;
            for &i in &v.path[..v.path.len() - 1] {
                let anc = &level[i];
                let f = geometry::frame(&anc.elem);
                dx += f.x;
                dy += f.y;
                level = &anc.children;
            }
            let mut e = v.elem.clone();
            if dx != 0 || dy != 0 {
                geometry::translate(&mut e, dx, dy);
            }
            out.push(e);
        }
        out
    }

    fn move_to(elems: &mut [Element], at: visusys_model::Point) {
        let x = elems.iter().map(|e| geometry::frame(e).x).min();
        let y = elems.iter().map(|e| geometry::frame(e).y).min();
        if let (Some(x), Some(y)) = (x, y) {
            for e in elems {
                geometry::translate(e, at.x - x, at.y - y);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn copy(
        ctx: &Ctx,
        file: PathBuf,
        page: Option<String>,
        elements: Vec<String>,
        at: Option<String>,
        no_text: bool,
        seed: Option<u64>,
    ) -> anyhow::Result<()> {
        let schema = ctx.schema()?;
        let l = input::load(&file, &schema)?;
        let at = at.as_deref().map(input::parse_point).transpose()?;
        let pages = view::build(&l);
        let vp = view::one_page(&pages, page.as_deref())?;
        let sels = view::parse_selectors(&elements)?;
        let (mut elems, editor) = match &l.body {
            Body::Doc(doc) => {
                let pid = vp.page_id.ok_or_else(|| errors::input("page not found"))?;
                let pg = doc
                    .page(pid)
                    .ok_or_else(|| errors::input("page not found"))?;
                let ids: Vec<_> = if sels.is_empty() {
                    pg.roots().to_vec()
                } else {
                    view::select_some(vp, &sels, &elements)?
                        .iter()
                        .filter_map(|v| v.id)
                        .collect()
                };
                (mclip::selection_elements(pg, &ids)?, Some(pg.guid()))
            }
            Body::Payload { bytes, .. } => {
                let chosen: Vec<&ViewElem> = if sels.is_empty() {
                    vp.roots.iter().collect()
                } else {
                    view::select_some(vp, &sels, &elements)?
                };
                (selected_detached(vp, &chosen), input::payload_editor(bytes))
            }
        };
        if elems.is_empty() {
            return Err(errors::input(format!(
                "page {:?} has no elements to copy",
                vp.name
            )));
        }
        if let Some(p) = at {
            move_to(&mut elems, p);
        }
        let bytes = input::encode_elements(&elems, editor, false, seed)?;
        let text = (!no_text).then(|| mclip::payload_summary(&elems));
        pclip::write_codesys_payload(&bytes, text.as_deref()).map_err(busy)?;
        let v = json!({
            "file": file,
            "page": vp.name,
            "elements": elems.iter().map(|e| {
                let f = geometry::frame(e);
                json!({
                    "identifier": e.identifier(),
                    "name": e.element_name(),
                    "type": e.type_name(),
                    "frame": { "x": f.x, "y": f.y, "w": f.w, "h": f.h },
                })
            }).collect::<Vec<_>>(),
            "bytes": bytes.len(),
            "text": text.is_some(),
        });
        ctx.out.emit(&v, || {
            let mut s = format!(
                "{} {} element(s) ({} bytes) from {} page {:?}\n",
                style::ok("copied"),
                elems.len(),
                bytes.len(),
                file.display(),
                vp.name
            );
            for e in &elems {
                let f = geometry::frame(e);
                s.push_str(&format!(
                    "  {} {} at {},{} size {}x{}\n",
                    e.element_name(),
                    e.identifier(),
                    f.x,
                    f.y,
                    f.w,
                    f.h
                ));
            }
            s.push_str("Now click into an open visualization in CODESYS and press Ctrl+V.\n");
            s
        });
        Ok(())
    }

    fn paste(
        ctx: &Ctx,
        output: PathBuf,
        page_name: String,
        page_size: Option<String>,
    ) -> anyhow::Result<()> {
        let schema = ctx.schema()?;
        let kind = input::kind_for_output(&output)?;
        let size = page_size.as_deref().map(input::parse_size).transpose()?;
        let raw = read_payload()?;
        let bytes = canonical_payload(&raw);
        let elements = input::decode_payload(&bytes, "clipboard")?;
        let n = elements.len();
        let data = match kind {
            Kind::Payload => bytes.clone(),
            _ => {
                let (doc, _) = input::doc_from_elements(&schema, elements, &page_name, size, None)?;
                input::write_doc(&doc, kind, None, true, None)?
            }
        };
        input::write_file(&output, &data)?;
        let v = json!({
            "output": output,
            "kind": kind.key(),
            "elements": n,
            "bytes": data.len(),
            "clipboard_bytes": raw.len(),
        });
        ctx.out.emit(&v, || {
            format!(
                "{} {n} element(s) from the clipboard to {} ({}, {} bytes)\n",
                style::ok("saved"),
                output.display(),
                kind.key(),
                data.len()
            )
        });
        Ok(())
    }

    fn now_hms() -> String {
        let t = visusys_platform::utc_now();
        t.get(11..19).unwrap_or(&t).to_string()
    }

    fn watch(
        ctx: &Ctx,
        count: Option<usize>,
        all: bool,
        save_dir: Option<PathBuf>,
    ) -> anyhow::Result<()> {
        let (_w, rx) = ClipboardWatcher::start(|| {}).map_err(busy)?;
        if let Some(d) = &save_dir {
            std::fs::create_dir_all(d)?;
        }
        if ctx.out.json {
            ctx.out.json_line(&json!({ "event": "watching" }));
        } else {
            ctx.out
                .note("watching the clipboard; copy elements in CODESYS (Ctrl+C to stop)");
        }
        let mut seen = 0usize;
        loop {
            let Ok(change) = rx.recv_timeout(Duration::from_secs(3600)) else {
                continue;
            };
            if !change.has_codesys_payload {
                if all {
                    let f = format_names();
                    if ctx.out.json {
                        ctx.out.json_line(&json!({
                            "event": "change", "sequence": change.sequence,
                            "codesys_payload": false, "formats": f,
                        }));
                    } else {
                        ctx.out.stream_text(format!(
                            "{} seq {}: no CODESYS payload ({})",
                            now_hms(),
                            change.sequence,
                            f.join(", ")
                        ));
                    }
                    seen += 1;
                }
            } else {
                // the owner may still hold the clipboard right after the update
                let mut payload = None;
                for _ in 0..10 {
                    match pclip::read_codesys_payload() {
                        Ok(p) => {
                            payload = p;
                            break;
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(50)),
                    }
                }
                let bytes = payload.map(|b| canonical_payload(&b)).unwrap_or_default();
                let (n, names) = summary_of(&bytes);
                let saved = match &save_dir {
                    Some(d) if !bytes.is_empty() => {
                        let p = d.join(format!("{}.bin", change.sequence));
                        std::fs::write(&p, &bytes)?;
                        Some(p)
                    }
                    _ => None,
                };
                if ctx.out.json {
                    ctx.out.json_line(&json!({
                        "event": "payload", "sequence": change.sequence,
                        "codesys_payload": true, "bytes": bytes.len(),
                        "elements": n, "summary": names, "saved": saved,
                    }));
                } else {
                    ctx.out.stream_text(format!(
                        "{} seq {}: {} element(s), {} bytes: {}{}",
                        now_hms(),
                        change.sequence,
                        n,
                        bytes.len(),
                        names,
                        saved
                            .map(|p| format!(" -> {}", p.display()))
                            .unwrap_or_default()
                    ));
                }
                seen += 1;
            }
            if count.is_some_and(|c| seen >= c) {
                return Ok(());
            }
        }
    }
}
