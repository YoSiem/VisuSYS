//! Headless UI tests (egui_kittest): the app state hosted at 1920×1080 and
//! 1280×800, scripted interaction for the core flows, snapshot images of the
//! main states in `tests/snapshots/`.
//!
//! The Windows clipboard is used only by `real_clipboard_roundtrip` and can
//! be skipped with `VISUSYS_SKIP_CLIPBOARD_TESTS=1`; it saves and restores
//! the user's clipboard. All other tests use the in-memory clipboard.

use std::path::PathBuf;

use egui::{Key, Modifiers, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, ScriptedDialogs, StartOptions};
use visusys_app::clip::MemoryClipboard;
use visusys_app::commands::Cmd;
use visusys_app::dialogs::Then;
use visusys_model::panel::RowValue;
use visusys_model::{ElemId, PageId, ids};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn state_with(clip: MemoryClipboard, dialogs: ScriptedDialogs) -> AppState {
    let mut o = StartOptions::for_tests();
    o.clipboard = Box::new(clip);
    o.dialogs = Box::new(dialogs);
    let mut s = AppState::new(o);
    // background checks finish at wall-clock dependent times; the snapshots
    // and flows here do not need them (tests/checks.rs covers them)
    s.settings.lint_auto = false;
    s
}

fn harness(state: AppState, size: Vec2) -> Harness<'static, AppState> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .allow_missing_glyphs()
        // egui_dock's dock splitters carry no accessible name (third-party);
        // every VisuSYS widget is labelled (checked manually with this on).
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), state);
    settle(&mut h);
    h
}

fn settle(h: &mut Harness<'static, AppState>) {
    h.run_steps(6);
}

fn demo(size: Vec2) -> Harness<'static, AppState> {
    let mut s = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    s.continue_with(Then::Demo);
    harness(s, size)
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

fn frame(h: &Harness<'static, AppState>, id: ElemId) -> visusys_model::Rect {
    let p = h.state().project.as_ref().expect("project");
    p.doc
        .page(page(h))
        .and_then(|pg| pg.absolute_frame(id))
        .expect("frame")
}

/// Screen position of a page point on the active canvas.
fn screen(h: &Harness<'static, AppState>, x: f32, y: f32) -> Pos2 {
    let r = h.state().canvas.last_canvas_rect.expect("canvas shown");
    let p = h.state().project.as_ref().expect("project");
    let v = p.views.get(&page(h)).expect("view");
    r.min + v.offset + vec2(x, y) * v.zoom
}

// ------------------------------------------------------------------ snapshots

/// Snapshot with the clock-dependent right part of the status bar masked
/// (variables "imported HH:MM", last-check timing).
fn snap(h: &mut Harness<'static, AppState>, name: &str) {
    let r = h.state().screen;
    h.mask(egui::Rect::from_min_max(
        pos2(r.right() - 640.0, r.bottom() - 24.0),
        r.max,
    ));
    h.snapshot(name);
}

#[test]
fn snapshot_empty_app() {
    let mut h = harness(
        state_with(MemoryClipboard::default(), ScriptedDialogs::default()),
        vec2(1920.0, 1080.0),
    );
    snap(&mut h, "empty_app");
}

#[test]
fn snapshot_page_with_selection_1920() {
    let mut h = demo(vec2(1920.0, 1080.0));
    snap(&mut h, "page_selection_1920x1080");
}

#[test]
fn snapshot_page_with_selection_1280() {
    let mut h = demo(vec2(1280.0, 800.0));
    snap(&mut h, "page_selection_1280x800");
}

#[test]
fn snapshot_properties_of_a_button() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnStartPump");
    h.state_mut().set_selection(vec![b]);
    settle(&mut h);
    snap(&mut h, "properties_button");
}

#[test]
fn snapshot_toolbox_categories() {
    let mut h = demo(vec2(1920.0, 1080.0));
    h.get_by_label("Common Controls").click();
    settle(&mut h);
    assert_eq!(h.state().toolbox.category, 1);
    snap(&mut h, "toolbox_common_controls");
}

#[test]
fn snapshot_dark_theme() {
    let mut h = demo(vec2(1920.0, 1080.0));
    h.state_mut().settings.theme = visusys_app::theme::ThemePref::Dark;
    settle(&mut h);
    snap(&mut h, "dark_theme");
}

// ------------------------------------------------------------------ flows

#[test]
fn place_rectangle_from_toolbox() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let before = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    h.get_by_label("Toolbox Rectangle").click();
    settle(&mut h);
    assert!(matches!(
        h.state().canvas.tool.0,
        visusys_app::canvas::Tool::Create(_)
    ));
    let at = screen(&h, 600.0, 380.0);
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.drop_at(at);
    settle(&mut h);
    let st = h.state();
    let pg = st.project.as_ref().unwrap().doc.page(page(&h)).unwrap();
    assert_eq!(pg.len(), before + 1, "one element inserted");
    let sel = st.selection();
    assert_eq!(sel.len(), 1);
    let e = pg.element(sel[0]).unwrap();
    assert_eq!(e.type_name(), "VisuFbElemSimple");
    let f = pg.absolute_frame(sel[0]).unwrap();
    assert_eq!((f.x, f.y), (600, 380), "placed at the click (grid 10)");
    let name = e.identifier().to_string();
    // the element list shows it, the properties show its type
    h.state_mut()
        .execute(Cmd::ElementList, &egui::Context::default());
    settle(&mut h);
    assert!(
        h.query_by_label("Element rectHeader").is_some(),
        "element list rows"
    );
    assert!(name.starts_with("GenElemInst_"), "{name}");
    assert!(
        h.query_by_label("Element name").is_some(),
        "properties grid"
    );
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.undo_label(),
        Some("Insert")
    );
}

#[test]
fn drag_from_toolbox_onto_canvas() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let before = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    let tile = h.get_by_label("Toolbox Ellipse").rect().center();
    let target = screen(&h, 900.0, 100.0);
    h.drag_at(tile);
    for k in 1..=10 {
        h.hover_at(tile + (target - tile) * (k as f32 / 10.0));
        h.run_steps(1);
    }
    h.drop_at(target);
    settle(&mut h);
    let pg_len = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    assert_eq!(pg_len, before + 1);
}

#[test]
fn edit_x_in_properties_moves_and_undo_restores() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![b]);
    settle(&mut h);
    let x0 = frame(&h, b).x;
    let field = h.get_by_label("X");
    field.click();
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("X").type_text("120+16");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(frame(&h, b).x, 136, "arithmetic applied");
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.undo_label(),
        Some("Set X")
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(frame(&h, b).x, x0, "undo restores");
}

#[test]
fn relative_number_input_on_mixed_selection() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let ids = h.state().selection();
    assert_eq!(ids.len(), 3);
    let before: Vec<i32> = ids.iter().map(|&i| frame(&h, i).x).collect();
    h.get_by_label("X").click();
    settle(&mut h);
    h.get_by_label("X").type_text("+10");
    h.key_press(Key::Enter);
    settle(&mut h);
    let after: Vec<i32> = ids.iter().map(|&i| frame(&h, i).x).collect();
    assert_eq!(after, before.iter().map(|x| x + 10).collect::<Vec<_>>());
    // one undo step for all three
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    let undone: Vec<i32> = ids.iter().map(|&i| frame(&h, i).x).collect();
    assert_eq!(undone, before);
}

#[test]
fn three_elements_show_mixed_values() {
    let h = demo(vec2(1920.0, 1080.0));
    let st = h.state();
    let sel = st.selection();
    assert_eq!(sel.len(), 3);
    let doc = &st.project.as_ref().unwrap().doc;
    let rows = visusys_app::panels::properties::model_rows(doc, page(&h), &sel, "en");
    let find = |id: u32| rows.iter().find_map(|r| r.find(id)).cloned();
    let x = find(ids::X).expect("X row");
    assert_eq!(x.value, RowValue::Mixed, "X differs");
    let y = find(ids::Y).expect("Y row");
    assert!(matches!(y.value, RowValue::Value(_)), "Y equal");
    assert!(h.query_by_label("X").is_some(), "the X editor is shown");
}

#[test]
fn copy_puts_the_selection_on_the_clipboard() {
    let clip = MemoryClipboard::default();
    let mut s = state_with(clip.clone(), ScriptedDialogs::default());
    s.continue_with(Then::Demo);
    let mut h = harness(s, vec2(1920.0, 1080.0));
    let sel = h.state().selection();
    h.get_by_label("Copy for CODESYS").click();
    settle(&mut h);
    let bytes = clip
        .0
        .lock()
        .unwrap()
        .codesys
        .clone()
        .expect("payload written");
    let elems = visusys_model::clipboard::payload_to_elements(&bytes).expect("decodes");
    assert_eq!(elems.len(), 3);
    let pg_frames: Vec<_> = sel.iter().map(|&i| frame(&h, i)).collect();
    let mut got: Vec<_> = elems.iter().map(visusys_model::geometry::frame).collect();
    let mut want = pg_frames;
    got.sort_by_key(|r| (r.x, r.y));
    want.sort_by_key(|r| (r.x, r.y));
    assert_eq!(got, want, "same geometry");
    assert!(elems.iter().all(|e| e.type_name() == "VisuFbElemButton"));
    assert!(
        h.state()
            .toasts
            .iter()
            .any(|t| t.title == "Copied 3 elements for CODESYS")
    );
    assert!(
        h.state()
            .messages
            .items
            .iter()
            .any(|m| m.text.contains("copied for CODESYS"))
    );
    // plain Ctrl+C on the canvas does the same
    clip.0.lock().unwrap().codesys = None;
    h.key_press_modifiers(Modifiers::COMMAND, Key::C);
    settle(&mut h);
    assert!(
        clip.0.lock().unwrap().codesys.is_some(),
        "Ctrl+C copies for CODESYS"
    );
}

#[test]
fn paste_cascades_and_lights_up() {
    let clip = MemoryClipboard::default();
    let mut s = state_with(clip.clone(), ScriptedDialogs::default());
    s.continue_with(Then::Demo);
    let mut h = harness(s, vec2(1920.0, 1080.0));
    h.state_mut()
        .run(Cmd::CopyForCodesys, &egui::Context::default());
    settle(&mut h);
    assert!(h.state().clip_has_codesys, "paste button lit");
    h.hover_at(pos2(10.0, 1000.0)); // pointer off the canvas → centre of the view
    settle(&mut h);
    h.state_mut()
        .run(Cmd::PasteFromCodesys, &egui::Context::default());
    let first: Vec<_> = h
        .state()
        .selection()
        .iter()
        .map(|&i| frame(&h, i))
        .collect();
    h.state_mut()
        .run(Cmd::PasteFromCodesys, &egui::Context::default());
    let second: Vec<_> = h
        .state()
        .selection()
        .iter()
        .map(|&i| frame(&h, i))
        .collect();
    assert_eq!(first.len(), 3);
    assert_eq!(second[0].x - first[0].x, 10, "cascade offset");
    assert_eq!(second[0].y - first[0].y, 10);
    // paste in place keeps the coordinates of the copy
    h.state_mut()
        .run(Cmd::PasteInPlace, &egui::Context::default());
    let inplace: Vec<i32> = h
        .state()
        .selection()
        .iter()
        .map(|&i| frame(&h, i).x)
        .collect();
    assert!(inplace.contains(&20));
}

#[test]
fn busy_clipboard_is_reported_with_retry() {
    let clip = MemoryClipboard::default();
    clip.0.lock().unwrap().busy_writes = 1;
    let mut s = state_with(clip.clone(), ScriptedDialogs::default());
    s.continue_with(Then::Demo);
    let mut h = harness(s, vec2(1920.0, 1080.0));
    h.state_mut()
        .run(Cmd::CopyForCodesys, &egui::Context::default());
    settle(&mut h);
    assert!(
        h.state()
            .toasts
            .iter()
            .any(|t| t.title == "Clipboard copy failed")
    );
    h.get_by_label("Retry").click();
    settle(&mut h);
    assert!(clip.0.lock().unwrap().codesys.is_some(), "retry succeeded");
}

#[test]
fn move_by_dragging_is_one_undo_step() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![b]);
    settle(&mut h);
    let f0 = frame(&h, b);
    let start = screen(&h, f0.x as f32 + 40.0, f0.y as f32 + 20.0);
    h.hover_at(start);
    h.run_steps(1);
    h.drag_at(start);
    for k in 1..=8 {
        h.hover_at(start + vec2(37.0, 53.0) * (k as f32 / 8.0));
        h.run_steps(1);
    }
    h.drop_at(start + vec2(37.0, 53.0));
    settle(&mut h);
    let f1 = frame(&h, b);
    assert_ne!((f1.x, f1.y), (f0.x, f0.y), "moved");
    assert!(
        (f1.y - f0.y - 53).abs() <= 6,
        "moved by the drag (± snapping)"
    );
    let label = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .undo_label()
        .map(str::to_string);
    assert_eq!(label.as_deref(), Some("Move btnReset"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    settle(&mut h);
    assert_eq!(frame(&h, b), f0);
}

#[test]
fn arrow_keys_nudge_and_shift_moves_ten() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnStopPump");
    h.state_mut().set_selection(vec![b]);
    settle(&mut h);
    let f0 = frame(&h, b);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    settle(&mut h);
    let f1 = frame(&h, b);
    assert_eq!((f1.x - f0.x, f1.y - f0.y), (2, 10));
}

#[test]
fn arrange_commands_use_visusys_edit() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let ids = h.state().selection();
    let ctx = egui::Context::default();
    // all on one row: align top is a no-op with a reason
    let why = h.state().availability(Cmd::AlignTop).unwrap_err();
    assert!(why.contains("Nothing to do"), "{why}");
    h.state_mut().run(Cmd::AlignBottom, &ctx);
    // move one up, then align top to the primary element
    let b = by_name(&h, "btnReset");
    let p = page(&h);
    let proj = h.state_mut().project.as_mut().unwrap();
    visusys_app::edit::move_by(&mut proj.doc, p, &[b], 0, 30, None).unwrap();
    h.state_mut().changed_all();
    h.state_mut().set_selection(ids.clone());
    h.state_mut().run(Cmd::AlignTop, &ctx);
    let ys: Vec<i32> = ids.iter().map(|&i| frame(&h, i).y).collect();
    assert!(ys.iter().all(|&y| y == ys[0]), "{ys:?}");
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.undo_label(),
        Some("Align top")
    );
}

#[test]
fn open_fixture_export_lists_pages() {
    let mut s = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    assert!(s.open_path(&fixtures().join("visu_page.export")));
    let mut h = harness(s, vec2(1920.0, 1080.0));
    let names: Vec<String> = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .pages()
        .iter()
        .map(|p| p.name().to_string())
        .collect();
    assert!(!names.is_empty());
    for n in &names {
        assert!(
            h.query_by_label(&format!("Page {n}")).is_some(),
            "tree lists {n}"
        );
    }
    settle(&mut h);
}

#[test]
fn export_then_reopen_lists_all_demo_pages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plant.export");
    let mut s = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    s.continue_with(Then::Demo);
    let ids: Vec<PageId> = s
        .project
        .as_ref()
        .unwrap()
        .doc
        .pages()
        .iter()
        .map(|p| p.id())
        .collect();
    visusys_app::dialogs::run_export(&mut s, &ids, &path, false);
    assert!(path.exists());
    let mut s2 = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    assert!(s2.open_path(&path));
    let h = harness(s2, vec2(1920.0, 1080.0));
    for n in ["Overview", "AHU1_Supply", "Alarms", "dlgLogin"] {
        assert!(h.query_by_label(&format!("Page {n}")).is_some(), "{n}");
    }
}

#[test]
fn save_and_load_visusys_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("AHU_Plant.visusys");
    let dialogs = ScriptedDialogs {
        open: Vec::new(),
        save: vec![path.clone()],
    };
    let mut s = state_with(MemoryClipboard::default(), dialogs);
    s.continue_with(Then::Demo);
    let mut h = harness(s, vec2(1920.0, 1080.0));
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut h);
    assert!(path.exists(), "saved via Ctrl+S → Save As dialog");
    assert!(!h.state().project.as_ref().unwrap().is_dirty());
    let original = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .to_project_json()
        .unwrap();
    let mut s2 = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    assert!(s2.open_path(&path));
    let reloaded = s2.project.as_ref().unwrap().doc.to_project_json().unwrap();
    assert_eq!(original, reloaded, "identical project JSON");
    assert_eq!(s2.settings.recent.first().map(PathBuf::from), Some(path));
}

#[test]
fn every_available_command_runs_without_panic() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let ctx = egui::Context::default();
    for &c in Cmd::ALL {
        if matches!(
            c,
            Cmd::Exit
                | Cmd::CloseProject
                | Cmd::NewProject
                | Cmd::OpenDemo
                | Cmd::OpenProject
                | Cmd::ImportExport
        ) {
            continue;
        }
        match h.state().availability(c) {
            Ok(()) => {
                h.state_mut().execute(c, &ctx);
                h.state_mut().modal = None;
                h.state_mut().palette = None;
                h.run_steps(2);
            }
            Err(why) => assert!(!why.is_empty(), "{c:?} needs a disabled reason"),
        }
    }
    // and with nothing open
    let mut h = harness(
        state_with(MemoryClipboard::default(), ScriptedDialogs::default()),
        vec2(1280.0, 800.0),
    );
    for &c in Cmd::ALL {
        if let Err(why) = h.state().availability(c) {
            assert!(!why.is_empty(), "{c:?}");
        }
    }
    h.state_mut().run(Cmd::About, &ctx);
    h.run_steps(2);
}

#[test]
fn group_ungroup_and_enter_group() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let ctx = egui::Context::default();
    let n0 = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .roots()
        .len();
    h.state_mut().run(Cmd::Group, &ctx);
    let g = h.state().selection()[0];
    let pg = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap();
    assert!(pg.element(g).unwrap().is_group());
    assert_eq!(pg.roots().len(), n0 - 2);
    h.state_mut().run(Cmd::EnterGroup, &ctx);
    assert_eq!(
        h.state().project.as_ref().unwrap().views[&page(&h)].entered,
        Some(g)
    );
    h.state_mut().run(Cmd::SelectParent, &ctx);
    h.state_mut().run(Cmd::Ungroup, &ctx);
    assert_eq!(h.state().selection().len(), 3);
    settle(&mut h);
}

#[test]
fn undo_menu_label_names_the_step() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnStartPump");
    h.state_mut().set_selection(vec![b]);
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.undo_label(),
        Some("Move btnStartPump")
    );
}

#[test]
fn real_clipboard_roundtrip() {
    if std::env::var_os("VISUSYS_SKIP_CLIPBOARD_TESTS").is_some() {
        eprintln!("skipped (VISUSYS_SKIP_CLIPBOARD_TESTS)");
        return;
    }
    use visusys_platform::clipboard as wc;
    let saved = wc::snapshot().ok();
    let mut o = StartOptions::for_tests();
    o.clipboard = Box::new(visusys_app::clip::WinClipboard);
    let mut s = AppState::new(o);
    s.continue_with(Then::Demo);
    let n = s.selection().len();
    let ok = s.copy_for_codesys();
    let read = wc::read_codesys_payload();
    if let Some(snap) = saved {
        let _ = wc::restore_snapshot(&snap, &wc::RestoreOptions::default());
    }
    assert!(ok, "copy succeeded");
    let bytes = read.expect("read").expect("payload present");
    let elems = visusys_model::clipboard::payload_to_elements(&bytes).expect("decode");
    assert_eq!(elems.len(), n);
}

// ------------------------------------------------------------------ mock comparison

/// Renders the state of the approved mock (`docs/design/preview/app-*.png`)
/// and writes `implementation-*.png` next to it (only with
/// `VISUSYS_WRITE_PREVIEWS=1`; compare the two by eye).
#[test]
fn implementation_vs_mock_previews() {
    if std::env::var_os("VISUSYS_WRITE_PREVIEWS").is_none() {
        return;
    }
    let preview = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/preview");
    for (w, h, dark) in [
        (1920.0, 1080.0, false),
        (1920.0, 1080.0, true),
        (1280.0, 800.0, false),
    ] {
        let clip = MemoryClipboard::default();
        let mut s = state_with(clip, ScriptedDialogs::default());
        s.continue_with(Then::Demo);
        if dark {
            s.settings.theme = visusys_app::theme::ThemePref::Dark;
        }
        let mut hs = harness(s, vec2(w, h));
        // tabs Overview | AHU1_Supply | Alarms, Supply active with the three buttons selected
        let pages: Vec<(String, PageId)> = hs
            .state()
            .project
            .as_ref()
            .unwrap()
            .doc
            .pages()
            .iter()
            .map(|p| (p.name().to_string(), p.id()))
            .collect();
        let id_of = |n: &str| pages.iter().find(|p| p.0 == n).map(|p| p.1).unwrap();
        let supply = id_of("AHU1_Supply");
        let sel = hs.state().selection();
        hs.state_mut()
            .execute(Cmd::CloseAllEditors, &egui::Context::default());
        hs.state_mut().open_page(id_of("Overview"));
        hs.state_mut().open_page(supply);
        hs.state_mut().open_page(id_of("Alarms"));
        hs.state_mut().open_page(supply);
        hs.state_mut().set_selection(sel);
        if w < 1600.0 {
            hs.state_mut().run(Cmd::ZoomOut, &egui::Context::default());
        }
        settle(&mut hs);
        hs.state_mut()
            .run(Cmd::CopyForCodesys, &egui::Context::default());
        // an unsaved change (the mock shows "AHU1_Supply*")
        hs.key_press(Key::ArrowLeft);
        hs.key_press(Key::ArrowRight);
        hs.hover_at(screen(&hs, 400.0, 300.0));
        settle(&mut hs);
        let img = hs.render().expect("render");
        img.save(preview.join(format!(
            "implementation-{}x{}-{}.png",
            w as u32,
            h as u32,
            if dark { "dark" } else { "light" }
        )))
        .expect("write implementation image");
    }
}

#[test]
fn dragging_500_elements_stays_interactive() {
    let mut s = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    s.continue_with(Then::New);
    let pid = s.active_page().unwrap();
    let tpl = visusys_model::TemplateStore::builtin()
        .get("Basis/Rechteck")
        .unwrap();
    let mut elems = Vec::new();
    for k in 0..500 {
        let mut e = tpl.element().unwrap();
        let (x, y) = ((k % 25) * 30, (k / 25) * 22);
        visusys_model::geometry::set_frame(&mut e, visusys_model::Rect::new(x, y, 26, 18));
        elems.push(e);
    }
    {
        let p = s.project.as_mut().unwrap();
        p.doc.resize_page(pid, 800, 480).unwrap();
        p.doc.insert_elements(pid, elems, None, None).unwrap();
    }
    s.changed_all();
    let mut h = harness(s, vec2(1920.0, 1080.0));
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    settle(&mut h);
    assert_eq!(h.state().selection().len(), 500);
    let start = screen(&h, 13.0, 9.0);
    h.hover_at(start);
    h.run_steps(1);
    h.drag_at(start);
    h.run_steps(1);
    let t0 = std::time::Instant::now();
    let n = 30;
    for k in 1..=n {
        h.hover_at(start + vec2(k as f32 * 3.0, k as f32 * 2.0));
        h.step();
    }
    let per = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
    h.drop_at(start + vec2(n as f32 * 3.0, n as f32 * 2.0));
    settle(&mut h);
    eprintln!("drag frame with 500 selected elements: {per:.1} ms");
    assert!(per < 100.0, "{per:.1} ms per frame");
    assert_eq!(
        h.state().project.as_ref().unwrap().doc.undo_label(),
        Some("Move 500 elements")
    );
}

#[test]
fn recovery_snapshot_is_offered_and_restored() {
    let dir = tempfile::tempdir().unwrap();
    let paths = visusys_app::settings::AppPaths::under(dir.path(), true);
    // session 1: a dirty demo project leaves a snapshot behind
    let mut s = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    s.paths = paths.clone();
    s.continue_with(Then::Demo);
    let b = s.selection()[0];
    let pid = s.active_page().unwrap();
    visusys_app::edit::move_by(&mut s.project.as_mut().unwrap().doc, pid, &[b], 5, 0, None)
        .unwrap();
    let snap = visusys_app::docio::write_recovery(
        &paths.recovery_dir(),
        "session-1",
        s.project.as_ref().unwrap(),
    )
    .unwrap();
    assert!(snap.exists());
    // session 2 finds it
    let files = visusys_app::docio::list_recovery(&paths.recovery_dir(), "session-2");
    assert_eq!(files, vec![snap.clone()]);
    let mut s2 = state_with(MemoryClipboard::default(), ScriptedDialogs::default());
    s2.paths = paths.clone();
    s2.modal = Some(visusys_app::dialogs::Modal::Recovery { files });
    let mut h = harness(s2, vec2(1280.0, 800.0));
    h.get_by_label("Restore").click();
    settle(&mut h);
    let p = h.state().project.as_ref().expect("restored");
    assert!(p.is_dirty(), "a recovered project is unsaved");
    assert!(p.path.is_none());
    assert!(p.doc.page_by_name("AHU1_Supply").is_some());
    assert!(!snap.exists(), "snapshot consumed");
}

#[test]
fn in_place_text_edit_with_f2() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![b]);
    settle(&mut h);
    h.key_press(Key::F2);
    settle(&mut h);
    assert!(h.state().canvas.text_edit.is_some(), "editor open");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Element text").type_text("Acknowledge");
    h.key_press(Key::Enter);
    settle(&mut h);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(b).unwrap();
    assert_eq!(visusys_model::access::text(e), Some("Acknowledge"));
    assert_eq!(p.doc.undo_label(), Some("Edit Text"));
}

#[test]
fn pen_tool_draws_a_polyline() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let n0 = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .page(page(&h))
        .unwrap()
        .len();
    h.state_mut().run(Cmd::ToolPen, &egui::Context::default());
    for (x, y) in [(600.0, 380.0), (700.0, 400.0), (760.0, 360.0)] {
        let p = screen(&h, x, y);
        h.hover_at(p);
        h.run_steps(1);
        h.drag_at(p);
        h.drop_at(p);
        h.run_steps(2);
    }
    h.key_press(Key::Enter);
    settle(&mut h);
    let st = h.state();
    let pg = st.project.as_ref().unwrap().doc.page(page(&h)).unwrap();
    assert_eq!(pg.len(), n0 + 1);
    let e = pg.element(st.selection()[0]).unwrap();
    assert_eq!(e.type_name(), "VisuFbElemPolygon");
    assert_eq!(visusys_model::access::points(e).len(), 3);
}

#[test]
fn input_configuration_dialog_writes_actions() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let b = by_name(&h, "btnStopPump");
    h.state_mut().set_selection(vec![b]);
    h.state_mut()
        .run(Cmd::InputConfiguration, &egui::Context::default());
    settle(&mut h);
    h.get_by_label("+ Toggle a variable").click();
    settle(&mut h);
    h.get_by_role_and_label(egui::Role::TextInput, "Variable")
        .click();
    settle(&mut h);
    h.get_by_role_and_label(egui::Role::TextInput, "Variable")
        .type_text("PLC_PRG.xPump");
    settle(&mut h);
    h.get_by_label("OK").click();
    settle(&mut h);
    assert!(h.state().modal.is_none(), "dialog closed with OK");
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(b).unwrap();
    let acts = visusys_model::access::input_actions(e);
    let all: Vec<_> = acts.iter().flat_map(|a| a.actions.iter()).collect();
    assert!(
        all.iter().any(|a| matches!(a, visusys_model::actions::InputAction::ToggleVariable { variable } if variable == "PLC_PRG.xPump")),
        "{acts:?}"
    );
}

#[test]
fn lock_and_hide_take_elements_out_of_reach() {
    let mut h = demo(vec2(1920.0, 1080.0));
    let ctx = egui::Context::default();
    let b = by_name(&h, "btnReset");
    h.state_mut().set_selection(vec![b]);
    h.state_mut().run(Cmd::ToggleLock, &ctx);
    settle(&mut h);
    let f = frame(&h, b);
    let at = screen(&h, f.x as f32 + 20.0, f.y as f32 + 20.0);
    h.drag_at(at);
    h.drop_at(at);
    settle(&mut h);
    assert!(
        !h.state().selection().contains(&b),
        "locked element is not picked"
    );
    h.state_mut().set_selection(vec![b]);
    h.state_mut().run(Cmd::ToggleHide, &ctx);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(b).unwrap();
    assert!(e.editor.locked && e.editor.hidden);
}
