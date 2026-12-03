//! Page-interface scopes, frame generation, frame parameter rewriting and
//! the frame-parameter auto-fix.

mod common;

use common::*;
use visusys_edit::duplicate::{self, ArraySpec, Rewrite};
use visusys_edit::generate::{self, FaceplateSpec, FrameLayout, FrameOptions};
use visusys_edit::lint::{self, Finding, Level, LintContext, LintOptions};
use visusys_model::geometry::Rect;
use visusys_model::{Document, Point, PropValue, access, ids};

fn lint_doc(d: &Document, sym: Option<&visusys_symbols::SymbolIndex>) -> Vec<Finding> {
    let cx = LintContext {
        doc: d,
        symbols: sym,
        measurer: None,
        document_is_complete: false,
    };
    lint::run(&cx, &LintOptions::default()).findings
}

fn of_rule<'a>(f: &'a [Finding], rule: &str) -> Vec<&'a Finding> {
    f.iter().filter(|x| x.rule == rule).collect()
}

fn frame_faceplate(
    instances: Vec<String>,
) -> (Document, visusys_model::PageId, generate::Faceplate) {
    let (mut d, p) = doc();
    let sym = symbols();
    let spec = FaceplateSpec {
        instance: "PLC_PRG.fbPump1".into(),
        frame: Some(FrameOptions {
            visu_name: "FP_Pump".into(),
            parameter: "inst".into(),
        }),
        frame_instances: instances,
        frame_layout: FrameLayout {
            origin: Some(Point::new(20, 400)),
            columns: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let fp = generate::faceplate(&d, Some(p), &sym, &spec).unwrap();
    fp.plan.apply(&mut d).unwrap();
    (d, p, fp)
}

#[test]
fn frame_faceplate_bindings_resolve_in_the_page_interface() {
    // regression: `inst.*` bindings of an --as-frame faceplate were reported
    // as unknown symbols
    let (d, _, _) = frame_faceplate(Vec::new());
    let sym = symbols();
    for s in [None, Some(&sym)] {
        let f = lint_doc(&d, s);
        let bad: Vec<_> = f
            .iter()
            .filter(|x| x.rule.starts_with("binding-") || x.rule == "format-type-mismatch")
            .map(|x| format!("{} {} {}", x.rule, x.element_name, x.message))
            .collect();
        assert!(bad.is_empty(), "symbols: {}: {bad:#?}", s.is_some());
    }
}

#[test]
fn interface_scope_without_and_with_symbols() {
    let (mut d, p) = doc();
    d.set_page_interface(
        p,
        "VAR_INPUT\n  xIn : BOOL;\nEND_VAR\nVAR_IN_OUT\n  stOpaque : ST_Unknown;\n  stPump : ST_Pump;\nEND_VAR",
    )
    .unwrap();
    let x = |s: &str| PropValue::Expression(s.into());
    let a = rect(&mut d, p, 0, 0, 50, 20);
    d.set_property(p, &[a], ids::INVISIBLE, x("xIn.nope"))
        .unwrap();
    let b = rect(&mut d, p, 0, 30, 50, 20);
    d.set_property(p, &[b], ids::INVISIBLE, x("stOpaque.anything.deep[3]"))
        .unwrap();
    let c = rect(&mut d, p, 0, 60, 50, 20);
    d.set_property(p, &[c], ids::INVISIBLE, x("GVL.nope"))
        .unwrap();
    let e = rect(&mut d, p, 0, 90, 50, 20);
    d.set_complex_input(p, e, "Toggle", "xIn").unwrap();
    let g = rect(&mut d, p, 0, 120, 50, 20);
    d.set_property(p, &[g], ids::INVISIBLE, x("stPump.xRun AND stPump.nope"))
        .unwrap();
    // without symbols: only the page interface is known
    let f = lint_doc(&d, None);
    let unknown: Vec<_> = of_rule(&f, "binding-unknown-symbol")
        .iter()
        .map(|x| x.element)
        .collect();
    assert_eq!(unknown, vec![Some(a)], "{f:#?}");
    let nw: Vec<_> = of_rule(&f, "binding-not-writable")
        .iter()
        .map(|x| x.element)
        .collect();
    assert_eq!(nw, vec![Some(e)], "VAR_INPUT of a visu is read-only");
    // with symbols: project names and the interface's project types resolve
    let sym = symbols();
    let f = lint_doc(&d, Some(&sym));
    let mut unknown: Vec<_> = of_rule(&f, "binding-unknown-symbol")
        .iter()
        .map(|x| x.element)
        .collect();
    unknown.sort();
    assert_eq!(unknown, vec![Some(a), Some(c), Some(g)], "{f:#?}");
    assert!(
        of_rule(&f, "binding-unknown-symbol")
            .iter()
            .all(|x| x.element != Some(b)),
        "members of an opaque interface type are accepted"
    );
}

#[test]
fn frame_mode_creates_frames_for_instances() {
    let (d, p, fp) = frame_faceplate(vec![
        "PLC_PRG.fbPump1".into(),
        "PLC_PRG.fbPump2".into(),
        "PLC_PRG.fbPump3".into(),
    ]);
    assert_eq!(fp.frames.len(), 3);
    let page = d.page(p).unwrap();
    let frames: Vec<_> = page
        .roots()
        .iter()
        .filter_map(|&id| page.element(id).map(|e| (id, e)))
        .filter(|(_, e)| e.type_name() == "VisuFbFrame")
        .collect();
    assert_eq!(frames.len(), 3);
    let fp_page = d.page_by_name("FP_Pump").unwrap();
    let (w, h) = fp_page.size().unwrap();
    let rows: Vec<_> = frames
        .iter()
        .map(|(id, e)| {
            let r = &access::frame_references(e)[0];
            let p0 = &r.parameters[0];
            (
                page.absolute_frame(*id).unwrap(),
                r.visualization.clone(),
                p0.name.clone(),
                p0.value.clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                Rect::new(20, 400, w, h),
                "FP_Pump".into(),
                "inst".into(),
                Some("PLC_PRG.fbPump1".into())
            ),
            (
                Rect::new(30 + w, 400, w, h),
                "FP_Pump".into(),
                "inst".into(),
                Some("PLC_PRG.fbPump2".into())
            ),
            (
                Rect::new(20, 410 + h, w, h),
                "FP_Pump".into(),
                "inst".into(),
                Some("PLC_PRG.fbPump3".into())
            ),
        ]
    );
    // the stamped frames lint clean with symbols
    let sym = symbols();
    let f = lint_doc(&d, Some(&sym));
    let serious: Vec<_> = f
        .iter()
        .filter(|x| x.level >= Level::Warning && x.rule != "element-off-page")
        .map(|x| format!("{} {} {}", x.rule, x.element_name, x.message))
        .collect();
    assert!(serious.is_empty(), "{serious:#?}");
    // and the parameter binding is checked: fbPump9 does not exist
    let plan = generate::frames_for_instances(
        &d,
        p,
        "FP_Pump",
        &["PLC_PRG.fbPump9".into()],
        &FrameLayout::default(),
    )
    .unwrap();
    let mut d2 = d.clone();
    plan.apply(&mut d2).unwrap();
    let f = lint_doc(&d2, Some(&sym));
    assert_eq!(of_rule(&f, "binding-unknown-symbol").len(), 1, "{f:#?}");
}

#[test]
fn array_duplicate_rewrites_frame_parameters() {
    let (mut d, p, _) = frame_faceplate(Vec::new());
    let frame = *d.page(p).unwrap().roots().last().unwrap();
    let sym = symbols();
    let spec = ArraySpec {
        rows: 1,
        cols: 3,
        rewrite: Rewrite::IncrementNameSuffix {
            path: "PLC_PRG.fbPump1".into(),
            step: 1,
        },
        ..Default::default()
    };
    let (plan, preview) = duplicate::array_duplicate(&d, p, &[frame], &spec, Some(&sym)).unwrap();
    assert_eq!(preview.problems, 0);
    let afters: Vec<_> = preview
        .copies
        .iter()
        .map(|c| (c.bindings[0].label.clone(), c.bindings[0].after.clone()))
        .collect();
    assert_eq!(
        afters,
        vec![
            ("FP_Pump › inst".to_string(), "PLC_PRG.fbPump2".to_string()),
            ("FP_Pump › inst".to_string(), "PLC_PRG.fbPump3".to_string()),
        ]
    );
    let applied = plan.apply(&mut d).unwrap();
    let page = d.page(p).unwrap();
    let vals: Vec<_> = applied
        .inserted
        .iter()
        .map(|&id| {
            access::frame_references(page.element(id).unwrap())[0].parameters[0]
                .value
                .clone()
        })
        .collect();
    assert_eq!(
        vals,
        vec![
            Some("PLC_PRG.fbPump2".into()),
            Some("PLC_PRG.fbPump3".into())
        ]
    );
}

#[test]
fn frame_parameter_mismatch_is_fixed_by_the_sync() {
    let (mut d, p, _) = frame_faceplate(Vec::new());
    let fp_page = d.page_by_name("FP_Pump").unwrap().id();
    d.set_page_interface(
        fp_page,
        "VAR_IN_OUT\n\tinst : FB_Pump;\nEND_VAR\nVAR_INPUT\n\txCompact : BOOL;\nEND_VAR\n",
    )
    .unwrap();
    let f = lint_doc(&d, None);
    let m = of_rule(&f, "frame-parameter-mismatch");
    assert_eq!(m.len(), 1, "{f:#?}");
    assert!(
        m[0].message.contains("missing xCompact"),
        "{}",
        m[0].message
    );
    let fix = m[0].fix.clone().expect("fix");
    fix.plan.apply(&mut d).unwrap();
    let f = lint_doc(&d, None);
    assert!(of_rule(&f, "frame-parameter-mismatch").is_empty());
    // the assigned instance survived
    let page = d.page(p).unwrap();
    let frame = page
        .roots()
        .iter()
        .find_map(|&id| page.element(id).filter(|e| e.type_name() == "VisuFbFrame"))
        .unwrap();
    let r = &access::frame_references(frame)[0];
    let got: Vec<_> = r
        .parameters
        .iter()
        .map(|p| (p.name.as_str(), p.value.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![("inst", Some("PLC_PRG.fbPump1")), ("xCompact", None)]
    );
    // errors
    assert!(
        generate::frames_for_instances(&d, p, "Nope", &["x".into()], &FrameLayout::default())
            .is_err()
    );
    assert!(
        generate::frames_for_instances(&d, p, "FP_Pump", &[], &FrameLayout::default())
            .unwrap_err()
            .is_noop()
    );
}

#[test]
fn input_covered_reports_the_covered_share() {
    let (mut d, p) = doc();
    let half = rect(&mut d, p, 0, 0, 100, 40);
    d.set_complex_input(p, half, "Tap", "GVL.xRun").unwrap();
    // later element over the right half
    let _ = rect(&mut d, p, 50, 0, 50, 40);
    let corner = rect(&mut d, p, 200, 0, 100, 40);
    d.set_complex_input(p, corner, "Tap", "GVL.xRun").unwrap();
    // a small badge in the corner: below the 25 % threshold
    let _ = rect(&mut d, p, 280, 0, 20, 10);
    let f = lint_doc(&d, None);
    let c = of_rule(&f, "input-covered");
    assert_eq!(c.len(), 1, "{f:#?}");
    assert_eq!(c[0].element, Some(half));
    assert!(
        c[0].message.starts_with("50% of the input area"),
        "{}",
        c[0].message
    );
}
