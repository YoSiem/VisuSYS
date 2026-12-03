//! The expression editor used by every binding field (property grid,
//! Tap/Toggle rows, input configuration, frame parameters, generator
//! dialogs): monospace text field with a completion popup driven by
//! `SymbolIndex::complete` (global fuzzy search, member completion after
//! `.` / `[`), keyboard navigation (↑ ↓, Enter/Tab accept, Esc close,
//! Ctrl+Space open) and the inline validation state from `index.analyze`.

use egui::{
    Align2, Color32, CornerRadius, Id, Key, Modifiers, Order, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use visusys_assets::Icon;
use visusys_symbols::{Completion, CompletionContext, SymbolIndex};

use crate::icons;
use crate::shell::widgets::label_widget;
use crate::theme::{Pal, mono_font, ui_font};

/// Popup state of one field (egui temp memory).
#[derive(Clone, Default)]
struct PopupState {
    open: bool,
    for_text: String,
    items: Vec<Completion>,
    selected: usize,
}

/// A pending insertion from the Variables panel into a field.
#[derive(Clone, Debug)]
pub struct PendingInsert(pub Id, pub String);

/// The field the user typed in last (Variables panel double-click target).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastField(pub Id);

/// Result of [`expr_field`].
pub struct ExprOutcome {
    /// The text edit response.
    pub response: Response,
    /// Text committed (Enter or focus lost with a change).
    pub committed: bool,
    /// Text was inserted from the Variables panel this frame.
    pub inserted: bool,
}

fn byte_of_char(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

/// Requests inserting `text` into field `id` at its cursor.
pub fn request_insert(ctx: &egui::Context, id: Id, text: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(
            Id::unique("visusys-pending-insert"),
            PendingInsert(id, text.into()),
        )
    });
}

/// The last focused expression field, if it is still on screen.
pub fn last_field(ctx: &egui::Context) -> Option<Id> {
    let id = ctx
        .data(|d| d.get_temp::<LastField>(Id::unique("visusys-last-expr-field")))
        .map(|l| l.0)?;
    let seen: u64 = ctx.data(|d| d.get_temp(id.with("alive")))?;
    (seen + 2 >= ctx.cumulative_pass_nr()).then_some(id)
}

/// Draws the field in `rect`. `validation` = `(is_error, message)`.
#[allow(clippy::too_many_arguments)]
pub fn expr_field(
    ui: &mut Ui,
    pal: &Pal,
    index: Option<&SymbolIndex>,
    id: Id,
    rect: Rect,
    text: &mut String,
    cctx: &CompletionContext,
    label: &str,
    validation: Option<&(bool, String)>,
) -> ExprOutcome {
    let ctx = ui.ctx().clone();
    let pid = id.with("completion");
    let mut st: PopupState = ctx.data(|d| d.get_temp(pid)).unwrap_or_default();
    let focused_before = ctx.memory(|m| m.has_focus(id));
    // keys handled by the popup must not reach the text edit
    let (mut accept, mut nav) = (false, 0i32);
    if focused_before && st.open && !st.items.is_empty() {
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                nav = 1;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                nav = -1;
            }
            if i.consume_key(Modifiers::NONE, Key::Enter)
                || i.consume_key(Modifiers::NONE, Key::Tab)
            {
                accept = true;
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                st.open = false;
            }
        });
    }
    let ctrl_space =
        focused_before && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Space));
    // pending insertion from the Variables panel
    let pending = ctx.data(|d| d.get_temp::<PendingInsert>(Id::unique("visusys-pending-insert")));
    let mut inserted = false;
    if let Some(PendingInsert(target, ins)) = pending
        && target == id
    {
        ctx.data_mut(|d| d.remove::<PendingInsert>(Id::unique("visusys-pending-insert")));
        let cur = egui::TextEdit::load_state(&ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map_or(text.chars().count(), |r| r.primary.index.into());
        let b = byte_of_char(text, cur);
        text.insert_str(b, &ins);
        set_cursor(&ctx, id, cur + ins.chars().count());
        inserted = true;
    }
    // frame
    let (stroke, icon) = match validation {
        Some((true, _)) => (Stroke::new(1.0, pal.error), Some((Icon::Error, pal.error))),
        Some((false, _)) => (
            Stroke::new(1.0, pal.warning),
            Some((Icon::Warning, pal.warning)),
        ),
        None => (Stroke::NONE, None),
    };
    let bound = !text.trim().is_empty();
    if bound && validation.is_none() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(2), pal.binding_subtle);
    }
    let inner = if icon.is_some() {
        Rect::from_min_max(rect.min, pos2(rect.right() - 16.0, rect.bottom()))
    } else {
        rect
    };
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .font(mono_font(12.0))
        .text_color(if bound { pal.binding_text } else { pal.text })
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::symmetric(2, 0))
        .align(Align2::LEFT_CENTER);
    let resp = ui.put(inner, te);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id.with("alive"), pass));
    label_widget(&resp, egui::Role::TextInput, true, label);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.0, pal.border_focus),
            StrokeKind::Inside,
        );
        ctx.data_mut(|d| d.insert_temp(Id::unique("visusys-last-expr-field"), LastField(id)));
    } else if stroke != Stroke::NONE {
        ui.painter()
            .rect_stroke(rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
    }
    if let (Some((ic, col)), Some((_, msg))) = (icon, validation) {
        let c = pos2(rect.right() - 8.0, rect.center().y);
        icons::paint(ui.painter(), ic, c, 12.0, col);
        let r = Rect::from_center_size(c, vec2(14.0, 14.0));
        ui.interact(r, id.with("diag"), Sense::hover())
            .on_hover_text(msg.as_str());
    }
    let resp = match validation {
        Some((_, msg)) => resp.on_hover_text(msg.as_str()),
        None => resp,
    };
    // completion
    let cursor = egui::TextEdit::load_state(&ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map_or(text.chars().count(), |r| r.primary.index.into());
    let before = text[..byte_of_char(text, cursor)].to_string();
    if let Some(index) = index
        && resp.has_focus()
    {
        if (resp.changed() && !inserted) || ctrl_space {
            st.open = true;
        }
        if st.open && st.for_text != before {
            st.items = index.complete(cctx, &before, 40);
            st.for_text = before.clone();
            st.selected = 0;
        }
        if nav != 0 && !st.items.is_empty() {
            let n = st.items.len() as i32;
            st.selected = ((st.selected as i32 + nav).rem_euclid(n)) as usize;
        }
        if accept && let Some(c) = st.items.get(st.selected).cloned() {
            apply_completion(text, &before, &c);
            let end = before[..c.replace.start.min(before.len())].chars().count()
                + c.insert_text.chars().count();
            set_cursor(&ctx, id, end);
            st.open = c.has_children;
            st.for_text.clear();
            resp.request_focus();
        }
    } else if !resp.has_focus() {
        st.open = false;
    }
    let committed = resp.lost_focus() && !accept;
    if st.open && resp.has_focus() && !st.items.is_empty() {
        popup(ui, pal, rect, pid, &mut st, text, &before, id);
    }
    ctx.data_mut(|d| d.insert_temp(pid, st));
    ExprOutcome {
        response: resp,
        committed,
        inserted,
    }
}

fn apply_completion(text: &mut String, before: &str, c: &Completion) {
    // `replace` covers the typed token, which ends at the cursor
    let start = c.replace.start.min(before.len());
    let after = &text[before.len()..];
    *text = format!("{}{}{}", &before[..start], c.insert_text, after);
}

fn set_cursor(ctx: &egui::Context, id: Id, char_index: usize) {
    if let Some(mut s) = egui::TextEdit::load_state(ctx, id) {
        s.cursor.set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(char_index),
        )));
        s.store(ctx, id);
    }
}

#[allow(clippy::too_many_arguments)]
fn popup(
    ui: &Ui,
    pal: &Pal,
    rect: Rect,
    pid: Id,
    st: &mut PopupState,
    text: &mut String,
    before: &str,
    field: Id,
) {
    let ctx = ui.ctx().clone();
    let w = rect.width().max(380.0);
    let row = 22.0;
    let n = st.items.len().min(12);
    let h = n as f32 * row + 6.0;
    let screen = ctx.content_rect();
    let below = rect.bottom() + h < screen.bottom();
    let pos = if below {
        rect.left_bottom() + vec2(0.0, 2.0)
    } else {
        rect.left_top() - vec2(0.0, h + 2.0)
    };
    let pos = pos2(pos.x.min(screen.right() - w - 4.0), pos.y);
    let mut clicked: Option<usize> = None;
    egui::Area::new(pid.with("area"))
        .fixed_pos(pos)
        .order(Order::Tooltip)
        .interactable(true)
        .show(&ctx, |ui| {
            let r = Rect::from_min_size(ui.max_rect().min, vec2(w, h));
            ui.painter()
                .add(pal.shadow_popover.as_shape(r, CornerRadius::same(4)));
            ui.painter().rect(
                r,
                CornerRadius::same(4),
                pal.overlay,
                Stroke::new(1.0, pal.border),
                StrokeKind::Inside,
            );
            let first = st
                .selected
                .saturating_sub(n - 1)
                .min(st.items.len().saturating_sub(n));
            for (k, c) in st.items.iter().enumerate().skip(first).take(n) {
                let y = r.top() + 3.0 + (k - first) as f32 * row;
                let rr = Rect::from_min_size(pos2(r.left() + 3.0, y), vec2(w - 6.0, row));
                let resp = ui.interact(rr, pid.with(("item", k)), Sense::click());
                label_widget(&resp, egui::Role::ListItem, true, &c.insert_text);
                if k == st.selected || resp.hovered() {
                    ui.painter()
                        .rect_filled(rr, CornerRadius::same(3), pal.accent_subtle);
                }
                let col = if c.writable { pal.text } else { pal.text2 };
                let p = ui.painter().with_clip_rect(rr);
                p.text(
                    pos2(rr.left() + 6.0, rr.center().y),
                    Align2::LEFT_CENTER,
                    &c.label,
                    mono_font(12.0),
                    col,
                );
                let detail = p.text(
                    pos2(rr.right() - 6.0, rr.center().y),
                    Align2::RIGHT_CENTER,
                    &c.detail,
                    mono_font(11.0),
                    pal.binding_text,
                );
                if let Some(doc) = &c.doc {
                    let lw = ui
                        .painter()
                        .layout_no_wrap(c.label.clone(), mono_font(12.0), Color32::WHITE)
                        .size()
                        .x;
                    let dx = rr.left() + 18.0 + lw;
                    if dx < detail.left() - 20.0 {
                        p.with_clip_rect(Rect::from_min_max(
                            pos2(dx, rr.top()),
                            pos2(detail.left() - 8.0, rr.bottom()),
                        ))
                        .text(
                            pos2(dx, rr.center().y),
                            Align2::LEFT_CENTER,
                            doc,
                            ui_font(11.0),
                            pal.text3,
                        );
                    }
                }
                if resp.clicked() {
                    clicked = Some(k);
                }
            }
        });
    if let Some(k) = clicked
        && let Some(c) = st.items.get(k).cloned()
    {
        apply_completion(text, before, &c);
        let end = before[..c.replace.start.min(before.len())].chars().count()
            + c.insert_text.chars().count();
        set_cursor(&ctx, field, end);
        ctx.memory_mut(|m| m.request_focus(field));
        st.open = c.has_children;
        st.for_text.clear();
    }
}
