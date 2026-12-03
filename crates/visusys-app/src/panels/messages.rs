//! Messages (bottom dock, CODESYS wording) and Find Results.

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use visusys_assets::Icon;

use crate::app::AppState;
use crate::icons;
use crate::messages::{Severity, Source};
use crate::shell::widgets::{self, label_widget, text_width};
use crate::theme::{mono_font, ui_font};

/// The Messages panel body.
#[allow(clippy::too_many_lines)]
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, pal.panel);
    // toolbar (28): source, error/warning/message toggles, clear
    let ty = rect.top();
    let src_rect = Rect::from_min_size(pos2(rect.left() + 6.0, ty + 4.0), vec2(220.0, 20.0));
    let sresp = ui.interact(src_rect, ui.scope_id().with("msg-source"), Sense::click());
    label_widget(&sresp, egui::Role::ComboBox, true, "Message source");
    p.rect(
        src_rect,
        CornerRadius::same(3),
        pal.raised,
        Stroke::new(
            1.0,
            if sresp.hovered() {
                pal.border_strong
            } else {
                pal.border
            },
        ),
        StrokeKind::Inside,
    );
    let src_label = state.messages.source.map_or("All sources", Source::label);
    p.text(
        pos2(src_rect.left() + 6.0, src_rect.center().y),
        Align2::LEFT_CENTER,
        src_label,
        ui_font(12.0),
        pal.text,
    );
    icons::paint(
        &p,
        Icon::ChevronDown,
        pos2(src_rect.right() - 10.0, src_rect.center().y),
        12.0,
        pal.text2,
    );
    egui::Popup::menu(&sresp).width(220.0).show(|ui| {
        if ui
            .add(egui::Button::selectable(
                state.messages.source.is_none(),
                "All sources",
            ))
            .clicked()
        {
            state.messages.source = None;
            ui.close();
        }
        for s in Source::ALL {
            if ui
                .add(egui::Button::selectable(
                    state.messages.source == Some(s),
                    s.label(),
                ))
                .clicked()
            {
                state.messages.source = Some(s);
                ui.close();
            }
        }
    });
    let (e, w, i) = state.messages.counts();
    let mut x = src_rect.right() + 8.0;
    for (sev, icon, col, label) in [
        (
            Severity::Error,
            Icon::Error,
            pal.error,
            format!("{e} error(s)"),
        ),
        (
            Severity::Warning,
            Icon::Warning,
            pal.warning,
            format!("{w} warning(s)"),
        ),
        (
            Severity::Info,
            Icon::Info,
            pal.info,
            format!("{i} message(s)"),
        ),
    ] {
        let bw = text_width(ui, &label, 12.0, false) + 28.0;
        let br = Rect::from_min_size(pos2(x, ty + 4.0), vec2(bw, 20.0));
        let resp = ui.interact(
            br,
            ui.scope_id().with(("msg-toggle", label.as_str())),
            Sense::click(),
        );
        label_widget(&resp, egui::Role::Button, true, &label);
        let on = match sev {
            Severity::Error => state.messages.show_errors,
            Severity::Warning => state.messages.show_warnings,
            Severity::Info => state.messages.show_infos,
        };
        let fill = if on {
            pal.accent_subtle
        } else if resp.hovered() {
            pal.raised_hover
        } else {
            pal.panel
        };
        p.rect(
            br,
            CornerRadius::same(3),
            fill,
            Stroke::new(1.0, pal.border),
            StrokeKind::Inside,
        );
        icons::paint(&p, icon, pos2(br.left() + 11.0, br.center().y), 14.0, col);
        p.text(
            pos2(br.left() + 22.0, br.center().y),
            Align2::LEFT_CENTER,
            &label,
            ui_font(12.0),
            pal.text,
        );
        if resp.clicked() {
            match sev {
                Severity::Error => state.messages.show_errors = !on,
                Severity::Warning => state.messages.show_warnings = !on,
                Severity::Info => state.messages.show_infos = !on,
            }
        }
        x += bw + 3.0;
    }
    let cr = Rect::from_center_size(pos2(x + 12.0, ty + 14.0), vec2(18.0, 18.0));
    if widgets::icon_button(ui, &pal, Icon::Close, 14.0, cr, "Clear messages").clicked() {
        state.messages.clear();
    }
    // header
    let hy = ty + 28.0;
    let hr = Rect::from_min_size(pos2(rect.left(), hy), vec2(rect.width(), 20.0));
    p.rect_filled(hr, 0.0, pal.chrome);
    let cw = rect.width();
    let cols = [0.0, cw * 0.55, cw * 0.70, cw * 0.86];
    for (k, h) in ["Description", "Page", "Element", "Position"]
        .iter()
        .enumerate()
    {
        p.text(
            pos2(rect.left() + 8.0 + cols[k], hr.center().y),
            Align2::LEFT_CENTER,
            *h,
            ui_font(12.0),
            pal.text2,
        );
        if k > 0 {
            p.vline(
                rect.left() + cols[k],
                hr.y_range(),
                Stroke::new(1.0, pal.border_subtle),
            );
        }
    }
    let list = Rect::from_min_max(pos2(rect.left(), hr.bottom()), rect.max);
    let vis = state.messages.visible();
    if vis.is_empty() {
        p.text(
            pos2(list.center().x, list.top() + 30.0),
            Align2::CENTER_CENTER,
            "No messages.",
            ui_font(13.0),
            pal.text2,
        );
        return;
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("msg-list"));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let mut select: Option<usize> = None;
    let mut goto: Option<usize> = None;
    let mut fix: Option<usize> = None;
    egui::ScrollArea::vertical()
        .id_salt("msg-scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(&mut child, 20.0, vis.len(), |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for k in range {
                let idx = vis[k];
                let m = &state.messages.items[idx];
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                let pp = ui.painter();
                if state.messages.selected == Some(idx) {
                    pp.rect_filled(r, 0.0, pal.accent_subtle);
                } else if resp.hovered() {
                    pp.rect_filled(r, 0.0, pal.raised_hover);
                }
                let (icon, col) = match m.severity {
                    Severity::Error => (Icon::Error, pal.error),
                    Severity::Warning => (Icon::Warning, pal.warning),
                    Severity::Info => (Icon::Info, pal.info),
                };
                icons::paint(pp, icon, pos2(r.left() + 15.0, r.center().y), 14.0, col);
                // quick fix button at the right end of the description
                let mut c0 = Rect::from_min_max(r.min, pos2(r.left() + cols[1] - 4.0, r.bottom()));
                if let Some((k, label)) = &m.fix {
                    let t = format!("Fix: {label}");
                    let bw = (text_width(ui, &t, 11.0, false) + 14.0).min(c0.width() * 0.5);
                    let br = Rect::from_min_max(
                        pos2(c0.right() - bw, r.top() + 2.0),
                        pos2(c0.right(), r.bottom() - 2.0),
                    );
                    let b = ui.interact(br, ui.scope_id().with(("fix", idx)), Sense::click());
                    let pp = ui.painter();
                    pp.rect(
                        br,
                        CornerRadius::same(3),
                        if b.hovered() {
                            pal.accent_hover
                        } else {
                            pal.accent
                        },
                        Stroke::NONE,
                        StrokeKind::Inside,
                    );
                    pp.with_clip_rect(br).text(
                        br.center(),
                        Align2::CENTER_CENTER,
                        &t,
                        ui_font(11.0),
                        pal.text_on_accent,
                    );
                    label_widget(&b, egui::Role::Button, true, &t);
                    if b.on_hover_text("Apply the quick fix (one undo step)")
                        .clicked()
                    {
                        fix = Some(*k);
                    }
                    c0.max.x = br.left() - 6.0;
                }
                let pp = ui.painter();
                pp.with_clip_rect(c0).text(
                    pos2(r.left() + 28.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &m.text,
                    ui_font(12.0),
                    pal.text,
                );
                let page = m.page.as_ref().map_or("–", |x| x.1.as_str());
                pp.text(
                    pos2(r.left() + 8.0 + cols[1], r.center().y),
                    Align2::LEFT_CENTER,
                    page,
                    ui_font(12.0),
                    pal.text,
                );
                let el = m.element.as_ref().map_or("–", |x| x.1.as_str());
                pp.text(
                    pos2(r.left() + 8.0 + cols[2], r.center().y),
                    Align2::LEFT_CENTER,
                    el,
                    mono_font(11.0),
                    pal.text,
                );
                let pos = m
                    .position
                    .map_or("–".to_string(), |(x, y)| format!("{x}, {y}"));
                pp.text(
                    pos2(r.left() + 8.0 + cols[3], r.center().y),
                    Align2::LEFT_CENTER,
                    pos,
                    ui_font(12.0),
                    pal.text,
                );
                pp.hline(
                    r.x_range(),
                    r.bottom() - 0.5,
                    Stroke::new(1.0, pal.border_subtle),
                );
                label_widget(&resp, egui::Role::Label, true, &m.text);
                let tip = match (&m.rule, &m.location) {
                    (Some(r), Some(l)) => format!(
                        "{}
{l} · rule {r}",
                        m.text
                    ),
                    (Some(r), None) => format!(
                        "{}
rule {r}",
                        m.text
                    ),
                    _ => m.text.clone(),
                };
                let resp = resp.on_hover_text(tip);
                if resp.clicked() {
                    select = Some(idx);
                    goto = Some(idx);
                }
            }
        });
    if let Some(s) = select {
        state.messages.selected = Some(s);
    }
    if let Some(g) = goto {
        let m = state.messages.items[g].clone();
        goto_message(state, &m);
    }
    if let Some(k) = fix {
        crate::checks::apply_fix(state, k);
    }
}

/// Opens the page of a message, selects its element and focuses the
/// property the finding is about.
pub fn goto_message(state: &mut AppState, m: &crate::messages::Message) {
    let Some((pid, _)) = m.page else {
        return;
    };
    if state
        .project
        .as_ref()
        .and_then(|p| p.doc.page(pid))
        .is_none()
    {
        return;
    }
    state.open_page(pid);
    let Some((eid, _)) = m.element else {
        return;
    };
    state.set_selection(vec![eid]);
    let Some(loc) = m.location.clone() else {
        return;
    };
    // the row whose label the location names (last path segment)
    let lang = state.settings.property_language.clone();
    let rows = state
        .project
        .as_ref()
        .map(|p| crate::panels::properties::model_rows(&p.doc, pid, &[eid], &lang))
        .unwrap_or_default();
    let want = loc
        .rsplit(['›', '>', '/'])
        .next()
        .unwrap_or(&loc)
        .trim()
        .to_lowercase();
    let mut found = None;
    let mut stack: Vec<&visusys_model::panel::PanelRow> = rows.iter().collect();
    while let Some(r) = stack.pop() {
        if r.label.to_lowercase() == want || loc.to_lowercase() == r.label.to_lowercase() {
            found = Some((r.id, r.label.clone()));
            break;
        }
        stack.extend(r.children.iter());
    }
    if let Some((id, label)) = found {
        state.props.focused = Some((crate::panels::properties::RowKey::Prop(id), label));
    }
}

/// Find Results.
pub fn find_results_ui(state: &mut AppState, ui: &mut Ui) {
    crate::tools::find::results_ui(state, ui);
}
