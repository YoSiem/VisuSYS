//! VisuSYS checks in Messages: background lint, quick fix, rule levels,
//! status bar counts, check before copy (egui_kittest, 1920×1080).

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, ScriptedDialogs, StartOptions};
use visusys_app::clip::MemoryClipboard;
use visusys_app::dialogs::Then;
use visusys_app::messages::{Source, ToastKind};
use visusys_model::{ElemId, PageId, PropValue, access, ids};

fn harness() -> Harness<'static, AppState> {
    let mut o = StartOptions::for_tests();
    o.clipboard = Box::new(MemoryClipboard::default());
    o.dialogs = Box::new(ScriptedDialogs::default());
    let mut s = AppState::new(o);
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

fn by_name(h: &Harness<'static, AppState>, name: &str) -> ElemId {
    let p = h.state().project.as_ref().expect("project");
    let pg = p.doc.page(page(h)).expect("page");
    pg.all_ids()
        .into_iter()
        .find(|&i| pg.element(i).is_some_and(|e| e.identifier() == name))
        .unwrap_or_else(|| panic!("element {name}"))
}

fn set(h: &mut Harness<'static, AppState>, id: ElemId, prop: u32, v: PropValue) {
    let pid = page(h);
    let s = h.state_mut();
    let p = s.project.as_mut().unwrap();
    let r = visusys_app::edit::set_property(&mut p.doc, pid, &[id], prop, &v, "test", None)
        .expect("set");
    s.changed(&r);
}

fn text_of(h: &Harness<'static, AppState>, id: ElemId) -> String {
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(h)).unwrap().element(id).unwrap();
    access::text(e).unwrap_or("").to_string()
}

/// `%d` for a REAL text variable: a format-type finding with a fix.
fn bad_format(h: &mut Harness<'static, AppState>) -> ElemId {
    let lbl = by_name(h, "lblSupplyTemp");
    set(
        h,
        lbl,
        ids::TEXT_VARIABLE,
        PropValue::Expression("GVL_Hvac.rSupplyTemp".into()),
    );
    set(h, lbl, ids::TEXT, PropValue::Text("%d °C".into()));
    lbl
}

fn check_now(h: &mut Harness<'static, AppState>) {
    visusys_app::checks::request(h.state_mut(), true);
    h.run_steps(4);
}

fn lint_messages(h: &Harness<'static, AppState>) -> Vec<visusys_app::messages::Message> {
    h.state()
        .messages
        .items
        .iter()
        .filter(|m| m.source == Source::Lint)
        .cloned()
        .collect()
}

#[test]
fn findings_appear_with_element_rule_and_fix_and_fix_is_one_undo_step() {
    let mut h = harness();
    let lbl = bad_format(&mut h);
    check_now(&mut h);
    let ms = lint_messages(&h);
    let m = ms
        .iter()
        .find(|m| m.rule.as_deref() == Some("format-type-mismatch"))
        .unwrap_or_else(|| panic!("finding in {ms:#?}"));
    assert_eq!(m.element.as_ref().map(|e| e.0), Some(lbl));
    let (_, label) = m.fix.clone().expect("quick fix");
    // status bar counts
    assert!(
        h.state().checks.summary().contains("warning")
            || h.state().checks.summary().contains("error")
    );
    // the Messages panel shows the fix button: apply it
    h.get_by_label(&format!("Fix: {label}")).click();
    h.run_steps(4);
    assert_eq!(text_of(&h, lbl), "%.1f °C");
    assert!(
        !lint_messages(&h)
            .iter()
            .any(|m| m.rule.as_deref() == Some("format-type-mismatch")),
        "re-checked after the fix"
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(4);
    assert_eq!(text_of(&h, lbl), "%d °C", "the fix is one undo step");
}

#[test]
fn clicking_a_finding_selects_the_element() {
    let mut h = harness();
    let lbl = bad_format(&mut h);
    h.state_mut().set_selection(vec![]);
    check_now(&mut h);
    let text = lint_messages(&h)
        .into_iter()
        .find(|m| m.rule.as_deref() == Some("format-type-mismatch"))
        .unwrap()
        .text;
    // click the description (left part; the fix button sits at its right end)
    let r = h.get_by_label(&text).rect();
    let at = egui::pos2(r.left() + 60.0, r.center().y);
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
    assert_eq!(h.state().selection(), vec![lbl]);
    assert!(h.state().props.focused.is_some(), "property focused");
}

#[test]
fn rule_level_off_hides_the_rule_and_error_level_upgrades_it() {
    let mut h = harness();
    bad_format(&mut h);
    h.state_mut()
        .settings
        .lint_levels
        .insert("format-type-mismatch".into(), "off".into());
    check_now(&mut h);
    assert!(
        !lint_messages(&h)
            .iter()
            .any(|m| m.rule.as_deref() == Some("format-type-mismatch"))
    );
    h.state_mut()
        .settings
        .lint_levels
        .insert("format-type-mismatch".into(), "error".into());
    check_now(&mut h);
    let m = lint_messages(&h)
        .into_iter()
        .find(|m| m.rule.as_deref() == Some("format-type-mismatch"))
        .unwrap();
    assert_eq!(m.severity, visusys_app::messages::Severity::Error);
}

#[test]
fn edits_trigger_a_debounced_background_run() {
    let mut h = harness();
    // the first run happens on its own
    for _ in 0..20 {
        h.run_steps(1);
        if h.state().checks.last.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(h.state().checks.last.is_some(), "initial check ran");
    let before = h.state().checks.last.as_ref().unwrap().revision;
    bad_format(&mut h);
    h.run_steps(1);
    assert!(h.state().checks.busy(), "a run is scheduled after the edit");
    std::thread::sleep(std::time::Duration::from_millis(800));
    h.run_steps(3);
    let after = h.state().checks.last.as_ref().unwrap().revision;
    assert!(after > before);
}

#[test]
fn text_overflow_uses_gdi_measurement() {
    let mut h = harness();
    let b = by_name(&h, "btnReset");
    set(
        &mut h,
        b,
        ids::TEXT,
        PropValue::Text("Reset all alarms of the air handling unit now".into()),
    );
    check_now(&mut h);
    let ms = lint_messages(&h);
    assert!(
        ms.iter()
            .any(|m| m.rule.as_deref() == Some("text-overflow")),
        "{:#?}\nskipped {:?}",
        ms,
        h.state().checks.last.as_ref().map(|l| l.skipped.clone())
    );
}

#[test]
fn copy_warns_when_checks_find_problems() {
    let mut h = harness();
    let lbl = bad_format(&mut h);
    h.state_mut().set_selection(vec![lbl]);
    h.run_steps(2);
    assert!(h.state_mut().copy_for_codesys());
    let t = h.state().toasts.last().expect("toast").clone();
    assert_eq!(t.kind, ToastKind::Warning);
    assert!(t.title.contains("checks found"), "{}", t.title);
    // with the option off the copy toast is plain success
    h.state_mut().settings.check_before_copy = false;
    assert!(h.state_mut().copy_for_codesys());
    assert_eq!(h.state().toasts.last().unwrap().kind, ToastKind::Success);
}
