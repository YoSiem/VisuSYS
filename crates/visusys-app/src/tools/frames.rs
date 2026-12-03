//! Frame Selection (like CODESYS *Frame selection*): pick the referenced
//! visualizations of a Frame / Tab control, order them, assign their
//! interface parameters with autocomplete and update the parameters from
//! the current interfaces. OK writes all references as one undo step.

use egui::{Color32, RichText, vec2};
use visusys_model::frames::{self, FrameParameter, FrameReference, ParamScope};
use visusys_model::{ElemId, PageId};

use crate::app::AppState;
use crate::shell::widgets::label_widget;
use crate::theme::mono_font;

/// Dialog state.
pub struct FrameDialog {
    /// Page of the element.
    pub page: PageId,
    /// The frame / tab element.
    pub element: ElemId,
    /// Edited references.
    pub refs: Vec<FrameReference>,
    /// Selected reference (parameter grid).
    pub selected: Option<usize>,
    /// Available list filter.
    pub filter: String,
    /// Selected available visualization.
    pub pick: Option<String>,
}

/// Opens the dialog for the selected frame.
pub fn open(state: &mut AppState) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    let Some((page, sel)) = p.active_selection() else {
        return;
    };
    let Some(&id) = sel.first() else {
        return;
    };
    let Some(e) = p.doc.page(page).and_then(|pg| pg.element(id)) else {
        return;
    };
    if !frames::has_references(e) {
        state.status = "Select a Frame or Tab control element".into();
        return;
    }
    let refs = frames::frame_references(e);
    state.tools.frames = Some(FrameDialog {
        page,
        element: id,
        selected: (!refs.is_empty()).then_some(0),
        refs,
        filter: String::new(),
        pick: None,
    });
}

/// Visualizations that can be referenced: the document's pages (with
/// interfaces) and the project visualizations known from the symbols.
fn available(state: &AppState, own: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    if let Some(p) = &state.project {
        for pg in p.doc.pages() {
            if pg.name() != own && pg.usage_type() != visusys_model::UsageType::Dialog {
                out.push((pg.name().to_string(), true));
            }
        }
    }
    if let Some(ix) = state.symbols.index() {
        for &r in ix.roots() {
            let e = ix.entry(r);
            if e.kind == visusys_symbols::SymbolKind::Visu
                && e.path != own
                && !out.iter().any(|(n, _)| *n == e.path)
            {
                out.push((e.path.clone(), false));
            }
        }
    }
    out.sort_by_key(|a| a.0.to_lowercase());
    out
}

fn interface_of(state: &AppState, name: &str) -> Option<Vec<FrameParameter>> {
    let p = state.project.as_ref()?;
    let pg = p.doc.page_by_name(name)?;
    Some(frames::interface_frame_parameters(pg.interface()))
}

/// Shows the dialog.
#[allow(clippy::too_many_lines)]
pub fn show(state: &mut AppState, ctx: &egui::Context) {
    let Some(mut d) = state.tools.frames.take() else {
        return;
    };
    let pal = state.pal.clone();
    let own = state
        .project
        .as_ref()
        .and_then(|p| p.doc.page(d.page))
        .map(|pg| pg.name().to_string())
        .unwrap_or_default();
    let avail = available(state, &own);
    let index = state.symbols.index();
    let mut keep = true;
    let mut ok = false;
    egui::Window::new("Frame Selection")
        .id(egui::Id::unique("frame-selection"))
        .collapsible(false)
        .resizable(false)
        .fixed_size(vec2(860.0, 460.0))
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // available visualizations
                ui.vertical(|ui| {
                    ui.set_width(250.0);
                    ui.label(RichText::new("Available visualizations").strong());
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut d.filter)
                            .hint_text("Filter")
                            .desired_width(240.0),
                    );
                    label_widget(&r, egui::Role::TextInput, true, "Filter visualizations");
                    egui::ScrollArea::vertical()
                        .id_salt("frame-avail")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            let q = d.filter.to_lowercase();
                            for (name, local) in avail.iter().filter(|(n, _)| n.to_lowercase().contains(&q)) {
                                let t = if *local {
                                    RichText::new(name)
                                } else {
                                    RichText::new(format!("{name}  (project)")).color(pal.text2)
                                };
                                let b = ui.selectable_label(d.pick.as_ref() == Some(name), t);
                                label_widget(&b, egui::Role::ListItem, true, &format!("Visualization {name}"));
                                if b.clicked() {
                                    d.pick = Some(name.clone());
                                }
                                if b.double_clicked() {
                                    add(state, &mut d, name);
                                }
                            }
                        });
                });
                // add / remove / order
                ui.vertical(|ui| {
                    ui.add_space(60.0);
                    let can_add = d.pick.is_some();
                    if ui
                        .add_enabled(can_add, egui::Button::new("Add  →"))
                        .on_disabled_hover_text("Pick a visualization on the left.")
                        .clicked()
                        && let Some(n) = d.pick.clone()
                    {
                        add(state, &mut d, &n);
                    }
                    let has = d.selected.is_some();
                    if ui
                        .add_enabled(has, egui::Button::new("←  Remove"))
                        .on_disabled_hover_text("Select a reference on the right.")
                        .clicked()
                        && let Some(i) = d.selected
                    {
                        d.refs.remove(i);
                        d.selected = (!d.refs.is_empty()).then(|| i.min(d.refs.len() - 1));
                    }
                    ui.add_space(12.0);
                    let up = d.selected.is_some_and(|i| i > 0);
                    if ui
                        .add_enabled(up, egui::Button::new("Move Up"))
                        .on_disabled_hover_text("Already first.")
                        .clicked()
                        && let Some(i) = d.selected
                    {
                        d.refs.swap(i, i - 1);
                        d.selected = Some(i - 1);
                    }
                    let down = d.selected.is_some_and(|i| i + 1 < d.refs.len());
                    if ui
                        .add_enabled(down, egui::Button::new("Move Down"))
                        .on_disabled_hover_text("Already last.")
                        .clicked()
                        && let Some(i) = d.selected
                    {
                        d.refs.swap(i, i + 1);
                        d.selected = Some(i + 1);
                    }
                });
                // selected references + parameters
                ui.vertical(|ui| {
                    ui.set_width(520.0);
                    ui.label(RichText::new("Selected visualizations").strong());
                    egui::ScrollArea::vertical()
                        .id_salt("frame-refs")
                        .max_height(110.0)
                        .show(ui, |ui| {
                            for (i, r) in d.refs.iter().enumerate() {
                                let unknown = interface_of(state, &r.visu_name).is_none();
                                let t = format!(
                                    "{}. {}{}",
                                    i + 1,
                                    r.visu_name,
                                    if unknown { "  (interface not in this document)" } else { "" }
                                );
                                let b = ui.selectable_label(d.selected == Some(i), t);
                                label_widget(&b, egui::Role::ListItem, true, &format!("Reference {}", r.visu_name));
                                if b.clicked() {
                                    d.selected = Some(i);
                                }
                            }
                            if d.refs.is_empty() {
                                ui.label(RichText::new("No visualization referenced yet.").color(pal.text3));
                            }
                        });
                    ui.separator();
                    let sel = d.selected.filter(|&i| i < d.refs.len());
                    match sel {
                        None => {
                            ui.label(RichText::new("Select a reference to assign its parameters.").color(pal.text3));
                        }
                        Some(i) => {
                            let page_name = own.clone();
                            let r = &mut d.refs[i];
                            ui.label(RichText::new(format!("Parameters of {}", r.visu_name)).strong());
                            if r.parameters.is_empty() {
                                ui.label(RichText::new("This visualization has no interface parameters.").color(pal.text3));
                            }
                            egui::Grid::new(("frame-params", i))
                                .num_columns(3)
                                .striped(true)
                                .spacing(vec2(10.0, 4.0))
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Name").color(pal.text2));
                                    ui.label(RichText::new("Type").color(pal.text2));
                                    ui.label(RichText::new("Value").color(pal.text2));
                                    ui.end_row();
                                    for p in &mut r.parameters {
                                        ui.label(RichText::new(&p.name).font(mono_font(12.0)));
                                        let scope = match p.scope {
                                            ParamScope::VarInput => "VAR_INPUT",
                                            ParamScope::VarInOut => "VAR_IN_OUT",
                                            ParamScope::VarOutput => "VAR_OUTPUT",
                                        };
                                        ui.label(
                                            RichText::new(format!("{} · {scope}", p.iec_type))
                                                .font(mono_font(11.0))
                                                .color(pal.binding_text),
                                        );
                                        let (rect, _) = ui.allocate_exact_size(vec2(240.0, 20.0), egui::Sense::hover());
                                        ui.painter().rect_stroke(
                                            rect,
                                            2.0,
                                            egui::Stroke::new(1.0, pal.border),
                                            egui::StrokeKind::Inside,
                                        );
                                        let write = p.scope != ParamScope::VarInput;
                                        let tc = frames::type_class(&p.iec_type, p.scope);
                                        let filter = crate::symbols::filter_for(&tc);
                                        let mut text = p.value_expression.clone().unwrap_or_default();
                                        let validation = index
                                            .as_ref()
                                            .and_then(|ix| crate::symbols::validate(ix, &text, filter.clone(), write));
                                        let cctx = crate::symbols::completion_context(filter, write, Some(&page_name));
                                        let out = crate::expr_edit::expr_field(
                                            ui,
                                            &pal,
                                            index.as_deref(),
                                            egui::Id::unique(("frame-param", i, p.name.as_str())),
                                            rect,
                                            &mut text,
                                            &cctx,
                                            &format!("Parameter {}", p.name),
                                            validation.as_ref(),
                                        );
                                        let _ = out;
                                        let v = Some(text).filter(|s| !s.trim().is_empty());
                                        if v != p.value_expression {
                                            p.value_expression = v;
                                        }
                                        ui.end_row();
                                    }
                                });
                        }
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .button("Update Parameters")
                    .on_hover_text("Re-read the interfaces of the referenced pages; assigned values are kept by name.")
                    .clicked()
                {
                    d.refs = frames::refresh_parameters(&d.refs, &|n| interface_of(state, n));
                    state.status = "Frame parameters updated from the interfaces".into();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                    let b = ui.add(egui::Button::new(RichText::new("OK").color(Color32::WHITE)).fill(pal.accent));
                    label_widget(&b, egui::Role::Button, true, "Frame Selection: OK");
                    if b.clicked() {
                        ok = true;
                    }
                });
            });
        });
    if ok {
        if let Some(p) = state.project.as_mut() {
            let r = p
                .doc
                .set_frame_references(d.page, d.element, &d.refs)
                .map(|r| ((), r));
            state.apply_result(r, "Frame references");
        }
        return;
    }
    if keep && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.tools.frames = Some(d);
    }
}

fn add(state: &AppState, d: &mut FrameDialog, name: &str) {
    let params = interface_of(state, name).unwrap_or_default();
    d.refs.push(FrameReference {
        visu_name: name.to_string(),
        parameters: params,
    });
    d.selected = Some(d.refs.len() - 1);
}
