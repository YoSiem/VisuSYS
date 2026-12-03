//! Pack into Grid and Tidy Up dialogs, responsive anchors and
//! File > Send Page to CODESYS.

use egui::{RichText, vec2};
use visusys_edit::arrange::{self, FillOrder, GridPack};
use visusys_edit::responsive::{self, Anchor, HAnchor, VAnchor};
use visusys_edit::{EditError, EditResult, Plan};
use visusys_model::{Document, ElemId, PageId};

use crate::app::AppState;
use crate::commands::Cmd;
use crate::messages::{Message, Severity, Source, ToastKind};
use crate::shell::widgets::label_widget;

/// Which dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrangeKind {
    /// Pack into grid.
    PackGrid,
    /// Tidy up.
    Tidy,
}

/// Dialog state.
#[derive(Default)]
pub struct ArrangeWindows {
    /// Open dialog.
    pub open: Option<ArrangeKind>,
    /// Pack grid parameters.
    pub rows: u32,
    /// Columns.
    pub cols: u32,
    /// Gap X.
    pub gap_x: i32,
    /// Gap Y.
    pub gap_y: i32,
    /// Fill column by column.
    pub column_major: bool,
    /// Tidy grid.
    pub grid: i32,
    /// Tidy also snaps sizes.
    pub sizes: bool,
}

/// Opens a dialog.
pub fn open(state: &mut AppState, kind: ArrangeKind) {
    let n = state.selection().len().max(1) as u32;
    let a = &mut state.tools.arrange;
    if kind == ArrangeKind::PackGrid {
        let cols = (f64::from(n).sqrt().ceil() as u32).max(1);
        a.cols = cols;
        a.rows = n.div_ceil(cols);
        if a.gap_x == 0 && a.gap_y == 0 {
            a.gap_x = 8;
            a.gap_y = 8;
        }
    } else if a.grid <= 0 {
        a.grid = i32::try_from(state.settings.grid_size.max(1)).unwrap_or(10);
    }
    a.open = Some(kind);
}

fn plan(state: &AppState, kind: ArrangeKind) -> EditResult<Plan> {
    let p = state
        .project
        .as_ref()
        .ok_or_else(|| EditError::invalid("no project"))?;
    let (page, ids) = p
        .active_selection()
        .ok_or_else(|| EditError::noop("nothing selected"))?;
    let a = &state.tools.arrange;
    match kind {
        ArrangeKind::PackGrid => arrange::pack_grid(
            &p.doc,
            page,
            &ids,
            GridPack {
                rows: a.rows,
                cols: a.cols,
                gap_x: a.gap_x,
                gap_y: a.gap_y,
                order: if a.column_major {
                    FillOrder::ColumnMajor
                } else {
                    FillOrder::RowMajor
                },
                origin: None,
            },
        ),
        ArrangeKind::Tidy => arrange::tidy(&p.doc, page, &ids, a.grid, a.sizes),
    }
}

/// Shows the dialogs.
pub fn show(state: &mut AppState, ctx: &egui::Context) {
    let Some(kind) = state.tools.arrange.open else {
        return;
    };
    let pal = state.pal.clone();
    let preview = plan(state, kind);
    let mut close = false;
    let mut apply = false;
    let title = match kind {
        ArrangeKind::PackGrid => "Pack into Grid",
        ArrangeKind::Tidy => "Tidy Up",
    };
    let n = state.selection().len();
    egui::Window::new(title)
        .id(egui::Id::unique(("arrange", title)))
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(320.0, 0.0))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -80.0))
        .show(ctx, |ui| {
            let a = &mut state.tools.arrange;
            egui::Grid::new("arrange-grid")
                .num_columns(2)
                .spacing(vec2(10.0, 6.0))
                .show(ui, |ui| match kind {
                    ArrangeKind::PackGrid => {
                        ui.label("Rows:");
                        ui.add(egui::DragValue::new(&mut a.rows).range(1..=200));
                        ui.end_row();
                        ui.label("Columns:");
                        ui.add(egui::DragValue::new(&mut a.cols).range(1..=200));
                        ui.end_row();
                        ui.label("Gap X / Y:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut a.gap_x)
                                    .range(-200..=500)
                                    .suffix(" px"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut a.gap_y)
                                    .range(-200..=500)
                                    .suffix(" px"),
                            );
                        });
                        ui.end_row();
                        ui.label("Fill:");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut a.column_major, false, "Row by row");
                            ui.radio_value(&mut a.column_major, true, "Column by column");
                        });
                        ui.end_row();
                    }
                    ArrangeKind::Tidy => {
                        ui.label("Grid:");
                        ui.add(
                            egui::DragValue::new(&mut a.grid)
                                .range(1..=200)
                                .suffix(" px"),
                        );
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut a.sizes, "Also snap widths and heights");
                        ui.end_row();
                    }
                });
            ui.separator();
            let (text, col, ok) = match &preview {
                Ok(p) => (p.summary().describe(), pal.text, true),
                Err(e) => (crate::exec::edit_reason(e), pal.error, false),
            };
            ui.label(
                RichText::new(format!("{n} element(s): {text}"))
                    .color(col)
                    .size(12.0),
            );
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    let b = ui
                        .add_enabled(ok, egui::Button::new("Apply"))
                        .on_disabled_hover_text(text.clone());
                    label_widget(&b, egui::Role::Button, ok, &format!("{title}: Apply"));
                    if b.clicked() {
                        apply = true;
                    }
                });
            });
        });
    if apply {
        if state.apply_plan(preview, false).is_some() {
            state.tools.arrange.open = None;
        }
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.tools.arrange.open = None;
    }
}

/// The anchor plan for an anchor command (combines with the anchor the
/// first element already has).
pub fn anchor_plan(doc: &Document, page: PageId, ids: &[ElemId], cmd: Cmd) -> EditResult<Plan> {
    if ids.is_empty() {
        return Err(EditError::noop("nothing selected"));
    }
    if cmd == Cmd::ClearAnchors {
        return responsive::clear_anchors(doc, page, ids);
    }
    let cur = doc
        .page(page)
        .and_then(|p| p.element(ids[0]))
        .and_then(responsive::detect)
        .unwrap_or_default();
    let a = match cmd {
        Cmd::AnchorRight => Anchor {
            h: HAnchor::Right,
            ..cur
        },
        Cmd::AnchorBottom => Anchor {
            v: VAnchor::Bottom,
            ..cur
        },
        Cmd::AnchorStretchH => Anchor {
            h: HAnchor::Stretch,
            ..cur
        },
        Cmd::AnchorStretchV => Anchor {
            v: VAnchor::Stretch,
            ..cur
        },
        Cmd::AnchorCenter => Anchor {
            h: HAnchor::Center,
            v: VAnchor::Center,
        },
        _ => return Err(EditError::invalid("not an anchor command")),
    };
    if a == cur {
        return Err(EditError::noop("the element already has this anchor"));
    }
    responsive::set_anchor(doc, page, ids, a)
}

/// Readable anchor description (properties grid).
pub fn describe_anchor(a: Anchor) -> String {
    let h = match a.h {
        HAnchor::Left => "left",
        HAnchor::Right => "right",
        HAnchor::Center => "centre",
        HAnchor::Stretch => "stretch horizontally",
    };
    let v = match a.v {
        VAnchor::Top => "top",
        VAnchor::Bottom => "bottom",
        VAnchor::Center => "centre",
        VAnchor::Stretch => "stretch vertically",
    };
    format!("Anchored {h}, {v} (Container.* expressions)")
}

/// The outbox the CODESYS "Import page from VisuSYS" command reads
/// (a private folder in tests).
pub fn outbox(state: &AppState) -> Option<std::path::PathBuf> {
    if state.paths.persist {
        crate::docio::outbox_dir()
    } else {
        Some(state.paths.data.join("outbox"))
    }
}

/// File > Send Page to CODESYS: writes the active page as a native export
/// into the outbox and tells the user what to click in CODESYS.
pub fn send_page_to_codesys(state: &mut AppState) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    let Some(pid) = p.active else {
        return;
    };
    let Some(name) = p.doc.page(pid).map(|pg| pg.name().to_string()) else {
        return;
    };
    let Some(dir) = outbox(state) else {
        state.error(Source::Import, "The VisuSYS outbox folder is not available");
        return;
    };
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("{safe}.export"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        state.error(
            Source::Import,
            format!("Cannot create {}: {e}", dir.display()),
        );
        return;
    }
    match crate::docio::export(&p.doc, &[pid], &path) {
        Ok(bytes) => {
            state.messages.push(
                Message::new(
                    Severity::Info,
                    Source::Import,
                    format!(
                        "Page {name} sent to CODESYS ({bytes} bytes): {}",
                        path.display()
                    ),
                )
                .on_page(pid, &name),
            );
            state.toast(
                ToastKind::Success,
                format!("Page {name} is ready for CODESYS"),
                "In CODESYS, click VisuSYS > Import Page from VisuSYS: the page is added as a new visualization.",
                None,
            );
            state.status = format!("Sent {name} to the CODESYS outbox");
        }
        Err(e) => state.error(Source::Import, e),
    }
}
