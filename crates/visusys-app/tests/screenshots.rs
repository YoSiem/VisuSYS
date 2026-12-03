//! End-user screenshots for `docs/screenshots/` (1920×1080, rendered
//! headless with wgpu). Ignored by default; regenerate with
//!
//! ```text
//! cargo test -p visusys-app --test screenshots -- --ignored
//! ```

use std::path::PathBuf;

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, StartOptions};
use visusys_app::dialogs::Then;
use visusys_app::shell::dock::{self, Tab};
use visusys_app::tools::generators::{self, GenKind};
use visusys_model::{ElemId, PropValue, ids};

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots")
}

fn demo() -> Harness<'static, AppState> {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    let mut h = Harness::builder()
        .with_size(vec2(1920.0, 1080.0))
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), s);
    h.run_steps(8);
    h
}

fn by_name(h: &Harness<'static, AppState>, name: &str) -> ElemId {
    let p = h.state().project.as_ref().unwrap();
    let pg = p.doc.page(h.state().active_page().unwrap()).unwrap();
    pg.all_ids()
        .into_iter()
        .find(|&i| pg.element(i).is_some_and(|e| e.identifier() == name))
        .unwrap_or_else(|| panic!("element {name}"))
}

fn shoot(h: &mut Harness<'static, AppState>, name: &str) {
    h.run_steps(6);
    // let the background checks finish (status bar "Last check")
    for _ in 0..100 {
        if h.state().checks.last.is_some() && !h.state().checks.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(1);
    }
    h.run_steps(2);
    let img = h.render().expect("render");
    assert_eq!((img.width(), img.height()), (1920, 1080));
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    img.save(dir.join(name)).expect("save png");
}

fn bad_format(h: &mut Harness<'static, AppState>) -> ElemId {
    let lbl = by_name(h, "lblSupplyTemp");
    let pid = h.state().active_page().unwrap();
    for (prop, v) in [
        (
            ids::TEXT_VARIABLE,
            PropValue::Expression("GVL_Hvac.rSupplyTemp".into()),
        ),
        (ids::TEXT, PropValue::Text("%d °C".into())),
    ] {
        let s = h.state_mut();
        let p = s.project.as_mut().unwrap();
        let r = visusys_app::edit::set_property(&mut p.doc, pid, &[lbl], prop, &v, "demo", None)
            .unwrap();
        s.changed(&r);
    }
    lbl
}

#[test]
#[ignore = "writes docs/screenshots; run with --ignored"]
fn docs_screenshots() {
    // 01: the editor with one selected element
    let mut h = demo();
    let start = by_name(&h, "btnStartPump");
    h.state_mut().set_selection(vec![start]);
    shoot(&mut h, "01-editor.png");

    // 02: three buttons selected: shared properties, mixed values
    let stop = by_name(&h, "btnStopPump");
    let reset = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![start, stop, reset]);
    shoot(&mut h, "02-properties-multi-select.png");

    // 03: variables panel and autocomplete in an expression field
    let mut h = demo();
    dock::focus_tab(&mut h.state_mut().dock, Tab::Variables);
    let lbl = by_name(&h, "lblSupplyTemp");
    h.state_mut().set_selection(vec![lbl]);
    h.state_mut().props.search = "Text variable".into();
    h.run_steps(4);
    h.get_by_label("Text variable").click();
    h.run_steps(2);
    h.get_by_label("Text variable").type_text("GVL_Hvac.r");
    h.run_steps(4);
    shoot(&mut h, "03-variables-autocomplete.png");

    // 04: Copy for CODESYS → toast
    let mut h = demo();
    h.state_mut().settings.check_before_copy = false;
    h.state_mut().set_selection(vec![start, stop, reset]);
    h.run_steps(2);
    assert!(h.state_mut().copy_for_codesys());
    shoot(&mut h, "04-copy-to-codesys-toast.png");

    // 05: Generate > Faceplate from Type
    let mut h = demo();
    h.state_mut().set_selection(Vec::new());
    generators::open(
        h.state_mut(),
        GenKind::Faceplate(Some("PLC_PRG.fbPump1".into())),
    );
    h.run_steps(8);
    shoot(&mut h, "05-generate-faceplate.png");

    // 06: Find and Replace with results
    let mut h = demo();
    h.state_mut().set_selection(Vec::new());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::H);
    h.run_steps(3);
    h.get_by_label("Find what").type_text("PLC_PRG");
    h.get_by_label("Replace with").focus();
    h.get_by_label("Replace with").type_text("PLC_MAIN");
    h.run_steps(3);
    h.get_by_label("Show Results").click();
    h.run_steps(4);
    shoot(&mut h, "06-find-replace.png");

    // 07: VisuSYS checks in Messages with a quick fix
    let mut h = demo();
    let lbl = bad_format(&mut h);
    h.state_mut().set_selection(vec![lbl]);
    visusys_app::checks::request(h.state_mut(), true);
    h.run_steps(6);
    shoot(&mut h, "07-checks.png");

    // 08: dark theme
    let mut h = demo();
    h.state_mut().settings.theme = visusys_app::theme::ThemePref::Dark;
    h.state_mut().set_selection(vec![start]);
    shoot(&mut h, "08-dark-theme.png");
}

#[test]
#[ignore = "writes docs/screenshots; run with --ignored"]
fn docs_screenshot_welcome() {
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.welcome_dismissed = false;
    let mut h = Harness::builder()
        .with_size(vec2(1920.0, 1080.0))
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), s);
    h.run_steps(8);
    assert!(h.query_by_label("Workflow: Copy and paste").is_some());
    shoot(&mut h, "09-welcome.png");
}

#[test]
#[ignore = "review image for the menus; run with --ignored"]
fn review_visualization_menu() {
    let mut h = demo();
    let r = h
        .get_all_by_label("Visualization")
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    h.hover_at(r.center());
    h.run_steps(1);
    h.drag_at(r.center());
    h.drop_at(r.center());
    h.run_steps(3);
    let a = h.get_by_label("Alignment").rect();
    h.hover_at(a.center());
    h.run_steps(6);
    let img = h.render().expect("render");
    img.save(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("review_menu.png"))
        .expect("save");
}
