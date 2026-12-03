//! Stage-1 gaps (egui_kittest, 1920×1080): resize and rotate by mouse
//! (Shift keeps the ratio / snaps 15°), Esc cancels a gesture, dropped
//! files open, auto-hide panels, "Follow Windows" theme, page reorder and
//! duplicate, toolbox fidelity notes.

use egui::{Key, Modifiers, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, StartOptions};
use visusys_app::commands::Cmd;
use visusys_app::dialogs::Then;
use visusys_app::shell::dock::Tab;
use visusys_app::theme::ThemePref;
use visusys_model::{ElemId, PageId, geometry};

fn build(s: AppState) -> Harness<'static, AppState> {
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

fn demo() -> Harness<'static, AppState> {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    build(s)
}

fn page(h: &Harness<'static, AppState>) -> PageId {
    h.state().active_page().expect("active page")
}

fn rect_at(h: &mut Harness<'static, AppState>, at: (i32, i32)) -> ElemId {
    let pid = page(h);
    let id = visusys_app::canvas::insert_template(h.state_mut(), pid, "Basis/Rechteck", at, None)
        .expect("inserted");
    h.state_mut().set_selection(vec![id]);
    h.run_steps(3);
    id
}

fn frame(h: &Harness<'static, AppState>, id: ElemId) -> visusys_model::Rect {
    let p = h.state().project.as_ref().unwrap();
    p.doc.page(page(h)).unwrap().absolute_frame(id).unwrap()
}

fn screen(h: &Harness<'static, AppState>, x: f32, y: f32) -> Pos2 {
    let r = h.state().canvas.last_canvas_rect.expect("canvas shown");
    let p = h.state().project.as_ref().unwrap();
    let v = p.views.get(&page(h)).unwrap();
    r.min + v.offset + vec2(x, y) * v.zoom
}

fn zoom(h: &Harness<'static, AppState>) -> f32 {
    let p = h.state().project.as_ref().unwrap();
    p.views.get(&page(h)).unwrap().zoom
}

fn shift(h: &mut Harness<'static, AppState>, on: bool) {
    let m = if on {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    h.event(egui::Event::ModifiersChanged(m));
    h.run_steps(1);
}

/// Press at `from`, move in steps to `to`; optionally release.
fn drag(h: &mut Harness<'static, AppState>, from: Pos2, to: Pos2, release: bool) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run_steps(1);
    }
    if release {
        h.drop_at(to);
        h.run_steps(3);
    }
}

fn no_snap(h: &mut Harness<'static, AppState>) {
    h.state_mut().settings.snap = false;
    h.state_mut().settings.snap_elements = false;
}

#[test]
fn resize_by_the_corner_handle_is_one_undo_step() {
    let mut h = demo();
    no_snap(&mut h);
    let id = rect_at(&mut h, (300, 300));
    let f0 = frame(&h, id);
    let se = screen(&h, (f0.x + f0.w) as f32, (f0.y + f0.h) as f32);
    let z = zoom(&h);
    drag(&mut h, se, se + vec2(40.0, 10.0) * z, true);
    let f1 = frame(&h, id);
    assert_eq!((f1.x, f1.y), (f0.x, f0.y), "top-left stays");
    assert!((f1.w - f0.w - 40).abs() <= 1, "{f0:?} -> {f1:?}");
    assert!((f1.h - f0.h - 10).abs() <= 1, "{f0:?} -> {f1:?}");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
    assert_eq!(frame(&h, id), f0, "one undo step");
}

#[test]
fn shift_keeps_the_aspect_ratio_while_resizing() {
    let mut h = demo();
    no_snap(&mut h);
    let id = rect_at(&mut h, (300, 300));
    let f0 = frame(&h, id);
    let ratio = f0.w as f64 / f0.h as f64;
    let se = screen(&h, (f0.x + f0.w) as f32, (f0.y + f0.h) as f32);
    let z = zoom(&h);
    h.hover_at(se);
    h.run_steps(1);
    h.drag_at(se);
    h.run_steps(1);
    shift(&mut h, true);
    for k in 1..=8 {
        h.hover_at(se + vec2(60.0, 5.0) * z * (k as f32 / 8.0));
        h.run_steps(1);
    }
    h.drop_at(se + vec2(60.0, 5.0) * z);
    h.run_steps(3);
    shift(&mut h, false);
    let f1 = frame(&h, id);
    assert!(f1.w > f0.w + 50, "{f0:?} -> {f1:?}");
    let r1 = f1.w as f64 / f1.h as f64;
    assert!((r1 - ratio).abs() < 0.05, "ratio {ratio:.3} -> {r1:.3}");
}

#[test]
fn escape_cancels_a_resize_in_progress() {
    let mut h = demo();
    no_snap(&mut h);
    let id = rect_at(&mut h, (300, 300));
    let f0 = frame(&h, id);
    let undo0 = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .undo_label()
        .map(str::to_string);
    let se = screen(&h, (f0.x + f0.w) as f32, (f0.y + f0.h) as f32);
    drag(&mut h, se, se + vec2(80.0, 40.0), false);
    assert_ne!(frame(&h, id), f0, "live preview while dragging");
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.drop_at(se + vec2(80.0, 40.0));
    h.run_steps(3);
    assert_eq!(frame(&h, id), f0, "restored");
    assert_eq!(
        h.state()
            .project
            .as_ref()
            .unwrap()
            .doc
            .undo_label()
            .map(str::to_string),
        undo0,
        "no undo step left behind"
    );
}

#[test]
fn escape_cancels_a_move_in_progress() {
    let mut h = demo();
    no_snap(&mut h);
    let id = rect_at(&mut h, (300, 300));
    let f0 = frame(&h, id);
    let c = screen(&h, (f0.x + f0.w / 2) as f32, (f0.y + f0.h / 2) as f32);
    drag(&mut h, c, c + vec2(70.0, 30.0), false);
    h.key_press(Key::Escape);
    h.run_steps(2);
    h.drop_at(c + vec2(70.0, 30.0));
    h.run_steps(3);
    assert_eq!(frame(&h, id), f0);
}

#[test]
fn rotate_by_mouse_and_shift_snaps_to_15_degrees() {
    let mut h = demo();
    no_snap(&mut h);
    let id = rect_at(&mut h, (400, 300));
    let f0 = frame(&h, id);
    let z = zoom(&h);
    // just outside the top-right corner handle
    let ne = screen(&h, (f0.x + f0.w) as f32, f0.y as f32) + vec2(10.0, -10.0);
    let centre = screen(&h, (f0.x + f0.w / 2) as f32, (f0.y + f0.h / 2) as f32);
    // a quarter turn around the centre (clockwise on screen)
    let v = ne - centre;
    let to = centre + vec2(-v.y, v.x) * 0.98 + vec2(3.0, 2.0) * z;
    h.hover_at(ne);
    h.run_steps(1);
    h.drag_at(ne);
    h.run_steps(1);
    shift(&mut h, true);
    for k in 1..=12 {
        let t = k as f32 / 12.0;
        let a = t * std::f32::consts::FRAC_PI_2;
        let p = centre + vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
        h.hover_at(p);
        h.run_steps(1);
    }
    h.hover_at(to);
    h.run_steps(1);
    h.drop_at(to);
    h.run_steps(3);
    shift(&mut h, false);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(id).unwrap();
    let a = geometry::angle(e);
    assert!(a != 0, "rotated");
    assert_eq!(a.rem_euclid(15), 0, "Shift snaps to 15°: {a}");
    assert!((a - 90).abs() <= 15, "about a quarter turn: {a}");
    assert!(
        p.doc.undo_label().is_some_and(|l| l.contains("Rotate")),
        "{:?}",
        p.doc.undo_label()
    );
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn dropping_a_file_onto_the_window_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = demo();
    let path = dir.path().join("Dropped.visusys");
    {
        let s = h.state_mut();
        let p = s.project.as_mut().unwrap();
        visusys_app::docio::save(p, &path).unwrap();
    }
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.welcome_dismissed = true;
    let mut h = build(s);
    assert!(h.state().project.is_none());
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(Dropped(path.clone())));
    h.run_steps(4);
    let p = h.state().project.as_ref().expect("opened");
    assert_eq!(p.path.as_deref(), Some(path.as_path()));
}

#[test]
fn auto_hide_moves_a_panel_to_the_strip_and_shows_it_on_demand() {
    let mut h = demo();
    h.state_mut().canvas.panel_menu = Some((Tab::Toolbox, pos2(900.0, 200.0)));
    h.run_steps(2);
    h.get_by_label("Auto Hide").click();
    h.run_steps(3);
    assert!(h.state().auto_hidden.contains(&Tab::Toolbox));
    assert!(
        h.state().dock.find_tab(&Tab::Toolbox).is_none(),
        "out of the dock"
    );
    // the strip button slides the panel in
    let strip = h
        .get_all_by_label("Visualization Toolbox")
        .map(|n| n.rect())
        .find(|r| r.width() <= 24.0 || r.height() <= 24.0)
        .expect("strip button");
    h.hover_at(strip.center());
    h.run_steps(1);
    h.drag_at(strip.center());
    h.drop_at(strip.center());
    h.run_steps(3);
    assert_eq!(h.state().auto_shown, Some(Tab::Toolbox));
    assert!(
        h.query_by_label_contains("Toolbox Rect").is_some(),
        "toolbox content in the overlay"
    );
    // a click elsewhere hides it again
    let c = h.state().canvas.last_canvas_rect.unwrap().center();
    h.hover_at(c);
    h.run_steps(1);
    h.drag_at(c);
    h.drop_at(c);
    h.run_steps(3);
    assert_eq!(h.state().auto_shown, None);
}

#[test]
fn follow_windows_theme_switches_while_running() {
    let mut s = AppState::new(StartOptions::for_tests());
    s.continue_with(Then::Demo);
    s.settings.theme = ThemePref::System;
    let mut h = build(s);
    h.input_mut().system_theme = Some(egui::Theme::Light);
    h.run_steps(3);
    let light = h.state().pal.panel;
    h.input_mut().system_theme = Some(egui::Theme::Dark);
    h.run_steps(3);
    let dark = h.state().pal.panel;
    assert_ne!(light, dark, "palette follows Windows");
    assert!(dark.r() < light.r());
    assert_eq!(h.state().system_dark, Some(true));
    // an explicit theme ignores Windows
    h.state_mut().settings.theme = ThemePref::Light;
    h.run_steps(3);
    assert_eq!(h.state().pal.panel, light);
}

#[test]
fn pages_move_up_and_down_and_duplicate_as_undo_steps() {
    let mut h = demo();
    let names = |h: &Harness<'static, AppState>| -> Vec<String> {
        h.state()
            .project
            .as_ref()
            .unwrap()
            .doc
            .pages()
            .iter()
            .map(|p| p.name().to_string())
            .collect()
    };
    let before = names(&h);
    let i = before.iter().position(|n| n == "AHU1_Supply").unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().run(Cmd::MovePageDown, &ctx);
    h.run_steps(3);
    let after = names(&h);
    assert_eq!(after[i + 1], "AHU1_Supply", "{after:?}");
    assert_eq!(after[i], before[i + 1]);
    // the project tree shows the new order
    let y_supply = h.get_by_label("Page AHU1_Supply").rect().top();
    let y_other = h
        .get_by_label(&format!("Page {}", before[i + 1]))
        .rect()
        .top();
    assert!(y_other < y_supply, "tree order");
    h.state_mut().run(Cmd::MovePageUp, &ctx);
    h.run_steps(3);
    assert_eq!(names(&h), before);
    h.state_mut().run(Cmd::DuplicatePage, &ctx);
    h.run_steps(3);
    assert_eq!(names(&h).len(), before.len() + 1);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(3);
    assert_eq!(names(&h), before, "duplicate undone in one step");
}

#[test]
fn toolbox_marks_approximate_and_placeholder_elements() {
    use visusys_app::canvas::backend::Fidelity;
    let mut h = demo();
    // Alarm Manager: placeholders
    h.state_mut().toolbox.category = 2;
    h.run_steps(3);
    let b = h.state().backend.as_ref().expect("backend");
    // a simple rectangle is drawn exactly; an HTML5 control is a placeholder
    assert_eq!(b.fidelity("VisuFbElemSimple"), Fidelity::Exact);
    let ph = b.fidelity("WebBrowser_VisuElemsWinControls");
    assert_ne!(ph, Fidelity::Exact);
    assert!(ph.note().is_some_and(|n| n.contains("CODESYS")));
    // the toolbox badge carries the note for screen readers
    assert!(
        h.query_by_label("Alarm Table: placeholder in VisuSYS")
            .is_some()
    );
    h.state_mut().toolbox.category = 1;
    h.run_steps(3);
    assert!(h.query_by_label("Slider: drawn approximately").is_some());
    h.state_mut().toolbox.category = 0;
    h.run_steps(3);
    assert!(
        h.query_by_label_contains(": drawn approximately").is_none(),
        "basic shapes are exact"
    );
}
