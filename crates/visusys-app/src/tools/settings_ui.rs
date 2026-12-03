//! Options, CODESYS Integration, editing-tools cheat sheet, image-pool
//! preview mapping, texts table and style conversion windows.
//!
//! Every window is a modeless [`egui::Window`] whose state lives in
//! [`CfgWindows`]; [`open`] creates it, [`show`] draws the open ones. The
//! windows never write anything before an explicit OK / Apply / confirm
//! click, and every disabled control says why on hover.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, Context, CornerRadius, Id, Layout, RichText, Role, ScrollArea, Sense,
    Stroke, TextFormat, Ui, Vec2, vec2,
};
use visusys_edit::lint::{self, Level};
use visusys_edit::style::{self as estyle, ToStyleOptions};
use visusys_edit::text::{self as etext, TextRow};
use visusys_edit::{Op, Plan, Scope};
use visusys_model::{ColorValue, ElemId, PageId, PropValue, props};
use visusys_platform::codesys::{
    self as cds, Action, IdeInstallation, InstallOptions, IntegrationTarget, Operation, Report,
    UninstallOptions,
};

use crate::app::AppState;
use crate::settings::Settings;
use crate::shell::widgets::{label_widget, search_field};
use crate::theme::{Pal, ThemePref, mono_font, strong_font, ui_font};

/// Which window to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CfgKind {
    /// Tools > Options…
    Options,
    /// Tools > CODESYS Integration…
    Integration,
    /// Help > Editing Tools Cheat Sheet
    CheatSheet,
    /// Project tree > Image pool > Map images…
    ImagePool,
    /// Visualization > Texts…
    Texts,
    /// Visualization > Style > Convert to Style Colours/Fonts…
    StyleConvert,
    /// Visualization > Style > Detach from Style…
    StyleDetach,
}

/// Open windows.
#[derive(Default)]
pub struct CfgWindows {
    /// Tools > Options.
    pub options: Option<OptionsWin>,
    /// Tools > CODESYS Integration.
    pub integration: Option<IntegrationWin>,
    /// Help > Editing Tools Cheat Sheet.
    pub cheat: Option<CheatSheetWin>,
    /// Image-pool preview mapping.
    pub images: Option<ImagePoolWin>,
    /// Texts table.
    pub texts: Option<TextsWin>,
    /// Style convert / detach.
    pub style: Option<StyleWin>,
    /// Where the CODESYS integration installs. `None` = the current user's
    /// directories ([`IntegrationTarget::for_current_user`]); tests point it
    /// at a temporary folder before opening the window.
    pub integration_target: Option<IntegrationTarget>,
}

/// Opens a window.
pub fn open(state: &mut AppState, kind: CfgKind) {
    match kind {
        CfgKind::Options => {
            if state.tools.settings.options.is_none() {
                state.tools.settings.options = Some(OptionsWin::new(&state.settings));
            }
        }
        CfgKind::Integration => {
            let t = state.tools.settings.integration_target.clone();
            state.tools.settings.integration = Some(IntegrationWin::new(t));
        }
        CfgKind::CheatSheet => {
            if state.tools.settings.cheat.is_none() {
                state.tools.settings.cheat = Some(CheatSheetWin::default());
            }
        }
        CfgKind::ImagePool => state.tools.settings.images = Some(ImagePoolWin::new(state)),
        CfgKind::Texts => state.tools.settings.texts = Some(TextsWin::new(state)),
        CfgKind::StyleConvert => {
            state.tools.settings.style = Some(StyleWin::new(state, StyleMode::Convert));
        }
        CfgKind::StyleDetach => {
            state.tools.settings.style = Some(StyleWin::new(state, StyleMode::Detach));
        }
    }
}

/// Shows the open windows.
pub fn show(state: &mut AppState, ctx: &Context) {
    if let Some(mut w) = state.tools.settings.options.take()
        && options_ui(state, ctx, &mut w)
    {
        state.tools.settings.options = Some(w);
    }
    if let Some(mut w) = state.tools.settings.integration.take()
        && integration_ui(state, ctx, &mut w)
    {
        state.tools.settings.integration = Some(w);
    }
    if let Some(mut w) = state.tools.settings.cheat.take()
        && cheat_ui(state, ctx, &mut w)
    {
        state.tools.settings.cheat = Some(w);
    }
    if let Some(mut w) = state.tools.settings.images.take()
        && images_ui(state, ctx, &mut w)
    {
        state.tools.settings.images = Some(w);
    }
    if let Some(mut w) = state.tools.settings.texts.take()
        && texts_ui(state, ctx, &mut w)
    {
        state.tools.settings.texts = Some(w);
    }
    if let Some(mut w) = state.tools.settings.style.take()
        && style_ui(state, ctx, &mut w)
    {
        state.tools.settings.style = Some(w);
    }
}

// ====================================================================== shared

/// Shows a centred, resizable tool window of initial `size`.
fn show_window(
    ctx: &Context,
    title: &str,
    id: &str,
    size: Vec2,
    open: &mut bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    egui::Window::new(title.to_string())
        .id(Id::unique(("visusys-cfg", id.to_string())))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_size(size)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            // the first (sizing) pass lays out without wrapping: bound it
            // so long texts do not make the window as wide as they are
            if ui.is_sizing_pass() {
                ui.set_max_width(size.x);
            }
            add_contents(ui);
        });
}

/// A footer button: text, enabled, reason when disabled.
struct FootBtn<'a> {
    text: &'a str,
    enabled: bool,
    reason: &'a str,
}

fn btn<'a>(text: &'a str) -> FootBtn<'a> {
    FootBtn {
        text,
        enabled: true,
        reason: "",
    }
}

fn btn_if<'a>(text: &'a str, enabled: bool, reason: &'a str) -> FootBtn<'a> {
    FootBtn {
        text,
        enabled,
        reason,
    }
}

/// Right-aligned footer; the first button is the primary one (left-most).
/// Returns the index of the clicked button. Accessible names are
/// `"<window>: <text>"`.
fn footer(ui: &mut Ui, window: &str, buttons: &[FootBtn<'_>]) -> Option<usize> {
    let mut out = None;
    ui.add_space(6.0);
    ui.separator();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        for (i, b) in buttons.iter().enumerate().rev() {
            let text = if i == 0 {
                RichText::new(b.text).strong()
            } else {
                RichText::new(b.text)
            };
            let r = ui
                .add_enabled(
                    b.enabled,
                    egui::Button::new(text).min_size(vec2(84.0, 28.0)),
                )
                .on_disabled_hover_text(b.reason);
            label_widget(
                &r,
                Role::Button,
                b.enabled,
                &format!("{window}: {}", b.text),
            );
            if r.clicked() {
                out = Some(i);
            }
        }
    });
    out
}

/// Section heading inside a window.
fn heading(ui: &mut Ui, pal: &Pal, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(strong_font(14.0)).color(pal.text));
    ui.add_space(2.0);
}

/// Secondary explanatory text (wrapping).
fn note(ui: &mut Ui, pal: &Pal, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(pal.text2).size(11.5)).wrap());
}

/// A widget in a fixed-size, left-aligned cell (table columns).
fn sized(ui: &mut Ui, size: [f32; 2], w: impl egui::Widget) -> egui::Response {
    ui.allocate_ui_with_layout(
        vec2(size[0], size[1]),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(vec2(size[0], size[1]));
            ui.set_max_width(size[0]);
            ui.add(w)
        },
    )
    .inner
}

/// A coloured banner (info / warning / error).
fn banner(ui: &mut Ui, fill: Color32, stroke: Color32, text_color: Color32, text: &str) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).color(text_color)).wrap());
        });
}

/// Which elements a document tool works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    /// The selected elements of the active page.
    Selection,
    /// Every element of the active page.
    Page,
    /// Every element of every page.
    Document,
}

impl ScopeKind {
    fn label(self) -> &'static str {
        match self {
            ScopeKind::Selection => "Selection",
            ScopeKind::Page => "Active page",
            ScopeKind::Document => "Whole project",
        }
    }
}

/// The scope a document tool starts with: the selection if any, else the
/// active page, else the document.
fn default_scope(state: &AppState) -> ScopeKind {
    if !state.selection().is_empty() {
        ScopeKind::Selection
    } else if state.active_page().is_some() {
        ScopeKind::Page
    } else {
        ScopeKind::Document
    }
}

/// Resolves a scope kind against the current selection.
fn scope_of(state: &AppState, kind: ScopeKind) -> Result<Scope, &'static str> {
    match kind {
        ScopeKind::Selection => {
            let page = state.active_page().ok_or("No page is open.")?;
            let ids = state.selection();
            if ids.is_empty() {
                return Err("Nothing is selected on the active page.");
            }
            Ok(Scope::Selection { page, ids })
        }
        ScopeKind::Page => state
            .active_page()
            .map(Scope::Page)
            .ok_or("No page is open."),
        ScopeKind::Document => Ok(Scope::Document),
    }
}

/// A row of scope buttons; returns `true` when the scope changed.
fn scope_picker(ui: &mut Ui, state: &AppState, scope: &mut ScopeKind) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Scope:");
        for k in [ScopeKind::Selection, ScopeKind::Page, ScopeKind::Document] {
            let avail = scope_of(state, k);
            let r = ui
                .add_enabled(
                    avail.is_ok(),
                    egui::Button::selectable(*scope == k, k.label()),
                )
                .on_disabled_hover_text(avail.as_ref().err().copied().unwrap_or_default());
            label_widget(
                &r,
                Role::Button,
                avail.is_ok(),
                &format!("Scope: {}", k.label()),
            );
            if r.clicked() && *scope != k {
                *scope = k;
                changed = true;
            }
        }
    });
    changed
}

/// A window body shown when no project is open; returns `false` on close.
fn no_project(ui: &mut Ui, pal: &Pal, window: &str) -> bool {
    ui.add_space(12.0);
    ui.label(RichText::new("Open or create a project first.").color(pal.text2));
    footer(ui, window, &[btn("Close")]).is_none()
}

// ===================================================================== options

/// Pages of the Options window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsTab {
    /// Theme, density, property labels.
    Appearance,
    /// Grid, snapping, nudge.
    Editing,
    /// Lint rule levels.
    Checks,
    /// Autosave, symbols.
    Files,
    /// Copy for CODESYS.
    Clipboard,
}

impl OptionsTab {
    const ALL: [OptionsTab; 5] = [
        OptionsTab::Appearance,
        OptionsTab::Editing,
        OptionsTab::Checks,
        OptionsTab::Files,
        OptionsTab::Clipboard,
    ];
    fn label(self) -> &'static str {
        match self {
            OptionsTab::Appearance => "Appearance",
            OptionsTab::Editing => "Editing",
            OptionsTab::Checks => "Checks",
            OptionsTab::Files => "Files",
            OptionsTab::Clipboard => "Clipboard",
        }
    }
}

/// State of the Options window: a draft of the settings.
pub struct OptionsWin {
    /// Shown page.
    pub tab: OptionsTab,
    /// The edited settings (only the fields of this window are committed).
    pub draft: Settings,
    original_theme: ThemePref,
}

impl OptionsWin {
    fn new(s: &Settings) -> Self {
        OptionsWin {
            tab: OptionsTab::Appearance,
            draft: s.clone(),
            original_theme: s.theme,
        }
    }
}

/// Copies the fields the Options window edits.
fn commit_options(d: &Settings, s: &mut Settings) {
    s.theme = d.theme;
    s.ui_density.clone_from(&d.ui_density);
    s.property_language.clone_from(&d.property_language);
    s.grid = d.grid;
    s.grid_size = d.grid_size;
    s.snap = d.snap;
    s.snap_elements = d.snap_elements;
    s.rulers = d.rulers;
    s.big_nudge = d.big_nudge;
    s.lint_levels.clone_from(&d.lint_levels);
    s.lint_auto = d.lint_auto;
    s.autosave_secs = d.autosave_secs;
    s.auto_reload_symbols = d.auto_reload_symbols;
    s.check_before_copy = d.check_before_copy;
    s.copy_text_summary = d.copy_text_summary;
}

/// (id, description, default level) of every lint rule.
fn rule_list() -> Vec<(&'static str, &'static str, Level)> {
    lint::all_rules()
        .iter()
        .map(|r| (r.id(), r.description(), r.default_level()))
        .collect()
}

fn options_ui(state: &mut AppState, ctx: &Context, w: &mut OptionsWin) -> bool {
    let pal = state.pal.clone();
    let langs = state.schema.repository.texts.languages();
    let rules = rule_list();
    let mut open = true;
    let mut clicked = None;
    show_window(
        ctx,
        "Options",
        "options",
        vec2(760.0, 600.0),
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                for t in OptionsTab::ALL {
                    let r = ui.add(
                        egui::Button::selectable(w.tab == t, RichText::new(t.label()).size(13.0))
                            .min_size(vec2(96.0, 28.0)),
                    );
                    label_widget(&r, Role::Tab, true, &format!("Options tab {}", t.label()));
                    if r.clicked() {
                        w.tab = t;
                    }
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt("options-body")
                .max_height(460.0)
                .auto_shrink([false, false])
                .show(ui, |ui| match w.tab {
                    OptionsTab::Appearance => options_appearance(ui, &pal, &mut w.draft, &langs),
                    OptionsTab::Editing => options_editing(ui, &pal, &mut w.draft),
                    OptionsTab::Checks => options_checks(ui, &pal, &mut w.draft, &rules),
                    OptionsTab::Files => options_files(ui, &pal, &mut w.draft),
                    OptionsTab::Clipboard => options_clipboard(ui, &pal, &mut w.draft),
                });
            clicked = footer(ui, "Options", &[btn("OK"), btn("Apply"), btn("Cancel")]);
        },
    );
    // the theme previews immediately; Cancel restores it
    state.settings.theme = w.draft.theme;
    match clicked {
        Some(0 | 1) => {
            commit_options(&w.draft, &mut state.settings);
            state.paths.save_settings(&state.settings);
            w.original_theme = w.draft.theme;
            state.status = "Options saved".into();
            clicked == Some(1)
        }
        Some(_) => {
            state.settings.theme = w.original_theme;
            false
        }
        None if !open => {
            state.settings.theme = w.original_theme;
            false
        }
        None => true,
    }
}

fn options_appearance(ui: &mut Ui, pal: &Pal, d: &mut Settings, langs: &[String]) {
    heading(ui, pal, "Theme");
    ui.horizontal(|ui| {
        for (p, name) in [
            (ThemePref::Light, "Light"),
            (ThemePref::Dark, "Dark"),
            (ThemePref::System, "Follow Windows"),
        ] {
            let r = ui.radio_value(&mut d.theme, p, name);
            label_widget(&r, Role::RadioButton, true, &format!("Theme: {name}"));
        }
    });
    note(
        ui,
        pal,
        "Applied immediately. Cancel restores the previous theme.",
    );

    heading(ui, pal, "UI density");
    ui.horizontal(|ui| {
        for (v, name) in [
            ("compact", "Compact (CODESYS-like)"),
            ("comfortable", "Comfortable"),
        ] {
            let r = ui.radio(d.ui_density == v, name);
            label_widget(&r, Role::RadioButton, true, &format!("Density: {name}"));
            if r.clicked() {
                d.ui_density = v.into();
            }
        }
    });
    note(
        ui,
        pal,
        "Comfortable adds room between rows, buttons and dialog edges. Applied after OK.",
    );

    heading(ui, pal, "Property labels");
    ui.horizontal(|ui| {
        for (code, name) in [("en", "English"), ("de", "Deutsch")] {
            let available = code == "en" || langs.iter().any(|l| l.starts_with(code));
            let on = d.property_language.starts_with(code);
            let r = ui
                .add_enabled(available, egui::RadioButton::new(on, name))
                .on_disabled_hover_text(
                    "German labels need an installed CODESYS (the built-in profile has \
                     English labels only).",
                );
            label_widget(&r, Role::RadioButton, available, &format!("Labels: {name}"));
            if r.clicked() {
                d.property_language = code.into();
            }
        }
    });
    note(
        ui,
        pal,
        "Language of the property names in the Properties panel.",
    );
}

fn options_editing(ui: &mut Ui, pal: &Pal, d: &mut Settings) {
    heading(ui, pal, "Grid and snapping");
    egui::Grid::new("opt-editing")
        .num_columns(2)
        .spacing(vec2(16.0, 8.0))
        .show(ui, |ui| {
            ui.label("Show grid");
            ui.checkbox(&mut d.grid, "");
            ui.end_row();
            ui.label("Grid size");
            ui.add(
                egui::DragValue::new(&mut d.grid_size)
                    .range(1..=200)
                    .suffix(" px"),
            );
            ui.end_row();
            ui.label("Snap to grid");
            ui.checkbox(&mut d.snap, "");
            ui.end_row();
            ui.label("Snap to elements and the page");
            ui.checkbox(&mut d.snap_elements, "");
            ui.end_row();
            ui.label("Show rulers");
            ui.checkbox(&mut d.rulers, "");
            ui.end_row();
        });
    heading(ui, pal, "Keyboard");
    egui::Grid::new("opt-nudge")
        .num_columns(2)
        .spacing(vec2(16.0, 8.0))
        .show(ui, |ui| {
            ui.label("Nudge step with Shift+arrow");
            ui.add(
                egui::DragValue::new(&mut d.big_nudge)
                    .range(1..=200)
                    .suffix(" px"),
            );
            ui.end_row();
        });
    note(
        ui,
        pal,
        "Arrow keys alone always move by 1 px. Hold Alt while dragging to bypass snapping.",
    );
}

fn options_checks(
    ui: &mut Ui,
    pal: &Pal,
    d: &mut Settings,
    rules: &[(&'static str, &'static str, Level)],
) {
    heading(ui, pal, "Checks");
    ui.checkbox(&mut d.lint_auto, "Run the checks automatically after edits");
    ui.horizontal(|ui| {
        let any = !d.lint_levels.is_empty();
        let r = ui
            .add_enabled(any, egui::Button::new("Reset all rules to their defaults"))
            .on_disabled_hover_text("Every rule already uses its default level.");
        if r.clicked() {
            d.lint_levels.clear();
        }
    });
    heading(ui, pal, "Rule levels");
    let width = ui.available_width();
    egui::Grid::new("opt-rules")
        .num_columns(3)
        .striped(true)
        .spacing(vec2(12.0, 6.0))
        .show(ui, |ui| {
            for &(id, desc, def) in rules {
                let cur = d
                    .lint_levels
                    .get(id)
                    .and_then(|s| Level::parse(s))
                    .unwrap_or(def);
                ui.label(RichText::new(id).font(mono_font(12.0)).color(pal.text))
                    .on_hover_text(desc);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for lv in [Level::Off, Level::Info, Level::Warning, Level::Error] {
                        let mut text = RichText::new(level_title(lv)).size(12.0);
                        if lv == def {
                            text = text.underline();
                        }
                        let r = ui
                            .add(egui::Button::selectable(cur == lv, text))
                            .on_hover_text(format!(
                                "{}\nDefault: {}",
                                level_title(lv),
                                level_title(def)
                            ));
                        label_widget(&r, Role::Button, true, &format!("{id}: {}", lv.name()));
                        if r.clicked() {
                            if lv == def {
                                d.lint_levels.remove(id);
                            } else {
                                d.lint_levels.insert(id.to_string(), lv.name().to_string());
                            }
                        }
                    }
                });
                sized(
                    ui,
                    [(width - 420.0).max(200.0), 18.0],
                    egui::Label::new(RichText::new(desc).color(pal.text2).size(11.5)).truncate(),
                )
                .on_hover_text(desc);
                ui.end_row();
            }
        });
    note(ui, pal, "The underlined level is the rule's default.");
}

fn level_title(l: Level) -> &'static str {
    match l {
        Level::Off => "Off",
        Level::Info => "Info",
        Level::Warning => "Warning",
        Level::Error => "Error",
    }
}

fn options_files(ui: &mut Ui, pal: &Pal, d: &mut Settings) {
    heading(ui, pal, "Crash recovery");
    egui::Grid::new("opt-files")
        .num_columns(2)
        .spacing(vec2(16.0, 8.0))
        .show(ui, |ui| {
            ui.label("Recovery snapshot interval");
            ui.add(
                egui::DragValue::new(&mut d.autosave_secs)
                    .range(0..=3600)
                    .suffix(" s"),
            );
            ui.end_row();
        });
    note(
        ui,
        pal,
        "Unsaved changes are written to a recovery snapshot (never over your project file). \
         0 turns the snapshots off; snapshots are at most 60 s apart.",
    );
    heading(ui, pal, "Project variables");
    ui.checkbox(
        &mut d.auto_reload_symbols,
        "Reload the variables automatically when the symbols file changes",
    );
}

fn options_clipboard(ui: &mut Ui, pal: &Pal, d: &mut Settings) {
    heading(ui, pal, "Copy for CODESYS");
    ui.checkbox(
        &mut d.check_before_copy,
        "Warn when the copied elements have check errors",
    );
    ui.checkbox(
        &mut d.copy_text_summary,
        "Also put a plain-text summary on the clipboard",
    );
    note(
        ui,
        pal,
        "The plain-text summary lets you paste a readable list of the copied elements into \
         mails or tickets; CODESYS itself only reads the visualization data.",
    );
}

// ================================================================= integration

/// State of the CODESYS Integration window.
pub struct IntegrationWin {
    /// Where to install (error text when the user directories are unknown).
    pub target: Result<IntegrationTarget, String>,
    /// `visusys.exe` baked into the open script.
    pub exe: PathBuf,
    /// Installed CODESYS versions.
    pub installs: Vec<IdeInstallation>,
    /// The last check of the target.
    pub status: Option<Report>,
    /// A CODESYS process runs (toolbar files are then left alone).
    pub codesys_running: bool,
    /// Put the button on the Standard toolbar.
    pub toolbar: bool,
    /// Also install the experimental import command.
    pub include_import: bool,
    /// Dry-run report waiting for confirmation.
    pub pending: Option<Report>,
    /// Report of the last real install / uninstall.
    pub result: Option<Report>,
    /// Scroll the new preview / result into view on the next frame.
    scroll_to_report: bool,
}

impl IntegrationWin {
    /// A window for `target` (default: the current user's directories).
    pub fn new(target: Option<IntegrationTarget>) -> Self {
        let target = match target {
            Some(t) => Ok(t),
            None => IntegrationTarget::for_current_user().map_err(|e| e.to_string()),
        };
        let mut w = IntegrationWin {
            target,
            exe: std::env::current_exe().unwrap_or_default(),
            installs: Vec::new(),
            status: None,
            codesys_running: false,
            toolbar: true,
            include_import: false,
            pending: None,
            result: None,
            scroll_to_report: false,
        };
        w.refresh();
        w
    }

    /// Re-reads installations, the running state and the check report.
    pub fn refresh(&mut self) {
        self.installs = cds::discover_installations(&cds::default_program_files_roots());
        self.codesys_running = cds::is_codesys_running();
        self.status = self
            .target
            .as_ref()
            .ok()
            .map(|t| cds::check(t, Some(&self.exe)));
    }

    /// `true` when the check found an installation (or its remains).
    pub fn installed(&self) -> bool {
        self.status.as_ref().is_some_and(|r| {
            !r.items
                .iter()
                .any(|i| i.action == Action::Note && i.message.contains("not installed"))
        })
    }

    fn install_options(&self, dry_run: bool) -> InstallOptions {
        InstallOptions {
            exe: self.exe.clone(),
            include_import: self.include_import,
            toolbar: self.toolbar && !self.codesys_running,
            dry_run,
            codesys_running: self.codesys_running,
        }
    }

    /// Runs the operation as a dry run and keeps the report for confirmation.
    pub fn preview(&mut self, op: Operation) {
        let Ok(t) = &self.target else { return };
        self.result = None;
        self.scroll_to_report = true;
        self.pending = Some(match op {
            Operation::Uninstall => cds::uninstall(
                t,
                &UninstallOptions {
                    dry_run: true,
                    codesys_running: self.codesys_running,
                },
            ),
            _ => cds::install(t, &self.install_options(true)),
        });
    }

    /// Runs the previewed operation for real.
    pub fn confirm(&mut self) {
        let (Some(p), Ok(t)) = (self.pending.take(), &self.target) else {
            return;
        };
        self.scroll_to_report = true;
        self.result = Some(match p.operation {
            Operation::Uninstall => cds::uninstall(
                t,
                &UninstallOptions {
                    dry_run: false,
                    codesys_running: self.codesys_running,
                },
            ),
            _ => cds::install(t, &self.install_options(false)),
        });
        self.status = Some(cds::check(t, Some(&self.exe)));
    }
}

fn action_text(a: Action, dry: bool) -> &'static str {
    match (a, dry) {
        (Action::Write, false) => "wrote",
        (Action::Write, true) => "would write",
        (Action::Unchanged, _) => "up to date",
        (Action::Patch, false) => "patched",
        (Action::Patch, true) => "would patch",
        (Action::Backup, false) => "backed up",
        (Action::Backup, true) => "would back up",
        (Action::Remove, false) => "removed",
        (Action::Remove, true) => "would remove",
        (Action::Placeholder, false) => "left placeholder",
        (Action::Placeholder, true) => "would leave placeholder",
        (Action::Skip, _) => "skipped",
        (Action::Note, _) => "note",
        (Action::Problem, _) => "problem",
    }
}

fn action_color(a: Action, pal: &Pal) -> Color32 {
    match a {
        Action::Problem => pal.error,
        Action::Skip => pal.warning,
        Action::Unchanged => pal.success,
        Action::Note => pal.text2,
        _ => pal.text_accent,
    }
}

/// Renders an install / uninstall / check report.
fn report_ui(ui: &mut Ui, pal: &Pal, rep: &Report) {
    if !rep.commands.is_empty() {
        for c in &rep.commands {
            ui.label(
                RichText::new(format!(
                    "Command \"{}\" → {} (Script Command slot {})",
                    c.name, c.command, c.index
                ))
                .color(pal.text),
            );
        }
        ui.add_space(4.0);
    }
    for it in &rep.items {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(150.0, 18.0),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.set_min_width(150.0);
                    ui.label(
                        RichText::new(action_text(it.action, rep.dry_run))
                            .font(strong_font(12.0))
                            .color(action_color(it.action, pal)),
                    );
                },
            );
            ui.vertical(|ui| {
                if let Some(p) = &it.path {
                    ui.add(
                        egui::Label::new(
                            RichText::new(p.display().to_string())
                                .font(mono_font(11.5))
                                .color(pal.text),
                        )
                        .wrap(),
                    );
                }
                if !it.message.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&it.message).color(pal.text2)).wrap());
                }
            });
        });
    }
    let problems = rep.problems().count();
    ui.label(
        RichText::new(format!(
            "{} change(s), {} problem(s)",
            rep.changes(),
            problems
        ))
        .color(if problems > 0 { pal.error } else { pal.text2 })
        .size(11.5),
    );
}

const MANUAL_STEPS: &str = "1. Install the integration here (without the toolbar option if you prefer).\n\
2. Start CODESYS and open Tools > Customize > Toolbars.\n\
3. Select the Standard toolbar and choose Add Command > ScriptEngine Commands > VisuSYS.\n\
4. Close the dialog with OK. The report above names the command slot (ExecuteScript11 and so on).\n\
The automatic toolbar option does the same, but only while CODESYS is closed: CODESYS rewrites its toolbar files when it exits.";

#[allow(clippy::too_many_lines)]
fn integration_ui(state: &mut AppState, ctx: &Context, w: &mut IntegrationWin) -> bool {
    let pal = state.pal.clone();
    let mut open = true;
    let mut close = false;
    show_window(
        ctx,
        "CODESYS Integration",
        "integration",
        vec2(900.0, 760.0),
        &mut open,
        |ui| {
            ScrollArea::vertical()
            .id_salt("integration-body")
            .max_height(640.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                note(
                    ui,
                    &pal,
                    "Adds a \"VisuSYS\" Script Command (and optionally a toolbar button) to \
                     CODESYS for your Windows user. No administrator rights, no registry; \
                     nothing is changed until you confirm a previewed operation.",
                );
                heading(ui, &pal, "Installed CODESYS versions");
                if w.installs.is_empty() {
                    ui.label(
                        RichText::new("No CODESYS 3.5 installation found under Program Files.")
                            .color(pal.text2),
                    );
                } else {
                    egui::Grid::new("cds-installs")
                        .num_columns(4)
                        .striped(true)
                        .spacing(vec2(16.0, 4.0))
                        .show(ui, |ui| {
                            for h in ["Version", "Profiles", "Status", "Folder"] {
                                ui.label(RichText::new(h).font(strong_font(12.0)).color(pal.text2));
                            }
                            ui.end_row();
                            for i in &w.installs {
                                ui.label(
                                    i.version.map_or_else(|| "unknown".to_string(), |v| v.to_string()),
                                );
                                ui.label(if i.profiles.is_empty() {
                                    "–".to_string()
                                } else {
                                    i.profiles.join(", ")
                                });
                                if i.supported {
                                    ui.label(RichText::new("supported").color(pal.success));
                                } else {
                                    let why = if i.exe_exists {
                                        "VisuSYS needs CODESYS 3.5.22.30 or newer."
                                    } else {
                                        "CODESYS.exe is missing in this folder."
                                    };
                                    ui.label(RichText::new("not supported").color(pal.warning))
                                        .on_hover_text(why);
                                }
                                ui.label(
                                    RichText::new(i.install_dir.display().to_string())
                                        .font(mono_font(11.5)),
                                );
                                ui.end_row();
                            }
                        });
                }

                heading(ui, &pal, "This Windows user");
                match &w.target {
                    Ok(t) => {
                        ui.horizontal(|ui| {
                            ui.label("Script Commands folder:");
                            ui.label(
                                RichText::new(t.script_commands().display().to_string())
                                    .font(mono_font(11.5)),
                            );
                        });
                        let (text, color) = match &w.status {
                            Some(r) if r.has_problems() => {
                                ("Installed, with problems (see details)", pal.error)
                            }
                            Some(_) if w.installed() => ("Installed", pal.success),
                            _ => ("Not installed", pal.text2),
                        };
                        ui.horizontal(|ui| {
                            ui.label("State:");
                            ui.label(RichText::new(text).font(strong_font(13.0)).color(color));
                        });
                        if let Some(r) = &w.status {
                            egui::CollapsingHeader::new("Check details")
                                .id_salt("cds-check")
                                .default_open(r.has_problems())
                                .show(ui, |ui| report_ui(ui, &pal, r));
                        }
                    }
                    Err(e) => banner(
                        ui,
                        pal.error_subtle,
                        pal.error,
                        pal.text,
                        &format!("The per-user folders are unknown: {e}"),
                    ),
                }
                if w.codesys_running {
                    ui.add_space(4.0);
                    banner(
                        ui,
                        pal.warning_subtle,
                        pal.warning,
                        pal.text,
                        "CODESYS is running. Script Commands can be installed now; the toolbar \
                         button can only be added or removed while CODESYS is closed.",
                    );
                }

                heading(ui, &pal, "Install options");
                // while CODESYS runs the toolbar is left alone: show it unticked
                let mut toolbar_shown = w.toolbar && !w.codesys_running;
                let r = ui
                    .add_enabled(
                        !w.codesys_running,
                        egui::Checkbox::new(
                            &mut toolbar_shown,
                            "Add the VisuSYS button to the Standard toolbar of every profile",
                        ),
                    )
                    .on_disabled_hover_text(
                        "CODESYS is running and rewrites its toolbar files when it exits. \
                         Close CODESYS and press Refresh.",
                    );
                label_widget(&r, Role::CheckBox, !w.codesys_running, "Toolbar button");
                if !w.codesys_running {
                    w.toolbar = toolbar_shown;
                }
                ui.checkbox(
                    &mut w.include_import,
                    "Also install \"VisuSYS Import\" (experimental: imports pages from the VisuSYS outbox)",
                );

                let has_target = w.target.is_ok();
                let exe_ok = w.exe.is_absolute();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (en, why) = if !has_target {
                        (false, "The per-user folders are unknown.")
                    } else if !exe_ok {
                        (false, "The path of visusys.exe is unknown.")
                    } else {
                        (true, "")
                    };
                    let r = ui
                        .add_enabled(en, egui::Button::new("Preview install…").min_size(vec2(120.0, 28.0)))
                        .on_hover_text("Shows what would be written. Nothing changes yet.")
                        .on_disabled_hover_text(why);
                    label_widget(&r, Role::Button, en, "Preview install");
                    if r.clicked() {
                        w.preview(Operation::Install);
                    }
                    let installed = w.installed();
                    let (en, why) = if !has_target {
                        (false, "The per-user folders are unknown.")
                    } else if !installed {
                        (false, "VisuSYS is not installed for this user.")
                    } else {
                        (true, "")
                    };
                    let r = ui
                        .add_enabled(en, egui::Button::new("Preview uninstall…").min_size(vec2(120.0, 28.0)))
                        .on_hover_text("Shows what would be removed. Nothing changes yet.")
                        .on_disabled_hover_text(why);
                    label_widget(&r, Role::Button, en, "Preview uninstall");
                    if r.clicked() {
                        w.preview(Operation::Uninstall);
                    }
                    let r = ui
                        .button("Refresh")
                        .on_hover_text("Search CODESYS again and re-check the installation");
                    if r.clicked() {
                        w.refresh();
                        w.pending = None;
                    }
                });

                let mut confirm = false;
                let mut discard = false;
                if let Some(p) = &w.pending {
                    ui.add_space(8.0);
                    let fr = egui::Frame::new()
                        .fill(pal.accent_subtle)
                        .stroke(Stroke::new(1.0, pal.accent))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let what = if p.operation == Operation::Uninstall {
                                "Uninstall"
                            } else {
                                "Install"
                            };
                            ui.label(
                                RichText::new(format!("{what} preview — nothing has been written yet"))
                                    .font(strong_font(13.0))
                                    .color(pal.text),
                            );
                            ui.add_space(4.0);
                            report_ui(ui, &pal, p);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let (en, why) = if p.has_problems() {
                                    (false, "The preview reports problems; resolve them and preview again.")
                                } else if p.changes() == 0 {
                                    (false, "Nothing would change: everything is up to date.")
                                } else {
                                    (true, "")
                                };
                                let label = format!("{what} now");
                                let r = ui
                                    .add_enabled(
                                        en,
                                        egui::Button::new(RichText::new(&label).strong())
                                            .min_size(vec2(120.0, 28.0)),
                                    )
                                    .on_disabled_hover_text(why);
                                label_widget(&r, Role::Button, en, &label);
                                if r.clicked() {
                                    confirm = true;
                                }
                                let r = ui.add(egui::Button::new("Discard").min_size(vec2(84.0, 28.0)));
                                label_widget(&r, Role::Button, true, "Discard preview");
                                if r.clicked() {
                                    discard = true;
                                }
                            });
                        });
                    if w.scroll_to_report {
                        fr.response.scroll_to_me(Some(Align::Max));
                        w.scroll_to_report = false;
                    }
                }
                if confirm {
                    w.confirm();
                    if let Some(r) = &w.result {
                        state.status = if r.has_problems() {
                            "CODESYS integration: finished with problems".into()
                        } else {
                            format!("CODESYS integration: {} change(s)", r.changes())
                        };
                    }
                }
                if discard {
                    w.pending = None;
                }
                if let Some(r) = &w.result {
                    ui.add_space(8.0);
                    let title = if r.operation == Operation::Uninstall {
                        "Uninstall result"
                    } else {
                        "Install result"
                    };
                    let top = ui.cursor().min;
                    heading(ui, &pal, title);
                    report_ui(ui, &pal, r);
                    if !r.has_problems() {
                        note(ui, &pal, "Restart CODESYS to see the changes.");
                    }
                    if w.scroll_to_report {
                        let rect = egui::Rect::from_min_max(top, ui.cursor().min + vec2(1.0, 0.0));
                        ui.scroll_to_rect(rect, Some(Align::Min));
                        w.scroll_to_report = false;
                    }
                }

                ui.add_space(8.0);
                egui::CollapsingHeader::new("Add the button manually (Tools > Customize)")
                    .id_salt("cds-manual")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(MANUAL_STEPS).color(pal.text)).wrap());
                    });
            });
            close = footer(ui, "CODESYS Integration", &[btn("Close")]).is_some();
        },
    );
    open && !close
}

// ================================================================= cheat sheet

const CHEAT_MD: &str = include_str!("../../../../docs/editing-tools.md");

#[derive(Clone, Debug)]
enum Block {
    Para(String),
    Bullet(usize, String),
    Table(Vec<Vec<String>>),
    Code(String),
}

#[derive(Clone, Debug)]
struct Section {
    level: usize,
    title: String,
    blocks: Vec<Block>,
    /// Lower-case text of the section (search).
    hay: String,
}

/// State of the cheat-sheet viewer.
pub struct CheatSheetWin {
    /// Search text.
    pub query: String,
    sections: Vec<Section>,
    jump: Option<usize>,
}

impl Default for CheatSheetWin {
    fn default() -> Self {
        CheatSheetWin {
            query: String::new(),
            sections: parse_markdown(CHEAT_MD),
            jump: None,
        }
    }
}

impl CheatSheetWin {
    /// Titles of the sections that match the search.
    pub fn matching_titles(&self) -> Vec<String> {
        let q = self.query.trim().to_lowercase();
        self.sections
            .iter()
            .filter(|s| !s.title.is_empty() && (q.is_empty() || s.hay.contains(&q)))
            .map(|s| s.title.clone())
            .collect()
    }
}

fn split_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cur.push('|');
            chars.next();
        } else if c == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn is_separator_row(cells: &[String]) -> bool {
    cells.iter().all(|c| {
        let c = c.trim();
        !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
    })
}

/// A small Markdown subset: ATX headings, paragraphs, bullets / numbered
/// items, pipe tables and fenced code.
fn parse_markdown(md: &str) -> Vec<Section> {
    let mut out = vec![Section {
        level: 0,
        title: String::new(),
        blocks: Vec::new(),
        hay: String::new(),
    }];
    let mut para = String::new();
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut code: Option<String> = None;
    fn flush(out: &mut [Section], para: &mut String, table: &mut Vec<Vec<String>>) {
        let s = out.last_mut().expect("one section");
        if !para.is_empty() {
            s.blocks.push(Block::Para(std::mem::take(para)));
        }
        if !table.is_empty() {
            s.blocks.push(Block::Table(std::mem::take(table)));
        }
    }
    for line in md.lines() {
        let t = line.trim_end();
        let ts = t.trim_start();
        if let Some(c) = code.as_mut() {
            if ts.starts_with("```") {
                let c = code.take().unwrap_or_default();
                out.last_mut()
                    .expect("one section")
                    .blocks
                    .push(Block::Code(c.trim_end().to_string()));
            } else {
                c.push_str(t);
                c.push('\n');
            }
            continue;
        }
        if ts.starts_with("```") {
            flush(&mut out, &mut para, &mut table);
            code = Some(String::new());
            continue;
        }
        if t.starts_with('#') {
            flush(&mut out, &mut para, &mut table);
            let level = t.chars().take_while(|&c| c == '#').count();
            out.push(Section {
                level,
                title: t[level..].trim().to_string(),
                blocks: Vec::new(),
                hay: String::new(),
            });
            continue;
        }
        if ts.starts_with('|') {
            if !para.is_empty() {
                let s = out.last_mut().expect("one section");
                s.blocks.push(Block::Para(std::mem::take(&mut para)));
            }
            let cells = split_row(ts);
            if !is_separator_row(&cells) {
                table.push(cells);
            }
            continue;
        }
        if !table.is_empty() {
            flush(&mut out, &mut para, &mut table);
        }
        if ts.is_empty() {
            flush(&mut out, &mut para, &mut table);
            continue;
        }
        let indent = (t.len() - ts.len()) / 2;
        let numbered = ts
            .split_once(". ")
            .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if let Some(rest) = ts.strip_prefix("- ").or_else(|| ts.strip_prefix("* ")) {
            flush(&mut out, &mut para, &mut table);
            out.last_mut()
                .expect("one section")
                .blocks
                .push(Block::Bullet(indent, rest.to_string()));
            continue;
        }
        if let Some((n, rest)) = numbered {
            flush(&mut out, &mut para, &mut table);
            out.last_mut()
                .expect("one section")
                .blocks
                .push(Block::Bullet(indent, format!("{n}. {rest}")));
            continue;
        }
        // continuation of a bullet
        if para.is_empty()
            && indent > 0
            && let Some(Block::Bullet(_, b)) =
                out.last_mut().expect("one section").blocks.last_mut()
        {
            b.push(' ');
            b.push_str(ts);
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(ts.strip_prefix("> ").unwrap_or(ts));
    }
    if let Some(c) = code {
        out.last_mut()
            .expect("one section")
            .blocks
            .push(Block::Code(c));
    }
    flush(&mut out, &mut para, &mut table);
    for s in &mut out {
        let mut hay = s.title.to_lowercase();
        for b in &s.blocks {
            hay.push('\n');
            match b {
                Block::Para(t) | Block::Bullet(_, t) | Block::Code(t) => {
                    hay.push_str(&t.to_lowercase())
                }
                Block::Table(rows) => {
                    for r in rows {
                        hay.push_str(&r.join(" ").to_lowercase());
                        hay.push('\n');
                    }
                }
            }
        }
        s.hay = hay;
    }
    out.retain(|s| !(s.title.is_empty() && s.blocks.is_empty()));
    out
}

/// Inline Markdown (`code`, **bold**, *italic*, [links](…)) as a layout job.
fn inline_job(text: &str, size: f32, color: Color32, pal: &Pal, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut bold = false;
    let mut italic = false;
    let mut buf = String::new();
    let fmt = |bold: bool, italic: bool| TextFormat {
        font_id: if bold {
            strong_font(size)
        } else {
            ui_font(size)
        },
        color,
        italics: italic,
        ..Default::default()
    };
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '`'
            && let Some(end) = rest[1..].find('`')
        {
            job.append(&std::mem::take(&mut buf), 0.0, fmt(bold, italic));
            job.append(
                &rest[1..=end],
                0.0,
                TextFormat {
                    font_id: mono_font(size - 1.0),
                    color: pal.text,
                    background: pal.chrome,
                    ..Default::default()
                },
            );
            rest = &rest[end + 2..];
            continue;
        }
        if let Some(r) = rest.strip_prefix("**") {
            job.append(&std::mem::take(&mut buf), 0.0, fmt(bold, italic));
            bold = !bold;
            rest = r;
            continue;
        }
        if c == '*' && (italic || rest[1..].contains('*')) {
            job.append(&std::mem::take(&mut buf), 0.0, fmt(bold, italic));
            italic = !italic;
            rest = &rest[1..];
            continue;
        }
        if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close..].find(')')
        {
            buf.push_str(&rest[1..close]);
            rest = &rest[close + end + 1..];
            continue;
        }
        buf.push(c);
        rest = &rest[c.len_utf8()..];
    }
    job.append(&buf, 0.0, fmt(bold, italic));
    job
}

fn rich_label(ui: &mut Ui, text: &str, size: f32, color: Color32, pal: &Pal) {
    let w = ui.available_width();
    let job = inline_job(text, size, color, pal, w);
    let plain: String = job.text.clone();
    let r = ui.add(egui::Label::new(job).wrap());
    label_widget(&r, Role::Label, true, &plain);
}

fn section_ui(ui: &mut Ui, pal: &Pal, s: &Section) -> egui::Response {
    let size = match s.level {
        1 => 20.0,
        2 => 16.0,
        _ => 14.0,
    };
    ui.add_space(if s.level <= 2 { 10.0 } else { 6.0 });
    let head = ui.label(
        RichText::new(&s.title)
            .font(strong_font(size))
            .color(pal.text),
    );
    for b in &s.blocks {
        match b {
            Block::Para(t) => {
                rich_label(ui, t, 13.0, pal.text, pal);
                ui.add_space(4.0);
            }
            Block::Bullet(indent, t) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(8.0 + 16.0 * *indent as f32);
                    ui.label(RichText::new("•").color(pal.text2));
                    ui.vertical(|ui| rich_label(ui, t, 13.0, pal.text, pal));
                });
            }
            Block::Code(c) => {
                egui::Frame::new()
                    .fill(pal.chrome)
                    .corner_radius(CornerRadius::same(3))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(c).font(mono_font(12.0)).color(pal.text));
                    });
            }
            Block::Table(rows) => table_ui(ui, pal, rows),
        }
    }
    head
}

fn table_ui(ui: &mut Ui, pal: &Pal, rows: &[Vec<String>]) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let total = ui.available_width() - 4.0;
    // first column narrower, the rest share
    let first = if cols == 1 {
        total
    } else {
        (total * 0.3).min(260.0)
    };
    let other = if cols > 1 {
        (total - first) / (cols - 1) as f32
    } else {
        0.0
    };
    egui::Frame::new()
        .stroke(Stroke::new(1.0, pal.border_subtle))
        .corner_radius(CornerRadius::same(3))
        .show(ui, |ui| {
            for (ri, r) in rows.iter().enumerate() {
                let fill = if ri == 0 {
                    pal.chrome
                } else if ri % 2 == 0 {
                    pal.panel
                } else {
                    Color32::TRANSPARENT
                };
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            for ci in 0..cols {
                                let w = if ci == 0 { first } else { other } - 12.0;
                                let cell = r.get(ci).map_or("", String::as_str);
                                ui.allocate_ui_with_layout(
                                    vec2(w.max(40.0), 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(w.max(40.0));
                                        let color = if ri == 0 { pal.text2 } else { pal.text };
                                        rich_label(ui, cell, 12.0, color, pal);
                                    },
                                );
                            }
                        });
                    });
            }
        });
    ui.add_space(6.0);
}

fn cheat_ui(state: &mut AppState, ctx: &Context, w: &mut CheatSheetWin) -> bool {
    let pal = state.pal.clone();
    let mut open = true;
    show_window(
        ctx,
        "Editing Tools Cheat Sheet",
        "cheat",
        vec2(1000.0, 760.0),
        &mut open,
        |ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 28.0), Sense::hover());
            search_field(
                ui,
                &pal,
                rect,
                &mut w.query,
                "Search the cheat sheet",
                "cheat-search",
            );
            let q = w.query.trim().to_lowercase();
            let visible: Vec<usize> = w
                .sections
                .iter()
                .enumerate()
                .filter(|(_, s)| q.is_empty() || s.hay.contains(&q))
                .map(|(i, _)| i)
                .collect();
            if !q.is_empty() {
                ui.label(
                    RichText::new(format!("{} section(s) match", visible.len()))
                        .color(pal.text2)
                        .size(11.5),
                );
            }
            ui.add_space(4.0);
            let h = 620.0;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(220.0, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(220.0);
                    ScrollArea::vertical()
                        .id_salt("cheat-toc")
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for &i in &visible {
                                let s = &w.sections[i];
                                if s.level > 2 || s.title.is_empty() {
                                    continue;
                                }
                                let text = if s.level == 1 {
                                    RichText::new(&s.title).font(strong_font(13.0))
                                } else {
                                    RichText::new(&s.title).size(12.5)
                                };
                                if ui.add(egui::Button::selectable(false, text)).clicked() {
                                    w.jump = Some(i);
                                }
                            }
                        });
                });
                ui.separator();
                ScrollArea::vertical()
                    .id_salt("cheat-body")
                    .max_height(h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // the parent row is horizontal; the sections stack
                        ui.set_width(ui.available_width());
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            if visible.is_empty() {
                                ui.label(
                                    RichText::new("No section matches the search.")
                                        .color(pal.text2),
                                );
                            }
                            for &i in &visible {
                                let r = section_ui(ui, &pal, &w.sections[i]);
                                if w.jump == Some(i) {
                                    ui.scroll_to_rect(r.rect, Some(Align::TOP));
                                    w.jump = None;
                                }
                            }
                        });
                    });
            });
        },
    );
    open
}

// ================================================================== image pool

/// State of the image-pool preview mapping window.
pub struct ImagePoolWin {
    /// Explicit id → file mapping (draft).
    pub map: BTreeMap<String, PathBuf>,
    /// Folder searched by file name (draft).
    pub folder: Option<PathBuf>,
    /// Ids listed.
    pub ids: Vec<String>,
    /// Text of the "add id" field.
    pub new_id: String,
    thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

impl ImagePoolWin {
    fn new(state: &AppState) -> Self {
        let (map, folder, ids) = state.project.as_ref().map_or_else(
            || (BTreeMap::new(), None, Vec::new()),
            |p| {
                (
                    crate::images::image_map(&p.doc),
                    crate::images::image_folder(&p.doc),
                    crate::images::known_ids(&p.doc),
                )
            },
        );
        ImagePoolWin {
            map,
            folder,
            ids,
            new_id: String::new(),
            thumbs: HashMap::new(),
        }
    }

    /// The file an id resolves to with the draft mapping, and whether it
    /// came from the folder.
    fn resolve(&self, id: &str) -> Option<(PathBuf, bool)> {
        if let Some(p) = self.map.get(id) {
            return Some((p.clone(), false));
        }
        let folder = self.folder.as_ref()?;
        let short = id.rsplit('.').next().unwrap_or(id);
        for name in [id, short] {
            for ext in IMAGE_EXTS {
                let p = folder.join(format!("{name}.{ext}"));
                if p.is_file() {
                    return Some((p, true));
                }
            }
        }
        None
    }

    fn thumb(&mut self, ctx: &Context, path: &Path) -> Option<egui::TextureHandle> {
        self.thumbs
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let (w, h, px) = crate::images::decode(path)?;
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
                Some(ctx.load_texture(
                    format!("pool-thumb:{}", path.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                ))
            })
            .clone()
    }
}

const IMAGE_EXTS: [&str; 5] = ["png", "bmp", "jpg", "jpeg", "svg"];

#[allow(clippy::too_many_lines)]
fn images_ui(state: &mut AppState, ctx: &Context, w: &mut ImagePoolWin) -> bool {
    let pal = state.pal.clone();
    let mut open = true;
    let mut keep = true;
    show_window(
        ctx,
        "Image Pool Preview Mapping",
        "images",
        vec2(820.0, 640.0),
        &mut open,
        |ui| {
            if state.project.is_none() {
                keep = no_project(ui, &pal, "Image pool");
                return;
            }
            banner(
                ui,
                pal.info_subtle,
                pal.info,
                pal.text,
                "Preview only — VisuSYS never writes images to CODESYS. The mapping is stored in the \
             VisuSYS project file and only feeds the canvas preview.",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Image folder:");
                match &w.folder {
                    Some(f) => {
                        ui.label(RichText::new(f.display().to_string()).font(mono_font(11.5)))
                    }
                    None => ui.label(RichText::new("none").color(pal.text3)),
                };
                if ui
                    .button("Choose folder…")
                    .on_hover_text("Ids are looked up as <Id>.png|bmp|jpg|svg in this folder")
                    .clicked()
                    && let Some(f) = state.dialogs.pick_folder("Image folder")
                {
                    w.folder = Some(f);
                }
                let has = w.folder.is_some();
                if ui
                    .add_enabled(has, egui::Button::new("Clear folder"))
                    .on_disabled_hover_text("No folder is set.")
                    .clicked()
                {
                    w.folder = None;
                }
            });
            ui.add_space(4.0);
            let list_h = 400.0;
            ScrollArea::vertical()
            .id_salt("pool-ids")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if w.ids.is_empty() {
                    ui.label(
                        RichText::new(
                            "No element of this project uses an image id yet. Add an id below to map it.",
                        )
                        .color(pal.text2),
                    );
                }
                let ids = w.ids.clone();
                egui::Grid::new("pool-grid")
                    .num_columns(4)
                    .striped(true)
                    .spacing(vec2(12.0, 6.0))
                    .min_row_height(44.0)
                    .show(ui, |ui| {
                        for id in &ids {
                            let res = w.resolve(id);
                            // thumbnail
                            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::same(2),
                                Stroke::new(1.0, pal.border_subtle),
                                egui::StrokeKind::Inside,
                            );
                            if let Some((p, _)) = &res
                                && let Some(tex) = w.thumb(ui.ctx(), p)
                            {
                                let s = tex.size_vec2();
                                let k = (36.0 / s.x.max(s.y)).min(1.0);
                                let ir = egui::Rect::from_center_size(r.center(), s * k);
                                ui.painter().image(
                                    tex.id(),
                                    ir,
                                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            ui.label(RichText::new(id).font(mono_font(12.0)).color(pal.text));
                            match &res {
                                Some((p, from_folder)) => {
                                    let what = if *from_folder { "folder" } else { "file" };
                                    ui.label(
                                        RichText::new(format!("{what}: {}", p.display()))
                                            .color(pal.text2)
                                            .size(11.5),
                                    )
                                }
                                None => ui.label(RichText::new("not found").color(pal.warning)),
                            };
                            ui.horizontal(|ui| {
                                let r = ui.button("Choose file…");
                                label_widget(&r, Role::Button, true, &format!("Choose file for {id}"));
                                if r.clicked()
                                    && let Some(f) = state.dialogs.open_file(
                                        &format!("Image for {id}"),
                                        &[("Images", &IMAGE_EXTS)],
                                    )
                                {
                                    w.map.insert(id.clone(), f);
                                }
                                let mapped = w.map.contains_key(id);
                                let r = ui
                                    .add_enabled(mapped, egui::Button::new("Clear"))
                                    .on_disabled_hover_text("No file is mapped explicitly.");
                                label_widget(&r, Role::Button, mapped, &format!("Clear file for {id}"));
                                if r.clicked() {
                                    w.map.remove(id);
                                }
                            });
                            ui.end_row();
                        }
                    });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Add image id:");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut w.new_id)
                        .hint_text("e.g. Pool.Logo")
                        .desired_width(220.0),
                );
                label_widget(&r, Role::TextInput, true, "New image id");
                let id = w.new_id.trim().to_string();
                let (en, why) = if id.is_empty() {
                    (false, "Type an image id first.")
                } else if w.ids.contains(&id) {
                    (false, "This id is already listed.")
                } else {
                    (true, "")
                };
                let r = ui
                    .add_enabled(en, egui::Button::new("Add"))
                    .on_disabled_hover_text(why);
                label_widget(&r, Role::Button, en, "Add image id");
                if r.clicked() {
                    w.ids.push(id);
                    w.ids.sort();
                    w.new_id.clear();
                }
            });
            match footer(ui, "Image pool", &[btn("OK"), btn("Apply"), btn("Cancel")]) {
                Some(i @ (0 | 1)) => {
                    let map = w.map.clone();
                    crate::images::set_image_map(state, &map, w.folder.as_deref());
                    state.status = format!("Image preview mapping: {} file(s)", map.len());
                    keep = i == 1;
                }
                Some(_) => keep = false,
                None => {}
            }
        },
    );
    open && keep
}

// ======================================================================= texts

/// State of the texts table.
pub struct TextsWin {
    /// Scope.
    pub scope: ScopeKind,
    /// Edited rows.
    pub rows: Vec<TextRow>,
    /// Rows as extracted from the document.
    pub loaded: Vec<TextRow>,
    /// Filter text.
    pub filter: String,
    /// Problems of the last apply / import.
    pub problems: Vec<String>,
    /// Document revision the rows were extracted at.
    pub revision: u64,
    /// Last info line (export / import).
    pub info: String,
}

type RowKey = (String, String, &'static str);

fn row_key(r: &TextRow) -> RowKey {
    (
        r.page.to_ascii_lowercase(),
        r.element.to_ascii_lowercase(),
        r.member.name(),
    )
}

impl TextsWin {
    fn new(state: &AppState) -> Self {
        let mut w = TextsWin {
            scope: default_scope(state),
            rows: Vec::new(),
            loaded: Vec::new(),
            filter: String::new(),
            problems: Vec::new(),
            revision: 0,
            info: String::new(),
        };
        w.reload(state);
        w
    }

    /// Re-extracts the rows of the scope (discards edits).
    pub fn reload(&mut self, state: &AppState) {
        let Some(p) = state.project.as_ref() else {
            return;
        };
        self.revision = p.doc.revision();
        self.loaded = match scope_of(state, self.scope) {
            Ok(s) => etext::extract_texts(&p.doc, &s),
            Err(_) => Vec::new(),
        };
        self.rows = self.loaded.clone();
    }

    /// Rows whose text differs from the document.
    pub fn changed(&self) -> usize {
        let orig: HashMap<RowKey, &str> = self
            .loaded
            .iter()
            .map(|r| (row_key(r), r.text.as_str()))
            .collect();
        self.rows
            .iter()
            .filter(|r| orig.get(&row_key(r)) != Some(&r.text.as_str()))
            .count()
    }
}

/// Applies the edited rows as one undo step.
fn apply_texts(state: &mut AppState, w: &mut TextsWin) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    w.problems.clear();
    match etext::apply_texts(&p.doc, &w.rows) {
        Ok(res) => {
            for (k, why) in &res.problems {
                w.problems.push(format!("Row {}: {why}", k + 1));
            }
            if let Some(plan) = res.plan {
                state.apply_plan(Ok(plan), false);
            } else if w.problems.is_empty() {
                w.info = "No text differs from the project.".into();
            }
        }
        Err(e) => w.problems.push(e.to_string()),
    }
    let problems = std::mem::take(&mut w.problems);
    w.reload(state);
    w.problems = problems;
}

#[allow(clippy::too_many_lines)]
fn texts_ui(state: &mut AppState, ctx: &Context, w: &mut TextsWin) -> bool {
    let pal = state.pal.clone();
    let mut open = true;
    let mut keep = true;
    // follow the document while nothing is edited
    if let Some(p) = state.project.as_ref()
        && p.doc.revision() != w.revision
        && w.changed() == 0
    {
        w.reload(state);
    }
    show_window(
        ctx,
        "Texts",
        "texts",
        vec2(1000.0, 680.0),
        &mut open,
        |ui| {
            if state.project.is_none() {
                keep = no_project(ui, &pal, "Texts");
                return;
            }
            if scope_picker(ui, state, &mut w.scope) {
                w.reload(state);
            }
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(260.0, 26.0), Sense::hover());
                search_field(
                    ui,
                    &pal,
                    rect,
                    &mut w.filter,
                    "Filter texts",
                    "texts-filter",
                );
                if ui
                    .button("Reload")
                    .on_hover_text("Read the texts from the project again (discards edits)")
                    .clicked()
                {
                    w.reload(state);
                    w.problems.clear();
                }
                let has_rows = !w.rows.is_empty();
                let r = ui
                    .add_enabled(has_rows, egui::Button::new("Export CSV…"))
                    .on_hover_text("Semicolon-separated page;element;member;text (UTF-8)")
                    .on_disabled_hover_text("There are no texts to export.");
                label_widget(&r, Role::Button, has_rows, "Export CSV");
                if r.clicked()
                    && let Some(path) =
                        state
                            .dialogs
                            .save_file("Export Texts", "texts.csv", &[("CSV", &["csv"])])
                {
                    match std::fs::write(&path, etext::to_csv(&w.rows)) {
                        Ok(()) => {
                            w.info =
                                format!("Exported {} text(s) to {}", w.rows.len(), path.display())
                        }
                        Err(e) => w.problems = vec![format!("Export failed: {e}")],
                    }
                }
                let r = ui.button("Import CSV…").on_hover_text(
                    "Replaces the table; nothing changes in the project until Apply",
                );
                label_widget(&r, Role::Button, true, "Import CSV");
                if r.clicked()
                    && let Some(path) = state
                        .dialogs
                        .open_file("Import Texts", &[("CSV", &["csv", "txt"])])
                {
                    match std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|s| etext::from_csv(&s).map_err(|e| e.to_string()))
                    {
                        Ok(rows) => {
                            w.info =
                                format!("Imported {} row(s) from {}", rows.len(), path.display());
                            w.rows = rows;
                            w.problems.clear();
                        }
                        Err(e) => w.problems = vec![format!("Import failed: {e}")],
                    }
                }
            });
            let changed = w.changed();
            let stale = state
                .project
                .as_ref()
                .is_some_and(|p| p.doc.revision() != w.revision);
            ui.label(
                RichText::new(format!("{} text(s), {} changed", w.rows.len(), changed))
                    .color(pal.text2)
                    .size(11.5),
            );
            if stale {
                banner(
                    ui,
                    pal.warning_subtle,
                    pal.warning,
                    pal.text,
                    "The project changed after the table was loaded. Apply still matches rows by page \
                 and element name; Reload discards your edits.",
                );
            }
            // header
            let total = ui.available_width();
            let (cw_page, cw_elem, cw_mem) = (170.0, 170.0, 70.0);
            let cw_text = (total - cw_page - cw_elem - cw_mem - 40.0).max(160.0);
            ui.horizontal(|ui| {
                for (t, wd) in [
                    ("Page", cw_page),
                    ("Element", cw_elem),
                    ("Member", cw_mem),
                    ("Text", cw_text),
                ] {
                    sized(
                        ui,
                        [wd, 18.0],
                        egui::Label::new(RichText::new(t).font(strong_font(12.0)).color(pal.text2)),
                    );
                }
            });
            let orig: HashMap<RowKey, String> = w
                .loaded
                .iter()
                .map(|r| (row_key(r), r.text.clone()))
                .collect();
            let f = w.filter.trim().to_lowercase();
            let shown: Vec<usize> = (0..w.rows.len())
                .filter(|&i| {
                    let r = &w.rows[i];
                    f.is_empty()
                        || r.text.to_lowercase().contains(&f)
                        || r.element.to_lowercase().contains(&f)
                        || r.page.to_lowercase().contains(&f)
                })
                .collect();
            let row_h = 24.0;
            ScrollArea::vertical()
                .id_salt("texts-rows")
                .max_height(400.0)
                .auto_shrink([false, false])
                .show_rows(ui, row_h, shown.len(), |ui, range| {
                    for &i in &shown[range] {
                        let is_changed = orig.get(&row_key(&w.rows[i])) != Some(&w.rows[i].text);
                        let r = &mut w.rows[i];
                        ui.horizontal(|ui| {
                            let color = if is_changed {
                                pal.text_accent
                            } else {
                                pal.text
                            };
                            sized(
                                ui,
                                [cw_page, row_h - 4.0],
                                egui::Label::new(RichText::new(&r.page).color(color)).truncate(),
                            );
                            sized(
                                ui,
                                [cw_elem, row_h - 4.0],
                                egui::Label::new(
                                    RichText::new(&r.element).font(mono_font(11.5)).color(color),
                                )
                                .truncate(),
                            );
                            sized(
                                ui,
                                [cw_mem, row_h - 4.0],
                                egui::Label::new(RichText::new(r.member.name()).color(pal.text2)),
                            );
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut r.text)
                                    .id_salt(("text-row", i))
                                    .desired_width(cw_text),
                            );
                            label_widget(
                                &resp,
                                Role::TextInput,
                                true,
                                &format!("Text row {}", i + 1),
                            );
                        });
                    }
                });
            if w.rows.is_empty() {
                ui.label(
                    RichText::new("No static texts or tooltips in this scope.").color(pal.text2),
                );
            }
            if !w.info.is_empty() {
                ui.label(RichText::new(&w.info).color(pal.text2).size(11.5));
            }
            for p in w.problems.iter().take(8) {
                ui.label(RichText::new(p).color(pal.error).size(11.5));
            }
            if w.problems.len() > 8 {
                ui.label(
                    RichText::new(format!("… and {} more", w.problems.len() - 8))
                        .color(pal.error)
                        .size(11.5),
                );
            }
            match footer(
                ui,
                "Texts",
                &[
                    btn_if("Apply", changed > 0, "No text differs from the project."),
                    btn("Close"),
                ],
            ) {
                Some(0) => apply_texts(state, w),
                Some(_) => keep = false,
                None => {}
            }
        },
    );
    open && keep
}

// ======================================================================= style

/// Style tool mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StyleMode {
    /// Literal colours / fonts → style tokens.
    Convert,
    /// Style tokens → literal values.
    Detach,
}

/// One previewed property change.
#[derive(Clone, Debug)]
pub struct StyleChange {
    /// Page name.
    pub page: String,
    /// Element name.
    pub element: String,
    /// Property label.
    pub what: String,
    /// Value before.
    pub before: String,
    /// Value after.
    pub after: String,
    /// Swatches (colours only).
    pub colors: Option<(Color32, Color32)>,
}

type StyleKey = (
    u64,
    ScopeKind,
    Option<PageId>,
    Vec<ElemId>,
    u8,
    bool,
    StyleMode,
);

/// State of the style convert / detach window.
pub struct StyleWin {
    /// Mode.
    pub mode: StyleMode,
    /// Scope.
    pub scope: ScopeKind,
    /// Colour tolerance per channel (convert).
    pub tolerance: u8,
    /// Also convert explicit fonts (convert).
    pub fonts: bool,
    cache: Option<(StyleKey, Result<Plan, String>, Vec<StyleChange>)>,
}

impl StyleWin {
    fn new(state: &AppState, mode: StyleMode) -> Self {
        StyleWin {
            mode,
            scope: default_scope(state),
            tolerance: 0,
            fonts: true,
            cache: None,
        }
    }

    /// The plan for the current parameters (cached per document revision).
    pub fn plan(&mut self, state: &AppState) -> (Result<Plan, String>, Vec<StyleChange>) {
        let Some(p) = state.project.as_ref() else {
            return (Err("No project is open.".into()), Vec::new());
        };
        let key: StyleKey = (
            p.doc.revision(),
            self.scope,
            state.active_page(),
            state.selection(),
            self.tolerance,
            self.fonts,
            self.mode,
        );
        if let Some((k, plan, ch)) = &self.cache
            && *k == key
        {
            return (plan.clone(), ch.clone());
        }
        let lang = state.settings.property_language.clone();
        let plan = scope_of(state, self.scope)
            .map_err(str::to_string)
            .and_then(|s| {
                match self.mode {
                    StyleMode::Convert => estyle::literals_to_style(
                        &p.doc,
                        &s,
                        None,
                        ToStyleOptions {
                            tolerance: self.tolerance,
                            fonts: self.fonts,
                        },
                    ),
                    StyleMode::Detach => estyle::detach_from_style(&p.doc, &s, None),
                }
                .map_err(|e| e.to_string())
            });
        let changes = plan
            .as_ref()
            .map(|pl| style_changes(&p.doc, pl, &lang))
            .unwrap_or_default();
        self.cache = Some((key, plan.clone(), changes.clone()));
        (plan, changes)
    }
}

fn color_of(v: &PropValue) -> Option<Color32> {
    let PropValue::Color(c) = v else {
        return None;
    };
    let argb = c.argb();
    let [a, r, g, b] = argb.to_be_bytes();
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

fn fmt_value(v: &PropValue) -> String {
    match v {
        PropValue::Unset => "–".into(),
        PropValue::Color(ColorValue::Named { name, .. }) => format!("style colour {name}"),
        PropValue::Color(c) => format!("#{:08X}", c.argb()),
        PropValue::Font(f) => {
            let color = match &f.color {
                ColorValue::Named { name, .. } => name.clone(),
                c => format!("#{:08X}", c.argb()),
            };
            match &f.style_name {
                Some(n) => format!("style font {n}, {color}"),
                None => format!("{} {} px, {color}", f.family, f.size),
            }
        }
        other => {
            let s = format!("{other:?}");
            if s.chars().count() > 60 {
                format!("{}…", s.chars().take(60).collect::<String>())
            } else {
                s
            }
        }
    }
}

/// The property changes of a style plan (element replacements).
fn style_changes(doc: &visusys_model::Document, plan: &Plan, lang: &str) -> Vec<StyleChange> {
    let repo = doc.repo();
    let mut out = Vec::new();
    for op in &plan.ops {
        let Op::Replace {
            page, id, element, ..
        } = op
        else {
            continue;
        };
        let Some(pg) = doc.page(*page) else { continue };
        let Some(old) = pg.element(*id) else { continue };
        let mut mids = old.member_ids();
        mids.extend(element.member_ids());
        mids.sort_unstable();
        mids.dedup();
        for mid in mids {
            let a = props::get(repo, old, mid);
            let b = props::get(repo, element, mid);
            if a == b {
                continue;
            }
            let what = repo
                .label_path(old.type_name(), mid, lang)
                .map_or_else(|| format!("member {mid}"), |v| v.join(" › "));
            let colors = color_of(&a).zip(color_of(&b));
            out.push(StyleChange {
                page: pg.name().to_string(),
                element: old.identifier().to_string(),
                what,
                before: fmt_value(&a),
                after: fmt_value(&b),
                colors,
            });
        }
    }
    out
}

fn swatch(ui: &mut Ui, pal: &Pal, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    ui.painter().rect(
        r,
        CornerRadius::same(2),
        c,
        Stroke::new(1.0, pal.border),
        egui::StrokeKind::Inside,
    );
}

#[allow(clippy::too_many_lines)]
fn style_ui(state: &mut AppState, ctx: &Context, w: &mut StyleWin) -> bool {
    let pal = state.pal.clone();
    let mut open = true;
    let mut keep = true;
    let (title, id) = match w.mode {
        StyleMode::Convert => ("Convert to Style Colours/Fonts", "style-convert"),
        StyleMode::Detach => ("Detach from Style", "style-detach"),
    };
    show_window(ctx, title, id, vec2(860.0, 600.0), &mut open, |ui| {
        if state.project.is_none() {
            keep = no_project(ui, &pal, "Style");
            return;
        }
        note(
            ui,
            &pal,
            match w.mode {
                StyleMode::Convert => {
                    "Replaces fixed colours (and optionally explicit fonts) that equal a colour or \
                     font of the project's style by the style token, so the elements follow the \
                     style. Nearest match within the tolerance; alpha must match."
                }
                StyleMode::Detach => {
                    "Replaces style colours and style fonts by their current values, so the \
                     elements no longer change with the style."
                }
            },
        );
        ui.add_space(4.0);
        scope_picker(ui, state, &mut w.scope);
        if w.mode == StyleMode::Convert {
            ui.horizontal(|ui| {
                ui.label("Colour tolerance (per channel):");
                let r = ui.add(egui::Slider::new(&mut w.tolerance, 0..=64));
                label_widget(&r, Role::Slider, true, "Colour tolerance");
            });
            ui.checkbox(
                &mut w.fonts,
                "Also convert explicit fonts that equal a style font",
            );
        }
        let (plan, changes) = w.plan(state);
        ui.add_space(6.0);
        match &plan {
            Ok(p) => {
                ui.label(
                    RichText::new(format!(
                        "{} — {} property change(s)",
                        p.summary().describe(),
                        changes.len()
                    ))
                    .font(strong_font(13.0))
                    .color(pal.text),
                );
            }
            Err(e) => {
                ui.label(RichText::new(e).color(pal.text2));
            }
        }
        let row_h = 22.0;
        ScrollArea::vertical()
            .id_salt("style-preview")
            .max_height(360.0)
            .auto_shrink([false, false])
            .show_rows(ui, row_h, changes.len(), |ui, range| {
                for c in &changes[range] {
                    ui.horizontal(|ui| {
                        sized(
                            ui,
                            [220.0, row_h - 4.0],
                            egui::Label::new(
                                RichText::new(format!("{} / {}", c.page, c.element))
                                    .font(mono_font(11.5))
                                    .color(pal.text),
                            )
                            .truncate(),
                        );
                        sized(
                            ui,
                            [200.0, row_h - 4.0],
                            egui::Label::new(RichText::new(&c.what).color(pal.text2)).truncate(),
                        );
                        if let Some((a, _)) = c.colors {
                            swatch(ui, &pal, a);
                        }
                        ui.label(RichText::new(&c.before).color(pal.text2));
                        ui.label(RichText::new("→").color(pal.text3));
                        if let Some((_, b)) = c.colors {
                            swatch(ui, &pal, b);
                        }
                        ui.label(RichText::new(&c.after).color(pal.text));
                    });
                }
            });
        let reason = plan.as_ref().err().cloned().unwrap_or_default();
        match footer(
            ui,
            "Style",
            &[btn_if("Apply", plan.is_ok(), &reason), btn("Close")],
        ) {
            Some(0) => {
                if let Ok(p) = plan {
                    state.apply_plan(Ok(p), false);
                }
            }
            Some(_) => keep = false,
            None => {}
        }
    });
    open && keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_tables_and_headings() {
        let s = parse_markdown(
            "# A\n\ntext *it* **b**\n\n## B\n| x | y \\| z |\n|---|---|\n| `a` | b |\n- one\n  more\n",
        );
        assert_eq!(s[0].title, "A");
        assert_eq!(s[1].title, "B");
        let Block::Table(rows) = &s[1].blocks[0] else {
            panic!("table")
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], "y | z");
        let Block::Bullet(_, b) = &s[1].blocks[1] else {
            panic!("bullet")
        };
        assert_eq!(b, "one more");
    }

    #[test]
    fn cheat_sheet_parses_the_document() {
        let w = CheatSheetWin::default();
        let t = w.matching_titles();
        assert!(t.iter().any(|t| t == "Snapping"));
        assert!(t.len() > 5);
    }
}
