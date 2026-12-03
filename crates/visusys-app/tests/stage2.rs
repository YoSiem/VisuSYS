//! Stage-2 flows: Frame Selection, Pack into Grid / Tidy Up, anchors,
//! Send Page, Open Pages from CODESYS project, gradient editor, image
//! picker, submenus, the welcome panel and the "Show" action of the check
//! toast (egui_kittest, 1920×1080). Files go to temp folders only.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use visusys_app::app::{AppState, StartOptions};
use visusys_app::commands::Cmd;
use visusys_app::dialogs::Then;
use visusys_app::messages::{ToastAction, ToastKind};
use visusys_model::{ElemId, PageId, PropValue, geometry, ids};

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

fn run(h: &mut Harness<'static, AppState>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().run(cmd, &ctx);
    h.run_steps(4);
}

fn insert(h: &mut Harness<'static, AppState>, key: &str, at: (i32, i32)) -> ElemId {
    let pid = page(h);
    let id =
        visusys_app::canvas::insert_template(h.state_mut(), pid, key, at, None).expect("inserted");
    h.run_steps(2);
    id
}

fn frame(h: &Harness<'static, AppState>, id: ElemId) -> (i32, i32, i32, i32) {
    let p = h.state().project.as_ref().unwrap();
    let f = p.doc.page(page(h)).unwrap().absolute_frame(id).unwrap();
    (f.x, f.y, f.w, f.h)
}

fn undo(h: &mut Harness<'static, AppState>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(4);
}

fn page_names(h: &Harness<'static, AppState>) -> Vec<String> {
    let p = h.state().project.as_ref().unwrap();
    p.doc
        .pages()
        .iter()
        .map(|pg| pg.name().to_string())
        .collect()
}

#[test]
fn frame_selection_adds_orders_and_writes_references_in_one_step() {
    let mut h = demo();
    let fr = insert(&mut h, "Basis/Frame", (420, 300));
    h.state_mut().set_selection(vec![fr]);
    h.run_steps(2);
    run(&mut h, Cmd::FrameSelection);
    assert!(h.state().tools.frames.is_some(), "dialog open");
    assert!(
        h.query_by_label("Visualization AHU1_Supply").is_none(),
        "the frame's own page is not offered"
    );
    h.get_by_label("Visualization AHU1_Exhaust").click();
    h.run_steps(2);
    h.get_by_label("Add  →").click();
    h.run_steps(2);
    let d = h.state().tools.frames.as_ref().unwrap();
    assert_eq!(d.refs.len(), 1);
    h.get_by_label("Frame Selection: OK").click();
    h.run_steps(4);
    assert!(h.state().tools.frames.is_none(), "closed");
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(fr).unwrap();
    let refs = visusys_model::frames::frame_references(e);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].visu_name, "AHU1_Exhaust");
    assert_eq!(p.doc.undo_label(), Some("Frame references"));
    undo(&mut h);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(fr).unwrap();
    assert!(
        visusys_model::frames::frame_references(e).is_empty(),
        "one undo step"
    );
}

#[test]
fn frame_selection_cancel_keeps_the_references() {
    let mut h = demo();
    let fr = insert(&mut h, "Basis/Frame", (420, 300));
    h.state_mut().set_selection(vec![fr]);
    h.run_steps(2);
    run(&mut h, Cmd::FrameSelection);
    h.get_by_label("Visualization AHU1_Exhaust").click();
    h.run_steps(2);
    h.get_by_label("Add  →").click();
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().tools.frames.is_none());
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(fr).unwrap();
    assert!(visusys_model::frames::frame_references(e).is_empty());
}

#[test]
fn pack_into_grid_arranges_the_selection_as_one_step() {
    let mut h = demo();
    // reading order a b / c d; scattered positions
    let a = insert(&mut h, "Basis/Rechteck", (300, 300));
    let b = insert(&mut h, "Basis/Rechteck", (520, 310));
    let c = insert(&mut h, "Basis/Rechteck", (310, 440));
    let d = insert(&mut h, "Basis/Rechteck", (600, 450));
    h.state_mut().set_selection(vec![a, b, c, d]);
    h.run_steps(2);
    run(&mut h, Cmd::PackGrid);
    let w = &h.state().tools.arrange;
    assert_eq!((w.rows, w.cols), (2, 2), "square default");
    h.get_by_label("Pack into Grid: Apply").click();
    h.run_steps(4);
    assert!(h.state().tools.arrange.open.is_none(), "closed after apply");
    let fa = frame(&h, a);
    let fb = frame(&h, b);
    let fc = frame(&h, c);
    assert_eq!(fa.1, fb.1, "first row shares the top edge");
    assert_eq!(fb.0, fa.0 + fa.2 + 8, "8 px gap");
    assert_eq!(fc.0, fa.0, "second row starts in the first column");
    assert_eq!(fc.1, fa.1 + fa.3 + 8);
    undo(&mut h);
    assert_eq!(frame(&h, b).0, 520, "one undo step");
}

#[test]
fn tidy_up_snaps_positions_to_the_grid() {
    let mut h = demo();
    let a = insert(&mut h, "Basis/Rechteck", (303, 297));
    h.state_mut().set_selection(vec![a]);
    h.run_steps(2);
    run(&mut h, Cmd::Tidy);
    h.state_mut().tools.arrange.grid = 10;
    h.run_steps(2);
    h.get_by_label("Tidy Up: Apply").click();
    h.run_steps(4);
    let f = frame(&h, a);
    assert_eq!((f.0, f.1), (300, 300));
}

#[test]
fn anchors_are_written_and_shown_in_properties() {
    let mut h = demo();
    let a = insert(&mut h, "Basis/Rechteck", (300, 300));
    h.state_mut().set_selection(vec![a]);
    h.run_steps(2);
    run(&mut h, Cmd::AnchorRight);
    {
        let p = h.state().project.as_ref().unwrap();
        let e = p.doc.page(page(&h)).unwrap().element(a).unwrap();
        let an = visusys_edit::responsive::detect(e).expect("anchor");
        assert_eq!(an.h, visusys_edit::responsive::HAnchor::Right);
    }
    h.run_steps(3);
    assert!(
        h.query_by_label_contains("Anchored right").is_some(),
        "properties show the anchor"
    );
    // the same anchor again is a no-op with a reason, not a new step
    let before = h
        .state()
        .project
        .as_ref()
        .unwrap()
        .doc
        .undo_label()
        .map(str::to_string);
    run(&mut h, Cmd::AnchorRight);
    assert_eq!(
        h.state()
            .project
            .as_ref()
            .unwrap()
            .doc
            .undo_label()
            .map(str::to_string),
        before
    );
    run(&mut h, Cmd::ClearAnchors);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(a).unwrap();
    assert!(visusys_edit::responsive::detect(e).is_none_or(|x| x == Default::default()));
}

#[test]
fn send_page_writes_an_export_into_the_private_outbox() {
    let mut h = demo();
    let out = visusys_app::tools::arrange::outbox(h.state()).unwrap();
    assert!(
        out.starts_with(&h.state().paths.data),
        "never the real user outbox in tests"
    );
    let file = out.join("AHU1_Supply.export");
    let _ = std::fs::remove_file(&file);
    run(&mut h, Cmd::SendPageToCodesys);
    assert!(file.exists(), "{}", file.display());
    let t = h.state().toasts.last().unwrap();
    assert_eq!(t.kind, ToastKind::Success);
    assert!(t.body.contains("Import Page from VisuSYS"));
    // the export opens again with that page
    let p = visusys_app::docio::open(&file, h.state().schema.clone()).unwrap();
    assert!(p.doc.page_by_name("AHU1_Supply").is_some());
}

fn handover(dir: &std::path::Path, h: &Harness<'static, AppState>) -> std::path::PathBuf {
    let p = h.state().project.as_ref().unwrap();
    let pages: Vec<PageId> = ["AHU1_Exhaust", "dlgLogin"]
        .iter()
        .map(|n| p.doc.page_by_name(n).unwrap().id())
        .collect();
    let path = dir.join("Plant_handover.export");
    visusys_app::docio::export(&p.doc, &pages, &path).unwrap();
    path
}

#[test]
fn open_pages_from_codesys_project_adds_missing_pages_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = demo();
    let export = handover(dir.path(), &h);
    // a fresh project started from CODESYS
    h.state_mut().continue_with(Then::New);
    h.run_steps(3);
    assert!(
        h.state().availability(Cmd::OpenCodesysPages).is_err(),
        "only available when started from CODESYS"
    );
    h.state_mut().ide_handover = Some(("C:/Plants/Plant.project".into(), Some(export)));
    run(&mut h, Cmd::OpenCodesysPages);
    let names = page_names(&h);
    assert!(names.iter().any(|n| n == "AHU1_Exhaust"), "{names:?}");
    assert!(names.iter().any(|n| n == "dlgLogin"), "{names:?}");
    let n = names.len();
    // a second run adds nothing
    run(&mut h, Cmd::OpenCodesysPages);
    assert_eq!(page_names(&h).len(), n);
    assert!(
        h.state().status.contains("already open"),
        "{}",
        h.state().status
    );
    // the pages keep usage, interface and elements
    let p = h.state().project.as_ref().unwrap();
    let dlg = p.doc.page_by_name("dlgLogin").unwrap();
    assert_eq!(dlg.usage_type(), visusys_model::UsageType::Dialog);
    assert!(p.doc.page_by_name("AHU1_Exhaust").unwrap().len() > 3);
    undo(&mut h);
    assert!(
        !page_names(&h).iter().any(|n| n == "AHU1_Exhaust"),
        "one undo step"
    );
}

#[test]
fn started_from_codesys_reopens_the_saved_project_and_offers_new_pages() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = demo();
    let export = handover(dir.path(), &h);
    // the user's VisuSYS project for that CODESYS project lacks the pages
    let saved = dir.path().join("Plant.visusys");
    {
        let s = h.state_mut();
        let p = s.project.as_mut().unwrap();
        for n in ["AHU1_Exhaust", "dlgLogin"] {
            let id = p.doc.page_by_name(n).unwrap().id();
            p.doc.remove_page(id).unwrap();
        }
        visusys_app::docio::save(p, &saved).unwrap();
    }
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.codesys_projects.insert(
        "C:/Plants/Plant.project".into(),
        saved.to_string_lossy().into_owned(),
    );
    let q = s.start_from_codesys("C:/Plants/Plant.project", Some(export));
    assert_eq!(q.as_deref(), Some(saved.as_path()));
    let mut h = build(s);
    h.run_steps(4);
    assert!(page_names(&h).iter().all(|n| n != "AHU1_Exhaust"));
    let t = h.state().toasts.last().unwrap();
    assert_eq!(
        t.action.as_ref().map(|a| a.1),
        Some(ToastAction::OpenCodesysPages)
    );
    h.get_by_label("Add CODESYS pages").click();
    h.run_steps(4);
    assert!(page_names(&h).iter().any(|n| n == "AHU1_Exhaust"));
}

#[test]
fn started_from_codesys_without_a_saved_project_opens_the_export() {
    let dir = tempfile::tempdir().unwrap();
    let h = demo();
    let export = handover(dir.path(), &h);
    let mut s = AppState::new(StartOptions::for_tests());
    let q = s.start_from_codesys("C:/Plants/Other.project", Some(export.clone()));
    assert_eq!(q, Some(export));
    let mut s2 = AppState::new(StartOptions::for_tests());
    assert!(
        s2.start_from_codesys("C:/Plants/Other.project", None)
            .is_none()
    );
    assert!(
        s2.messages
            .items
            .iter()
            .any(|m| m.text.contains("No visualization export"))
    );
}

#[test]
fn saving_remembers_the_project_for_the_codesys_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut o = StartOptions::for_tests();
    let target = dir.path().join("Mine.visusys");
    o.dialogs = Box::new(visusys_app::app::ScriptedDialogs {
        save: vec![target.clone()],
        ..Default::default()
    });
    let mut s = AppState::new(o);
    s.continue_with(Then::Demo);
    s.ide_handover = Some(("C:/Plants/Plant.project".into(), None));
    assert!(s.save(true));
    assert_eq!(
        s.settings
            .codesys_projects
            .get("C:/Plants/Plant.project")
            .map(String::as_str),
        Some(target.to_string_lossy().as_ref())
    );
}

#[test]
fn gradient_editor_changes_the_angle_as_one_undo_step() {
    let mut h = demo();
    let a = insert(&mut h, "Basis/Rechteck", (300, 300));
    {
        let pid = page(&h);
        let s = h.state_mut();
        let p = s.project.as_mut().unwrap();
        let r = visusys_app::edit::set_property(
            &mut p.doc,
            pid,
            &[a],
            ids::USE_GRADIENT,
            &PropValue::Bool(true),
            "test",
            None,
        )
        .unwrap();
        s.changed(&r);
    }
    h.state_mut().set_selection(vec![a]);
    h.state_mut().props.search = "gradient".into();
    h.run_steps(4);
    let label = {
        let n = h
            .query_by_label_contains("Edit Gradient")
            .or_else(|| h.query_by_label_contains("Edit gradient"));
        n.expect("gradient row")
            .accesskit_node()
            .label()
            .unwrap()
            .to_string()
    };
    h.get_by_label(&label).click();
    h.run_steps(3);
    let angle = h.get_by_label("Gradient angle");
    angle.focus();
    h.run_steps(1);
    h.get_by_label("Gradient angle").type_text("45");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let g = {
        let p = h.state().project.as_ref().unwrap();
        let e = p.doc.page(page(&h)).unwrap().element(a).unwrap();
        visusys_model::props::get(&h.state().schema.repository, e, ids::GRADIENT)
    };
    match g {
        PropValue::Gradient(g) => assert_eq!(g.angle, 45),
        other => panic!("{other:?}"),
    }
    // close the popup and undo once
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    undo(&mut h);
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(a).unwrap();
    let g = visusys_model::props::get(&h.state().schema.repository, e, ids::GRADIENT);
    assert!(
        !matches!(g, PropValue::Gradient(ref g) if g.angle == 45),
        "{g:?}"
    );
}

#[test]
fn image_picker_lists_ids_and_opens_the_mapping() {
    let mut h = demo();
    let a = insert(&mut h, "Basis/Bild", (300, 300));
    h.state_mut().set_selection(vec![a]);
    h.state_mut().props.search = "id".into();
    h.run_steps(4);
    let label = h
        .query_by_label_contains("Pick ")
        .expect("image picker")
        .accesskit_node()
        .label()
        .unwrap()
        .to_string();
    h.get_by_label(&label).click();
    h.run_steps(3);
    h.get_by_label("Map images to files…").click();
    h.run_steps(4);
    assert!(
        h.state().tools.settings.images.is_some(),
        "image pool mapping opened"
    );
}

/// Clicks a menu-bar menu (the top-most node with that label).
fn menu(h: &mut Harness<'static, AppState>, name: &str) {
    let r = h
        .get_all_by_label(name)
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    let at = r.center();
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
}

#[test]
fn visualization_submenus_open_and_run_commands() {
    let mut h = demo();
    let a = insert(&mut h, "Basis/Rechteck", (300, 300));
    let b = insert(&mut h, "Basis/Rechteck", (500, 360));
    h.state_mut().set_selection(vec![a, b]);
    h.run_steps(2);
    menu(&mut h, "Visualization");
    h.get_by_label("Alignment").hover();
    h.run_steps(3);
    h.get_by_label("Pack into Grid…").click();
    h.run_steps(3);
    assert_eq!(
        h.state().tools.arrange.open,
        Some(visusys_app::tools::arrange::ArrangeKind::PackGrid)
    );
    // submenu labels are indented like the items (icon column)
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    menu(&mut h, "Visualization");
    let sub = h.get_by_label("Anchors").rect();
    let item = h.get_by_label("Frame Selection…").rect();
    assert!((sub.left() - item.left()).abs() < 1.0, "same left edge");
}

#[test]
fn welcome_panel_shows_workflows_and_can_be_dismissed() {
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.welcome_dismissed = false;
    let mut h = build(s);
    for w in [
        "Copy and paste",
        "Toolbar button and variables",
        "Whole pages",
    ] {
        assert!(h.query_by_label(&format!("Workflow: {w}")).is_some(), "{w}");
    }
    h.get_by_label("CODESYS Integration…").click();
    h.run_steps(3);
    assert!(
        h.state().tools.settings.integration.is_some(),
        "integration dialog"
    );
    h.state_mut().tools.settings.integration = None;
    h.run_steps(2);
    h.get_by_label("Don't show again").click();
    h.run_steps(3);
    assert!(h.state().settings.welcome_dismissed);
    assert!(h.query_by_label("Workflow: Copy and paste").is_none());
    assert!(
        h.query_by_label("Import CODESYS Export…").is_some(),
        "empty-state links remain"
    );
}

#[test]
fn welcome_new_project_and_demo_buttons_work() {
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.welcome_dismissed = false;
    let mut h = build(s);
    h.get_by_label("Open Demo").click();
    h.run_steps(4);
    assert!(h.state().project.is_some());
    let mut s = AppState::new(StartOptions::for_tests());
    s.settings.welcome_dismissed = false;
    let mut h = build(s);
    h.get_by_label("Create New Project").click();
    h.run_steps(4);
    assert!(h.state().project.is_some());
}

#[test]
fn check_toast_show_action_opens_messages_and_runs_checks() {
    let mut h = demo();
    h.state_mut().toast(
        ToastKind::Warning,
        "Copied 1 element — checks found 1 warning",
        "",
        Some(("Show".into(), ToastAction::ShowChecks)),
    );
    h.run_steps(2);
    h.get_by_label("Show").click();
    h.run_steps(6);
    assert!(
        h.state()
            .panel_visible(visusys_app::shell::dock::Tab::Messages)
    );
    assert!(h.state().checks.last.is_some() || h.state().checks.busy());
}

#[test]
fn geometry_helper_is_consistent() {
    // the insert helper places the frame's top-left at the point
    let mut h = demo();
    let a = insert(&mut h, "Basis/Rechteck", (310, 320));
    let p = h.state().project.as_ref().unwrap();
    let e = p.doc.page(page(&h)).unwrap().element(a).unwrap();
    let f = geometry::frame(e);
    assert_eq!((f.x, f.y), (310, 320));
}

#[test]
fn comfortable_density_widens_the_spacing() {
    let mut h = demo();
    let compact = h.ctx.global_style().spacing.item_spacing;
    h.state_mut().settings.ui_density = "comfortable".into();
    h.run_steps(3);
    let comfy = h.ctx.global_style().spacing.item_spacing;
    assert!(
        comfy.y > compact.y && comfy.x > compact.x,
        "{compact:?} -> {comfy:?}"
    );
    h.state_mut().settings.ui_density = "compact".into();
    h.run_steps(3);
    assert_eq!(h.ctx.global_style().spacing.item_spacing, compact);
}
