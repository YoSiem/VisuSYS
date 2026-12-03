//! Modal dialogs (flat, OK/Cancel order, Enter = OK, Esc = Cancel) and the
//! command palette.

use egui::{Align2, Context, Id, Key, Rect, RichText, Sense, Ui, pos2, vec2};
use visusys_model::actions::{self, EventActions, InputAction};
use visusys_model::{ColorValue, ElemId, Page, PageId, UsageType};

use crate::app::AppState;
use crate::commands::{self, Cmd};
use crate::messages::{Message, Severity, Source, ToastKind};
use crate::project::Project;
use crate::shell::widgets::label_widget;
use crate::theme::{mono_font, strong_font, ui_font};

/// What runs after the unsaved-changes prompt.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    /// New project.
    New,
    /// Open dialog.
    Open,
    /// Import dialog.
    Import,
    /// Open this file.
    OpenPath(std::path::PathBuf),
    /// Demo project.
    Demo,
    /// Close the project.
    Close,
    /// Quit.
    Exit,
}

/// The ten known input action classes (CODESYS "Input configuration").
pub const ACTION_CLASSES: [(&str, &str); 10] = [
    (actions::EXECUTE_ST, "Execute ST code"),
    (actions::TOGGLE_VARIABLE, "Toggle a variable"),
    (actions::WRITE_VARIABLE, "Write a variable"),
    (actions::CHANGE_VISU, "Change shown visualization"),
    (actions::OPEN_DIALOG, "Open dialog"),
    (actions::CLOSE_DIALOG, "Close dialog"),
    (actions::FRAME_SELECTION, "Switch frame visualization"),
    (actions::CHANGE_LANGUAGE, "Change language"),
    (actions::EXECUTE_COMMAND, "Execute command"),
    (actions::FILE_TRANSFER, "File transfer"),
];

/// Display name of an action.
pub fn action_label(a: &InputAction) -> String {
    match a.class_id() {
        Some(c) => ACTION_CLASSES
            .iter()
            .find(|x| x.0.eq_ignore_ascii_case(c))
            .map_or_else(|| "Other action".to_string(), |x| x.1.to_string()),
        None => "Other action".into(),
    }
}

/// "Toggle a variable, Execute ST code".
pub fn actions_summary(a: &[InputAction]) -> String {
    a.iter().map(action_label).collect::<Vec<_>>().join(", ")
}

/// Draft of the Input configuration dialog.
#[derive(Clone, Debug)]
pub struct InputConfigDraft {
    page: PageId,
    elem: ElemId,
    elem_name: String,
    /// All configured events (edited in place).
    pub events: Vec<EventActions>,
    names: Vec<String>,
    sel_event: usize,
    sel_action: Option<usize>,
}

impl InputConfigDraft {
    /// Selects an event by name.
    pub fn select_event(&mut self, name: &str) {
        if let Some(i) = self.names.iter().position(|n| n == name) {
            self.sel_event = i;
            self.sel_action = None;
        }
    }
    fn actions_mut(&mut self) -> &mut Vec<InputAction> {
        let name = self.names[self.sel_event].clone();
        if !self.events.iter().any(|e| e.event == name) {
            self.events.push(EventActions {
                event: name.clone(),
                actions: Vec::new(),
            });
        }
        &mut self
            .events
            .iter_mut()
            .find(|e| e.event == name)
            .expect("inserted above")
            .actions
    }
}

/// Draft of the export dialog.
#[derive(Clone, Debug)]
pub struct ExportDraft {
    /// Pages with their check state.
    pub pages: Vec<(PageId, String, bool)>,
    /// Also copy the file to the CODESYS outbox.
    pub outbox: bool,
}

/// Draft of the page properties dialog.
#[derive(Clone, Debug)]
pub struct PagePropsDraft {
    page: PageId,
    name: String,
    width: i32,
    height: i32,
    usage: UsageType,
    use_color: bool,
    color: egui::Color32,
    bg: Option<visusys_model::Background>,
    error: Option<String>,
}

/// An open modal dialog.
#[derive(Clone, Debug)]
pub enum Modal {
    /// Save changes?
    Unsaved {
        /// Continuation.
        then: Then,
    },
    /// Recovery snapshots found at start-up.
    Recovery {
        /// Snapshot files (newest first).
        files: Vec<std::path::PathBuf>,
    },
    /// Page properties.
    PageProps(PagePropsDraft),
    /// New page.
    NewPage {
        /// Name.
        name: String,
        /// Width.
        width: i32,
        /// Height.
        height: i32,
        /// Dialog page.
        dialog: bool,
        /// Error text.
        error: Option<String>,
    },
    /// Rename page.
    RenamePage {
        /// Page.
        page: PageId,
        /// New name.
        name: String,
        /// Error text.
        error: Option<String>,
    },
    /// Delete page?
    ConfirmDeletePage {
        /// Page.
        page: PageId,
    },
    /// Export for CODESYS.
    Export(ExportDraft),
    /// Input configuration.
    InputConfig(Box<InputConfigDraft>),
    /// About VisuSYS.
    About,
    /// Keyboard shortcuts.
    Shortcuts {
        /// Filter text.
        filter: String,
    },
    /// Third-party notices.
    Notices,
    /// An error report (e.g. a crash in the previous session).
    Error {
        /// Title.
        title: String,
        /// Text.
        text: String,
    },
}

impl Modal {
    /// The export dialog for a project (active page checked).
    pub fn export(p: &Project) -> Modal {
        Modal::Export(ExportDraft {
            pages: p
                .doc
                .pages()
                .iter()
                .map(|pg| (pg.id(), pg.name().to_string(), Some(pg.id()) == p.active))
                .collect(),
            outbox: false,
        })
    }

    /// The page properties dialog.
    pub fn page_props(pg: &Page) -> Modal {
        let (w, h) = pg.size().unwrap_or((800, 480));
        let bg = pg.background();
        let col = bg.as_ref().map_or(0xFFFF_FFFF, |b| b.color.argb());
        Modal::PageProps(PagePropsDraft {
            page: pg.id(),
            name: pg.name().to_string(),
            width: w,
            height: h,
            usage: pg.usage_type(),
            use_color: bg.as_ref().is_some_and(|b| b.use_color),
            color: crate::panels::editors::color32(col | 0xFF00_0000),
            bg,
            error: None,
        })
    }

    /// The input configuration dialog of an element.
    pub fn input_config(p: &Project, page: PageId, elem: ElemId) -> Option<Modal> {
        let pg = p.doc.page(page)?;
        let e = pg.element(elem)?;
        let events = actions::input_actions(e);
        let mut names: Vec<String> = p
            .doc
            .repo()
            .element(e.type_name())
            .map(|t| t.events.iter().map(|ev| ev.name.clone()).collect())
            .unwrap_or_default();
        for ev in &events {
            if !names.contains(&ev.event) {
                names.push(ev.event.clone());
            }
        }
        if names.is_empty() {
            names = [
                "OnMouseClick",
                "OnMouseDown",
                "OnMouseUp",
                "OnMouseEnter",
                "OnMouseLeave",
            ]
            .map(String::from)
            .to_vec();
        }
        let mut d = InputConfigDraft {
            page,
            elem,
            elem_name: visusys_model::access::display_name(e),
            events,
            names,
            sel_event: 0,
            sel_action: None,
        };
        d.select_event("OnMouseClick");
        Some(Modal::InputConfig(Box::new(d)))
    }

    fn title(&self) -> &'static str {
        match self {
            Modal::Unsaved { .. } => "Unsaved Changes",
            Modal::Recovery { .. } => "Recover Unsaved Work",
            Modal::PageProps(_) => "Visualization Properties",
            Modal::NewPage { .. } => "Add Visualization",
            Modal::RenamePage { .. } => "Rename Visualization",
            Modal::ConfirmDeletePage { .. } => "Delete Visualization",
            Modal::Export(_) => "Export for CODESYS",
            Modal::InputConfig(_) => "Input Configuration",
            Modal::About => "About VisuSYS",
            Modal::Shortcuts { .. } => "Keyboard Shortcuts",
            Modal::Notices => "Third-Party Notices",
            Modal::Error { .. } => "VisuSYS",
        }
    }
}

enum Btn {
    None,
    Ok,
    Cancel,
    Other,
}

/// Right-aligned footer buttons (OK / Cancel order); `extra` buttons first.
fn footer(ui: &mut Ui, ok: &str, cancel: Option<&str>, extra: &[&str]) -> Btn {
    let mut out = Btn::None;
    ui.add_space(12.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if let Some(c) = cancel
            && ui
                .add(egui::Button::new(c).min_size(vec2(76.0, 28.0)))
                .clicked()
        {
            out = Btn::Cancel;
        }
        for (i, e) in extra.iter().enumerate().rev() {
            if ui
                .add(egui::Button::new(*e).min_size(vec2(76.0, 28.0)))
                .clicked()
            {
                let _ = i;
                out = Btn::Other;
            }
        }
        let okb = ui.add(egui::Button::new(RichText::new(ok).strong()).min_size(vec2(76.0, 28.0)));
        if okb.clicked() {
            out = Btn::Ok;
        }
    });
    let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if matches!(out, Btn::None) {
        if enter && !crate::app::text_input_focused(ui.ctx()) {
            out = Btn::Ok;
        } else if esc {
            out = Btn::Cancel;
        }
    }
    out
}

/// Shows the open dialog / palette.
pub fn show(state: &mut AppState, ctx: &Context) {
    if state.palette.is_some() {
        palette(state, ctx);
    }
    let Some(mut modal) = state.modal.take() else {
        return;
    };
    let pal = state.pal.clone();
    let mut keep = true;
    let width = match &modal {
        Modal::InputConfig(_) => 760.0,
        Modal::Shortcuts { .. } | Modal::Notices => 640.0,
        Modal::About => 480.0,
        _ => 440.0,
    };
    let frame = egui::Frame::window(&ctx.global_style())
        .fill(pal.overlay)
        .inner_margin(egui::Margin::same(16));
    let resp = egui::Modal::new(Id::unique("visusys-modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.label(
                RichText::new(modal.title())
                    .font(strong_font(15.0))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            keep = body(state, ui, &mut modal);
        });
    if resp.should_close() && !matches!(modal, Modal::Unsaved { .. } | Modal::Recovery { .. }) {
        keep = false;
    }
    if keep && state.modal.is_none() {
        state.modal = Some(modal);
    }
}

#[allow(clippy::too_many_lines)]
fn body(state: &mut AppState, ui: &mut Ui, modal: &mut Modal) -> bool {
    let pal = state.pal.clone();
    match modal {
        Modal::Unsaved { then } => {
            let name = state
                .project
                .as_ref()
                .map(Project::file_label)
                .unwrap_or_default();
            ui.label(format!("Save changes to {name} before continuing?"));
            match footer(ui, "Save", Some("Cancel"), &["Don't Save"]) {
                Btn::Ok => {
                    let t = then.clone();
                    if state.save(false) {
                        state.continue_with(t);
                    }
                    false
                }
                Btn::Other => {
                    let t = then.clone();
                    if let Some(p) = state.project.as_mut() {
                        p.mark_saved();
                    }
                    state.continue_with(t);
                    false
                }
                Btn::Cancel => {
                    state.exit_requested = false;
                    false
                }
                Btn::None => true,
            }
        }
        Modal::Recovery { files } => {
            ui.label(
                "VisuSYS found unsaved work from a previous session that did not end normally:",
            );
            for f in files.iter().take(5) {
                let t = std::fs::metadata(f)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| visusys_platform::utc_timestamp(d.as_secs()))
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!("• {} ({t})", crate::docio::recovery_name(f)))
                        .color(pal.text2),
                );
            }
            match footer(ui, "Restore", Some("Discard"), &[]) {
                Btn::Ok => {
                    if let Some(f) = files.first().cloned()
                        && state.open_path(&f)
                    {
                        if let Some(p) = state.project.as_mut() {
                            p.path = None;
                            p.imported_from = None;
                            p.untitled_name =
                                format!("{} (recovered)", crate::docio::recovery_name(&f));
                            p.saved_revision = u64::MAX;
                        }
                        state
                            .settings
                            .recent
                            .retain(|r| std::path::Path::new(r) != f);
                        state.paths.save_settings(&state.settings);
                    }
                    for f in files.iter() {
                        crate::docio::remove_recovery(f);
                    }
                    false
                }
                Btn::Cancel => {
                    for f in files.iter() {
                        crate::docio::remove_recovery(f);
                    }
                    false
                }
                _ => true,
            }
        }
        Modal::PageProps(d) => {
            egui::Grid::new("pageprops")
                .num_columns(2)
                .spacing(vec2(16.0, 8.0))
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(240.0));
                    ui.end_row();
                    ui.label("Size (px)");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut d.width)
                                .range(1..=8192)
                                .prefix("W "),
                        );
                        ui.add(
                            egui::DragValue::new(&mut d.height)
                                .range(1..=8192)
                                .prefix("H "),
                        );
                    });
                    ui.end_row();
                    ui.label("Usage");
                    egui::ComboBox::from_id_salt("pp-usage")
                        .selected_text(usage_text(d.usage))
                        .show_ui(ui, |ui| {
                            for u in [
                                UsageType::Visualization,
                                UsageType::Dialog,
                                UsageType::NumpadKeypad,
                                UsageType::Login,
                            ] {
                                ui.selectable_value(&mut d.usage, u, usage_text(u));
                            }
                        });
                    ui.end_row();
                    ui.label("Background");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut d.use_color, "Use colour");
                        ui.add_enabled_ui(d.use_color, |ui| {
                            egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut d.color,
                                egui::color_picker::Alpha::Opaque,
                            );
                        });
                    });
                    ui.end_row();
                });
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).color(pal.error));
            }
            match footer(ui, "OK", Some("Cancel"), &[]) {
                Btn::Ok => {
                    let Some(p) = state.project.as_mut() else {
                        return false;
                    };
                    let pid = d.page;
                    let mut reports = Vec::new();
                    let cur = p
                        .doc
                        .page(pid)
                        .map(|pg| (pg.name().to_string(), pg.size(), pg.usage_type()));
                    let Some((cur_name, cur_size, cur_usage)) = cur else {
                        return false;
                    };
                    if d.name.trim() != cur_name {
                        match p.doc.rename_page(pid, d.name.trim()) {
                            Ok(r) => reports.push(r),
                            Err(e) => {
                                d.error = Some(format!("Name: {e}"));
                                return true;
                            }
                        }
                    }
                    if cur_size != Some((d.width, d.height))
                        && let Ok(r) = p.doc.resize_page(pid, d.width, d.height)
                    {
                        reports.push(r);
                    }
                    if cur_usage != d.usage
                        && let Ok(r) = p.doc.set_page_usage(pid, d.usage)
                    {
                        reports.push(r);
                    }
                    let mut bg = d.bg.clone().unwrap_or(visusys_model::Background {
                        use_color: false,
                        color: ColorValue::Argb(0xFFFF_FFFF),
                        use_image: false,
                        image: String::new(),
                        use_gradient: false,
                    });
                    let newc = crate::panels::editors::argb_of(d.color);
                    if bg.use_color != d.use_color || bg.color.argb() != newc {
                        bg.use_color = d.use_color;
                        bg.color = ColorValue::Argb(newc);
                        if let Ok(r) = p.doc.set_page_background(pid, &bg) {
                            reports.push(r);
                        }
                    }
                    for r in &reports {
                        state.changed(r);
                    }
                    state.changed_all();
                    false
                }
                Btn::Cancel => false,
                _ => true,
            }
        }
        Modal::NewPage {
            name,
            width,
            height,
            dialog,
            error,
        } => {
            egui::Grid::new("newpage")
                .num_columns(2)
                .spacing(vec2(16.0, 8.0))
                .show(ui, |ui| {
                    ui.label("Name");
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                    label_widget(&r, egui::Role::TextInput, true, "Visualization name");
                    ui.end_row();
                    ui.label("Size (px)");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(width).range(1..=8192).prefix("W "));
                        ui.add(egui::DragValue::new(height).range(1..=8192).prefix("H "));
                    });
                    ui.end_row();
                    ui.label("Usage");
                    ui.checkbox(dialog, "Dialog");
                    ui.end_row();
                });
            if let Some(e) = error {
                ui.label(RichText::new(e.as_str()).color(pal.error));
            }
            match footer(ui, "OK", Some("Cancel"), &[]) {
                Btn::Ok => {
                    let Some(p) = state.project.as_mut() else {
                        return false;
                    };
                    let n = name.trim().to_string();
                    if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                        *error = Some("Use an IEC identifier (letters, digits, _).".into());
                        return true;
                    }
                    if p.doc.page_by_name(&n).is_some() {
                        *error = Some("A visualization with this name exists.".into());
                        return true;
                    }
                    match p.doc.add_page(&n, (*width, *height)) {
                        Ok((pid, r)) => {
                            if *dialog {
                                let _ = p.doc.set_page_usage(pid, UsageType::Dialog);
                            }
                            state.changed(&r);
                            state.open_page(pid);
                            false
                        }
                        Err(e) => {
                            *error = Some(e.to_string());
                            true
                        }
                    }
                }
                Btn::Cancel => false,
                _ => true,
            }
        }
        Modal::RenamePage { page, name, error } => {
            let r = ui.add(egui::TextEdit::singleline(name).desired_width(300.0));
            label_widget(&r, egui::Role::TextInput, true, "New name");
            r.request_focus();
            if let Some(e) = error {
                ui.label(RichText::new(e.as_str()).color(pal.error));
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            match footer(ui, "OK", Some("Cancel"), &[]) {
                Btn::None if !enter => true,
                Btn::Cancel => false,
                _ => {
                    let Some(p) = state.project.as_mut() else {
                        return false;
                    };
                    match p.doc.rename_page(*page, name.trim()) {
                        Ok(r) => {
                            state.changed(&r);
                            false
                        }
                        Err(e) => {
                            *error = Some(e.to_string());
                            true
                        }
                    }
                }
            }
        }
        Modal::ConfirmDeletePage { page } => {
            let name = state
                .project
                .as_ref()
                .and_then(|p| p.doc.page(*page))
                .map(|p| p.name().to_string())
                .unwrap_or_default();
            ui.label(format!(
                "Delete the visualization {name}? You can undo this with Ctrl+Z."
            ));
            match footer(ui, "Delete", Some("Cancel"), &[]) {
                Btn::Ok => {
                    if let Some(p) = state.project.as_mut() {
                        let only = p.doc.pages().len() <= 1;
                        if only {
                            state.toast(
                                ToastKind::Warning,
                                "Cannot delete",
                                "A project needs at least one visualization.",
                                None,
                            );
                            return false;
                        }
                        let r = p.doc.remove_page(*page).map(|r| ((), r));
                        crate::shell::dock::close_document(
                            &mut state.dock,
                            crate::shell::dock::Tab::Page(page.0),
                        );
                        state.apply_result(r, "Delete visualization");
                        state.changed_all();
                        state.sync_active_from_dock();
                    }
                    false
                }
                Btn::Cancel => false,
                _ => true,
            }
        }
        Modal::Export(d) => {
            ui.label("Writes a CODESYS export (.export). Import it in CODESYS with Project > Import…; the pages arrive as new objects.");
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for (_, name, on) in &mut d.pages {
                        ui.checkbox(on, name.as_str());
                    }
                });
            ui.checkbox(
                &mut d.outbox,
                "Also place it in the VisuSYS outbox for “Import page from VisuSYS” in CODESYS",
            );
            match footer(ui, "Export…", Some("Cancel"), &[]) {
                Btn::Ok => {
                    let ids: Vec<PageId> = d.pages.iter().filter(|x| x.2).map(|x| x.0).collect();
                    if ids.is_empty() {
                        return true;
                    }
                    let default = if ids.len() == 1 {
                        format!(
                            "{}.export",
                            d.pages
                                .iter()
                                .find(|x| x.0 == ids[0])
                                .map_or("Visualization", |x| x.1.as_str())
                        )
                    } else {
                        format!(
                            "{}.export",
                            state
                                .project
                                .as_ref()
                                .map(Project::name)
                                .unwrap_or_default()
                        )
                    };
                    let Some(path) = state.dialogs.save_file(
                        "Export for CODESYS",
                        &default,
                        &[("CODESYS export", &["export"])],
                    ) else {
                        return true;
                    };
                    let outbox = d.outbox;
                    run_export(state, &ids, &path, outbox);
                    false
                }
                Btn::Cancel => false,
                _ => true,
            }
        }
        Modal::InputConfig(d) => input_config_body(state, ui, d),
        Modal::About => about_body(state, ui, &pal),
        Modal::Shortcuts { filter } => {
            ui.add(
                egui::TextEdit::singleline(filter)
                    .hint_text("Filter")
                    .desired_width(f32::INFINITY),
            );
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    egui::Grid::new("shortcuts")
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            let f = filter.to_lowercase();
                            for &c in Cmd::ALL {
                                let s = c.spec();
                                let keys: Vec<String> = [s.key, s.key2]
                                    .into_iter()
                                    .flatten()
                                    .map(|k| commands::format_shortcut(&k))
                                    .collect();
                                if keys.is_empty() {
                                    continue;
                                }
                                if !f.is_empty()
                                    && !s.label.to_lowercase().contains(&f)
                                    && !s.menu.to_lowercase().contains(&f)
                                {
                                    continue;
                                }
                                ui.label(s.label.trim_end_matches('…'));
                                ui.label(RichText::new(keys.join(" / ")).font(mono_font(12.0)));
                                ui.label(RichText::new(s.menu).color(pal.text3));
                                ui.end_row();
                            }
                        });
                });
            ui.label(RichText::new("Shortcuts follow CODESYS where CODESYS has one; Space+drag pans, Ctrl+wheel zooms at the cursor, arrows nudge 1 px (Shift 10 px).").color(pal.text2).size(11.0));
            !matches!(footer(ui, "OK", None, &[]), Btn::Ok | Btn::Cancel)
        }
        Modal::Notices => {
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(NOTICES).font(mono_font(11.0)));
                });
            !matches!(footer(ui, "OK", None, &[]), Btn::Ok | Btn::Cancel)
        }
        Modal::Error { text, .. } => {
            ui.label(text.as_str());
            !matches!(footer(ui, "OK", None, &[]), Btn::Ok | Btn::Cancel)
        }
    }
}

/// The non-affiliation section of `NOTICE.md`.
const NOTICE_MD: &str = include_str!("../../../NOTICE.md");

/// Paragraphs of the "Trademarks and affiliation" section of `NOTICE.md`
/// (Markdown emphasis removed).
fn notice_disclaimer() -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    let mut para = String::new();
    for line in NOTICE_MD.lines() {
        if line.starts_with("## ") {
            if inside {
                break;
            }
            inside = line.to_ascii_lowercase().contains("affiliation");
            continue;
        }
        if !inside {
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            if !para.is_empty() {
                out.push(std::mem::take(&mut para));
            }
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(&t.replace("**", "").replace('`', ""));
    }
    if !para.is_empty() {
        out.push(para);
    }
    out
}

/// About VisuSYS: version and build, non-affiliation disclaimer, licences.
fn about_body(state: &mut AppState, ui: &mut Ui, pal: &crate::theme::Pal) -> bool {
    let build = format!(
        "{} build · {}-{}",
        if cfg!(debug_assertions) {
            "Debug"
        } else {
            "Release"
        },
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        crate::icons::paint_logo(ui.painter(), r.center(), 64.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("VisuSYS")
                    .font(strong_font(28.0))
                    .color(pal.text_accent),
            );
            ui.label(format!(
                "Version {} · fast visualization editor for CODESYS 3.5",
                env!("CARGO_PKG_VERSION")
            ));
            ui.label(
                RichText::new(format!(
                    "{build} · Renderer: {} · Canvas: {} · Schema: {}",
                    state.renderer,
                    state.backend.as_ref().map_or("–", |b| b.name()),
                    match state.schema.source {
                        visusys_schema::SchemaSource::Installed => "installed CODESYS profile",
                        visusys_schema::SchemaSource::Builtin => "built-in profile 4.10",
                    }
                ))
                .color(pal.text2)
                .size(11.0),
            );
        });
    });
    ui.add_space(8.0);
    for p in notice_disclaimer() {
        ui.add(egui::Label::new(RichText::new(p).color(pal.text)).wrap());
        ui.add_space(2.0);
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new("Licences")
            .font(strong_font(13.0))
            .color(pal.text),
    );
    ui.label(
        RichText::new("VisuSYS is MIT-licensed. Third-party components:")
            .color(pal.text2)
            .size(11.5),
    );
    egui::Frame::new()
        .fill(pal.chrome)
        .stroke(egui::Stroke::new(1.0, pal.border_subtle))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("about-notices")
                .max_height(180.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label(RichText::new(NOTICES).font(mono_font(11.0)).color(pal.text));
                });
        });
    ui.add_space(6.0);
    let mut docs = false;
    ui.horizontal(|ui| {
        if ui.button("Copy version info").clicked() {
            ui.ctx().copy_text(format!(
                "VisuSYS {} ({build}, {})",
                env!("CARGO_PKG_VERSION"),
                state.renderer
            ));
        }
        if ui
            .button("Documentation")
            .on_hover_text("Same as Help > Contents: opens the user documentation")
            .clicked()
        {
            docs = true;
        }
        if ui.button("Open repository").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(crate::exec::REPO));
        }
    });
    if docs {
        state.pending.push(Cmd::HelpContents);
        return false;
    }
    !matches!(footer(ui, "OK", None, &[]), Btn::Ok | Btn::Cancel)
}

const NOTICES: &str = include_str!("../../../assets/THIRD_PARTY_NOTICES.md");

fn usage_text(u: UsageType) -> &'static str {
    match u {
        UsageType::Visualization => "Visualization",
        UsageType::Dialog => "Dialog",
        UsageType::NumpadKeypad => "Numpad / keypad dialog",
        UsageType::Login => "Login visualization",
        UsageType::Other(_) => "Other",
    }
}

/// Writes the export (and the outbox copy) and reports the result.
pub fn run_export(state: &mut AppState, ids: &[PageId], path: &std::path::Path, outbox: bool) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    match crate::docio::export(&p.doc, ids, path) {
        Ok(n) => {
            let mut text = format!(
                "Exported {} visualization(s) to {} ({n} bytes)",
                ids.len(),
                path.display()
            );
            if outbox && let Some(dir) = crate::docio::outbox_dir() {
                let target = dir.join(path.file_name().unwrap_or_default());
                match std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(path, &target)) {
                    Ok(_) => text.push_str(&format!("; copied to the outbox {}", dir.display())),
                    Err(e) => text.push_str(&format!("; the outbox copy failed: {e}")),
                }
            }
            state
                .messages
                .push(Message::new(Severity::Info, Source::Import, text.clone()));
            state.toast(
                ToastKind::Success,
                "Exported for CODESYS",
                "Import the file in CODESYS with Project > Import…",
                None,
            );
            state.status = text;
        }
        Err(e) => state.error(Source::Import, e),
    }
}

#[allow(clippy::too_many_lines)]
fn input_config_body(state: &mut AppState, ui: &mut Ui, d: &mut InputConfigDraft) -> bool {
    let pal = state.pal.clone();
    ui.label(RichText::new(format!("Element {}", d.elem_name)).color(pal.text2));
    ui.add_space(4.0);
    let body_w = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(body_w, 380.0),
        egui::Layout::left_to_right(egui::Align::Min),
        |ui| {
            ui.set_height(380.0);
            // events
            ui.vertical(|ui| {
                ui.set_width(170.0);
                ui.label(RichText::new("Events").font(strong_font(12.0)));
                egui::ScrollArea::vertical()
                    .id_salt("ic-events")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for (i, n) in d.names.clone().iter().enumerate() {
                            let count = d
                                .events
                                .iter()
                                .find(|e| &e.event == n)
                                .map_or(0, |e| e.actions.len());
                            let label = if count > 0 {
                                format!("{n} ({count})")
                            } else {
                                n.clone()
                            };
                            if ui
                                .add(egui::Button::selectable(i == d.sel_event, label))
                                .clicked()
                            {
                                d.sel_event = i;
                                d.sel_action = None;
                            }
                        }
                    });
            });
            ui.add_space(16.0);
            // available classes
            ui.vertical(|ui| {
                ui.set_width(190.0);
                ui.label(RichText::new("Add action").font(strong_font(12.0)));
                for (cls, label) in ACTION_CLASSES {
                    if ui.button(format!("+ {label}")).clicked()
                        && let Some(node) = InputAction::default_node(cls)
                    {
                        let a = InputAction::decode(&node);
                        let list = d.actions_mut();
                        list.push(a);
                        d.sel_action = Some(list.len() - 1);
                    }
                }
            });
            ui.add_space(16.0);
            // configured actions + editor
            ui.vertical(|ui| {
                let name = d.names[d.sel_event].clone();
                ui.label(RichText::new(format!("Actions on {name}")).font(strong_font(12.0)));
                let list = d.actions_mut().clone();
                let mut op: Option<(&str, usize)> = None;
                for (i, a) in list.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::selectable(
                                d.sel_action == Some(i),
                                action_label(a),
                            ))
                            .clicked()
                        {
                            d.sel_action = Some(i);
                        }
                        if ui.small_button("▲").on_hover_text("Move up").clicked() {
                            op = Some(("up", i));
                        }
                        if ui.small_button("▼").on_hover_text("Move down").clicked() {
                            op = Some(("down", i));
                        }
                        if ui.small_button("×").on_hover_text("Remove").clicked() {
                            op = Some(("del", i));
                        }
                    });
                }
                if list.is_empty() {
                    ui.label(
                        RichText::new("No actions. Add one from the list on the left.")
                            .color(pal.text3),
                    );
                }
                if let Some((what, i)) = op {
                    let l = d.actions_mut();
                    match what {
                        "up" if i > 0 => l.swap(i, i - 1),
                        "down" if i + 1 < l.len() => l.swap(i, i + 1),
                        "del" => {
                            l.remove(i);
                            d.sel_action = None;
                        }
                        _ => {}
                    }
                }
                ui.separator();
                if let Some(i) = d.sel_action {
                    let l = d.actions_mut();
                    if let Some(a) = l.get_mut(i) {
                        action_editor(ui, a, &pal);
                    }
                }
            });
        },
    );
    match footer(ui, "OK", Some("Cancel"), &[]) {
        Btn::Ok => {
            let events: Vec<EventActions> = d
                .events
                .iter()
                .filter(|e| !e.actions.is_empty())
                .cloned()
                .collect();
            if let Some(p) = state.project.as_mut() {
                let r = p
                    .doc
                    .set_input_actions(d.page, d.elem, &events)
                    .map(|r| ((), r));
                state.apply_result(r, "Input configuration");
            }
            false
        }
        Btn::Cancel => false,
        _ => true,
    }
}

fn field(ui: &mut Ui, label: &str, v: &mut String, mono: bool) {
    ui.horizontal(|ui| {
        ui.add_sized(vec2(110.0, 20.0), egui::Label::new(label));
        let mut te = egui::TextEdit::singleline(v).desired_width(220.0);
        if mono {
            te = te.font(mono_font(12.0));
        }
        let r = ui.add(te);
        label_widget(&r, egui::Role::TextInput, true, label);
    });
}

fn action_editor(ui: &mut Ui, a: &mut InputAction, pal: &crate::theme::Pal) {
    match a {
        InputAction::ToggleVariable { variable } => field(ui, "Variable", variable, true),
        InputAction::ExecuteSt { code } => {
            ui.label("ST code");
            ui.add(
                egui::TextEdit::multiline(code)
                    .font(mono_font(12.0))
                    .desired_rows(6)
                    .desired_width(330.0),
            );
        }
        InputAction::WriteVariable {
            variable,
            input_type,
            min,
            max,
            title,
            password,
            ..
        } => {
            field(ui, "Variable", variable, true);
            field(ui, "Input type", input_type, false);
            field(ui, "Minimum", min, true);
            field(ui, "Maximum", max, true);
            field(ui, "Dialog title", title, false);
            ui.checkbox(password, "Password input");
        }
        InputAction::ChangeVisu { kind, target, expr } => {
            field(ui, "Kind", kind, false);
            field(ui, "Visualization", target, false);
            field(ui, "Expression", expr, true);
        }
        InputAction::OpenDialog {
            dialog,
            modal,
            centered,
            x,
            y,
            ..
        } => {
            field(ui, "Dialog", dialog, false);
            ui.checkbox(modal, "Modal");
            ui.checkbox(centered, "Centered");
            field(ui, "Position X", x, true);
            field(ui, "Position Y", y, true);
        }
        InputAction::CloseDialog { dialog, result, .. } => {
            field(ui, "Dialog", dialog, false);
            field(ui, "Result", result, false);
        }
        InputAction::ChangeLanguage { language } => field(ui, "Language", language, true),
        InputAction::FrameSelection {
            index_expr,
            assign_expr,
            ..
        } => {
            field(ui, "Index", index_expr, true);
            field(ui, "Assign", assign_expr, true);
        }
        InputAction::FileTransfer {
            plc_object,
            active_var,
            success_var,
            error_var,
            dialog,
            ..
        } => {
            field(ui, "PLC object", plc_object, false);
            field(ui, "Active variable", active_var, true);
            field(ui, "Success variable", success_var, true);
            field(ui, "Error variable", error_var, true);
            ui.checkbox(dialog, "Show dialog");
        }
        InputAction::ExecuteCommand { .. } | InputAction::Unknown(_) => {
            ui.label(
                RichText::new("This action is kept unchanged; edit it in CODESYS.")
                    .color(pal.text2),
            );
        }
    }
}

// ------------------------------------------------------------------ palette

/// What the palette searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode {
    /// Commands.
    Commands,
    /// Pages and elements.
    GoTo,
}

/// Palette state.
#[derive(Clone, Debug)]
pub struct PaletteState {
    /// Mode.
    pub mode: PaletteMode,
    /// Query.
    pub query: String,
    /// Highlighted entry.
    pub selected: usize,
    first: bool,
}

impl PaletteState {
    /// A new palette.
    pub fn new(mode: PaletteMode) -> Self {
        PaletteState {
            mode,
            query: String::new(),
            selected: 0,
            first: true,
        }
    }
}

/// Subsequence match score (higher is better), `None` if no match.
pub fn fuzzy(hay: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let h: Vec<char> = hay.to_lowercase().chars().collect();
    let mut score = 0;
    let mut last: Option<usize> = None;
    let mut pos = 0;
    for c in needle.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let i = (pos..h.len()).find(|&i| h[i] == c)?;
        score += if last == Some(i.wrapping_sub(1)) {
            3
        } else {
            1
        };
        if i == 0 || h[i - 1] == ' ' {
            score += 2;
        }
        last = Some(i);
        pos = i + 1;
    }
    Some(score - (h.len() as i32 / 20))
}

enum Entry {
    Cmd(Cmd, String, String, bool),
    Page(PageId, String),
    Elem(ElemId, String),
}

#[allow(clippy::too_many_lines)]
fn palette(state: &mut AppState, ctx: &Context) {
    let Some(mut ps) = state.palette.take() else {
        return;
    };
    let pal = state.pal.clone();
    let mut entries: Vec<(i32, Entry)> = Vec::new();
    match ps.mode {
        PaletteMode::Commands => {
            for &c in Cmd::ALL {
                let s = c.spec();
                let text = format!("{} > {}", s.menu, s.label.trim_end_matches('…'));
                if let Some(sc) = fuzzy(&text, &ps.query) {
                    let ok = state.availability(c).is_ok();
                    entries.push((
                        sc + if ok { 5 } else { 0 },
                        Entry::Cmd(c, text, commands::shortcut_text(c), ok),
                    ));
                }
            }
        }
        PaletteMode::GoTo => {
            if let Some(p) = &state.project {
                for pg in p.doc.pages() {
                    if let Some(sc) = fuzzy(pg.name(), &ps.query) {
                        entries.push((sc + 2, Entry::Page(pg.id(), pg.name().to_string())));
                    }
                }
                if let Some(pg) = p.active.and_then(|a| p.doc.page(a)) {
                    for id in pg.all_ids() {
                        if let Some(e) = pg.element(id) {
                            let n = visusys_model::access::display_name(e);
                            if let Some(sc) = fuzzy(&n, &ps.query) {
                                entries.push((sc, Entry::Elem(id, n)));
                            }
                        }
                    }
                }
            }
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.0));
    entries.truncate(14);
    ps.selected = ps.selected.min(entries.len().saturating_sub(1));
    let (up, down, enter, esc) = ctx.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    if down {
        ps.selected = (ps.selected + 1).min(entries.len().saturating_sub(1));
    }
    if up {
        ps.selected = ps.selected.saturating_sub(1);
    }
    let screen = ctx.content_rect();
    let w = 560.0;
    let mut chosen: Option<usize> = None;
    let area = egui::Area::new(Id::unique("palette"))
        .fixed_pos(pos2(screen.center().x - w / 2.0, screen.top() + 90.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(pal.overlay)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(w);
                    let hint = match ps.mode {
                        PaletteMode::Commands => "Type a command (e.g. align left)",
                        PaletteMode::GoTo => "Go to a visualization or element",
                    };
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut ps.query)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .font(ui_font(13.0)),
                    );
                    label_widget(&r, egui::Role::TextInput, true, "Command palette");
                    if ps.first {
                        r.request_focus();
                        ps.first = false;
                    }
                    if r.changed() {
                        ps.selected = 0;
                    }
                    ui.add_space(4.0);
                    for (k, (_, e)) in entries.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
                        if k == ps.selected || resp.hovered() {
                            ui.painter().rect_filled(rect, 3.0, pal.accent_subtle);
                        }
                        let (text, right, enabled) = match e {
                            Entry::Cmd(_, t, s, ok) => (t.clone(), s.clone(), *ok),
                            Entry::Page(_, n) => {
                                (format!("Visualization {n}"), String::new(), true)
                            }
                            Entry::Elem(_, n) => (format!("Element {n}"), String::new(), true),
                        };
                        ui.painter().text(
                            pos2(rect.left() + 8.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &text,
                            ui_font(12.0),
                            if enabled { pal.text } else { pal.text_disabled },
                        );
                        ui.painter().text(
                            pos2(rect.right() - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            &right,
                            ui_font(12.0),
                            pal.text3,
                        );
                        label_widget(&resp, egui::Role::Button, enabled, &text);
                        if resp.clicked() {
                            chosen = Some(k);
                        }
                    }
                    if entries.is_empty() {
                        ui.label(RichText::new("No match.").color(pal.text3));
                    }
                });
        });
    if enter && !entries.is_empty() {
        chosen = Some(ps.selected);
    }
    let clicked_outside = ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !area.response.rect.contains(p));
    if let Some(k) = chosen {
        match &entries[k].1 {
            Entry::Cmd(c, ..) => {
                if state.availability(*c).is_ok() {
                    state.pending.push(*c);
                }
            }
            Entry::Page(id, _) => state.open_page(*id),
            Entry::Elem(id, _) => state.set_selection(vec![*id]),
        }
        return;
    }
    if esc || clicked_outside {
        return;
    }
    state.palette = Some(ps);
    let _ = Rect::NOTHING;
}
