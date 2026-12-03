mod common;

use common::*;
use visusys_edit::lint::{self, Level, LintContext, LintOptions, TextMeasurer};
use visusys_model::actions::{EventActions, InputAction};
use visusys_model::geometry::Rect;
use visusys_model::{ColorValue, Document, FontValue, PageId, PropValue, ids};

fn set(d: &mut Document, p: PageId, id: visusys_model::ElemId, key: u32, v: PropValue) {
    d.set_property(p, &[id], key, v).unwrap();
}

fn click(d: &mut Document, p: PageId, id: visusys_model::ElemId, a: Vec<InputAction>) {
    d.set_input_actions(
        p,
        id,
        &[EventActions {
            event: "OnMouseClick".into(),
            actions: a,
        }],
    )
    .unwrap();
}

/// A page with one instance of (almost) every problem.
fn problem_page() -> (Document, PageId) {
    let (mut d, p) = doc();
    let x = |s: &str| PropValue::Expression(s.into());
    let t = |s: &str| PropValue::Text(s.into());
    // texts
    let a = rect(&mut d, p, 10, 10, 120, 30);
    set(&mut d, p, a, ids::TEXT, t("Temp %.1f"));
    let b = rect(&mut d, p, 10, 50, 120, 30);
    set(&mut d, p, b, ids::TEXT, t("Temp"));
    set(&mut d, p, b, ids::TEXT_VARIABLE, x("GVL.rTemp"));
    let c = rect(&mut d, p, 10, 90, 120, 30);
    set(&mut d, p, c, ids::TEXT, t("T=%d"));
    set(&mut d, p, c, ids::TEXT_VARIABLE, x("GVL.rTemp"));
    let e = rect(&mut d, p, 10, 130, 120, 30);
    set(&mut d, p, e, ids::TEXT, t("%s %d"));
    set(&mut d, p, e, ids::TEXT_VARIABLE, x("GVL.sName"));
    // toggle placeholder with alarm colours but no Tap/Toggle
    let f = rect(&mut d, p, 10, 170, 120, 30);
    set(
        &mut d,
        p,
        f,
        ids::ALARM_FILL_COLOR,
        PropValue::Color(ColorValue::Argb(0xFF00_FF00)),
    );
    // input actions
    let g = rect(&mut d, p, 200, 10, 120, 30);
    let mut nav = InputAction::ChangeVisu {
        kind: "Assignment".into(),
        target: "Nowhere".into(),
        expr: String::new(),
    };
    click(
        &mut d,
        p,
        g,
        vec![
            visusys_edit::generate::write_action("", true, "", ""),
            nav.clone(),
            InputAction::ExecuteSt {
                code: String::new(),
            },
        ],
    );
    if let InputAction::ChangeVisu { target, .. } = &mut nav {
        target.clear();
    }
    let g2 = rect(&mut d, p, 200, 50, 120, 30);
    click(&mut d, p, g2, vec![nav]);
    // geometry
    let _off = rect(&mut d, p, 2000, 2000, 50, 50);
    let _partly = rect(&mut d, p, 1000, 100, 50, 50);
    let _zero = rect(&mut d, p, 300, 300, 0, 30);
    let covered = rect(&mut d, p, 400, 400, 20, 20);
    let _cover = rect(&mut d, p, 390, 390, 50, 50);
    let button = rect(&mut d, p, 500, 400, 100, 40);
    d.set_complex_input(p, button, "Tap", "GVL.xRun").unwrap();
    let _label = add(
        &mut d,
        p,
        "Allgemeine_Steuerelemente/Beschriftung",
        Rect::new(510, 410, 80, 20),
    );
    let _ = covered;
    // duplicate names
    let dup1 = rect(&mut d, p, 600, 10, 30, 30);
    let dup2 = rect(&mut d, p, 640, 10, 30, 30);
    for id in [dup1, dup2] {
        d.edit_element(p, id, "name", |e| {
            e.set_identifier("Dup");
            Ok(())
        })
        .unwrap();
    }
    // inconsistent fonts in a group
    let l1 = add(
        &mut d,
        p,
        "Allgemeine_Steuerelemente/Beschriftung",
        Rect::new(10, 600, 100, 20),
    );
    let l2 = add(
        &mut d,
        p,
        "Allgemeine_Steuerelemente/Beschriftung",
        Rect::new(10, 630, 100, 20),
    );
    let font = FontValue {
        style_name: None,
        family: "Arial".into(),
        size: 20,
        style: 1,
        additional_style: 0,
        color: ColorValue::Argb(0xFF00_0000),
        display_name: String::new(),
        script: 0,
        double_size: 0.0,
        legacy: false,
    };
    set(&mut d, p, l2, ids::FONT, PropValue::Font(font.clone()));
    d.group(p, &[l1, l2]).unwrap();
    // literal colour equal to the style colour used elsewhere
    let lit = rect(&mut d, p, 700, 10, 30, 30);
    set(
        &mut d,
        p,
        lit,
        ids::FILL_COLOR,
        PropValue::Color(ColorValue::Argb(0xFFFF_FFFF)),
    );
    // explicit font colour ignored
    let fc = add(
        &mut d,
        p,
        "Allgemeine_Steuerelemente/Beschriftung",
        Rect::new(700, 100, 100, 20),
    );
    let named = FontValue {
        color: ColorValue::Named {
            name: "Font-Default-Color".into(),
            cached: 0xFF00_0000,
        },
        ..font
    };
    set(&mut d, p, fc, ids::FONT, PropValue::Font(named));
    d.edit_element(p, fc, "raw", |e| {
        if let Some(obj) = e
            .member_mut(ids::FONT)
            .and_then(|l| l.children_mut())
            .and_then(|c| c.first_mut())
            && let Some(ec) = obj.field_mut("ExplicitColor")
        {
            let _ = ec.set_i64(i64::from(0xFFFF_0000u32 as i32));
        }
        Ok(())
    })
    .unwrap();
    // line with rectangle-style width
    let line = add(&mut d, p, "Basis/Linie", Rect::new(700, 200, 100, 0));
    set(&mut d, p, line, ids::LINE_WIDTH, PropValue::int(3));
    // bindings
    let s1 = rect(&mut d, p, 800, 300, 50, 30);
    set(
        &mut d,
        p,
        s1,
        ids::INVISIBLE,
        x("GVL.nope OR GVL.aPumps[7].xRun"),
    );
    set(&mut d, p, s1, ids::TOGGLE_COLOR, x("GVL.rTemp"));
    d.set_complex_input(p, s1, "Toggle", "GVL.cMax").unwrap();
    let s2 = rect(&mut d, p, 800, 350, 50, 30);
    set(&mut d, p, s2, ids::INVISIBLE, x("GVL.xRun AND ("));
    // text overflow candidate
    let long = rect(&mut d, p, 800, 400, 40, 20);
    set(&mut d, p, long, ids::TEXT, t("A rather long caption"));
    d.clear_history();
    (d, p)
}

struct Mono;
impl TextMeasurer for Mono {
    fn measure(&self, text: &str, font: &FontValue) -> (f64, f64) {
        (
            text.chars().count() as f64 * 7.0,
            f64::from(font.size) + 2.0,
        )
    }
}

#[test]
fn lint_without_symbols_snapshot() {
    let (d, _) = problem_page();
    let cx = LintContext::new(&d);
    // the toggle rule is off by default (noisy on real projects)
    let mut opts = LintOptions::default();
    opts.levels
        .insert("toggle-placeholder-without-input".into(), Level::Info);
    let r = lint::run(&cx, &opts);
    insta::assert_snapshot!("lint_no_symbols", r.to_text());
    let skipped: Vec<_> = r.skipped.iter().map(|s| s.0).collect();
    assert_eq!(
        skipped,
        [
            "action-unknown-target",
            "frame-missing-visu",
            "text-overflow"
        ]
    );
}

#[test]
fn lint_with_symbols_and_measurer_snapshot() {
    let (d, _) = problem_page();
    let sym = symbols();
    let cx = LintContext {
        doc: &d,
        symbols: Some(&sym),
        measurer: Some(&Mono),
        document_is_complete: false,
    };
    let r = lint::run(&cx, &LintOptions::default());
    insta::assert_snapshot!("lint_symbols", r.to_text());
    assert_eq!(
        r.skipped,
        vec![("toggle-placeholder-without-input", "disabled".to_string())]
    );
    // stable: a second run gives the same text
    assert_eq!(
        r.to_text(),
        lint::run(&cx, &LintOptions::default()).to_text()
    );
}

#[test]
fn configuration_and_scope() {
    let (d, p) = problem_page();
    let cx = LintContext::new(&d);
    let mut opts = LintOptions::default();
    opts.levels.insert("element-off-page".into(), Level::Off);
    opts.levels
        .insert("duplicate-element-name".into(), Level::Info);
    let r = lint::run(&cx, &opts);
    assert!(r.findings.iter().all(|f| f.rule != "element-off-page"));
    assert!(
        r.findings
            .iter()
            .filter(|f| f.rule == "duplicate-element-name")
            .all(|f| f.level == Level::Info)
    );
    let first = d.page(p).unwrap().roots()[0];
    let scoped = LintOptions {
        scope: Some(visusys_edit::Scope::Selection {
            page: p,
            ids: vec![first],
        }),
        ..Default::default()
    };
    let r = lint::run(&cx, &scoped);
    assert!(r.findings.iter().all(|f| f.element == Some(first)));
    assert_eq!(r.findings.len(), 1);
    assert_eq!(Level::parse("warn"), Some(Level::Warning));
    assert_eq!(lint::all_rules().len(), 26);
}

#[test]
fn auto_fixes_resolve_their_findings() {
    let (mut d, _) = problem_page();
    let sym = symbols();
    for rule in [
        "format-type-mismatch",
        "duplicate-element-name",
        "literal-color-matches-style",
        "font-color-ignored",
        "line-rectangle-members",
    ] {
        let (fix, key) = {
            let cx = LintContext {
                doc: &d,
                symbols: Some(&sym),
                measurer: None,
                document_is_complete: false,
            };
            let r = lint::run(&cx, &LintOptions::default());
            let f = r
                .findings
                .into_iter()
                .find(|f| f.rule == rule)
                .unwrap_or_else(|| panic!("no finding for {rule}"));
            let key = (f.element, f.location.clone());
            (f.fix.unwrap_or_else(|| panic!("no fix for {rule}")), key)
        };
        fix.plan.apply(&mut d).unwrap();
        let cx = LintContext {
            doc: &d,
            symbols: Some(&sym),
            measurer: None,
            document_is_complete: false,
        };
        let left = lint::run(&cx, &LintOptions::default())
            .findings
            .iter()
            .filter(|f| f.rule == rule && (f.element, f.location.clone()) == key)
            .count();
        assert_eq!(left, 0, "{rule} still reported after its fix");
    }
}

#[test]
fn navigation_to_a_parameterized_visu_is_reported() {
    let (mut d, p) = doc();
    let (fp, _) = d.add_page("FP_Motor", (300, 200)).unwrap();
    d.set_page_interface(fp, "VAR_IN_OUT\n\tinst : ST_Motor;\nEND_VAR\n")
        .unwrap();
    let (plain, _) = d.add_page("Overview", (300, 200)).unwrap();
    let _ = plain;
    let go = |target: &str| InputAction::ChangeVisu {
        kind: "Assignment".into(),
        target: target.into(),
        expr: String::new(),
    };
    let a = rect(&mut d, p, 10, 10, 120, 30);
    click(&mut d, p, a, vec![go("FP_Motor")]);
    let b = rect(&mut d, p, 10, 50, 120, 30);
    click(&mut d, p, b, vec![go("Overview")]);
    let cx = LintContext::new(&d);
    let r = lint::run(&cx, &LintOptions::default());
    let hits: Vec<_> = r
        .findings
        .iter()
        .filter(|f| f.rule == "action-target-has-parameters")
        .collect();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].element, Some(a));
    assert_eq!(hits[0].level, Level::Warning);
    assert!(hits[0].message.contains("inst"), "{}", hits[0].message);
}
