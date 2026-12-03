//! `new` and `templates list`.

use serde_json::json;
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::{Document, Point, PropValue, Rect, TemplateEntry, TemplateStore, geometry};

use crate::cli::{NewArgs, TemplatesCmd};
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Kind};
use crate::output::{style, table};
use crate::values;

/// Finds a toolbox entry by key, English/German name or element type.
pub fn find_template(q: &str) -> anyhow::Result<&'static TemplateEntry> {
    let store = TemplateStore::builtin();
    let q = q.trim();
    let norm = |s: &str| s.to_lowercase().replace(['_', ' ', '-'], "");
    let n = norm(q);
    let hit = store
        .entries()
        .iter()
        .find(|e| e.record.key.eq_ignore_ascii_case(q))
        .or_else(|| {
            store
                .entries()
                .iter()
                .find(|e| norm(&e.record.entry_en) == n || norm(&e.record.entry_de) == n)
        })
        .or_else(|| {
            store.entries().iter().find(|e| {
                e.record
                    .key
                    .rsplit('/')
                    .next()
                    .is_some_and(|k| norm(k) == n)
            })
        })
        .or_else(|| store.find(q, None));
    hit.ok_or_else(|| {
        errors::input_hint(
            format!("no toolbox entry {q:?}"),
            "list them with `visusys-cli templates list` (key, English or German name)",
        )
    })
}

pub fn run(ctx: &Ctx, a: NewArgs) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let t = find_template(&a.entry)?;
    let at = match &a.at {
        Some(s) => input::parse_point(s)?,
        None => Point::new(10, 10),
    };
    let size = a.size.as_deref().map(input::parse_size).transpose()?;
    let mut doc = Document::new(schema.clone());
    if let Some(s) = a.seed {
        doc.set_guid_generator(visusys_model::GuidGen::seeded(s));
    }
    let page_size = {
        let (w, h) = size.unwrap_or((t.record.width, t.record.height));
        (1024.max(at.x + w + 10), 768.max(at.y + h + 10))
    };
    let (pid, _) = doc.add_page(&a.page_name, page_size)?;
    let (id, _) = doc.create_element(pid, &t.record.key, at, None)?;
    if let Some((w, h)) = size {
        let f = doc
            .page(pid)
            .and_then(|p| p.element(id))
            .map(geometry::frame)
            .unwrap_or_default();
        doc.resize(pid, id, Rect::new(f.x, f.y, w, h))?;
    }
    if let Some(n) = &a.name {
        doc.rename_element(pid, id, n)
            .map_err(|e| errors::input(format!("name {n:?}: {e}")))?;
    }
    let mut applied = Vec::new();
    let mut points_set = false;
    for s in &a.set {
        let (k, v) = s.split_once('=').ok_or_else(|| {
            errors::input_hint(
                format!("--set {s:?}: expected PROPERTY=VALUE"),
                "e.g. --set \"Colors/Normal state/Fill color=#FF0000\"",
            )
        })?;
        let elem = doc
            .page(pid)
            .and_then(|p| p.element(id))
            .cloned()
            .ok_or_else(|| errors::input("element vanished"))?;
        let r = values::resolve_key(&schema.repository, elem.type_name(), k, &ctx.lang)?;
        // never write a member the element type does not have: CODESYS would
        // drop it, so the assignment would be lost without a word
        if !values::is_own_member(&schema.repository, elem.type_name(), r.id) {
            return Err(errors::input_hint(
                format!(
                    "--set {s:?}: {} has no property {} ({})",
                    elem.type_name(),
                    r.id,
                    r.display()
                ),
                format!(
                    "list its properties with `visusys-cli schema show {}`",
                    elem.type_name()
                ),
            ));
        }
        let val = values::parse_value(&schema, &elem, r.id, v)?;
        points_set |= matches!(val, PropValue::Points(_));
        doc.set_property(pid, &[id], r.id, val)
            .map_err(|e| errors::input(format!("--set {s:?}: {e}")))?;
        applied.push(json!({ "property": r.display(), "id": r.id, "value": v }));
    }
    // explicit points: --at (and --size) place their bounding box
    if points_set && (a.at.is_some() || size.is_some()) {
        let f = doc
            .page(pid)
            .and_then(|p| p.element(id))
            .map(geometry::frame)
            .unwrap_or_default();
        let (w, h) = size.unwrap_or((f.w, f.h));
        let (x, y) = if a.at.is_some() {
            (at.x, at.y)
        } else {
            (f.x, f.y)
        };
        if size.is_some() {
            doc.resize(pid, id, Rect::new(x, y, w, h))?;
        } else if (x, y) != (f.x, f.y) {
            doc.move_by(pid, &[id], x - f.x, y - f.y)?;
        }
        let (pw, ph) = doc.page(pid).and_then(|p| p.size()).unwrap_or(page_size);
        if pw < x + w + 10 || ph < y + h + 10 {
            doc.resize_page(pid, pw.max(x + w + 10), ph.max(y + h + 10))?;
        }
    }
    let inputs = apply_inputs(&mut doc, pid, id, &a.input)?;
    let page = doc
        .page(pid)
        .ok_or_else(|| errors::input("page vanished"))?;
    let elem = page
        .element(id)
        .cloned()
        .ok_or_else(|| errors::input("element vanished"))?;
    let f = geometry::frame(&elem);
    let mut v = json!({
        "template": t.record.key,
        "type": t.record.type_name,
        "identifier": elem.identifier(),
        "frame": { "x": f.x, "y": f.y, "w": f.w, "h": f.h },
        "set": applied,
    });
    if !inputs.is_empty() {
        v["input"] = json!(inputs);
    }
    let mut text = format!(
        "{} {} ({}) {} at {},{} size {}x{}\n",
        style::ok("created"),
        t.record.entry_en,
        t.record.key,
        elem.identifier(),
        f.x,
        f.y,
        f.w,
        f.h
    );
    if a.copy {
        copy_to_clipboard(&doc, pid, id, a.seed)?;
        v["copied"] = json!(true);
        text.push_str("on the clipboard: click into a visualization in CODESYS and press Ctrl+V\n");
    }
    if let Some(out) = &a.output {
        let kind = input::kind_for_output(out)?;
        let bytes = match kind {
            Kind::Payload => {
                let o = PayloadOptions {
                    seed: a.seed,
                    ..Default::default()
                };
                mclip::selection_to_payload(page, &[id], &o)?
            }
            k => input::write_doc(&doc, k, None, true, a.seed)?,
        };
        input::write_file(out, &bytes)?;
        v["output"] = json!(out);
        v["bytes"] = json!(bytes.len());
        text.push_str(&format!(
            "saved {} ({}, {} bytes)\n",
            out.display(),
            kind.key(),
            bytes.len()
        ));
    }
    ctx.out.emit(&v, || text);
    Ok(())
}

#[cfg(feature = "edit")]
fn apply_inputs(
    doc: &mut Document,
    pid: visusys_model::PageId,
    id: visusys_model::ElemId,
    specs: &[String],
) -> anyhow::Result<Vec<serde_json::Value>> {
    super::edit::generate::apply_inputs(doc, pid, id, specs)
}

#[cfg(not(feature = "edit"))]
fn apply_inputs(
    _doc: &mut Document,
    _pid: visusys_model::PageId,
    _id: visusys_model::ElemId,
    specs: &[String],
) -> anyhow::Result<Vec<serde_json::Value>> {
    if specs.is_empty() {
        Ok(Vec::new())
    } else {
        Err(errors::unavailable(
            "--input needs the `edit` feature",
            "rebuild visusys-cli with default features",
        ))
    }
}

#[cfg(windows)]
fn copy_to_clipboard(
    doc: &Document,
    pid: visusys_model::PageId,
    id: visusys_model::ElemId,
    seed: Option<u64>,
) -> anyhow::Result<()> {
    let page = doc
        .page(pid)
        .ok_or_else(|| errors::input("page vanished"))?;
    let o = PayloadOptions {
        seed,
        ..Default::default()
    };
    let bytes = mclip::selection_to_payload(page, &[id], &o)?;
    let elems = mclip::selection_elements(page, &[id])?;
    visusys_platform::clipboard::write_codesys_payload(
        &bytes,
        Some(&mclip::payload_summary(&elems)),
    )?;
    Ok(())
}

#[cfg(not(windows))]
fn copy_to_clipboard(
    _doc: &Document,
    _pid: visusys_model::PageId,
    _id: visusys_model::ElemId,
    _seed: Option<u64>,
) -> anyhow::Result<()> {
    Err(errors::unavailable(
        "--copy needs Windows",
        "use -o file.bin instead",
    ))
}

pub fn templates(ctx: &Ctx, c: TemplatesCmd) -> anyhow::Result<()> {
    match c {
        TemplatesCmd::List => {
            let store = TemplateStore::builtin();
            let cats = store.toolbox();
            let v = json!(
                cats.iter()
                    .map(|(cat, entries)| json!({
                        "category": cat,
                        "category_en": entries.first().map(|e| e.record.category_en.clone()),
                        "entries": entries.iter().map(|e| json!({
                            "key": e.record.key,
                            "en": e.record.entry_en,
                            "de": e.record.entry_de,
                            "type": e.record.type_name,
                            "variant": e.record.variant,
                            "size": { "w": e.record.width, "h": e.record.height },
                        })).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>()
            );
            ctx.out.emit(&v, || {
                let mut rows = Vec::new();
                for (_, entries) in &cats {
                    for e in entries {
                        rows.push(vec![
                            e.record.key.clone(),
                            e.record.entry_en.clone(),
                            e.record.entry_de.clone(),
                            match &e.record.variant {
                                Some(var) => format!("{}/{var}", e.record.type_name),
                                None => e.record.type_name.clone(),
                            },
                            format!("{}x{}", e.record.width, e.record.height),
                        ]);
                    }
                }
                format!(
                    "{} toolbox entries (CODESYS 3.5.22.30 IDE defaults)\n{}",
                    rows.len(),
                    table(&["key", "English", "German", "type", "size"], &rows)
                )
            });
            Ok(())
        }
    }
}
