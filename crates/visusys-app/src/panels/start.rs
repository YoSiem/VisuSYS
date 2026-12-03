//! The document area without an open editor (empty state, app-shell §9).

use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use visusys_assets::Icon;

use crate::app::AppState;
use crate::commands::Cmd;
use crate::shell::widgets::{self, label_widget};
use crate::theme::ui_font;

/// The start / empty editor area.
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, pal.backdrop);
    state.canvas.last_canvas_rect = Some(rect);
    if state.project.is_some() {
        widgets::empty_state(
            ui,
            &pal,
            rect,
            Icon::Pages,
            "Click a visualization in the Project tree to open it.",
            None,
        );
        return;
    }
    // welcome: the three CODESYS workflows (until dismissed)
    let rect = if state.settings.welcome_dismissed {
        rect
    } else {
        let used = welcome(state, ui, rect);
        Rect::from_min_max(pos2(rect.left(), used + 60.0), rect.max)
    };
    if widgets::empty_state(
        ui,
        &pal,
        rect,
        Icon::FileOpen,
        "Open a VisuSYS project or a CODESYS export, or paste visualization elements.",
        Some("Open Project…"),
    ) {
        state.pending.push(Cmd::OpenProject);
    }
    // secondary actions + recent projects
    let c = rect.center();
    // below the empty-state button (two lines of text above it)
    let mut y = c.y + 62.0;
    let links: [(&str, Cmd); 4] = [
        ("Import CODESYS Export…", Cmd::ImportExport),
        ("New Project", Cmd::NewProject),
        ("Open Demo Project", Cmd::OpenDemo),
        (
            "Paste from CODESYS (Ctrl+Shift+V) after New Project",
            Cmd::NewProject,
        ),
    ];
    let welcome_shown = !state.settings.welcome_dismissed;
    for (label, cmd) in links
        .iter()
        .take(3)
        .filter(|(_, c)| !(welcome_shown && matches!(c, Cmd::NewProject | Cmd::OpenDemo)))
    {
        if link(ui, &pal, pos2(c.x, y), label) {
            state.pending.push(*cmd);
        }
        y += 20.0;
    }
    if !state.settings.recent.is_empty() {
        y += 10.0;
        ui.painter().text(
            pos2(c.x, y),
            Align2::CENTER_CENTER,
            "Recent projects",
            crate::theme::strong_font(12.0),
            pal.text2,
        );
        y += 20.0;
        for r in state.settings.recent.clone().iter().take(8) {
            let name = std::path::Path::new(r)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| r.clone());
            if link(ui, &pal, pos2(c.x, y), &name) {
                state.open_queue.push(r.into());
            }
            y += 18.0;
        }
    }
}

/// The three ways VisuSYS works with CODESYS.
const WORKFLOWS: [(Icon, &str, &str); 3] = [
    (
        Icon::CodesysPaste,
        "Copy and paste",
        "Select elements in the CODESYS visualization editor and press Ctrl+C, then Ctrl+Shift+V here. \
         Edit, press Ctrl+Shift+C and paste them back into CODESYS with Ctrl+V.",
    ),
    (
        Icon::ImportVariables,
        "Toolbar button and variables",
        "Install the CODESYS integration once: the VisuSYS button in CODESYS opens the current \
         visualization here and loads the project's variables for autocomplete and checks.",
    ),
    (
        Icon::Codesys,
        "Whole pages",
        "File > Send Page to CODESYS puts a page into the outbox; in CODESYS click \
         VisuSYS > Import Page from VisuSYS to add it as a new visualization.",
    ),
];

/// The welcome block (title, workflow cards, first actions); returns its
/// bottom edge.
fn welcome(state: &mut AppState, ui: &mut Ui, rect: Rect) -> f32 {
    let pal = state.pal.clone();
    let card_w = 300.0;
    let gap = 16.0;
    let total = card_w * 3.0 + gap * 2.0;
    let left = rect.center().x - total / 2.0;
    let mut y = rect.top() + 48.0;
    let p = ui.painter().clone();
    p.text(
        pos2(rect.center().x, y),
        Align2::CENTER_CENTER,
        "Welcome to VisuSYS",
        crate::theme::strong_font(20.0),
        pal.text,
    );
    y += 26.0;
    p.text(
        pos2(rect.center().x, y),
        Align2::CENTER_CENTER,
        "Edit CODESYS visualizations faster: three ways to bring your work in and out.",
        ui_font(13.0),
        pal.text2,
    );
    y += 28.0;
    let card_h = 150.0;
    for (k, (icon, title, body)) in WORKFLOWS.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(left + k as f32 * (card_w + gap), y),
            vec2(card_w, card_h),
        );
        p.rect(
            r,
            egui::CornerRadius::same(6),
            pal.panel,
            egui::Stroke::new(1.0, pal.border_subtle),
            egui::StrokeKind::Inside,
        );
        crate::icons::paint(
            &p,
            *icon,
            pos2(r.left() + 26.0, r.top() + 26.0),
            20.0,
            pal.text_accent,
        );
        p.text(
            pos2(r.left() + 46.0, r.top() + 26.0),
            Align2::LEFT_CENTER,
            format!("{}. {title}", k + 1),
            crate::theme::strong_font(13.0),
            pal.text,
        );
        let g = p.layout(body.to_string(), ui_font(12.0), pal.text2, card_w - 32.0);
        p.galley(pos2(r.left() + 16.0, r.top() + 50.0), g, pal.text2);
        // accessible card (kittest / screen readers)
        let resp = ui.interact(r, ui.scope_id().with(("welcome-card", k)), Sense::hover());
        label_widget(
            &resp,
            egui::Role::Group,
            true,
            &format!("Workflow: {title}"),
        );
    }
    y += card_h + 20.0;
    // actions
    let actions: [(&str, Cmd, bool); 3] = [
        ("Create New Project", Cmd::NewProject, true),
        ("CODESYS Integration…", Cmd::CodesysIntegration, false),
        ("Open Demo", Cmd::OpenDemo, false),
    ];
    let widths: Vec<f32> = actions
        .iter()
        .map(|(l, _, _)| widgets::text_width(ui, l, 13.0, false) + 28.0)
        .collect();
    let row_w = widths.iter().sum::<f32>() + 10.0 * (actions.len() - 1) as f32;
    let mut x = rect.center().x - row_w / 2.0;
    for ((label, cmd, primary), w) in actions.iter().zip(widths) {
        let br = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
        let resp = ui.interact(
            br,
            ui.scope_id().with(("welcome-btn", *label)),
            Sense::click(),
        );
        let (fill, stroke, col) = if *primary {
            (
                if resp.hovered() {
                    pal.accent_hover
                } else {
                    pal.accent
                },
                egui::Stroke::NONE,
                pal.text_on_accent,
            )
        } else {
            (
                if resp.hovered() {
                    pal.raised_hover
                } else {
                    pal.raised
                },
                egui::Stroke::new(1.0, pal.border),
                pal.text,
            )
        };
        ui.painter().rect(
            br,
            egui::CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            br.center(),
            Align2::CENTER_CENTER,
            *label,
            ui_font(13.0),
            col,
        );
        label_widget(&resp, egui::Role::Button, true, label);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            state.pending.push(*cmd);
        }
        x += w + 10.0;
    }
    y += 30.0 + 18.0;
    if link(ui, &pal, pos2(rect.center().x, y), "Don't show again") {
        state.settings.welcome_dismissed = true;
        state.paths.save_settings(&state.settings);
    }
    y + 10.0
}

fn link(ui: &mut Ui, pal: &crate::theme::Pal, c: egui::Pos2, label: &str) -> bool {
    let w = widgets::text_width(ui, label, 12.0, false);
    let r = Rect::from_center_size(c, vec2(w + 8.0, 18.0));
    let resp = ui.interact(r, ui.scope_id().with(("start-link", label)), Sense::click());
    label_widget(&resp, egui::Role::Link, true, label);
    let col = if resp.hovered() {
        pal.accent_hover
    } else {
        pal.text_accent
    };
    ui.painter()
        .text(c, Align2::CENTER_CENTER, label, ui_font(12.0), col);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}
