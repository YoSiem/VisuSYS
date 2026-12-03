//! Toast notifications: bottom-right of the editor above the zoom box,
//! width 360, 3 px semantic stripe, icon, title + one line, close button.

use egui::{Align2, Context, CornerRadius, Id, Order, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use visusys_assets::Icon;

use crate::app::AppState;
use crate::commands::Cmd;
use crate::icons;
use crate::messages::{ToastAction, ToastKind};
use crate::shell::dock::Tab;
use crate::theme::{strong_font, ui_font};

/// Shows the toasts and expires them.
pub fn show(state: &mut AppState, ctx: &Context) {
    if state.toasts.is_empty() {
        return;
    }
    let now = ctx.input(|i| i.time);
    for t in &mut state.toasts {
        if t.shown_at.is_none() {
            t.shown_at = Some(now);
        }
    }
    state.toasts.retain(|t| match (t.lifetime(), t.shown_at) {
        (Some(l), Some(s)) => now - s < l,
        _ => true,
    });
    if state.toasts.is_empty() {
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let anchor = state
        .canvas
        .last_canvas_rect
        .unwrap_or_else(|| ctx.content_rect());
    let pal = state.pal.clone();
    let w = 360.0;
    let h = 48.0;
    let mut bottom = anchor.bottom() - 40.0;
    let mut close: Vec<u64> = Vec::new();
    let mut action: Option<ToastAction> = None;
    for t in state.toasts.iter().rev() {
        let rect = Rect::from_min_size(pos2(anchor.right() - 12.0 - w, bottom - h), vec2(w, h));
        egui::Area::new(Id::unique(("toast", t.id)))
            .fixed_pos(rect.min)
            .order(Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                let p = ui.painter();
                p.add(pal.shadow_toast.as_shape(r, CornerRadius::same(6)));
                p.rect(
                    r,
                    CornerRadius::same(6),
                    pal.overlay,
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
                let (col, icon) = match t.kind {
                    ToastKind::Success => (pal.success, Icon::Success),
                    ToastKind::Info => (pal.info, Icon::Info),
                    ToastKind::Warning => (pal.warning, Icon::Warning),
                    ToastKind::Error => (pal.error, Icon::Error),
                };
                p.rect_filled(
                    Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(3.0, h - 2.0)),
                    CornerRadius {
                        nw: 5,
                        sw: 5,
                        ne: 0,
                        se: 0,
                    },
                    col,
                );
                icons::paint(p, icon, pos2(r.left() + 20.0, r.top() + 16.0), 16.0, col);
                let text_clip = Rect::from_min_max(r.min, pos2(r.right() - 30.0, r.bottom()));
                let pc = p.with_clip_rect(text_clip);
                pc.text(
                    pos2(r.left() + 36.0, r.top() + 15.0),
                    Align2::LEFT_CENTER,
                    &t.title,
                    strong_font(12.0),
                    pal.text,
                );
                pc.text(
                    pos2(r.left() + 36.0, r.top() + 32.0),
                    Align2::LEFT_CENTER,
                    &t.body,
                    ui_font(12.0),
                    pal.text2,
                );
                let cr = Rect::from_center_size(
                    pos2(r.right() - 14.0, r.top() + 14.0),
                    vec2(16.0, 16.0),
                );
                let cresp = ui.interact(cr, ui.scope_id().with("close"), Sense::click());
                crate::shell::widgets::label_widget(
                    &cresp,
                    egui::Role::Button,
                    true,
                    "Close notification",
                );
                icons::paint(
                    p,
                    Icon::Close,
                    cr.center(),
                    12.0,
                    if cresp.hovered() { pal.text } else { pal.text3 },
                );
                if cresp.clicked() {
                    close.push(t.id);
                }
                if let Some((label, act)) = &t.action {
                    let bw = crate::shell::widgets::text_width(ui, label, 12.0, true) + 16.0;
                    let br = Rect::from_min_size(
                        pos2(r.right() - 40.0 - bw, r.top() + 22.0),
                        vec2(bw, 20.0),
                    );
                    let bresp = ui.interact(br, ui.scope_id().with("action"), Sense::click());
                    crate::shell::widgets::label_widget(&bresp, egui::Role::Button, true, label);
                    if bresp.hovered() {
                        p.rect_filled(br, CornerRadius::same(3), pal.accent_subtle);
                    }
                    p.text(
                        br.center(),
                        Align2::CENTER_CENTER,
                        label,
                        strong_font(12.0),
                        pal.text_accent,
                    );
                    if bresp.clicked() {
                        action = Some(*act);
                        close.push(t.id);
                    }
                }
            });
        bottom -= h + 8.0;
    }
    state.toasts.retain(|t| !close.contains(&t.id));
    match action {
        Some(ToastAction::Undo) => state.pending.push(Cmd::Undo),
        Some(ToastAction::ShowMessages) if !state.panel_visible(Tab::Messages) => {
            state.toggle_panel(Tab::Messages);
        }
        Some(ToastAction::ShowMessages) => {}
        Some(ToastAction::ReloadSymbols) => state.pending.push(Cmd::RefreshVariables),
        Some(ToastAction::ShowChecks) => {
            if !state.panel_visible(Tab::Messages) {
                state.toggle_panel(Tab::Messages);
            }
            crate::checks::request(state, true);
        }
        Some(ToastAction::OpenCodesysPages) => state.pending.push(Cmd::OpenCodesysPages),
        Some(ToastAction::RetryClipboard) => match state.canvas.last_clip_op {
            Some(true) => state.pending.push(Cmd::CopyForCodesys),
            Some(false) => state.pending.push(Cmd::PasteFromCodesys),
            None => {}
        },
        None => {}
    }
}

#[allow(dead_code)]
fn _rect(_: Rect) {}
