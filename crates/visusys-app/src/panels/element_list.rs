//! Element List strip: name, type, X/Y/W/H, z-order; inline rename;
//! selection synced with the canvas.

use egui::{Align2, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use visusys_model::{ElemId, PageId, TemplateStore, access, props};

use crate::app::AppState;
use crate::edit;
use crate::icons;
use crate::shell::widgets::label_widget;
use crate::theme::{mono_font, strong_font, ui_font};

/// Inline rename state.
#[derive(Clone, Debug, Default)]
pub struct RenameState {
    /// Element being renamed and the edited text.
    pub editing: Option<(ElemId, String, bool)>,
}

/// The strip body.
#[allow(clippy::too_many_lines)]
pub fn ui(state: &mut AppState, ui: &mut Ui, page: PageId) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let Some(pg) = state.project.as_ref().and_then(|p| p.doc.page(page)) else {
        return;
    };
    // flatten the tree in z-order (front-most last, like CODESYS' list)
    let mut rows: Vec<(usize, ElemId, String, String, visusys_model::Rect, usize)> = Vec::new();
    fn walk(
        pg: &visusys_model::Page,
        list: &[ElemId],
        depth: usize,
        out: &mut Vec<(usize, ElemId, String, String, visusys_model::Rect, usize)>,
    ) {
        for (z, &id) in list.iter().enumerate() {
            let Some(e) = pg.element(id) else { continue };
            let ty = TemplateStore::builtin()
                .find(e.type_name(), props::variant_of(e).as_deref())
                .map(crate::panels::toolbox::label_of)
                .unwrap_or_else(|| {
                    if e.is_group() {
                        "Group".into()
                    } else {
                        e.element_name().to_string()
                    }
                });
            let f = pg.absolute_frame(id).unwrap_or_default();
            out.push((depth, id, access::display_name(e), ty, f, z));
            walk(pg, pg.children(id), depth + 1, out);
        }
    }
    walk(pg, pg.roots(), 0, &mut rows);
    let sel = state.selection();
    let cols = [0.0, 0.30, 0.52, 0.62, 0.72, 0.82, 0.91];
    let w = rect.width();
    let hr = Rect::from_min_size(rect.min, vec2(w, 20.0));
    let p = ui.painter().clone();
    p.rect_filled(hr, 0.0, pal.chrome);
    for (k, h) in ["Name", "Type", "X", "Y", "Width", "Height", "Z"]
        .iter()
        .enumerate()
    {
        p.text(
            pos2(rect.left() + 8.0 + cols[k] * w, hr.center().y),
            Align2::LEFT_CENTER,
            *h,
            strong_font(11.0),
            pal.text2,
        );
        if k > 0 {
            p.vline(
                rect.left() + cols[k] * w,
                hr.y_range(),
                Stroke::new(1.0, pal.border_subtle),
            );
        }
    }
    let list = Rect::from_min_max(pos2(rect.left(), hr.bottom()), rect.max);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(list)
            .id_salt(("element-list", page.0)),
    );
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    if rows.is_empty() {
        child.painter().text(
            list.center(),
            Align2::CENTER_CENTER,
            "The page has no elements. Drag one from the Visualization Toolbox.",
            ui_font(12.0),
            pal.text2,
        );
        return;
    }
    let mut click: Option<(ElemId, bool)> = None;
    let mut start_rename: Option<(ElemId, String)> = None;
    let mut commit: Option<(ElemId, String)> = None;
    let editing = state.element_list.editing.clone();
    egui::ScrollArea::vertical()
        .id_salt(("el-scroll", page.0))
        .auto_shrink([false, false])
        .show_rows(&mut child, 20.0, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for k in range {
                let (depth, id, name, ty, f, z) = &rows[k];
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                let pp = ui.painter().clone();
                let on = sel.contains(id);
                if on {
                    pp.rect_filled(r, 0.0, pal.accent_subtle);
                } else if resp.hovered() {
                    pp.rect_filled(r, 0.0, pal.raised_hover);
                }
                let x0 = r.left() + 8.0 + *depth as f32 * 14.0;
                if let Some(e) = state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(page))
                    .and_then(|pg| pg.element(*id))
                {
                    icons::paint_element(
                        &pp,
                        e.type_name(),
                        props::variant_of(e).as_deref(),
                        pos2(x0 + 7.0, r.center().y),
                        14.0,
                        pal.text2,
                    );
                    if e.editor.locked {
                        icons::paint(
                            &pp,
                            visusys_assets::Icon::Lock,
                            pos2(r.left() + cols[1] * w - 10.0, r.center().y),
                            12.0,
                            pal.text3,
                        );
                    }
                }
                let name_rect = Rect::from_min_max(
                    pos2(x0 + 18.0, r.top() + 1.0),
                    pos2(r.left() + cols[1] * w - 18.0, r.bottom() - 1.0),
                );
                match &editing {
                    Some((eid, text, first)) if eid == id => {
                        let mut t = text.clone();
                        let te = ui.put(
                            name_rect,
                            egui::TextEdit::singleline(&mut t)
                                .id(Id::unique(("el-rename", id.0)))
                                .font(mono_font(12.0))
                                .margin(egui::Margin::symmetric(2, 0)),
                        );
                        label_widget(&te, egui::Role::TextInput, true, "Element name");
                        if *first {
                            te.request_focus();
                        }
                        state.element_list.editing = Some((*id, t.clone(), false));
                        if te.lost_focus() {
                            if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                commit = Some((*id, t));
                            } else {
                                state.element_list.editing = None;
                            }
                        }
                    }
                    _ => {
                        pp.with_clip_rect(name_rect).text(
                            pos2(name_rect.left(), r.center().y),
                            Align2::LEFT_CENTER,
                            name,
                            mono_font(12.0),
                            pal.text,
                        );
                    }
                }
                let cells = [
                    ty.clone(),
                    f.x.to_string(),
                    f.y.to_string(),
                    f.w.to_string(),
                    f.h.to_string(),
                    z.to_string(),
                ];
                for (c, v) in cells.iter().enumerate() {
                    let cx = r.left() + 8.0 + cols[c + 1] * w;
                    let clip = Rect::from_min_max(
                        pos2(cx - 4.0, r.top()),
                        pos2(
                            r.left() + cols.get(c + 2).map_or(w, |x| x * w) - 2.0,
                            r.bottom(),
                        ),
                    );
                    pp.with_clip_rect(clip).text(
                        pos2(cx, r.center().y),
                        Align2::LEFT_CENTER,
                        v,
                        ui_font(12.0),
                        pal.text,
                    );
                }
                pp.hline(
                    r.x_range(),
                    r.bottom() - 0.5,
                    Stroke::new(1.0, pal.border_subtle),
                );
                label_widget(&resp, egui::Role::Button, true, &format!("Element {name}"));
                if resp.double_clicked() {
                    start_rename = Some((*id, name.clone()));
                } else if resp.clicked() {
                    click = Some((*id, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
                }
            }
        });
    if let Some((id, add)) = click {
        let mut s = if add { sel.clone() } else { Vec::new() };
        if let Some(i) = s.iter().position(|x| *x == id) {
            s.remove(i);
        } else {
            s.push(id);
        }
        // selecting a group child enters its group (like a double-click on the canvas)
        if let Some(p) = state.project.as_mut() {
            let parent = p.doc.page(page).and_then(|pg| pg.parent(id));
            p.view(page).entered = parent;
        }
        state.set_selection(s);
    }
    if let Some((id, n)) = start_rename {
        state.element_list.editing = Some((id, n, true));
    }
    if let Some((id, n)) = commit {
        state.element_list.editing = None;
        if let Some(p) = state.project.as_mut() {
            match edit::rename(&mut p.doc, page, id, &n) {
                Ok(rep) => state.changed(&rep),
                Err(e) => state.toast(
                    crate::messages::ToastKind::Warning,
                    "Rename failed",
                    e,
                    None,
                ),
            }
        }
    }
}
