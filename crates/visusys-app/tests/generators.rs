//! Generator windows (Generate menu, Multiply Visu Element): each one is
//! opened, driven through its UI, inserted, and undone in one step.

use std::path::PathBuf;

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, StartOptions};
use visusys_app::commands::Cmd;
use visusys_app::dialogs::Then;
use visusys_app::tools::generators::{self, GenKind};
use visusys_edit::Op;
use visusys_edit::generate::{ValueRow, value_row};
use visusys_model::geometry::Point;
use visusys_model::{Element, ids};

fn symbols_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/demo_symbols.json")
}

fn harness(with_symbols: bool) -> Harness<'static, AppState> {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    if with_symbols {
        s.import_variables(&symbols_path());
        assert!(s.symbols.index.is_some(), "demo symbols load");
    }
    // generators place below the selection; start from a clean one
    s.set_selection(Vec::new());
    let mut h = Harness::builder()
        .with_size(vec2(1920.0, 1080.0))
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), state_or(s));
    settle(&mut h);
    h
}

fn state_or(s: AppState) -> AppState {
    s
}

fn settle(h: &mut Harness<'static, AppState>) {
    h.run_steps(6);
}

fn run(h: &mut Harness<'static, AppState>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().run(cmd, &ctx);
    settle(h);
}

/// Top-level elements and all elements of the active page.
fn counts(h: &Harness<'static, AppState>) -> (usize, usize) {
    let p = h.state().project.as_ref().expect("project");
    let pg = p.doc.page(p.active.expect("page")).expect("page");
    (pg.roots().len(), pg.len())
}

/// Every element of the active page (detached, with children).
fn elements(h: &Harness<'static, AppState>) -> Vec<Element> {
    let p = h.state().project.as_ref().expect("project");
    let pg = p.doc.page(p.active.expect("page")).expect("page");
    pg.all_ids()
        .into_iter()
        .filter_map(|i| pg.element(i).cloned())
        .collect()
}

fn texts(h: &Harness<'static, AppState>) -> Vec<String> {
    elements(h)
        .iter()
        .filter_map(|e| e.member_str(ids::TEXT).map(str::to_string))
        .collect()
}

fn text_vars(h: &Harness<'static, AppState>) -> Vec<String> {
    elements(h)
        .iter()
        .filter_map(|e| visusys_model::access::text_variable(e).map(str::to_string))
        .collect()
}

fn type_into(h: &mut Harness<'static, AppState>, label: &str, text: &str) {
    h.get_by_label(label).scroll_to_me();
    settle(h);
    h.get_by_label(label).click();
    settle(h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label(label).type_text(text);
    settle(h);
}

fn click(h: &mut Harness<'static, AppState>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    settle(h);
    h.get_by_label(label).click();
    settle(h);
}

/// Presses the window's OK button, asserts something was inserted, then
/// checks that one Undo restores the page. Returns the counts after insert.
fn insert_then_undo(
    h: &mut Harness<'static, AppState>,
    ok: &str,
    check: impl FnOnce(&Harness<'static, AppState>),
) -> (usize, usize) {
    let before = counts(h);
    let undo_before = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .undo_label()
        .map(str::to_string);
    click(h, ok);
    let after = counts(h);
    assert!(
        after.0 > before.0,
        "elements inserted: {before:?} -> {after:?}"
    );
    assert!(
        h.state().tools.generators.open_titles().is_empty(),
        "window closed after insert"
    );
    check(h);
    run(h, Cmd::Undo);
    assert_eq!(counts(h), before, "one undo restores the page");
    assert_eq!(
        h.state()
            .project
            .as_ref()
            .unwrap()
            .doc
            .undo_label()
            .map(str::to_string),
        undo_before,
        "exactly one undo step was recorded"
    );
    after
}

#[test]
fn faceplate_on_instance_creates_labelled_rows() {
    let mut h = harness(true);
    generators::open(
        h.state_mut(),
        GenKind::Faceplate(Some("PLC_PRG.fbPump1".into())),
    );
    settle(&mut h);
    assert_eq!(
        h.state().tools.generators.open_titles(),
        vec!["Faceplate from Type"]
    );
    // the member table: rename a label through the UI
    type_into(&mut h, "Label rSetpoint", "Pump setpoint");
    // drop a member
    click(&mut h, "Show rCurrent");
    insert_then_undo(&mut h, "Insert", |h| {
        let t = texts(h);
        for want in [
            "Supply pump",
            "Pump setpoint",
            "Enable",
            "Running",
            "Actual speed",
            "%",
        ] {
            assert!(t.iter().any(|x| x == want), "text {want:?} in {t:?}");
        }
        let v = text_vars(h);
        assert!(v.iter().any(|x| x == "PLC_PRG.fbPump1.rSetpoint"), "{v:?}");
        assert!(v.iter().any(|x| x == "PLC_PRG.fbPump1.rSpeed"), "{v:?}");
        assert!(
            !v.iter().any(|x| x == "PLC_PRG.fbPump1.rCurrent"),
            "unticked member skipped"
        );
    });
}

#[test]
fn faceplate_frame_mode_creates_visu_and_frames() {
    let mut h = harness(true);
    run(&mut h, Cmd::GenFaceplate);
    type_into(&mut h, "Faceplate instance", "FB_Pump");
    let pages_before = h.state().project.as_ref().unwrap().doc.pages().len();
    click(&mut h, "Add All Instances");
    let before = counts(&h);
    click(&mut h, "Create");
    let doc = &h.state().project.as_ref().unwrap().doc;
    assert_eq!(
        doc.pages().len(),
        pages_before + 1,
        "a visualization was added"
    );
    let fp = doc.page_by_name("Faceplate_Pump").expect("Faceplate_Pump");
    assert!(
        fp.interface().contains("fbPump : FB_Pump"),
        "{}",
        fp.interface()
    );
    assert!(!fp.is_empty());
    assert_eq!(counts(&h).0, before.0 + 3, "one frame per pump instance");
    run(&mut h, Cmd::Undo);
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.pages().len(),
        pages_before
    );
    assert_eq!(counts(&h), before);
}

#[test]
fn composite_button_from_ui() {
    let mut h = harness(true);
    run(&mut h, Cmd::GenCompositeButton);
    type_into(&mut h, "Button caption", "Pump On");
    click(&mut h, "Danger");
    type_into(&mut h, "Button variable", "PLC_PRG.xStartPump");
    let (roots, _) = counts(&h);
    let after = insert_then_undo(&mut h, "Insert", |h| {
        assert!(texts(h).iter().any(|t| t == "Pump On"));
        let sel = h.state().selection();
        assert_eq!(sel.len(), 1, "the new button is selected");
    });
    assert_eq!(after.0, roots + 1, "one group");
}

#[test]
fn button_bar_with_added_button() {
    let mut h = harness(false);
    run(&mut h, Cmd::GenButtonBar);
    click(&mut h, "Add Button");
    type_into(&mut h, "Button 4 caption", "Ack");
    let (roots, _) = counts(&h);
    let after = insert_then_undo(&mut h, "Insert", |h| {
        let t = texts(h);
        for want in ["Start", "Stop", "Reset", "Ack"] {
            assert!(t.iter().any(|x| x == want), "{want}");
        }
    });
    assert_eq!(after.0, roots + 4);
}

#[test]
fn navigation_bar_from_pages() {
    let mut h = harness(false);
    let visus = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .pages()
        .iter()
        .filter(|p| p.usage_type() == visusys_model::UsageType::Visualization)
        .count();
    run(&mut h, Cmd::GenNavigationBar);
    let (roots, _) = counts(&h);
    let after = insert_then_undo(&mut h, "Insert", |h| {
        assert!(texts(h).iter().any(|t| t == "Overview"));
    });
    assert_eq!(after.0, roots + visus);
}

#[test]
fn array_grid_over_struct_array() {
    let mut h = harness(true);
    generators::open(
        h.state_mut(),
        GenKind::ArrayGrid(Some("GVL_Hvac.aPumps".into())),
    );
    settle(&mut h);
    type_into(&mut h, "Header rSpeed", "Speed");
    insert_then_undo(&mut h, "Insert", |h| {
        let v = text_vars(h);
        assert!(v.iter().any(|x| x == "GVL_Hvac.aPumps[1].rSpeed"), "{v:?}");
        assert!(v.iter().any(|x| x == "GVL_Hvac.aPumps[3].xRun"), "{v:?}");
        assert!(texts(h).iter().any(|t| t == "Speed"));
    });
}

#[test]
fn frames_for_instances_fill_from_variables() {
    let mut h = harness(true);
    // a frame visualization with a VAR_IN_OUT of the pump type
    let mut plan = visusys_edit::Plan::new("Add faceplate visu");
    plan.push(Op::AddPage {
        name: "Faceplate_Pump".into(),
        size: (240, 160),
        usage: Some(visusys_model::UsageType::Visualization),
        interface: Some("VAR_IN_OUT\n\tfbPump : FB_Pump;\nEND_VAR\n".into()),
        elements: Vec::new(),
    });
    assert!(h.state_mut().apply_plan(Ok(plan), true).is_some());
    settle(&mut h);
    run(&mut h, Cmd::GenFramesForInstances);
    click(&mut h, "Fill from Variables");
    let (roots, _) = counts(&h);
    let after = insert_then_undo(&mut h, "Insert", |_| {});
    assert_eq!(after.0, roots + 3, "fbPump1..3");
}

#[test]
fn multiply_three_by_two_rewrites_indices() {
    let mut h = harness(true);
    // one text field bound to the first array element
    let (page, plan) = {
        let p = h.state().project.as_ref().unwrap();
        let page = p.active.unwrap();
        let r = ValueRow {
            expression: "GVL_Hvac.aPumps[1].rSpeed".into(),
            label_width: 0,
            origin: Point::new(420, 320),
            ..ValueRow::default()
        };
        (page, value_row(&p.doc, page, &r))
    };
    let applied = h.state_mut().apply_plan(plan, true).expect("value row");
    assert_eq!(applied.inserted.len(), 1);
    let _ = page;
    h.state_mut().set_selection(applied.inserted.clone());
    settle(&mut h);
    run(&mut h, Cmd::MultiplyElement);
    type_into(&mut h, "Multiply rows", "3");
    type_into(&mut h, "Multiply columns", "2");
    let (roots, _) = counts(&h);
    let after = insert_then_undo(&mut h, "Apply", |h| {
        let v = text_vars(h);
        for k in 1..=6 {
            let want = format!("GVL_Hvac.aPumps[{k}].rSpeed");
            assert_eq!(
                v.iter().filter(|x| **x == want).count(),
                1,
                "{want} in {v:?}"
            );
        }
    });
    assert_eq!(after.0, roots + 5, "3 × 2 = 5 copies");
}

#[test]
fn review_screenshot_faceplate() {
    let mut h = harness(true);
    generators::open(
        h.state_mut(),
        GenKind::Faceplate(Some("PLC_PRG.fbPump1".into())),
    );
    h.run_steps(10);
    if let Ok(img) = h.render() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
        let _ = std::fs::create_dir_all(&dir);
        img.save(dir.join("gen_faceplate_review.png"))
            .expect("save png");
    }
}
