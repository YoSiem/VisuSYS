//! Small custom-painted widgets in the "CODESYS, modernised" look: tool
//! buttons, hero buttons, dock title bars, bottom tab strips, search
//! fields, empty states. All colours come from [`crate::theme::Pal`].

use egui::{
    Align2, Color32, CornerRadius, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};
use visusys_assets::Icon;

use crate::app::AppState;
use crate::commands::{self, Cmd};
use crate::icons;
use crate::theme::{Pal, strong_font, ui_font};

/// Width of a text in the UI font.
pub fn text_width(ui: &Ui, s: &str, size: f32, strong: bool) -> f32 {
    let f = if strong {
        strong_font(size)
    } else {
        ui_font(size)
    };
    ui.painter()
        .layout_no_wrap(s.to_string(), f, Color32::WHITE)
        .size()
        .x
}

/// Attaches an accessible name (kittest queries widgets by it).
pub fn label_widget(r: &Response, ty: Role, enabled: bool, label: &str) {
    let l = label.to_string();
    r.widget_info(move || WidgetInfo::labeled(ty, enabled, &l));
}

/// A 24×24 toolbar button bound to a command (disabled → tooltip with the reason).
pub fn tool_button(ui: &mut Ui, state: &mut AppState, cmd: Cmd, toggled: bool) -> Response {
    let spec = cmd.spec();
    let avail = state.availability(cmd);
    let enabled = avail.is_ok();
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let pal = state.pal();
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let p = ui.painter();
    if toggled {
        p.rect(
            rect,
            CornerRadius::same(3),
            pal.accent_subtle,
            Stroke::new(1.0, pal.accent.gamma_multiply(110.0 / 255.0)),
            StrokeKind::Inside,
        );
    } else if pressed {
        p.rect_filled(rect, CornerRadius::same(3), pal.raised_active);
    } else if hovered {
        p.rect_filled(rect, CornerRadius::same(3), pal.raised_hover);
    }
    let tint = if !enabled {
        pal.text_disabled
    } else if toggled {
        pal.text_accent
    } else {
        pal.text2
    };
    if let Some(i) = spec.icon {
        icons::paint(p, i, rect.center(), 16.0, tint);
    } else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "1:1",
            ui_font(11.0),
            tint,
        );
    }
    label_widget(
        &resp,
        Role::Button,
        enabled,
        spec.label.trim_end_matches('…'),
    );
    let tip = match &avail {
        Ok(()) => commands::tooltip(cmd),
        Err(why) => format!("{}\n{why}", commands::tooltip(cmd)),
    };
    let resp = resp.on_hover_text(tip);
    if enabled && resp.hovered() && state.arrange_plan(cmd).is_some() {
        state.canvas.preview = Some(cmd);
    }
    if enabled && resp.clicked() {
        state.pending.push(cmd);
    }
    resp
}

/// A labelled toolbar button (the *Copy for CODESYS* / *Paste from CODESYS* heroes).
pub fn hero_button(
    ui: &mut Ui,
    state: &mut AppState,
    cmd: Cmd,
    primary: bool,
    lit: bool,
) -> Response {
    let spec = cmd.spec();
    let avail = state.availability(cmd);
    let enabled = avail.is_ok();
    let label = spec.label;
    let tw = text_width(ui, label, 12.0, primary);
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0 + tw + 10.0, 24.0), Sense::click());
    let pal = state.pal().clone();
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let r3 = CornerRadius::same(3);
    let (fill, stroke, fg) = if primary {
        let f = if !enabled {
            pal.accent.gamma_multiply(0.45)
        } else if pressed {
            pal.accent_active
        } else if hovered {
            pal.accent_hover
        } else {
            pal.accent
        };
        (f, Stroke::NONE, pal.text_on_accent)
    } else {
        let f = if pressed {
            pal.raised_active
        } else if hovered || (lit && enabled) {
            pal.raised_hover
        } else {
            pal.raised
        };
        let s = if lit && enabled {
            Stroke::new(1.0, pal.accent)
        } else {
            Stroke::new(1.0, pal.border)
        };
        (f, s, if enabled { pal.text } else { pal.text_disabled })
    };
    p.rect(rect, r3, fill, stroke, StrokeKind::Inside);
    if let Some(i) = spec.icon {
        icons::paint(p, i, pos2(rect.left() + 13.0, rect.center().y), 16.0, fg);
    }
    let font = if primary {
        strong_font(12.0)
    } else {
        ui_font(12.0)
    };
    p.text(
        pos2(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    label_widget(&resp, Role::Button, enabled, label);
    let tip = match &avail {
        Ok(()) => commands::tooltip(cmd),
        Err(why) => format!("{}\n{why}", commands::tooltip(cmd)),
    };
    let resp = resp.on_hover_text(tip);
    if enabled && resp.clicked() {
        state.pending.push(cmd);
    }
    resp
}

/// A 1×18 toolbar group divider.
pub fn separator(ui: &mut Ui, pal: &Pal) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 24.0), Sense::hover());
    let x = rect.left() + 4.5;
    ui.painter().vline(
        x,
        (rect.top() + 3.0)..=(rect.top() + 21.0),
        Stroke::new(1.0, pal.border),
    );
}

/// A small icon button (title bars, rows). `pt` is the icon size.
pub fn icon_button(
    ui: &mut Ui,
    pal: &Pal,
    icon: Icon,
    pt: f32,
    rect: Rect,
    label: &str,
) -> Response {
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("icon-btn", label)),
        Sense::click(),
    );
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(2), pal.raised_hover);
    }
    icons::paint(p, icon, rect.center(), pt, pal.text2);
    label_widget(&resp, Role::Button, true, label);
    resp.on_hover_text(label)
}

/// What a click on a dock title bar asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleAction {
    /// The panel menu (chevron).
    Menu,
    /// Pin / unpin (auto-hide).
    Pin,
    /// Close.
    Close,
}

/// A CODESYS-style dock title bar (24 high, chrome, title 12 regular,
/// chevron / pin / close icons at 14 px). Clicks on the icons are detected
/// from the raw pointer so egui_dock's drag area (registered on top of the
/// title bar) keeps working for re-docking.
pub fn title_bar(
    ui: &mut Ui,
    pal: &Pal,
    title: &str,
    rect: Rect,
    pinned: bool,
) -> Option<TitleAction> {
    let p = ui.painter();
    p.rect_filled(rect, 0.0, pal.chrome);
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    let title_clip = Rect::from_min_max(rect.min, pos2(rect.right() - 60.0, rect.bottom()));
    p.with_clip_rect(title_clip).text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        ui_font(12.0),
        pal.text,
    );
    let mut out = None;
    let (hover, clicked) = ui.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
    for (k, (icon, act)) in [
        (Icon::Close, TitleAction::Close),
        (
            if pinned { Icon::Pin } else { Icon::Unpin },
            TitleAction::Pin,
        ),
        (Icon::ChevronDown, TitleAction::Menu),
    ]
    .into_iter()
    .enumerate()
    {
        let c = pos2(rect.right() - 13.0 - k as f32 * 18.0, rect.center().y);
        let r = Rect::from_center_size(c, vec2(16.0, 16.0));
        let hot = hover.is_some_and(|h| r.contains(h));
        if hot {
            p.rect_filled(r, CornerRadius::same(2), pal.raised_hover);
        }
        icons::paint(p, icon, c, 14.0, if hot { pal.text } else { pal.text2 });
        if hot && clicked {
            out = Some(act);
        }
    }
    out
}

/// Bottom tab strip (24): active tab panel-coloured with a 2 px accent underline.
/// Returns the clicked index.
pub fn bottom_tabs(
    ui: &mut Ui,
    pal: &Pal,
    rect: Rect,
    tabs: &[(&str, Icon)],
    active: usize,
) -> Option<usize> {
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, pal.chrome);
    p.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    let mut x = rect.left() + 2.0;
    let mut out = None;
    for (i, (name, icon)) in tabs.iter().enumerate() {
        let w = text_width(ui, name, 12.0, false) + 34.0;
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, 23.0));
        let resp = ui.interact(r, ui.scope_id().with(("bottom-tab", *name)), Sense::click());
        label_widget(&resp, Role::Button, true, name);
        let on = i == active;
        if on {
            p.rect_filled(r, 0.0, pal.panel);
            p.rect_filled(
                Rect::from_min_size(pos2(x, rect.top() + 21.0), vec2(w, 2.0)),
                0.0,
                pal.accent,
            );
        } else if resp.hovered() {
            p.rect_filled(r, 0.0, pal.raised_hover);
        }
        let col = if on { pal.text } else { pal.text2 };
        icons::paint(&p, *icon, pos2(x + 15.0, rect.top() + 12.0), 16.0, col);
        p.text(
            pos2(x + 27.0, rect.top() + 12.0),
            Align2::LEFT_CENTER,
            *name,
            ui_font(12.0),
            col,
        );
        if resp.clicked() {
            out = Some(i);
        }
        x += w;
    }
    out
}

/// A bordered search/text field with a leading icon and placeholder text.
pub fn search_field(
    ui: &mut Ui,
    pal: &Pal,
    rect: Rect,
    text: &mut String,
    hint: &str,
    id: &str,
) -> Response {
    let p = ui.painter().clone();
    p.rect(
        rect,
        CornerRadius::same(3),
        pal.raised,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    icons::paint(
        &p,
        Icon::Search,
        pos2(rect.left() + 12.0, rect.center().y),
        14.0,
        pal.text3,
    );
    let inner = Rect::from_min_max(
        pos2(rect.left() + 22.0, rect.top() + 1.0),
        pos2(rect.right() - 4.0, rect.bottom() - 1.0),
    );
    let resp = ui.put(
        inner,
        egui::TextEdit::singleline(text)
            .id_salt(id)
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(hint).color(pal.text3))
            .font(ui_font(12.0))
            .align(egui::Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO),
    );
    label_widget(&resp, Role::TextInput, true, hint);
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.0, pal.border_focus),
            StrokeKind::Inside,
        );
    }
    resp
}

/// Centred empty state: 32 px icon, one sentence, optional button.
pub fn empty_state(
    ui: &mut Ui,
    pal: &Pal,
    rect: Rect,
    icon: Icon,
    text: &str,
    button: Option<&str>,
) -> bool {
    let w = rect.width().min(360.0);
    let c = rect.center();
    let p = ui.painter();
    let top = c.y - 48.0;
    icons::paint(p, icon, pos2(c.x, top), 32.0, pal.text3);
    let galley = p.layout(text.to_string(), ui_font(13.0), pal.text2, w - 16.0);
    let gpos = pos2(c.x - galley.size().x / 2.0, top + 26.0);
    let gh = galley.size().y;
    // centre each line
    let job_rect = Rect::from_min_size(gpos, galley.size());
    p.galley(job_rect.min, galley, pal.text2);
    let mut clicked = false;
    if let Some(b) = button {
        let bw = text_width(ui, b, 13.0, false) + 24.0;
        let br = Rect::from_center_size(pos2(c.x, top + 26.0 + gh + 24.0), vec2(bw, 28.0));
        let resp = ui.interact(br, ui.scope_id().with(("empty-btn", b)), Sense::click());
        let fill = if resp.hovered() {
            pal.accent_hover
        } else {
            pal.accent
        };
        ui.painter().rect_filled(br, CornerRadius::same(4), fill);
        ui.painter().text(
            br.center(),
            Align2::CENTER_CENTER,
            b,
            ui_font(13.0),
            pal.text_on_accent,
        );
        label_widget(&resp, Role::Button, true, b);
        clicked = resp.clicked();
    }
    clicked
}

/// A menu row bound to a command (icon, label, shortcut, check mark).
pub fn menu_item(ui: &mut Ui, state: &mut AppState, cmd: Cmd, checked: Option<bool>) {
    let label = match cmd {
        Cmd::Undo => state
            .project
            .as_ref()
            .and_then(|p| p.doc.undo_label())
            .map(|l| format!("Undo {l}"))
            .unwrap_or_else(|| "Undo".into()),
        Cmd::Redo => state
            .project
            .as_ref()
            .and_then(|p| p.doc.redo_label())
            .map(|l| format!("Redo {l}"))
            .unwrap_or_else(|| "Redo".into()),
        other => other.label().to_string(),
    };
    menu_row(ui, state, cmd, &label, checked);
}

/// [`menu_item`] with an explicit label.
pub fn menu_row(ui: &mut Ui, state: &mut AppState, cmd: Cmd, label: &str, checked: Option<bool>) {
    let avail = state.availability(cmd);
    let enabled = avail.is_ok();
    let pal = state.pal().clone();
    let spec = cmd.spec();
    let shortcut = commands::shortcut_text(cmd);
    let lw = text_width(ui, label, 12.0, false);
    let sw = if shortcut.is_empty() {
        0.0
    } else {
        text_width(ui, &shortcut, 12.0, false) + 32.0
    };
    // natural width; the menu's justified layout stretches rows to the widest one
    let width = (28.0 + lw + sw + 16.0).max(200.0);
    let resp = ui.allocate_response(vec2(width, 24.0), Sense::click());
    let rect = resp.rect;
    let p = ui.painter();
    if enabled && resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(3), pal.raised_hover);
    }
    let fg = if enabled { pal.text } else { pal.text_disabled };
    if checked == Some(true) {
        icons::paint(
            p,
            Icon::Check,
            pos2(rect.left() + 13.0, rect.center().y),
            14.0,
            if enabled { pal.text_accent } else { fg },
        );
    } else if let Some(i) = spec.icon {
        icons::paint(
            p,
            i,
            pos2(rect.left() + 13.0, rect.center().y),
            16.0,
            if enabled { pal.text2 } else { fg },
        );
    }
    p.text(
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        ui_font(12.0),
        fg,
    );
    if !shortcut.is_empty() {
        p.text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            &shortcut,
            ui_font(12.0),
            if enabled {
                pal.text3
            } else {
                pal.text_disabled
            },
        );
    }
    label_widget(&resp, Role::Button, enabled, label);
    if enabled && resp.hovered() && state.arrange_plan(cmd).is_some() {
        state.canvas.preview = Some(cmd);
    }
    let resp = match &avail {
        Err(why) => resp.on_hover_text(why.as_str()),
        Ok(()) => resp,
    };
    if enabled && resp.clicked() {
        state.pending.push(cmd);
        ui.close();
    }
}

/// A thin menu separator line.
pub fn menu_separator(ui: &mut Ui, pal: &Pal) {
    let rect = ui.allocate_response(vec2(1.0, 7.0), Sense::hover()).rect;
    ui.painter().hline(
        (rect.left() + 4.0)..=(rect.right() - 4.0),
        rect.center().y,
        Stroke::new(1.0, pal.border_subtle),
    );
}

/// A drop-down-like chip button: label + chevron.
pub fn dropdown_button(
    ui: &mut Ui,
    pal: &Pal,
    label: &str,
    icon: Option<Icon>,
    id: &str,
) -> Response {
    let tw = text_width(ui, label, 12.0, false);
    let w = tw + if icon.is_some() { 17.0 } else { 0.0 } + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(3), pal.raised_hover);
    }
    let mut x = rect.left();
    if let Some(i) = icon {
        icons::paint(p, i, pos2(x + 7.0, rect.center().y), 14.0, pal.text2);
        x += 17.0;
    }
    p.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        ui_font(12.0),
        pal.text,
    );
    icons::paint(
        p,
        Icon::ChevronDown,
        pos2(x + tw + 7.0, rect.center().y + 1.0),
        10.0,
        pal.text2,
    );
    label_widget(&resp, Role::ComboBox, true, id);
    resp
}
