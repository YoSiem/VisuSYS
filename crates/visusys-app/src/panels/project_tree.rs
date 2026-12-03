//! The Project navigator: project file, visualizations and dialogs, image
//! pools, text lists, style and imported symbols (app-shell §1).

use std::collections::HashMap;

use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use visusys_assets::Icon;
use visusys_model::{PageId, UsageType};

use crate::app::AppState;
use crate::commands::Cmd;
use crate::icons;
use crate::shell::widgets::{self, label_widget, menu_item, menu_separator};
use crate::theme::{strong_font, ui_font};

/// Folder expansion state.
#[derive(Clone, Debug, Default)]
pub struct TreeState {
    /// Folder key → open.
    pub open: HashMap<&'static str, bool>,
}

enum Node {
    Folder(&'static str, String, bool),
    Page(PageId, String),
    Leaf(Icon, String, egui::Color32, String),
}

/// The tree panel body.
#[allow(clippy::too_many_lines)]
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let Some(p) = state.project.as_ref() else {
        widgets::empty_state(ui, &pal, rect, Icon::Folder, "No project open.", None);
        return;
    };
    let is_open = |k: &'static str, def: bool| *state.tree.open.get(k).unwrap_or(&def);
    let mut rows: Vec<(usize, Node)> = Vec::new();
    rows.push((
        0,
        Node::Folder("root", p.file_label(), is_open("root", true)),
    ));
    if is_open("root", true) {
        let vis: Vec<(PageId, String)> = p
            .doc
            .pages()
            .iter()
            .filter(|pg| {
                pg.usage_type() == UsageType::Visualization
                    || matches!(pg.usage_type(), UsageType::Other(_))
            })
            .map(|pg| (pg.id(), pg.name().to_string()))
            .collect();
        let dlg: Vec<(PageId, String)> = p
            .doc
            .pages()
            .iter()
            .filter(|pg| {
                matches!(
                    pg.usage_type(),
                    UsageType::Dialog | UsageType::NumpadKeypad | UsageType::Login
                )
            })
            .map(|pg| (pg.id(), pg.name().to_string()))
            .collect();
        rows.push((
            1,
            Node::Folder("visus", "Visualizations".into(), is_open("visus", true)),
        ));
        if is_open("visus", true) {
            for (id, n) in vis {
                rows.push((2, Node::Page(id, n)));
            }
            if !dlg.is_empty() {
                rows.push((
                    2,
                    Node::Folder("dialogs", "Dialogs".into(), is_open("dialogs", true)),
                ));
                if is_open("dialogs", true) {
                    for (id, n) in dlg {
                        rows.push((3, Node::Page(id, n)));
                    }
                }
            }
        }
        rows.push((
            1,
            Node::Folder("images", "Image pool".into(), is_open("images", false)),
        ));
        if is_open("images", false) {
            for i in &p.doc.settings.image_pools {
                rows.push((
                    2,
                    Node::Leaf(
                        Icon::Folder,
                        i.clone(),
                        pal.text2,
                        "Image pool referenced by the project".into(),
                    ),
                ));
            }
            if p.doc.settings.image_pools.is_empty() {
                rows.push((
                    2,
                    Node::Leaf(
                        Icon::Info,
                        "(none referenced)".into(),
                        pal.text3,
                        "Image pools stay in CODESYS; VisuSYS keeps the references.".into(),
                    ),
                ));
            }
        }
        rows.push((
            1,
            Node::Folder("texts", "Text lists".into(), is_open("texts", false)),
        ));
        if is_open("texts", false) {
            for t in &p.doc.settings.text_lists {
                rows.push((
                    2,
                    Node::Leaf(
                        Icon::Folder,
                        t.clone(),
                        pal.text2,
                        "Text list referenced by the project".into(),
                    ),
                ));
            }
            if p.doc.settings.text_lists.is_empty() {
                rows.push((
                    2,
                    Node::Leaf(
                        Icon::Info,
                        "(none referenced)".into(),
                        pal.text3,
                        "Text lists stay in CODESYS; VisuSYS keeps the references.".into(),
                    ),
                ));
            }
        }
        let style = p
            .doc
            .settings
            .style
            .clone()
            .unwrap_or_else(|| "Flat style".into());
        rows.push((
            1,
            Node::Leaf(
                Icon::StyleToken,
                format!("Style: {style}"),
                pal.style_token,
                "Visualization style used for named colours and fonts".into(),
            ),
        ));
        let sym = match (&p.symbols, &p.doc.settings.symbols_source) {
            (Some(path), _) => format!(
                "Symbols: {}",
                path.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
            (None, Some(s)) => format!("Symbols: {s}"),
            (None, None) => "Symbols: not imported".into(),
        };
        rows.push((
            1,
            Node::Leaf(
                Icon::Variables,
                sym,
                pal.binding,
                "PLC variables for binding (import arrives with stage 2)".into(),
            ),
        ));
    }
    let active = p.active;
    let mut open_page: Option<PageId> = None;
    let mut toggle: Option<&'static str> = None;
    let mut ctx_page: Option<PageId> = None;
    let mut add_page = false;
    let row_h = 20.0;
    egui::ScrollArea::vertical()
        .id_salt("project-tree")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            ui.add_space(4.0);
            for (k, (lvl, node)) in rows.iter().enumerate() {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let ix = r.left() + 6.0 + *lvl as f32 * 16.0;
                let pnt = ui.painter();
                let selected = matches!(node, Node::Page(id, _) if Some(*id) == active);
                if selected {
                    pnt.rect_filled(r, 0.0, pal.accent_subtle);
                } else if resp.hovered() {
                    pnt.rect_filled(r, 0.0, pal.raised_hover);
                }
                let y = r.center().y;
                match node {
                    Node::Folder(key, name, open) => {
                        icons::paint(
                            pnt,
                            if *open {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            pos2(ix + 6.0, y),
                            12.0,
                            pal.text2,
                        );
                        icons::paint(pnt, Icon::Folder, pos2(ix + 22.0, y), 16.0, pal.text2);
                        pnt.with_clip_rect(r).text(
                            pos2(ix + 35.0, y),
                            Align2::LEFT_CENTER,
                            name,
                            ui_font(12.0),
                            pal.text,
                        );
                        label_widget(&resp, egui::Role::DisclosureTriangle, true, name);
                        if resp.clicked() {
                            toggle = Some(key);
                        }
                        if *key == "visus" {
                            resp.context_menu(|ui| {
                                if ui.button("Add Visualization…").clicked() {
                                    add_page = true;
                                    ui.close();
                                }
                            });
                        }
                    }
                    Node::Page(id, name) => {
                        icons::paint(pnt, Icon::Pages, pos2(ix + 22.0, y), 16.0, pal.accent);
                        pnt.with_clip_rect(r).text(
                            pos2(ix + 35.0, y),
                            Align2::LEFT_CENTER,
                            name,
                            if selected {
                                strong_font(12.0)
                            } else {
                                ui_font(12.0)
                            },
                            pal.text,
                        );
                        label_widget(&resp, egui::Role::Button, true, &format!("Page {name}"));
                        if resp.clicked() || resp.double_clicked() || resp.secondary_clicked() {
                            open_page = Some(*id);
                        }
                        if resp.secondary_clicked() {
                            ctx_page = Some(*id);
                        }
                        resp.context_menu(|ui| {
                            let pal = state.pal.clone();
                            for c in [Cmd::RenamePage, Cmd::DuplicatePage, Cmd::DeletePage] {
                                menu_item(ui, state, c, None);
                            }
                            menu_separator(ui, &pal);
                            menu_item(ui, state, Cmd::MovePageUp, None);
                            menu_item(ui, state, Cmd::MovePageDown, None);
                            menu_separator(ui, &pal);
                            menu_item(ui, state, Cmd::ExportForCodesys, None);
                            menu_item(ui, state, Cmd::PageProperties, None);
                            menu_separator(ui, &pal);
                            menu_item(ui, state, Cmd::AddPage, None);
                        });
                    }
                    Node::Leaf(icon, name, col, tip) => {
                        icons::paint(pnt, *icon, pos2(ix + 22.0, y), 16.0, *col);
                        pnt.with_clip_rect(r).text(
                            pos2(ix + 35.0, y),
                            Align2::LEFT_CENTER,
                            name,
                            ui_font(12.0),
                            pal.text,
                        );
                        label_widget(&resp, egui::Role::Label, true, name);
                        resp.on_hover_text(tip.as_str());
                    }
                }
                let _ = k;
            }
        });
    if let Some(k) = toggle {
        let cur = *state
            .tree
            .open
            .get(k)
            .unwrap_or(&!matches!(k, "images" | "texts"));
        state.tree.open.insert(k, !cur);
    }
    if let Some(id) = open_page.or(ctx_page) {
        state.open_page(id);
    }
    if add_page {
        state.pending.push(Cmd::AddPage);
    }
    // F2 renames the active page when the tree has the pointer
    if ui.rect_contains_pointer(rect)
        && ui.input(|i| i.key_pressed(egui::Key::F2))
        && !crate::app::text_input_focused(ui.ctx())
    {
        state.pending.push(Cmd::RenamePage);
    }
    let _ = Rect::NOTHING;
}
