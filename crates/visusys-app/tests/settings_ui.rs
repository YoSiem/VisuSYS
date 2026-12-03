//! Headless tests of the tool windows in `tools::settings_ui` (Options,
//! CODESYS Integration, cheat sheet, image pool, texts, style) and the
//! About dialog. The CODESYS integration only ever targets a temporary
//! folder here; CODESYS itself is never started.

use std::path::{Path, PathBuf};

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use visusys_app::app::{AppState, ScriptedDialogs, StartOptions};
use visusys_app::dialogs::{Modal, Then};
use visusys_app::settings::AppPaths;
use visusys_app::theme::ThemePref;
use visusys_app::tools::settings_ui::{self, CfgKind};
use visusys_edit::Scope;
use visusys_edit::text::{extract_texts, from_csv};
use visusys_model::{ColorValue, PropValue, ids, props};
use visusys_platform::codesys::IntegrationTarget;
use visusys_platform::paths::CodesysUserDirs;

const SIZE: Vec2 = vec2(1920.0, 1080.0);

fn harness(state: AppState) -> Harness<'static, AppState> {
    let mut h = Harness::builder()
        .with_size(SIZE)
        .with_pixels_per_point(1.0)
        .with_max_steps(64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut AppState| s.ui(ui), state);
    settle(&mut h);
    h
}

fn settle(h: &mut Harness<'static, AppState>) {
    h.run_steps(6);
}

fn demo_with(o: StartOptions) -> Harness<'static, AppState> {
    let mut s = AppState::new(o);
    s.continue_with(Then::Demo);
    harness(s)
}

fn demo() -> Harness<'static, AppState> {
    demo_with(StartOptions::for_tests())
}

fn open(h: &mut Harness<'static, AppState>, kind: CfgKind) {
    settings_ui::open(h.state_mut(), kind);
    settle(h);
}

fn temp_target(root: &Path) -> IntegrationTarget {
    IntegrationTarget {
        codesys: CodesysUserDirs {
            local: root.join("Local").join("CODESYS"),
            roaming: root.join("Roaming").join("CODESYS"),
        },
        state_file: root
            .join("Local")
            .join("VisuSYS")
            .join("codesys-integration.json"),
    }
}

fn snapshots() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

// ------------------------------------------------------------------ options

#[test]
fn options_change_theme_and_persist_a_lint_level() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut o = StartOptions::for_tests();
    o.paths = AppPaths::under(dir.path(), true);
    let mut h = demo_with(o);
    assert_eq!(h.state().settings.theme, ThemePref::Light);
    open(&mut h, CfgKind::Options);

    h.get_by_label("Theme: Dark").click();
    settle(&mut h);
    // previewed immediately
    assert_eq!(h.state().settings.theme, ThemePref::Dark);
    assert!(h.state().pal().dark);

    h.get_by_label("Options tab Checks").click();
    settle(&mut h);
    h.get_by_label("binding-syntax: off").click();
    settle(&mut h);
    h.get_by_label("Options: OK").click();
    settle(&mut h);

    let s = &h.state().settings;
    assert!(h.state().tools.settings.options.is_none(), "OK closes");
    assert_eq!(s.theme, ThemePref::Dark);
    assert_eq!(
        s.lint_levels.get("binding-syntax").map(String::as_str),
        Some("off")
    );
    let saved = AppPaths::under(dir.path(), true).load_settings();
    assert_eq!(saved.theme, ThemePref::Dark);
    assert_eq!(
        saved.lint_levels.get("binding-syntax").map(String::as_str),
        Some("off")
    );
}

#[test]
fn options_cancel_restores_the_theme() {
    let mut h = demo();
    open(&mut h, CfgKind::Options);
    h.get_by_label("Theme: Dark").click();
    settle(&mut h);
    assert_eq!(h.state().settings.theme, ThemePref::Dark);
    h.get_by_label("Options: Cancel").click();
    settle(&mut h);
    assert_eq!(h.state().settings.theme, ThemePref::Light);
    assert!(!h.state().pal().dark);
}

// -------------------------------------------------------------- integration

#[test]
fn integration_dry_run_writes_nothing_until_confirmed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = temp_target(dir.path());
    let config = target.script_commands().join("config.json");
    let script = target
        .script_commands()
        .join("VisuSYS")
        .join("visusys_open.py");
    let mut h = demo();
    h.state_mut().tools.settings.integration_target = Some(target.clone());
    open(&mut h, CfgKind::Integration);
    {
        let w = h
            .state()
            .tools
            .settings
            .integration
            .as_ref()
            .expect("window");
        assert_eq!(w.target.as_ref().ok(), Some(&target));
        assert!(!w.installed());
    }

    h.get_by_label("Preview install").click();
    settle(&mut h);
    {
        let w = h
            .state()
            .tools
            .settings
            .integration
            .as_ref()
            .expect("window");
        let p = w.pending.as_ref().expect("dry-run report");
        assert!(p.dry_run);
        assert!(p.changes() > 0, "{p}");
        assert!(!p.has_problems(), "{p}");
    }
    assert!(
        h.query_by_label_contains("nothing has been written yet")
            .is_some()
    );
    assert!(!config.exists(), "the dry run must not write");
    assert!(!script.exists());
    assert!(!target.state_file.exists());

    h.get_by_label("Install now").click();
    settle(&mut h);
    let w = h
        .state()
        .tools
        .settings
        .integration
        .as_ref()
        .expect("window");
    let r = w.result.as_ref().expect("result report");
    assert!(!r.dry_run);
    assert!(!r.has_problems(), "{r}");
    assert!(w.pending.is_none());
    assert!(config.exists());
    assert!(script.exists());
    assert!(w.installed());
    // nothing outside the temporary target
    assert!(target.state_file.starts_with(dir.path()));

    // uninstall the same way: preview, then confirm
    h.get_by_label("Preview uninstall").click();
    settle(&mut h);
    assert!(script.exists(), "the uninstall preview must not remove");
    h.get_by_label("Uninstall now").click();
    settle(&mut h);
    assert!(!script.exists());
}

// -------------------------------------------------------------------- texts

fn all_texts(h: &Harness<'static, AppState>) -> Vec<visusys_edit::text::TextRow> {
    let p = h.state().project.as_ref().expect("project");
    extract_texts(&p.doc, &Scope::Document)
}

#[test]
fn texts_edit_and_apply_is_one_undo_step() {
    let mut h = demo();
    let before = all_texts(&h);
    assert!(before.len() >= 2, "demo has texts");
    open(&mut h, CfgKind::Texts);
    h.get_by_label("Scope: Whole project").click();
    settle(&mut h);
    assert_eq!(
        h.state()
            .tools
            .settings
            .texts
            .as_ref()
            .expect("window")
            .rows
            .len(),
        before.len()
    );
    // one edit through the UI, one through the table state
    h.get_by_label("Text row 1").click();
    settle(&mut h);
    h.get_by_label("Text row 1").type_text("ZZ");
    settle(&mut h);
    h.state_mut()
        .tools
        .settings
        .texts
        .as_mut()
        .expect("window")
        .rows[1]
        .text = "Second edited".into();
    settle(&mut h);
    assert_eq!(
        h.state()
            .tools
            .settings
            .texts
            .as_ref()
            .expect("window")
            .changed(),
        2
    );
    let rev = h.state().project.as_ref().expect("project").doc.revision();

    h.get_by_label("Texts: Apply").click();
    settle(&mut h);
    let after = all_texts(&h);
    assert!(after[0].text.contains("ZZ"), "{:?}", after[0]);
    assert_eq!(after[1].text, "Second edited");
    assert_ne!(
        h.state().project.as_ref().expect("project").doc.revision(),
        rev
    );

    // a single undo restores both texts
    h.state_mut()
        .project
        .as_mut()
        .expect("project")
        .doc
        .undo()
        .expect("undo");
    assert_eq!(all_texts(&h), before);
}

#[test]
fn texts_csv_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let csv = dir.path().join("texts.csv");
    let mut o = StartOptions::for_tests();
    o.dialogs = Box::new(ScriptedDialogs {
        open: vec![csv.clone()],
        save: vec![csv.clone()],
    });
    let mut h = demo_with(o);
    open(&mut h, CfgKind::Texts);
    h.get_by_label("Scope: Whole project").click();
    settle(&mut h);
    let rows = h
        .state()
        .tools
        .settings
        .texts
        .as_ref()
        .expect("window")
        .rows
        .clone();

    h.get_by_label("Export CSV").click();
    settle(&mut h);
    let text = std::fs::read_to_string(&csv).expect("csv written");
    assert_eq!(from_csv(&text).expect("parse"), rows);

    // edit the file and import it back
    let mut edited = rows.clone();
    edited[0].text = "Imported; with \"quotes\"".into();
    std::fs::write(&csv, visusys_edit::text::to_csv(&edited)).expect("write");
    h.get_by_label("Import CSV").click();
    settle(&mut h);
    let w = h.state().tools.settings.texts.as_ref().expect("window");
    assert_eq!(w.rows, edited);
    assert_eq!(w.changed(), 1);
    // nothing applied yet
    assert_eq!(all_texts(&h), rows);
}

// --------------------------------------------------------------- image pool

#[test]
fn image_pool_mapping_is_stored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let png = dir.path().join("logo.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 30, 255]))
        .save(&png)
        .expect("png");
    let mut o = StartOptions::for_tests();
    o.dialogs = Box::new(ScriptedDialogs {
        open: vec![png.clone()],
        save: Vec::new(),
    });
    let mut h = demo_with(o);
    open(&mut h, CfgKind::ImagePool);
    assert!(
        h.query_by_label_contains("Preview only — VisuSYS never writes images to CODESYS")
            .is_some()
    );
    h.get_by_label("New image id").click();
    settle(&mut h);
    h.get_by_label("New image id").type_text("Pool.TestLogo");
    settle(&mut h);
    h.get_by_label("Add image id").click();
    settle(&mut h);
    h.get_by_label("Choose file for Pool.TestLogo").click();
    settle(&mut h);
    h.get_by_label("Image pool: OK").click();
    settle(&mut h);
    assert!(h.state().tools.settings.images.is_none());
    let p = h.state().project.as_ref().expect("project");
    let map = visusys_app::images::image_map(&p.doc);
    assert_eq!(map.get("Pool.TestLogo"), Some(&png));
    assert_eq!(
        visusys_app::images::resolve(&p.doc, "Pool.TestLogo"),
        Some(png)
    );
}

// -------------------------------------------------------------------- style

#[test]
fn style_convert_applies() {
    let mut h = demo();
    let (page, id) = {
        let p = h.state().project.as_ref().expect("project");
        let page = p.active.expect("active page");
        let pg = p.doc.page(page).expect("page");
        let repo = p.doc.repo();
        let id = pg
            .all_ids()
            .into_iter()
            .find(|&i| {
                pg.element(i).is_some_and(|e| {
                    e.identifier().starts_with("rect")
                        && matches!(props::get(repo, e, ids::FILL_COLOR), PropValue::Color(_))
                })
            })
            .expect("a rectangle with a fill colour");
        (page, id)
    };
    // a literal fill that equals the style's element fill colour
    {
        let st = h.state_mut();
        let p = st.project.as_mut().expect("project");
        let style = visusys_edit::style::document_style(&p.doc).expect("style");
        let v = style
            .color("BasicElement-Fill-Color")
            .expect("style colour");
        p.doc
            .set_property(
                page,
                &[id],
                ids::FILL_COLOR,
                PropValue::Color(ColorValue::Argb(v)),
            )
            .expect("set");
        st.changed_all();
    }
    h.state_mut().set_selection(vec![id]);
    open(&mut h, CfgKind::StyleConvert);
    h.get_by_label("Scope: Selection").click();
    settle(&mut h);
    {
        let st = h.state();
        let w = st.tools.settings.style.as_ref().expect("window");
        assert_eq!(w.scope, settings_ui::ScopeKind::Selection);
    }
    assert!(h.query_by_label_contains("property change(s)").is_some());
    h.get_by_label("Style: Apply").click();
    settle(&mut h);
    let p = h.state().project.as_ref().expect("project");
    let e = p
        .doc
        .page(page)
        .and_then(|pg| pg.element(id))
        .expect("element");
    assert!(
        matches!(
            props::get(p.doc.repo(), e, ids::FILL_COLOR),
            PropValue::Color(ColorValue::Named { .. })
        ),
        "fill is a style colour again"
    );
}

// -------------------------------------------------------------- cheat sheet

#[test]
fn cheat_sheet_search_finds_a_heading() {
    let mut h = demo();
    open(&mut h, CfgKind::CheatSheet);
    let gen_before = h.query_all_by_label("Generators").count();
    assert!(gen_before >= 1);
    h.get_by_label("Search the cheat sheet").click();
    settle(&mut h);
    h.get_by_label("Search the cheat sheet")
        .type_text("ruler guides");
    settle(&mut h);
    let w = h.state().tools.settings.cheat.as_ref().expect("window");
    assert!(w.matching_titles().iter().any(|t| t == "Snapping"));
    assert!(h.query_all_by_label("Snapping").count() >= 1);
    assert!(h.query_all_by_label("Generators").count() < gen_before);
}

// -------------------------------------------------------------------- about

#[test]
fn about_shows_the_disclaimer() {
    let mut h = demo();
    h.state_mut().modal = Some(Modal::About);
    settle(&mut h);
    assert!(
        h.query_all_by_label_contains("not affiliated with")
            .next()
            .is_some()
    );
    assert!(
        h.query_all_by_label_contains(env!("CARGO_PKG_VERSION"))
            .next()
            .is_some()
    );
    h.get_by_label("Documentation").click();
    settle(&mut h);
    assert!(h.state().modal.is_none());
}

// ----------------------------------------------------------- review images

#[test]
fn review_images_options_and_integration() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = snapshots();
    std::fs::create_dir_all(&out).expect("snapshots dir");

    let mut h = demo();
    open(&mut h, CfgKind::Options);
    h.get_by_label("Options tab Checks").click();
    settle(&mut h);
    h.render()
        .expect("render")
        .save(out.join("review_options.png"))
        .expect("save");

    let mut h = demo();
    h.state_mut().tools.settings.integration_target = Some(temp_target(dir.path()));
    open(&mut h, CfgKind::Integration);
    h.get_by_label("Preview install").click();
    settle(&mut h);
    h.render()
        .expect("render")
        .save(out.join("review_integration.png"))
        .expect("save");
}
