//! Find and Replace window and the Find Results tab (egui_kittest).

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, StartOptions};
use visusys_app::commands::Cmd;
use visusys_app::dialogs::Then;
use visusys_app::tools::find::Mode;
use visusys_model::{PageId, access};

fn harness() -> Harness<'static, AppState> {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    let mut h = Harness::builder()
        .with_size(vec2(1920.0, 1080.0))
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), s);
    h.run_steps(6);
    h
}

fn page(h: &Harness<'static, AppState>) -> PageId {
    h.state().active_page().expect("active page")
}

fn tap_vars(h: &Harness<'static, AppState>) -> Vec<String> {
    let p = h.state().project.as_ref().unwrap();
    let pg = p.doc.page(page(h)).unwrap();
    let mut v: Vec<String> = pg
        .all_ids()
        .into_iter()
        .filter_map(|i| pg.element(i))
        .flat_map(access::complex_inputs)
        .map(|c| c.variable)
        .collect();
    v.sort();
    v
}

#[test]
fn ctrl_h_replaces_selected_hits_in_one_undo_step() {
    let mut h = harness();
    h.state_mut().set_selection(vec![]);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::H);
    h.run_steps(3);
    assert!(h.state().tools.find.open);
    h.get_by_label("Find what").type_text("PLC_PRG");
    h.get_by_label("Replace with").focus();
    h.get_by_label("Replace with").type_text("PLC_MAIN");
    h.run_steps(3);
    let n = h.state().tools.find.hits.len();
    assert!(n >= 3, "{n} hits");
    // the hit list is in Find Results; untick the first hit
    h.get_by_label("Show Results").click();
    h.run_steps(3);
    h.get_by_label("Replace hit 1").click();
    h.run_steps(2);
    h.get_by_label("Replace Selected").click();
    h.run_steps(4);
    let vars = tap_vars(&h);
    let main = vars.iter().filter(|v| v.starts_with("PLC_MAIN.")).count();
    let prg = vars.iter().filter(|v| v.starts_with("PLC_PRG.")).count();
    assert!(main >= 2, "{vars:?}");
    assert!(prg >= 1, "the unticked hit stays: {vars:?}");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(4);
    assert!(
        tap_vars(&h).iter().all(|v| !v.starts_with("PLC_MAIN.")),
        "one undo step"
    );
}

#[test]
fn instance_path_mode_respects_segments() {
    let mut h = harness();
    {
        let f = &mut h.state_mut().tools.find;
        f.open = true;
        f.mode = Mode::Path;
        f.find = "PLC_PRG.xStart".into();
    }
    h.run_steps(3);
    assert_eq!(
        h.state().tools.find.hits.len(),
        0,
        "xStart is not xStartPump"
    );
    h.state_mut().tools.find.find = "PLC_PRG.xStartPump".into();
    h.run_steps(3);
    assert_eq!(h.state().tools.find.hits.len(), 1);
}

#[test]
fn text_mode_finds_texts_and_find_next_selects() {
    let mut h = harness();
    {
        let f = &mut h.state_mut().tools.find;
        f.open = true;
        f.mode = Mode::Plain;
        f.targets.texts = true;
        f.find = "pump".into();
    }
    h.run_steps(3);
    assert!(h.state().tools.find.hits.len() >= 2);
    let ctx = h.ctx.clone();
    h.state_mut().run(Cmd::FindNext, &ctx);
    h.run_steps(3);
    assert_eq!(h.state().selection().len(), 1);
    let first = h.state().selection()[0];
    let ctx = h.ctx.clone();
    h.state_mut().run(Cmd::FindNext, &ctx);
    h.run_steps(3);
    assert_eq!(h.state().tools.find.current, Some(1));
    let second = h.state().tools.find.hits[1].element;
    assert_eq!(h.state().selection(), vec![second]);
    let _ = first;
}

#[test]
fn regex_mode_reports_invalid_patterns() {
    let mut h = harness();
    {
        let f = &mut h.state_mut().tools.find;
        f.open = true;
        f.mode = Mode::Regex;
        f.find = "x(".into();
    }
    h.run_steps(3);
    assert!(h.state().tools.find.error.is_some());
}

#[test]
fn find_usages_from_the_variables_panel_lists_bindings() {
    let mut h = harness();
    visusys_app::tools::find::find_usages(h.state_mut(), "PLC_PRG.xReset");
    h.run_steps(4);
    assert_eq!(h.state().tools.find.hits.len(), 1);
    assert!(
        h.query_by_label("Hit 1: AHU1_Supply btnReset PLC_PRG.xReset")
            .is_some()
    );
}
