//! `selftest`: offline end-to-end checks with the embedded templates. Needs
//! no CODESYS, no clipboard and no files.

use std::sync::Arc;

use serde_json::json;
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::native::ExportOptions;
use visusys_model::{Document, GuidGen, Point, PropValue, TemplateEntry, TemplateStore, props};
use visusys_schema::Schema;

use super::convert::{canonical, signature};
use crate::cli::SelftestArgs;
use crate::ctx::{Ctx, source_name};
use crate::errors;
use crate::output::{style, table};

struct Check {
    name: String,
    ok: bool,
    detail: String,
}

fn check(name: impl Into<String>, r: anyhow::Result<String>) -> Check {
    match r {
        Ok(detail) => Check {
            name: name.into(),
            ok: true,
            detail,
        },
        Err(e) => Check {
            name: name.into(),
            ok: false,
            detail: format!("{e:#}"),
        },
    }
}

fn ensure(cond: bool, msg: impl Into<String>) -> anyhow::Result<()> {
    if cond {
        Ok(())
    } else {
        Err(anyhow::anyhow!(msg.into()))
    }
}

/// One template through payload, page, clipboard, `.export` and `.visusys`.
fn template_roundtrip(schema: &Arc<Schema>, t: &TemplateEntry) -> anyhow::Result<String> {
    let mut notes = Vec::new();
    // 1. embedded payload decodes and re-encodes
    let elems = mclip::payload_to_elements(t.payload())?;
    ensure(
        elems.len() == 1,
        format!("{} archives in the template", elems.len()),
    )?;
    ensure(
        elems[0]
            .type_name()
            .eq_ignore_ascii_case(&t.record.type_name),
        format!("type {} != {}", elems[0].type_name(), t.record.type_name),
    )?;
    let editor = crate::input::payload_editor(t.payload());
    let again = mclip::elements_to_payload(&elems, editor, &PayloadOptions::keep_identity())?;
    if again == t.payload() {
        notes.push("payload byte-identical");
    } else {
        let back = mclip::payload_to_elements(&again)?;
        ensure(
            canonical(&back[0]) == canonical(&elems[0]),
            "payload re-encode changed the tree",
        )?;
        notes.push("payload tree-identical");
    }
    // 2. instantiate on a page
    let mut doc = Document::new(schema.clone());
    doc.set_guid_generator(GuidGen::seeded(7));
    let (pid, _) = doc.add_page("Selftest", (1024, 768))?;
    let (id, _) = doc.create_element(pid, &t.record.key, Point::new(20, 30), None)?;
    let page = doc
        .page(pid)
        .ok_or_else(|| anyhow::anyhow!("page vanished"))?;
    let placed = page.extract(id)?;
    let f = visusys_model::geometry::frame(&placed);
    ensure(
        (f.x, f.y) == (20, 30),
        format!("placed at {},{} instead of 20,30", f.x, f.y),
    )?;
    // 3. page -> clipboard payload -> elements
    let opts = PayloadOptions {
        seed: Some(11),
        ..Default::default()
    };
    let bytes = mclip::selection_to_payload(page, &[id], &opts)?;
    let decoded = mclip::payload_to_elements(&bytes)?;
    ensure(decoded.len() == 1, "copy produced several archives")?;
    ensure(
        signature(&decoded[0]) == signature(&placed),
        "copy/decode changed the element",
    )?;
    // 4. page -> .export (as new) -> page -> .export (byte-identical)
    let xml = doc.export_pages_as_new(
        &[pid],
        &ExportOptions {
            seed: Some(3),
            ..Default::default()
        },
    )?;
    let d2 = Document::from_native(&xml, schema.clone())?;
    ensure(d2.pages().len() == 1, "export did not give one page")?;
    let p2 = &d2.pages()[0];
    ensure(p2.roots().len() == 1, "export lost the element")?;
    let e2 = p2.extract(p2.roots()[0])?;
    ensure(
        signature(&e2) == signature(&placed),
        "the element changed in the .export",
    )?;
    ensure(
        d2.to_native()? == xml,
        ".export did not write back byte-identically",
    )?;
    notes.push("export ok");
    // 5. .visusys round trip
    let json = doc.to_project_json()?;
    let d3 = Document::from_project_json(&json, schema.clone())?;
    ensure(
        d3.to_project_json()? == json,
        ".visusys did not write back identically",
    )?;
    notes.push("visusys ok");
    Ok(notes.join(", "))
}

fn props_check(schema: &Arc<Schema>) -> anyhow::Result<String> {
    let repo = &schema.repository;
    let t = super::new::find_template("Basis/Rechteck")?;
    let mut e = t.element()?;
    let r =
        crate::values::resolve_key(repo, e.type_name(), "Colors/Normal state/Fill color", "en")?;
    let v = crate::values::parse_value(schema, &e, r.id, "#FF336699")?;
    props::set(repo, &mut e, r.id, v)?;
    let back = props::get(repo, &e, r.id);
    ensure(
        crate::values::value_text(&back) == "#FF336699",
        format!("read back {}", crate::values::value_text(&back)),
    )?;
    let x = crate::values::resolve_key(repo, e.type_name(), "m_StaticPosition.iX", "en")?;
    props::set(repo, &mut e, x.id, PropValue::int(123))?;
    ensure(
        props::get(repo, &e, x.id).as_i64() == Some(123),
        "X did not read back",
    )?;
    Ok(format!("{} and X by member path", r.label_text()))
}

pub fn run(ctx: &Ctx, a: SelftestArgs) -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    let mut checks = Vec::new();
    checks.push(check(
        "schema: built-in snapshot",
        Schema::builtin()
            .map(|s| format!("{} element types", s.repository.elements().len()))
            .map_err(anyhow::Error::from),
    ));
    let schema = ctx.schema()?;
    checks.push(check(
        "schema: in use",
        Ok(format!(
            "{} ({}, {} element types)",
            source_name(&schema.source),
            schema.repository.profile.name,
            schema.repository.elements().len()
        )),
    ));
    let store = TemplateStore::builtin();
    let n_toolbox = store.entries().iter().filter(|e| e.record.toolbox).count();
    checks.push(check(
        "templates: embedded",
        if n_toolbox >= 59 {
            Ok(format!(
                "{} toolbox entries, {} total",
                n_toolbox,
                store.entries().len()
            ))
        } else {
            Err(anyhow::anyhow!("only {n_toolbox} toolbox entries"))
        },
    ));
    checks.push(check(
        "templates: page template",
        store
            .page_template()
            .map(|_| "parses".to_string())
            .map_err(anyhow::Error::from),
    ));
    checks.push(check(
        "props: label path / member path",
        props_check(&schema),
    ));
    for t in store.entries() {
        if let Some(f) = &a.filter
            && !t.record.key.to_lowercase().contains(&f.to_lowercase())
        {
            continue;
        }
        checks.push(check(
            format!("template {}", t.record.key),
            template_roundtrip(&schema, t),
        ));
    }
    #[cfg(feature = "edit")]
    {
        checks.push(check(
            "lint: every template",
            edit_checks::lint_templates(&schema),
        ));
        checks.push(check(
            "generate: faceplate -> payload -> decode",
            edit_checks::faceplate_roundtrip(&schema),
        ));
        checks.push(check(
            "generate: composite button -> payload -> decode",
            edit_checks::button_roundtrip(&schema),
        ));
    }
    let failed = checks.iter().filter(|c| !c.ok).count();
    let ms = started.elapsed().as_millis();
    let v = json!({
        "passed": checks.len() - failed,
        "failed": failed,
        "ms": ms,
        "checks": checks.iter().map(|c| json!({ "name": c.name, "ok": c.ok, "detail": c.detail })).collect::<Vec<_>>(),
    });
    ctx.out.emit(&v, || {
        let rows: Vec<Vec<String>> = checks
            .iter()
            .map(|c| {
                vec![
                    if c.ok { "PASS" } else { "FAIL" }.into(),
                    c.name.clone(),
                    c.detail.clone(),
                ]
            })
            .collect();
        let mut s = table(&["result", "check", "detail"], &rows);
        s = s
            .replace("\nPASS ", &format!("\n{} ", style::ok("PASS")))
            .replace("\nFAIL ", &format!("\n{} ", style::err("FAIL")));
        s.push_str(&format!(
            "{} passed, {} failed ({ms} ms)\n",
            checks.len() - failed,
            failed
        ));
        s
    });
    if failed > 0 {
        return Err(errors::check(format!("{failed} self-test check(s) failed")));
    }
    Ok(())
}

/// Self-tests of the editing tools (feature `edit`).
#[cfg(feature = "edit")]
mod edit_checks {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use visusys_edit::generate::{
        self, ButtonAction, ButtonPreset, CompositeButton, FaceplateSpec,
    };
    use visusys_edit::lint::Level;
    use visusys_model::clipboard::{self as mclip, PayloadOptions};
    use visusys_model::geometry::Rect;
    use visusys_model::{Document, ElemId, GuidGen, PageId, Point, TemplateStore};
    use visusys_schema::Schema;
    use visusys_symbols::{SymbolIndex, parse_symbols_json};

    use super::{ensure, signature};
    use crate::cmd::edit::lint::run_lint;
    use crate::cmd::symbols::build;

    /// A tiny embedded project (FB with inputs/outputs, one instance).
    const SYMBOLS: &str = r#"{
      "schema": "visusys.symbols/1",
      "project": { "name": "Selftest" },
      "applications": [{ "name": "Application", "active": true, "objects": [
        { "guid": "1", "kind": "pou_fb", "name": "FB_Pump",
          "declaration": "FUNCTION_BLOCK FB_Pump\nVAR_INPUT\n  xEnable : BOOL; // Enable\n  rSetpoint : REAL; // Setpoint (%)\nEND_VAR\nVAR_OUTPUT\n  xRunning : BOOL; // Running\n  rActual : REAL; // Actual speed [rpm]\nEND_VAR" },
        { "guid": "2", "kind": "pou_program", "name": "PLC_PRG",
          "declaration": "PROGRAM PLC_PRG\nVAR\n  fbPump : FB_Pump;\n  xStop : BOOL;\nEND_VAR" }
      ] }]
    }"#;

    fn symbols() -> anyhow::Result<SymbolIndex> {
        Ok(build(&parse_symbols_json(SYMBOLS)?).1)
    }

    fn doc(schema: &Arc<Schema>) -> anyhow::Result<(Document, PageId)> {
        let mut d = Document::new(schema.clone());
        d.set_guid_generator(GuidGen::seeded(5));
        let (p, _) = d.add_page("Selftest", (1600, 1200))?;
        Ok((d, p))
    }

    fn problems(d: &Document, ix: Option<&SymbolIndex>) -> (usize, usize, usize) {
        let rep = run_lint(d, ix, None, false, &BTreeMap::new(), None);
        let n = |l: Level| rep.findings.iter().filter(|f| f.level == l).count();
        (n(Level::Error), n(Level::Warning), n(Level::Info))
    }

    /// Copies `ids`, decodes the payload and compares with the page.
    fn roundtrip(d: &Document, p: PageId, ids: &[ElemId]) -> anyhow::Result<usize> {
        let page = d.page(p).ok_or_else(|| anyhow::anyhow!("page vanished"))?;
        let opts = PayloadOptions {
            seed: Some(1),
            ..Default::default()
        };
        let bytes = mclip::selection_to_payload(page, ids, &opts)?;
        let back = mclip::payload_to_elements(&bytes)?;
        let orig = mclip::selection_elements(page, ids)?;
        ensure(back.len() == orig.len(), "element count changed")?;
        for (a, b) in orig.iter().zip(&back) {
            ensure(
                signature(a) == signature(b),
                format!("{} changed", a.identifier()),
            )?;
        }
        Ok(bytes.len())
    }

    /// Every toolbox template on one page, lint without symbols.
    pub fn lint_templates(schema: &Arc<Schema>) -> anyhow::Result<String> {
        let (mut d, p) = doc(schema)?;
        let mut n = 0;
        for (k, t) in TemplateStore::builtin()
            .entries()
            .iter()
            .filter(|t| t.record.toolbox)
            .enumerate()
        {
            let at = Point::new(10 + (k as i32 % 8) * 190, 10 + (k as i32 / 8) * 150);
            d.create_element(p, &t.record.key, at, None)?;
            n += 1;
        }
        let (e, w, i) = problems(&d, None);
        ensure(
            e == 0,
            format!("{e} error finding(s) on unchanged IDE templates"),
        )?;
        Ok(format!(
            "{n} templates: {e} errors, {w} warnings, {i} infos"
        ))
    }

    pub fn faceplate_roundtrip(schema: &Arc<Schema>) -> anyhow::Result<String> {
        let ix = symbols()?;
        let (mut d, p) = doc(schema)?;
        let spec = FaceplateSpec {
            instance: "PLC_PRG.fbPump".into(),
            title: Some("Pump".into()),
            ..Default::default()
        };
        let fp = generate::faceplate(&d, Some(p), &ix, &spec)?;
        ensure(
            fp.fields.len() == 4,
            format!("{} fields instead of 4", fp.fields.len()),
        )?;
        let applied = fp.plan.apply(&mut d)?;
        let bytes = roundtrip(&d, p, &applied.inserted)?;
        let (e, w, _) = problems(&d, Some(&ix));
        ensure(e + w == 0, format!("lint: {e} errors, {w} warnings"))?;
        Ok(format!(
            "{} fields, {} elements, {bytes} bytes, lint clean",
            fp.fields.len(),
            applied.inserted.len()
        ))
    }

    pub fn button_roundtrip(schema: &Arc<Schema>) -> anyhow::Result<String> {
        let ix = symbols()?;
        let (mut d, p) = doc(schema)?;
        let b = CompositeButton::preset(
            ButtonPreset::Danger,
            "Stop",
            Rect::new(20, 20, 120, 40),
            ButtonAction::Tap("PLC_PRG.xStop".into()),
        );
        let plan = generate::composite_button(&d, p, &b)?;
        let applied = plan.apply(&mut d)?;
        let bytes = roundtrip(&d, p, &applied.inserted)?;
        let parts = d
            .page(p)
            .and_then(|pg| applied.inserted.first().map(|&g| pg.children(g).len()))
            .unwrap_or(0);
        let (e, w, _) = problems(&d, Some(&ix));
        ensure(e + w == 0, format!("lint: {e} errors, {w} warnings"))?;
        Ok(format!("group of {parts} parts, {bytes} bytes, lint clean"))
    }
}
