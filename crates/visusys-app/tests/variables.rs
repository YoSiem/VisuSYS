//! Variables: import, panel, autocomplete, validation and binding by
//! drag & drop (egui_kittest, 1920×1080).

use std::path::PathBuf;

use egui::{Key, Modifiers, Pos2, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, StartOptions};
use visusys_app::dialogs::Then;
use visusys_app::shell::dock::{self, Tab};
use visusys_model::{ElemId, PageId, PropValue, access, ids, props};

fn demo_symbols() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/demo_symbols.json")
}

fn demo_state() -> AppState {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    s
}

fn harness(state: AppState) -> Harness<'static, AppState> {
    let mut h = Harness::builder()
        .with_size(vec2(1920.0, 1080.0))
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), state);
    h.run_steps(6);
    h
}

fn with_variables_panel() -> Harness<'static, AppState> {
    let mut h = harness(demo_state());
    dock::focus_tab(&mut h.state_mut().dock, Tab::Variables);
    h.run_steps(4);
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

fn expr(h: &Harness<'static, AppState>, id: ElemId, prop: u32) -> String {
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(h)).unwrap().element(id).unwrap();
    match props::get(&p.doc.schema_arc().repository, e, prop) {
        PropValue::Expression(s) => s,
        other => format!("{other:?}"),
    }
}

fn text_of(h: &Harness<'static, AppState>, id: ElemId) -> String {
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(h)).unwrap().element(id).unwrap();
    access::text(e).unwrap_or("").to_string()
}

fn screen(h: &Harness<'static, AppState>, x: f32, y: f32) -> Pos2 {
    let r = h.state().canvas.last_canvas_rect.expect("canvas shown");
    let p = h.state().project.as_ref().expect("project");
    let v = p.views.get(&page(h)).expect("view");
    r.min + v.offset + vec2(x, y) * v.zoom
}

fn drag(h: &mut Harness<'static, AppState>, from: Pos2, to: Pos2) {
    h.drag_at(from);
    for k in 1..=10 {
        h.hover_at(from + (to - from) * (k as f32 / 10.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(6);
}

fn undo(h: &mut Harness<'static, AppState>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(4);
}

#[test]
fn demo_symbols_import_builds_an_index() {
    let mut s = AppState::new(StartOptions::for_tests());
    s.import_variables(&demo_symbols());
    assert!(s.symbols.error.is_none(), "{:?}", s.symbols.error);
    let idx = s.symbols.index().expect("index");
    assert!(s.symbols.count > 20, "count {}", s.symbols.count);
    assert!(idx.find("GVL_Hvac.rSupplyTemp").is_some());
    assert!(idx.find("PLC_PRG.fbPump1.xRun").is_some());
}

#[test]
fn demo_opens_with_variables_and_remembers_the_source() {
    let h = harness(demo_state());
    let s = h.state();
    assert!(s.symbols.index().is_some(), "demo imports its variables");
    let p = s.project.as_ref().unwrap();
    assert!(p.doc.settings.symbols_source.is_some());
    assert!(p.symbols.is_some());
    assert!(
        s.symbols.summary().unwrap().contains("AHU_Plant"),
        "{:?}",
        s.symbols.summary()
    );
}

#[test]
fn panel_tree_expands_and_search_is_flat() {
    let mut h = with_variables_panel();
    h.get_by_label("GVL_Hvac");
    h.get_by_label("Expand GVL_Hvac").click();
    h.run_steps(3);
    h.get_by_label("GVL_Hvac.rSupplyTemp");
    // flat fuzzy search
    h.get_by_label("Search variables").focus();
    h.get_by_label("Search variables").type_text("fbPump2.xRun");
    h.run_steps(3);
    h.get_by_label("PLC_PRG.fbPump2.xRun");
}

#[test]
fn type_filter_hides_other_types() {
    let mut h = with_variables_panel();
    h.state_mut().vars.filter = visusys_app::panels::variables::VarFilter::Bool;
    h.state_mut().vars.query = "GVL_Hvac".into();
    h.run_steps(3);
    assert!(h.query_by_label("GVL_Hvac.xAlarm").is_some());
    assert!(h.query_by_label("GVL_Hvac.rSupplyTemp").is_none());
}

#[test]
fn enter_in_panel_inserts_into_the_last_expression_field() {
    let mut h = with_variables_panel();
    let lbl = by_name(&h, "lblSupplyTemp");
    h.state_mut().set_selection(vec![lbl]);
    h.state_mut().props.search = "Text variable".into();
    h.run_steps(4);
    // focus the Text variable field of the properties grid
    h.get_by_label("Text variable").click();
    h.run_steps(2);
    // pick the variable in the panel and press Enter
    h.get_by_label("Search variables").focus();
    h.get_by_label("Search variables").type_text("rSupplyTemp");
    h.run_steps(3);
    h.get_by_label("GVL_Hvac.rSupplyTemp").click();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    eprintln!("status after enter: {}", h.state().status);
    let f = h.get_by_label("Text variable");
    eprintln!("field value {:?} focused {}", f.value(), f.is_focused());
    // the field got the text and focus; Enter commits
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(expr(&h, lbl, ids::TEXT_VARIABLE), "GVL_Hvac.rSupplyTemp");
}

#[test]
fn autocomplete_popup_inserts_members_and_validation_flags_unknowns() {
    let mut h = harness(demo_state());
    let lbl = by_name(&h, "lblSupplyTemp");
    h.state_mut().set_selection(vec![lbl]);
    h.state_mut().props.search = "Text variable".into();
    h.run_steps(4);
    let f = h.get_by_label("Text variable");
    f.click();
    h.run_steps(2);
    h.get_by_label("Text variable").type_text("GVL_Hvac.rSup");
    h.run_steps(3);
    // the popup lists the members; Enter accepts the selected completion
    assert!(
        h.query_by_label("rSupplyTemp").is_some()
            || h.query_by_label("GVL_Hvac.rSupplyTemp").is_some()
    );
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(4);
    let v = expr(&h, lbl, ids::TEXT_VARIABLE);
    assert!(v.starts_with("GVL_Hvac.rSupply"), "{v}");
    // unknown symbols are flagged
    let idx = h.state().symbols.index().unwrap();
    let bad = visusys_app::symbols::validate(
        &idx,
        "GVL_Hvac.rNoSuchThing",
        visusys_symbols::TypeFilter::Any,
        false,
    );
    assert!(matches!(bad, Some((true, _))), "{bad:?}");
    let ok = visusys_app::symbols::validate(
        &idx,
        "GVL_Hvac.rSupplyTemp",
        visusys_symbols::TypeFilter::Numeric,
        false,
    );
    assert!(ok.is_none(), "{ok:?}");
}

#[test]
fn drag_variable_onto_text_element_binds_text_variable_with_format() {
    let mut h = with_variables_panel();
    let lbl = by_name(&h, "lblSupplyTemp");
    h.state_mut().vars.query = "rSupplyTemp".into();
    h.run_steps(3);
    let from = h.get_by_label("GVL_Hvac.rSupplyTemp").rect().center();
    let to = screen(&h, 100.0, 160.0);
    drag(&mut h, from, to);
    assert_eq!(expr(&h, lbl, ids::TEXT_VARIABLE), "GVL_Hvac.rSupplyTemp");
    assert_eq!(text_of(&h, lbl), "%.1f °C");
    undo(&mut h);
    assert_eq!(text_of(&h, lbl), "21.4 °C", "one undo step");
}

#[test]
fn drag_bool_onto_button_binds_toggle_or_asks() {
    let mut h = with_variables_panel();
    let b = by_name(&h, "btnStopPump");
    h.state_mut().vars.query = "xAck".into();
    h.run_steps(3);
    let from = h.get_by_label("GVL_Hvac.xAck").rect().center();
    let to = screen(&h, 280.0, 324.0);
    drag(&mut h, from, to);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(b).unwrap();
    let ci = access::complex_inputs(e);
    if let Some(c) = h.state().canvas.bind_chooser.clone() {
        // ambiguous: choose Toggle
        assert!(c.targets.len() > 1);
        h.get_by_label("Bind as Toggle variable").click();
        h.run_steps(4);
    } else {
        assert!(ci.iter().any(|c| c.variable == "GVL_Hvac.xAck"), "{ci:?}");
    }
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(b).unwrap();
    assert!(
        access::complex_inputs(e)
            .iter()
            .any(|c| c.name == "Toggle" && c.variable == "GVL_Hvac.xAck")
    );
}

#[test]
fn drag_onto_empty_canvas_inserts_a_value_row() {
    let mut h = with_variables_panel();
    let before = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    h.state_mut().vars.query = "rFanSpeed".into();
    h.run_steps(3);
    let from = h.get_by_label("GVL_Hvac.rFanSpeed").rect().center();
    let to = screen(&h, 60.0, 400.0);
    drag(&mut h, from, to);
    let after = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    assert!(after > before, "value row inserted ({before} → {after})");
    undo(&mut h);
    let undone = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    assert_eq!(undone, before);
}

#[test]
fn drag_onto_property_row_binds_that_property() {
    let mut h = with_variables_panel();
    let lbl = by_name(&h, "lblSupplyTemp");
    h.state_mut().set_selection(vec![lbl]);
    h.state_mut().props.search = "Text variable".into();
    h.state_mut().vars.query = "rOutsideTemp".into();
    h.run_steps(4);
    let from = h.get_by_label("GVL_Hvac.rOutsideTemp").rect().center();
    let to = h.get_by_label("Text variable").rect().center();
    drag(&mut h, from, to);
    assert_eq!(expr(&h, lbl, ids::TEXT_VARIABLE), "GVL_Hvac.rOutsideTemp");
}

#[test]
fn format_placeholder_rules() {
    use visusys_app::binding::with_format;
    assert_eq!(with_format("21.4 °C", "%.1f"), "%.1f °C");
    assert_eq!(with_format("", "%d"), "%d");
    assert_eq!(with_format("Speed", "%d"), "Speed %d");
    assert_eq!(with_format("-3 K", "%d"), "%d K");
}

#[test]
fn reveal_focused_binding_selects_the_variable() {
    let mut h = with_variables_panel();
    let b = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![b]);
    h.state_mut().props.search = "Tap".into();
    h.run_steps(3);
    h.get_by_label("Tap variable").click();
    h.run_steps(2);
    visusys_app::panels::variables::reveal_focused(h.state_mut());
    h.run_steps(3);
    let idx = h.state().symbols.index().unwrap();
    let sel = h.state().vars.selected.expect("selected");
    assert_eq!(idx.entry(sel).path, "PLC_PRG.xReset");
    let _: Vec2 = vec2(0.0, 0.0);
}
