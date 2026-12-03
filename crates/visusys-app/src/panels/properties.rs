//! Properties: the classic CODESYS *Property | Value* grid, generated
//! entirely from `visusys_model::panel::PanelModel` (group tree, labels,
//! editor kinds, mixed state, defaults). No element-type-specific code.

use std::collections::HashMap;

use egui::{
    Align2, Color32, CornerRadius, Id, Popup, PopupCloseBehavior, Rect, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use visusys_assets::Icon;
use visusys_model::panel::{EditorKind, PanelModel, PanelRow, RowValue};
use visusys_model::{ColorValue, ElemId, FontValue, PageId, PropValue, UsageType, access};

use super::editors::{self, NumberInput};
use crate::app::AppState;
use crate::edit;
use crate::icons;
use crate::shell::widgets::{self, label_widget};
use crate::theme::{Pal, mono_font, strong_font, ui_font};

/// Filter of the toolbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PropFilter {
    /// All properties.
    #[default]
    All,
    /// Modified (not default).
    Modified,
    /// Bound to a variable (non-empty expression).
    Bound,
    /// Values taken from the style.
    FromStyle,
    /// Rows with errors (lint, stage 2).
    Errors,
}

impl PropFilter {
    const ALL: [PropFilter; 5] = [
        PropFilter::All,
        PropFilter::Modified,
        PropFilter::Bound,
        PropFilter::FromStyle,
        PropFilter::Errors,
    ];
    fn label(self) -> &'static str {
        match self {
            PropFilter::All => "All",
            PropFilter::Modified => "Modified",
            PropFilter::Bound => "Bound to variable",
            PropFilter::FromStyle => "From style",
            PropFilter::Errors => "Has errors",
        }
    }
}

/// Synthetic row ids (above the CRC id space used by real members is not
/// guaranteed, so a separate key type is used).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    /// A member row.
    Prop(u32),
    /// Element name.
    Name,
    /// Type of element.
    Type,
    /// Page name / size / usage / background.
    Page(&'static str),
    /// An input event.
    Event(String),
    /// A complex input (Tap / Toggle) variable.
    Complex(String),
}

/// (revision, page, selection, language, rows).
type RowsCache = (u64, PageId, Vec<ElemId>, String, Vec<PanelRow>);

struct Cache {
    rev: u64,
    page: PageId,
    sel: Vec<ElemId>,
    lang: String,
    model: PanelModel,
}

/// Property grid state.
#[derive(Default)]
pub struct PropsState {
    /// Toolbar filter.
    pub filter: PropFilter,
    /// Sort by name (else by category).
    pub sort_by_name: bool,
    /// Descending order.
    pub descending: bool,
    /// Search text.
    pub search: String,
    /// Group expansion per path.
    pub expanded: HashMap<String, bool>,
    /// Focused row (description area, Ctrl+Backspace).
    pub focused: Option<(RowKey, String)>,
    hovered: Option<(RowKey, String)>,
    /// Reset the focused row (command).
    pub reset_focused: bool,
    cache: Option<Cache>,
    rows_cache: Option<RowsCache>,
    buffers: HashMap<RowKey, String>,
    scrub: Option<(u32, f32, String)>,
    session: u64,
    /// Validation results per (text, filter, write) for the loaded index.
    vcache: HashMap<(String, String, bool), Option<(bool, String)>>,
    vcache_index: usize,
}

impl PropsState {
    /// The selection changed: drop edit buffers.
    pub fn on_selection_changed(&mut self) {
        self.buffers.clear();
        self.scrub = None;
        self.focused = None;
    }
    /// The document changed: the model cache follows the revision.
    pub fn on_document_changed(&mut self) {}

    fn next_key(&mut self) -> String {
        self.session += 1;
        format!("prop-session-{}", self.session)
    }

    /// The panel model for a selection (cached per revision).
    pub fn model(
        &mut self,
        state_doc: &visusys_model::Document,
        page: PageId,
        sel: &[ElemId],
        lang: &str,
    ) -> Option<&PanelModel> {
        let rev = state_doc.revision();
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|c| c.rev == rev && c.page == page && c.sel == sel && c.lang == lang);
        if !fresh {
            let model = PanelModel::build(state_doc, page, sel, lang).ok()?;
            self.cache = Some(Cache {
                rev,
                page,
                sel: sel.to_vec(),
                lang: lang.to_string(),
                model,
            });
        }
        self.cache.as_ref().map(|c| &c.model)
    }
}

/// Group paths open by default (as in the reference screenshot).
fn default_open(path: &str) -> bool {
    matches!(
        path,
        "Position"
            | "Colors"
            | "Colors/Normal state"
            | "Texts"
            | "Text variables"
            | "Input configuration"
    )
}

#[derive(Clone)]
enum FlatKind {
    Group { label: String, open: bool },
    Prop(PanelRow),
    Name(String),
    Type(String),
    Info(String),
    PageName(String),
    PageSize(i32, i32),
    PageUsage(UsageType),
    PageBg(Option<visusys_model::Background>),
    Event { name: String, summary: String },
    Complex { name: String, var: String },
}

#[derive(Clone)]
struct Flat {
    depth: usize,
    path: String,
    kind: FlatKind,
}

fn is_bound(r: &PanelRow) -> bool {
    matches!(&r.value, RowValue::Value(PropValue::Expression(s)) if !visusys_model::props::expression_is_empty(s))
}

fn from_style(r: &PanelRow) -> bool {
    matches!(
        &r.value,
        RowValue::Value(PropValue::Color(ColorValue::Named { .. }))
    ) || matches!(&r.value, RowValue::Value(PropValue::Font(f)) if f.style_name.is_some())
}

struct FlattenCtx<'a> {
    filter: PropFilter,
    search: String,
    advanced: bool,
    expanded: &'a HashMap<String, bool>,
    repo: &'a visusys_schema::Repository,
    type_name: String,
    descending: bool,
}

impl FlattenCtx<'_> {
    fn leaf_visible(&self, r: &PanelRow, path: &str) -> bool {
        let f = match self.filter {
            PropFilter::All => true,
            PropFilter::Modified => !r.is_default,
            PropFilter::Bound => is_bound(r),
            PropFilter::FromStyle => from_style(r),
            PropFilter::Errors => false,
        };
        let s = self.search.is_empty()
            || r.label.to_lowercase().contains(&self.search)
            || path.to_lowercase().contains(&self.search);
        let adv = self.advanced || !self.is_expert(r.id);
        f && s && adv
    }
    fn is_expert(&self, id: u32) -> bool {
        self.repo.resolve(&self.type_name, id).is_some_and(|r| {
            let c = &r.member.category;
            c.iter().any(|x| x == "Expert") && !c.iter().any(|x| x == "Standard" || x == "Simple")
        })
    }
    fn active(&self) -> bool {
        self.filter != PropFilter::All || !self.search.is_empty()
    }
    fn walk(&self, rows: &[PanelRow], depth: usize, prefix: &str, out: &mut Vec<Flat>) -> bool {
        let mut any = false;
        let order: Vec<&PanelRow> = if self.descending {
            rows.iter().rev().collect()
        } else {
            rows.iter().collect()
        };
        for r in order {
            let path = if prefix.is_empty() {
                r.label.clone()
            } else {
                format!("{prefix}/{}", r.label)
            };
            if r.editor == EditorKind::Group
                || !r.children.is_empty() && r.editor == EditorKind::Raw
            {
                let open =
                    self.active() || *self.expanded.get(&path).unwrap_or(&default_open(&path));
                let mut sub = Vec::new();
                let vis = self.walk(&r.children, depth + 1, &path, &mut sub);
                if vis || !self.active() && !r.children.is_empty() {
                    out.push(Flat {
                        depth,
                        path: path.clone(),
                        kind: FlatKind::Group {
                            label: r.label.clone(),
                            open,
                        },
                    });
                    if open {
                        out.extend(sub);
                    }
                    any = true;
                }
            } else if self.leaf_visible(r, &path) {
                out.push(Flat {
                    depth,
                    path,
                    kind: FlatKind::Prop(r.clone()),
                });
                any = true;
            }
        }
        any
    }
    fn leaves(&self, rows: &[PanelRow], prefix: &str, out: &mut Vec<Flat>) {
        for r in rows {
            let path = if prefix.is_empty() {
                r.label.clone()
            } else {
                format!("{prefix}/{}", r.label)
            };
            if r.children.is_empty() && r.editor != EditorKind::Group {
                if self.leaf_visible(r, &path) {
                    out.push(Flat {
                        depth: 0,
                        path,
                        kind: FlatKind::Prop(r.clone()),
                    });
                }
            } else {
                self.leaves(&r.children, &path, out);
            }
        }
    }
}

/// Builds the flat row list for the current selection.
#[allow(clippy::too_many_lines)]
fn build_rows(state: &mut AppState) -> (Vec<Flat>, Option<(PageId, Vec<ElemId>)>) {
    let Some((page, sel)) = state
        .project
        .as_ref()
        .and_then(crate::project::Project::active_selection)
    else {
        return (Vec::new(), None);
    };
    let lang = state.settings.property_language.clone();
    let mut out = Vec::new();
    let doc = &state.project.as_ref().expect("checked").doc;
    let Some(pg) = doc.page(page) else {
        return (Vec::new(), None);
    };
    if sel.is_empty() {
        out.push(Flat {
            depth: 0,
            path: String::new(),
            kind: FlatKind::Info("No element selected".into()),
        });
        out.push(Flat {
            depth: 0,
            path: "Visualization".into(),
            kind: FlatKind::Group {
                label: "Visualization".into(),
                open: true,
            },
        });
        out.push(Flat {
            depth: 1,
            path: "Name".into(),
            kind: FlatKind::PageName(pg.name().to_string()),
        });
        let (w, h) = pg.size().unwrap_or((0, 0));
        out.push(Flat {
            depth: 1,
            path: "Size".into(),
            kind: FlatKind::PageSize(w, h),
        });
        out.push(Flat {
            depth: 1,
            path: "Usage".into(),
            kind: FlatKind::PageUsage(pg.usage_type()),
        });
        out.push(Flat {
            depth: 1,
            path: "Background".into(),
            kind: FlatKind::PageBg(pg.background()),
        });
        return (out, Some((page, sel)));
    }
    let first = pg
        .element(sel[0])
        .map(|e| e.type_name().to_string())
        .unwrap_or_default();
    let name = if sel.len() == 1 {
        pg.element(sel[0])
            .map(|e| e.identifier().to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let types: Vec<String> = sel
        .iter()
        .filter_map(|&i| pg.element(i))
        .map(|e| {
            visusys_model::TemplateStore::builtin()
                .find(
                    e.type_name(),
                    visusys_model::props::variant_of(e).as_deref(),
                )
                .map(crate::panels::toolbox::label_of)
                .unwrap_or_else(|| e.element_name().to_string())
        })
        .collect();
    let type_text = if types.iter().all(|t| *t == types[0]) {
        types[0].clone()
    } else {
        "(mixed)".into()
    };
    // input configuration (single selection)
    let mut input_rows = Vec::new();
    if sel.len() == 1
        && let Some(e) = pg.element(sel[0])
        && let Some(t) = state.schema.repository.element(e.type_name())
    {
        let configured = access::input_actions(e);
        for ev in &t.events {
            let summary = configured
                .iter()
                .find(|c| c.event == ev.name)
                .map(|c| crate::dialogs::actions_summary(&c.actions))
                .unwrap_or_default();
            input_rows.push(FlatKind::Event {
                name: ev.name.clone(),
                summary,
            });
        }
        let ci = access::complex_inputs(e);
        for name in ["Tap", "Toggle"] {
            let ok = if name == "Tap" {
                t.supports_tap()
            } else {
                t.supports_toggle()
            };
            if ok {
                let var = ci
                    .iter()
                    .find(|c| c.name == name)
                    .map(|c| c.variable.clone())
                    .unwrap_or_default();
                input_rows.push(FlatKind::Complex {
                    name: name.into(),
                    var,
                });
            }
        }
    }
    let flt = FlattenCtx {
        filter: state.props.filter,
        search: state.props.search.trim().to_lowercase(),
        advanced: state.settings.properties_advanced,
        expanded: &state.props.expanded,
        repo: &state.schema.repository,
        type_name: first,
        descending: state.props.descending,
    };
    let filter_active = flt.active();
    let mut rows_out = Vec::new();
    let sort_name = state.props.sort_by_name;
    let descending = state.props.descending;
    let rev = doc.revision();
    let cached = state
        .props
        .rows_cache
        .as_ref()
        .filter(|c| c.0 == rev && c.1 == page && c.2 == sel && c.3 == lang)
        .map(|c| c.4.clone());
    let model_rows = match cached {
        Some(r) => r,
        None => {
            let rows = PanelModel::build(doc, page, &sel, &lang)
                .map(|m| m.rows)
                .unwrap_or_default();
            state.props.rows_cache = Some((rev, page, sel.clone(), lang.clone(), rows.clone()));
            rows
        }
    };
    if sort_name {
        flt.leaves(&model_rows, "", &mut rows_out);
        rows_out.sort_by(|a, b| {
            let la = match &a.kind {
                FlatKind::Prop(r) => r.label.to_lowercase(),
                _ => String::new(),
            };
            let lb = match &b.kind {
                FlatKind::Prop(r) => r.label.to_lowercase(),
                _ => String::new(),
            };
            if descending { lb.cmp(&la) } else { la.cmp(&lb) }
        });
    } else {
        flt.walk(&model_rows, 0, "", &mut rows_out);
    }
    let show_meta = !filter_active
        || "element name type of element".contains(&state.props.search.trim().to_lowercase())
            && state.props.filter == PropFilter::All;
    if show_meta {
        out.push(Flat {
            depth: 0,
            path: "Element name".into(),
            kind: FlatKind::Name(name),
        });
        out.push(Flat {
            depth: 0,
            path: "Type of element".into(),
            kind: FlatKind::Type(type_text),
        });
        // responsive anchors (Container.* movement expressions)
        if let Some(a) = sel
            .first()
            .filter(|_| sel.len() == 1)
            .and_then(|&id| pg.element(id))
            .and_then(visusys_edit::responsive::detect)
            .filter(|a| *a != visusys_edit::responsive::Anchor::default())
        {
            out.push(Flat {
                depth: 0,
                path: "Anchors".into(),
                kind: FlatKind::Info(crate::tools::arrange::describe_anchor(a)),
            });
        }
    }
    out.extend(rows_out);
    let q = state.props.search.trim().to_lowercase();
    if !q.is_empty() {
        input_rows.retain(|k| match k {
            FlatKind::Event { name, .. } => name.to_lowercase().contains(&q),
            FlatKind::Complex { name, .. } => {
                format!("{name} variable").to_lowercase().contains(&q)
            }
            _ => false,
        });
    }
    if !input_rows.is_empty()
        && (state.props.filter == PropFilter::All || state.props.filter == PropFilter::Bound)
    {
        let path = "Input configuration".to_string();
        let open = *state
            .props
            .expanded
            .get(&path)
            .unwrap_or(&default_open(&path));
        out.push(Flat {
            depth: 0,
            path: path.clone(),
            kind: FlatKind::Group {
                label: "Input configuration".into(),
                open,
            },
        });
        if open {
            for k in input_rows {
                let p = match &k {
                    FlatKind::Event { name, .. } | FlatKind::Complex { name, .. } => {
                        format!("{path}/{name}")
                    }
                    _ => path.clone(),
                };
                out.push(Flat {
                    depth: 1,
                    path: p,
                    kind: k,
                });
            }
        }
    }
    (out, Some((page, sel)))
}

/// The rows the grid shows for a selection (`PanelModel`).
pub fn model_rows(
    doc: &visusys_model::Document,
    page: PageId,
    sel: &[ElemId],
    lang: &str,
) -> Vec<PanelRow> {
    PanelModel::build(doc, page, sel, lang)
        .map(|m| m.rows)
        .unwrap_or_default()
}

/// The panel body.
#[allow(clippy::too_many_lines)]
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let mut y = rect.top();
    // ---- toolbar: Filter / Sort by / Sort order / Advanced
    let tb = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 24.0));
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tb.shrink2(vec2(4.0, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar.spacing_mut().item_spacing = vec2(4.0, 0.0);
    let r = widgets::dropdown_button(&mut bar, &pal, "Filter", Some(Icon::Filter), "Filter");
    Popup::menu(&r).show(|ui| {
        for f in PropFilter::ALL {
            if ui
                .add(egui::Button::selectable(state.props.filter == f, f.label()))
                .clicked()
            {
                state.props.filter = f;
                ui.close();
            }
        }
    });
    let r = widgets::dropdown_button(&mut bar, &pal, "Sort by", Some(Icon::Expand), "Sort by");
    Popup::menu(&r).show(|ui| {
        for (v, l) in [(false, "Category"), (true, "Name")] {
            if ui
                .add(egui::Button::selectable(state.props.sort_by_name == v, l))
                .clicked()
            {
                state.props.sort_by_name = v;
                ui.close();
            }
        }
    });
    let r = widgets::dropdown_button(
        &mut bar,
        &pal,
        "Sort order",
        Some(Icon::Collapse),
        "Sort order",
    );
    Popup::menu(&r).show(|ui| {
        for (v, l) in [(false, "Ascending"), (true, "Descending")] {
            if ui
                .add(egui::Button::selectable(state.props.descending == v, l))
                .clicked()
            {
                state.props.descending = v;
                ui.close();
            }
        }
    });
    let mut adv = state.settings.properties_advanced;
    if checkbox(&mut bar, &pal, &mut adv, "Advanced") {
        state.settings.properties_advanced = adv;
        state.paths.save_settings(&state.settings);
    }
    y += 24.0;
    // ---- search
    let sr = Rect::from_min_size(
        pos2(rect.left() + 6.0, y + 2.0),
        vec2(rect.width() - 12.0, 20.0),
    );
    let mut q = state.props.search.clone();
    widgets::search_field(ui, &pal, sr, &mut q, "Search properties", "props-search");
    state.props.search = q;
    y += 26.0;
    // ---- header
    let lw = state
        .settings
        .property_label_width
        .clamp(96.0, (rect.width() - 80.0).max(96.0));
    let hr = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 22.0));
    let p = ui.painter();
    p.rect_filled(hr, 0.0, pal.chrome);
    p.hline(
        hr.x_range(),
        hr.bottom() - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    p.text(
        pos2(hr.left() + 8.0, hr.center().y),
        Align2::LEFT_CENTER,
        "Property",
        strong_font(12.0),
        pal.text2,
    );
    p.text(
        pos2(hr.left() + lw + 6.0, hr.center().y),
        Align2::LEFT_CENTER,
        "Value",
        strong_font(12.0),
        pal.text2,
    );
    let div = Rect::from_center_size(pos2(hr.left() + lw, hr.center().y), vec2(6.0, 22.0));
    let dresp = ui.interact(div, ui.scope_id().with("prop-divider"), Sense::drag());
    p.vline(
        hr.left() + lw,
        hr.y_range(),
        Stroke::new(1.0, pal.border_subtle),
    );
    if dresp.hovered() || dresp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if dresp.dragged() {
        state.settings.property_label_width =
            (lw + dresp.drag_delta().x).clamp(96.0, rect.width() - 80.0);
    }
    if dresp.drag_stopped() {
        state.paths.save_settings(&state.settings);
    }
    y += 22.0;
    // ---- rows
    let desc_h = 44.0;
    let rows_rect = Rect::from_min_max(
        pos2(rect.left(), y),
        pos2(rect.right(), rect.bottom() - desc_h),
    );
    let (rows, target) = build_rows(state);
    if let (Some((page, sel)), true) = (target.clone(), state.props.reset_focused) {
        state.props.reset_focused = false;
        if let Some((RowKey::Prop(id), label)) = state.props.focused.clone() {
            reset_row(state, page, &sel, id, &label);
        }
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rows_rect)
            .id_salt("prop-rows"),
    );
    child.set_clip_rect(rows_rect.intersect(ui.clip_rect()));
    match target {
        None => {
            widgets::empty_state(
                &mut child,
                &pal,
                rows_rect,
                Icon::Properties,
                "Open a visualization to see its properties.",
                None,
            );
        }
        Some((page, sel)) => {
            state.props.hovered = None;
            egui::ScrollArea::vertical()
                .id_salt("prop-scroll")
                .auto_shrink([false, false])
                .show_rows(&mut child, 22.0, rows.len(), |ui, range| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for i in range {
                        row_ui(state, ui, &rows[i], page, &sel, lw);
                    }
                });
        }
    }
    // ---- description area
    let dr = Rect::from_min_max(pos2(rect.left(), rect.bottom() - desc_h), rect.max);
    let p = ui.painter();
    p.rect_filled(dr, 0.0, pal.chrome);
    p.hline(dr.x_range(), dr.top() + 0.5, Stroke::new(1.0, pal.border));
    let shown = state
        .props
        .focused
        .clone()
        .or_else(|| state.props.hovered.clone());
    if let Some((key, label)) = shown {
        let text = describe(state, &key);
        let pc = p.with_clip_rect(dr.shrink(2.0));
        pc.text(
            pos2(dr.left() + 8.0, dr.top() + 13.0),
            Align2::LEFT_CENTER,
            &label,
            strong_font(12.0),
            pal.text,
        );
        pc.text(
            pos2(dr.left() + 8.0, dr.top() + 31.0),
            Align2::LEFT_CENTER,
            &text,
            ui_font(11.0),
            pal.text2,
        );
    }
}

fn describe(state: &AppState, key: &RowKey) -> String {
    match key {
        RowKey::Name => "Instance name of the element (IEC identifier, unique on the page).".into(),
        RowKey::Type => "Toolbox element the selection was created from.".into(),
        RowKey::Page(w) => format!("Visualization {w}. Also editable in Project > Properties…"),
        RowKey::Event(e) => format!("Input actions run on {e}. Click to configure."),
        RowKey::Complex(n) => format!("{n}: the variable written by the {n} input (Boolean)."),
        RowKey::Prop(id) => {
            let Some((page, sel)) = state
                .project
                .as_ref()
                .and_then(crate::project::Project::active_selection)
            else {
                return String::new();
            };
            let ty = state
                .project
                .as_ref()
                .and_then(|p| p.doc.page(page))
                .and_then(|pg| pg.element(*sel.first()?))
                .map(|e| e.type_name().to_string())
                .unwrap_or_default();
            let repo = &state.schema.repository;
            let lang = &state.settings.property_language;
            let mut t = repo
                .resolve(&ty, *id)
                .and_then(|r| {
                    repo.description(r.member, lang)
                        .or_else(|| repo.description(r.member, "en"))
                })
                .map(str::to_string)
                .unwrap_or_else(|| {
                    repo.resolve(&ty, *id)
                        .map(|r| format!("Member {} ({})", r.path, r.member.iec_type))
                        .unwrap_or_default()
                });
            if t.is_empty() {
                t = "No description in the element descriptor.".into();
            }
            t
        }
    }
}

fn checkbox(ui: &mut Ui, pal: &Pal, v: &mut bool, label: &str) -> bool {
    let tw = widgets::text_width(ui, label, 12.0, false);
    let (r, resp) = ui.allocate_exact_size(vec2(18.0 + tw, 20.0), Sense::click());
    let b = Rect::from_min_size(pos2(r.left(), r.center().y - 6.5), vec2(13.0, 13.0));
    let p = ui.painter();
    if *v {
        p.rect_filled(b, CornerRadius::same(2), pal.accent);
        icons::paint(p, Icon::Check, b.center(), 10.0, pal.text_on_accent);
    } else {
        p.rect(
            b,
            CornerRadius::same(2),
            pal.raised,
            Stroke::new(1.0, pal.border_strong),
            StrokeKind::Inside,
        );
    }
    p.text(
        pos2(b.right() + 5.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        ui_font(12.0),
        pal.text,
    );
    label_widget(&resp, egui::Role::CheckBox, true, label);
    if resp.clicked() {
        *v = !*v;
        return true;
    }
    false
}

fn reset_row(state: &mut AppState, page: PageId, sel: &[ElemId], id: u32, label: &str) {
    if let Some(p) = state.project.as_mut() {
        let r = edit::reset_property(&mut p.doc, page, sel, id, &format!("Reset {label}"))
            .map(|r| ((), r));
        state.apply_result(r, "Reset");
        state.props.buffers.clear();
    }
}

fn commit(
    state: &mut AppState,
    page: PageId,
    ids: &[ElemId],
    id: u32,
    label: &str,
    v: PropValue,
    key: Option<String>,
) {
    if let Some(p) = state.project.as_mut() {
        let r = edit::set_property(&mut p.doc, page, ids, id, &v, &format!("Set {label}"), key)
            .map(|r| ((), r));
        state.apply_result(r, label);
    }
}

#[allow(clippy::too_many_lines)]
fn row_ui(state: &mut AppState, ui: &mut Ui, f: &Flat, page: PageId, sel: &[ElemId], lw: f32) {
    let pal = state.pal.clone();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let p = ui.painter().clone();
    let ind = f.depth as f32 * 14.0;
    let value_rect = Rect::from_min_max(
        pos2(rect.left() + lw + 4.0, rect.top() + 1.0),
        pos2(rect.right() - 22.0, rect.bottom() - 1.0),
    );
    let slot = Rect::from_center_size(pos2(rect.right() - 11.0, rect.center().y), vec2(18.0, 18.0));
    match &f.kind {
        FlatKind::Group { label, open } => {
            p.rect_filled(rect, 0.0, pal.chrome);
            let x = rect.left() + 6.0 + ind;
            icons::paint(
                &p,
                if *open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                pos2(x + 6.0, rect.center().y),
                12.0,
                pal.text2,
            );
            p.text(
                pos2(x + 16.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                strong_font(12.0),
                pal.text,
            );
            label_widget(&resp, egui::Role::DisclosureTriangle, true, label);
            if resp.clicked() {
                state.props.expanded.insert(f.path.clone(), !*open);
            }
        }
        FlatKind::Info(t) => {
            label_widget(&resp, egui::Role::Label, true, t);
            p.text(
                pos2(rect.left() + 8.0, rect.center().y),
                Align2::LEFT_CENTER,
                t,
                ui_font(12.0),
                pal.text3,
            );
        }
        other => {
            let (label, key, modified) = match other {
                FlatKind::Prop(r) => (r.label.clone(), RowKey::Prop(r.id), !r.is_default),
                FlatKind::Name(_) => ("Element name".to_string(), RowKey::Name, true),
                FlatKind::Type(_) => ("Type of element".to_string(), RowKey::Type, false),
                FlatKind::PageName(_) => ("Name".to_string(), RowKey::Page("name"), false),
                FlatKind::PageSize(..) => ("Size".to_string(), RowKey::Page("size"), false),
                FlatKind::PageUsage(_) => ("Usage".to_string(), RowKey::Page("usage type"), false),
                FlatKind::PageBg(_) => (
                    "Background color".to_string(),
                    RowKey::Page("background"),
                    false,
                ),
                FlatKind::Event { name, summary } => (
                    name.clone(),
                    RowKey::Event(name.clone()),
                    !summary.is_empty(),
                ),
                FlatKind::Complex { name, var } => {
                    (name.clone(), RowKey::Complex(name.clone()), !var.is_empty())
                }
                _ => (String::new(), RowKey::Name, false),
            };
            let focused = state.props.focused.as_ref().is_some_and(|(k, _)| *k == key);
            let hovered = ui.rect_contains_pointer(rect);
            if focused {
                p.rect_filled(rect, 0.0, pal.accent_subtle);
            } else if hovered {
                p.rect_filled(rect, 0.0, pal.raised_hover);
            }
            if hovered {
                state.props.hovered = Some((key.clone(), label.clone()));
            }
            let lx = rect.left() + 22.0 + ind;
            let label_rect = Rect::from_min_max(
                pos2(rect.left(), rect.top()),
                pos2(rect.left() + lw - 2.0, rect.bottom()),
            );
            p.with_clip_rect(label_rect).text(
                pos2(lx, rect.center().y),
                Align2::LEFT_CENTER,
                &label,
                if modified {
                    strong_font(12.0)
                } else {
                    ui_font(12.0)
                },
                if modified { pal.text } else { pal.text2 },
            );
            p.vline(
                rect.left() + lw,
                rect.y_range(),
                Stroke::new(1.0, pal.border_subtle),
            );
            if resp.clicked() {
                state.props.focused = Some((key.clone(), label.clone()));
            }
            drop_target(state, ui, &resp, rect, other, page, sel);
            // drag-scrub on the label of number rows
            if let FlatKind::Prop(r) = other
                && matches!(r.editor, EditorKind::Number(_) | EditorKind::Float)
            {
                let lresp = ui.interact(
                    label_rect,
                    ui.scope_id().with(("scrub", r.id)),
                    Sense::drag(),
                );
                if lresp.hovered() || lresp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                scrub(state, &lresp, r, page);
            }
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(value_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.set_clip_rect(value_rect.intersect(ui.clip_rect()));
            match other {
                FlatKind::Prop(r) => {
                    value_editor(state, &mut child, r, page, value_rect);
                    // reset slot
                    if !r.is_default && r.editor != EditorKind::Raw {
                        let sresp =
                            ui.interact(slot, ui.scope_id().with(("reset", r.id)), Sense::click());
                        label_widget(
                            &sresp,
                            egui::Role::Button,
                            true,
                            &format!("Reset {}", r.label),
                        );
                        icons::paint(
                            &p,
                            Icon::Reset,
                            slot.center(),
                            12.0,
                            if sresp.hovered() || hovered {
                                pal.text2
                            } else {
                                pal.text3
                            },
                        );
                        if sresp
                            .on_hover_text("Reset to default (Ctrl+Backspace)")
                            .clicked()
                        {
                            reset_row(state, page, &r.present_in, r.id, &r.label);
                        }
                    }
                }
                FlatKind::Name(n) => {
                    if sel.len() == 1 {
                        let k = RowKey::Name;
                        if let Some(new) =
                            text_cell(state, &mut child, k, n, true, "Element name", None)
                            && let Some(pr) = state.project.as_mut()
                        {
                            match edit::rename(&mut pr.doc, page, sel[0], &new) {
                                Ok(rep) => state.changed(&rep),
                                Err(e) => state.toast(
                                    crate::messages::ToastKind::Warning,
                                    "Rename failed",
                                    e,
                                    None,
                                ),
                            }
                        }
                    } else {
                        child.label(egui::RichText::new("(mixed)").color(pal.text3).size(12.0));
                    }
                }
                FlatKind::Type(t) => {
                    child.label(egui::RichText::new(t).size(12.0).color(pal.text));
                }
                FlatKind::PageName(n) => {
                    if let Some(new) = text_cell(
                        state,
                        &mut child,
                        RowKey::Page("name"),
                        n,
                        false,
                        "Page name",
                        None,
                    ) && let Some(pr) = state.project.as_mut()
                    {
                        let r = pr.doc.rename_page(page, new.trim()).map(|r| ((), r));
                        state.apply_result(r, "Rename page");
                    }
                }
                FlatKind::PageSize(w0, h0) => {
                    let cur = format!("{w0} × {h0}");
                    if let Some(new) = text_cell(
                        state,
                        &mut child,
                        RowKey::Page("size"),
                        &cur,
                        false,
                        "Page size",
                        None,
                    ) {
                        let parts: Vec<i32> = new
                            .split(['x', 'X', '×', ','])
                            .filter_map(|s| s.trim().parse().ok())
                            .collect();
                        if let [a, b] = parts[..]
                            && a > 0
                            && b > 0
                            && let Some(pr) = state.project.as_mut()
                        {
                            let r = pr.doc.resize_page(page, a, b).map(|r| ((), r));
                            state.apply_result(r, "Page size");
                        }
                    }
                }
                FlatKind::PageUsage(u) => {
                    let mut v = *u;
                    let cb = egui::ComboBox::from_id_salt("page-usage")
                        .selected_text(usage_label(v))
                        .width(value_rect.width() - 4.0)
                        .show_ui(&mut child, |ui| {
                            for o in [
                                UsageType::Visualization,
                                UsageType::Dialog,
                                UsageType::NumpadKeypad,
                                UsageType::Login,
                            ] {
                                ui.selectable_value(&mut v, o, usage_label(o));
                            }
                        });
                    label_widget(&cb.response, egui::Role::ComboBox, true, "Usage");
                    if v != *u
                        && let Some(pr) = state.project.as_mut()
                    {
                        let r = pr.doc.set_page_usage(page, v).map(|r| ((), r));
                        state.apply_result(r, "Usage type");
                    }
                }
                FlatKind::PageBg(bg) => {
                    let mut use_c = bg.as_ref().is_some_and(|b| b.use_color);
                    let col = bg.as_ref().map_or(0xFFFF_FFFF, |b| b.color.argb());
                    let mut c32 = editors::color32(col | 0xFF00_0000);
                    let cbx = child.checkbox(&mut use_c, "");
                    label_widget(&cbx, egui::Role::CheckBox, true, "Use background color");
                    let mut changed = cbx.changed();
                    changed |= egui::color_picker::color_edit_button_srgba(
                        &mut child,
                        &mut c32,
                        egui::color_picker::Alpha::Opaque,
                    )
                    .changed();
                    child.label(
                        egui::RichText::new(editors::argb_hex(editors::argb_of(c32)))
                            .font(mono_font(11.0))
                            .color(pal.text),
                    );
                    if changed && let Some(pr) = state.project.as_mut() {
                        let mut b = bg.clone().unwrap_or(visusys_model::Background {
                            use_color: false,
                            color: ColorValue::Argb(0xFFFF_FFFF),
                            use_image: false,
                            image: String::new(),
                            use_gradient: false,
                        });
                        b.use_color = use_c;
                        b.color = ColorValue::Argb(editors::argb_of(c32));
                        let r = pr.doc.set_page_background(page, &b).map(|r| ((), r));
                        state.apply_result(r, "Background");
                    }
                }
                FlatKind::Event { name, summary } => {
                    let text = if summary.is_empty() {
                        "Configure…".to_string()
                    } else {
                        summary.clone()
                    };
                    let b = child.add(
                        egui::Button::new(egui::RichText::new(text).size(12.0).color(
                            if summary.is_empty() {
                                pal.text3
                            } else {
                                pal.text
                            },
                        ))
                        .frame(false),
                    );
                    label_widget(&b, egui::Role::Button, true, &format!("Configure {name}"));
                    if b.clicked()
                        && let Some(pr) = state.project.as_ref()
                        && let Some(mut m) = crate::dialogs::Modal::input_config(pr, page, sel[0])
                    {
                        if let crate::dialogs::Modal::InputConfig(d) = &mut m {
                            d.select_event(name);
                        }
                        state.modal = Some(m);
                    }
                }
                FlatKind::Complex { name, var } => {
                    if let Some(new) = expr_cell(
                        state,
                        &mut child,
                        RowKey::Complex(name.clone()),
                        var,
                        &format!("{name} variable"),
                        visusys_symbols::TypeFilter::Bool,
                        true,
                        page,
                    ) && let Some(pr) = state.project.as_mut()
                    {
                        let r = pr
                            .doc
                            .set_complex_input(page, sel[0], name, new.trim())
                            .map(|r| ((), r));
                        state.apply_result(r, "Input configuration");
                    }
                }
                _ => {}
            }
        }
    }
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
}

fn usage_label(u: UsageType) -> String {
    match u {
        UsageType::Visualization => "Visualization".into(),
        UsageType::Dialog => "Dialog".into(),
        UsageType::NumpadKeypad => "Numpad / keypad dialog".into(),
        UsageType::Login => "Login visualization".into(),
        UsageType::Other(n) => format!("Other ({n})"),
    }
}

/// Sets an expression property on `ids` (Variables panel insert / drop).
pub fn commit_expression(
    state: &mut AppState,
    page: PageId,
    ids: &[ElemId],
    id: u32,
    label: &str,
    text: &str,
) {
    commit(
        state,
        page,
        ids,
        id,
        label,
        PropValue::Expression(text.trim().to_string()),
        None,
    );
}

/// Expression rows written by the element (input targets).
fn writes(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    l.contains("toggle") || l.contains("tap") || l.contains("write") || l.contains("input")
}

/// A variable dragged from the Variables panel onto an expression row binds it.
fn drop_target(
    state: &mut AppState,
    ui: &Ui,
    resp: &egui::Response,
    rect: Rect,
    kind: &FlatKind,
    page: PageId,
    sel: &[ElemId],
) {
    use crate::binding::VarDrag;
    let _ = resp;
    let filter = match kind {
        FlatKind::Prop(r) => match &r.editor {
            EditorKind::Expression { type_class } => {
                crate::symbols::filter_for_prop(r.id, type_class)
            }
            _ => return,
        },
        FlatKind::Complex { .. } => visusys_symbols::TypeFilter::Bool,
        _ => return,
    };
    let over = ui.rect_contains_pointer(rect);
    if over && let Some(v) = egui::DragAndDrop::payload::<VarDrag>(ui.ctx()) {
        let ok = crate::binding::accepts(&filter, &v);
        let pal = state.pal();
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            CornerRadius::same(2),
            Stroke::new(1.5, if ok { pal.binding_text } else { pal.error }),
            StrokeKind::Inside,
        );
        if !ok {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NoDrop);
        }
    }
    if over
        && egui::DragAndDrop::has_payload_of_type::<VarDrag>(ui.ctx())
        && ui.input(|i| i.pointer.any_released())
        && let Some(v) = egui::DragAndDrop::take_payload::<VarDrag>(ui.ctx())
    {
        if !crate::binding::accepts(&filter, &v) {
            state.status = format!("{} ({}) does not fit this property", v.path, v.type_name);
            return;
        }
        match kind {
            FlatKind::Prop(r) => {
                let ids = r.present_in.clone();
                commit_expression(state, page, &ids, r.id, &r.label, &v.path);
            }
            FlatKind::Complex { name, .. } => {
                if let (Some(pr), Some(&e)) = (state.project.as_mut(), sel.first()) {
                    let r = pr
                        .doc
                        .set_complex_input(page, e, name, &v.path)
                        .map(|r| ((), r));
                    state.apply_result(r, "Input configuration");
                }
            }
            _ => {}
        }
    }
}

/// The expression cell: autocomplete, inline validation, buffer semantics
/// like [`text_cell`] (Enter / focus lost commits, Esc reverts).
#[allow(clippy::too_many_arguments)]
fn expr_cell(
    state: &mut AppState,
    ui: &mut Ui,
    key: RowKey,
    current: &str,
    label: &str,
    filter: visusys_symbols::TypeFilter,
    write: bool,
    page: PageId,
) -> Option<String> {
    let pal = state.pal.clone();
    let id = Id::unique(("prop-cell", format!("{key:?}")));
    let editing = state.props.buffers.contains_key(&key);
    let mut buf = state
        .props
        .buffers
        .get(&key)
        .cloned()
        .unwrap_or_else(|| current.to_string());
    let index = state.symbols.index();
    let vfilter = filter.clone();
    let validation = index.as_ref().and_then(|ix| {
        let ptr = std::sync::Arc::as_ptr(ix) as usize;
        if state.props.vcache_index != ptr {
            state.props.vcache.clear();
            state.props.vcache_index = ptr;
        }
        let text = if editing {
            buf.clone()
        } else {
            current.to_string()
        };
        let k = (text.clone(), format!("{vfilter:?}"), write);
        if let Some(v) = state.props.vcache.get(&k) {
            return v.clone();
        }
        let v = crate::symbols::validate(ix, &text, vfilter.clone(), write);
        if state.props.vcache.len() > 4096 {
            state.props.vcache.clear();
        }
        state.props.vcache.insert(k, v.clone());
        v
    });
    let page_name = state
        .project
        .as_ref()
        .and_then(|p| p.doc.page(page))
        .map(|pg| pg.name().to_string());
    let cctx = crate::symbols::completion_context(filter, write, page_name.as_deref());
    let rect = ui.max_rect();
    let out = crate::expr_edit::expr_field(
        ui,
        &pal,
        index.as_deref(),
        id,
        rect,
        &mut buf,
        &cctx,
        label,
        validation.as_ref(),
    );
    let resp = out.response;
    if resp.has_focus() {
        state.props.focused = Some((key.clone(), label.to_string()));
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if resp.changed() || resp.has_focus() || out.inserted {
        state.props.buffers.insert(key.clone(), buf.clone());
    }
    if out.committed || resp.lost_focus() {
        state.props.buffers.remove(&key);
        if !esc && buf != current {
            return Some(buf);
        }
    }
    None
}

/// A single-line text cell with a buffer; returns the committed text
/// (Enter / focus lost), Esc reverts. `binding` draws the violet chip.
fn text_cell(
    state: &mut AppState,
    ui: &mut Ui,
    key: RowKey,
    current: &str,
    mono: bool,
    label: &str,
    binding: Option<&Pal>,
) -> Option<String> {
    let pal = state.pal.clone();
    let id = Id::unique(("prop-cell", format!("{key:?}")));
    let mut buf = state
        .props
        .buffers
        .get(&key)
        .cloned()
        .unwrap_or_else(|| current.to_string());
    let rect = ui.max_rect();
    if let Some(bp) = binding
        && !current.is_empty()
        && !state.props.buffers.contains_key(&key)
    {
        ui.painter().rect_filled(
            rect.shrink2(vec2(0.0, 0.0)),
            CornerRadius::same(2),
            bp.binding_subtle,
        );
    }
    let font = if mono { mono_font(12.0) } else { ui_font(12.0) };
    let color = if binding.is_some() && !current.is_empty() {
        pal.binding_text
    } else {
        pal.text
    };
    let resp = ui.add_sized(
        rect.size(),
        egui::TextEdit::singleline(&mut buf)
            .id(id)
            .font(font)
            .text_color(color)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(2, 0))
            .align(egui::Align2::LEFT_CENTER),
    );
    label_widget(&resp, egui::Role::TextInput, true, label);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.0, pal.border_focus),
            StrokeKind::Inside,
        );
        state.props.focused = Some((key.clone(), label.to_string()));
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if resp.changed() || resp.has_focus() {
        state.props.buffers.insert(key.clone(), buf.clone());
    }
    if resp.lost_focus() {
        state.props.buffers.remove(&key);
        if !esc && buf != current {
            return Some(buf);
        }
    }
    None
}

fn scrub(state: &mut AppState, resp: &egui::Response, r: &PanelRow, page: PageId) {
    if resp.drag_started() {
        let key = state.props.next_key();
        state.props.scrub = Some((r.id, 0.0, key));
    }
    if resp.dragged()
        && let Some((id, acc, key)) = state.props.scrub.clone()
        && id == r.id
    {
        let k = if resp.ctx.input(|i| i.modifiers.shift) {
            10.0
        } else {
            1.0
        };
        let acc2 = acc + resp.drag_delta().x;
        let steps = (acc2.trunc() * k) as i64 - (acc.trunc() * k) as i64;
        state.props.scrub = Some((id, acc2, key.clone()));
        if steps != 0 {
            apply_number(
                state,
                page,
                r,
                NumberInput::Relative(steps as f64),
                Some(key),
            );
        }
    }
    if resp.drag_stopped() {
        state.props.scrub = None;
    }
}

fn apply_number(
    state: &mut AppState,
    page: PageId,
    r: &PanelRow,
    input: NumberInput,
    key: Option<String>,
) {
    let Some(p) = state.project.as_mut() else {
        return;
    };
    let repo = p.doc.schema_arc();
    let width = match r.editor {
        EditorKind::Number(w) => Some(w),
        _ => None,
    };
    let (lo, hi) = width.map_or((i64::MIN, i64::MAX), visusys_model::IntWidth::range);
    let values: Vec<(ElemId, PropValue)> = r
        .present_in
        .iter()
        .filter_map(|&eid| {
            let cur = p
                .doc
                .page(page)?
                .element(eid)
                .map(|e| visusys_model::props::get(&repo.repository, e, r.id))?;
            let base = match &cur {
                PropValue::Int { value, .. } => *value as f64,
                PropValue::Float(f) => *f,
                _ => 0.0,
            };
            let v = match input {
                NumberInput::Absolute(v) => v,
                NumberInput::Relative(d) => base + d,
            };
            Some((
                eid,
                match (width, &cur) {
                    (Some(_), PropValue::Int { width, .. }) => PropValue::Int {
                        value: (v.round() as i64).clamp(lo, hi),
                        width: *width,
                    },
                    (Some(w), _) => PropValue::Int {
                        value: (v.round() as i64).clamp(lo, hi),
                        width: w,
                    },
                    (None, _) => PropValue::Float(v),
                },
            ))
        })
        .collect();
    let r2 = edit::set_property_each(
        &mut p.doc,
        page,
        &values,
        r.id,
        &format!("Set {}", r.label),
        key,
    )
    .map(|x| ((), x));
    state.apply_result(r2, &r.label);
}

#[allow(clippy::too_many_lines)]
fn value_editor(state: &mut AppState, ui: &mut Ui, r: &PanelRow, page: PageId, rect: Rect) {
    let pal = state.pal.clone();
    let mixed = r.value == RowValue::Mixed;
    let val = match &r.value {
        RowValue::Value(v) => Some(v.clone()),
        _ => None,
    };
    let ids = r.present_in.clone();
    match &r.editor {
        EditorKind::Number(_) | EditorKind::Float => {
            let cur = if mixed {
                String::new()
            } else {
                val.as_ref().map(editors::value_text).unwrap_or_default()
            };
            let key = RowKey::Prop(r.id);
            let has_buf = state.props.buffers.contains_key(&key);
            if mixed && !has_buf {
                ui.painter().text(
                    pos2(rect.left() + 2.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "(mixed)",
                    ui_font(12.0),
                    pal.text3,
                );
            }
            if let Some(t) = text_cell(state, ui, key, &cur, false, &r.label, None) {
                match editors::parse_number(&t) {
                    Some(n) => apply_number(state, page, r, n, None),
                    None => state.toast(
                        crate::messages::ToastKind::Warning,
                        format!("{}: not a number", r.label),
                        "Use a number or arithmetic like 120+16; +10 adds to each element.",
                        None,
                    ),
                }
            }
        }
        EditorKind::Bool => {
            let mut v = matches!(val, Some(PropValue::Bool(true)));
            let (cr, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
            let b = Rect::from_center_size(cr.center(), vec2(13.0, 13.0));
            let p = ui.painter();
            p.rect(
                b,
                CornerRadius::same(2),
                pal.raised,
                Stroke::new(1.0, pal.border_strong),
                StrokeKind::Inside,
            );
            if mixed {
                p.rect_filled(b.shrink(4.0), 0.0, pal.text3);
            } else if v {
                icons::paint(p, Icon::Check, b.center(), 10.0, pal.accent);
            }
            label_widget(&resp, egui::Role::CheckBox, true, &r.label);
            if resp.clicked() {
                v = if mixed { true } else { !v };
                commit(state, page, &ids, r.id, &r.label, PropValue::Bool(v), None);
            }
        }
        EditorKind::Enum { values, labels } => {
            let cur = match &val {
                Some(PropValue::Enum(s)) => values
                    .iter()
                    .position(|v| v == s)
                    .map(|i| labels[i].clone())
                    .unwrap_or_else(|| s.clone()),
                _ if mixed => "(mixed)".into(),
                _ => String::new(),
            };
            let mut pick: Option<usize> = None;
            let cb = egui::ComboBox::from_id_salt(("enum", r.id))
                .selected_text(egui::RichText::new(cur).size(12.0))
                .width(rect.width() - 2.0)
                .show_ui(ui, |ui| {
                    for (i, l) in labels.iter().enumerate() {
                        if ui.selectable_label(false, l).clicked() {
                            pick = Some(i);
                        }
                    }
                });
            label_widget(&cb.response, egui::Role::ComboBox, true, &r.label);
            if let Some(i) = pick {
                commit(
                    state,
                    page,
                    &ids,
                    r.id,
                    &r.label,
                    PropValue::Enum(values[i].clone()),
                    None,
                );
            }
        }
        EditorKind::Text | EditorKind::ImageId => {
            let cur = match &val {
                Some(v) => editors::value_text(v),
                None => String::new(),
            };
            if mixed && !state.props.buffers.contains_key(&RowKey::Prop(r.id)) {
                ui.painter().text(
                    pos2(rect.left() + 2.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "(mixed)",
                    ui_font(12.0),
                    pal.text3,
                );
            }
            let mono = r.editor == EditorKind::ImageId;
            if mono {
                // image-id picker: ids used in the document and mapped in the image pool
                let pr = Rect::from_min_max(pos2(rect.right() - 20.0, rect.top()), rect.max);
                let pick =
                    ui.interact(pr, ui.scope_id().with(("image-pick", r.id)), Sense::click());
                icons::paint(
                    ui.painter(),
                    Icon::ChevronDown,
                    pr.center(),
                    12.0,
                    pal.text2,
                );
                label_widget(
                    &pick,
                    egui::Role::ComboBox,
                    true,
                    &format!("Pick {}", r.label),
                );
                let known: Vec<String> = state
                    .project
                    .as_ref()
                    .map(|p| {
                        let mut v = crate::images::known_ids(&p.doc);
                        for k in crate::images::image_map(&p.doc).keys() {
                            if !v.contains(k) {
                                v.push(k.clone());
                            }
                        }
                        v.sort();
                        v
                    })
                    .unwrap_or_default();
                let mut chosen: Option<String> = None;
                Popup::from_toggle_button_response(&pick)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .width(240.0)
                    .show(|ui| {
                        if known.is_empty() {
                            ui.label(
                                egui::RichText::new("No image ids in this project yet.")
                                    .color(pal.text3),
                            );
                        }
                        for k in &known {
                            let mapped = state
                                .project
                                .as_ref()
                                .and_then(|p| crate::images::resolve(&p.doc, k))
                                .is_some();
                            let t = if mapped {
                                k.clone()
                            } else {
                                format!("{k}  (no preview)")
                            };
                            if ui.add(egui::Button::selectable(*k == cur, t)).clicked() {
                                chosen = Some(k.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Map images to files…").clicked() {
                            state.pending.push(crate::commands::Cmd::ImagePoolMap);
                            ui.close();
                        }
                    });
                if let Some(k) = chosen {
                    commit(state, page, &ids, r.id, &r.label, PropValue::Text(k), None);
                }
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_max(rect.min, pos2(pr.left(), rect.bottom()))),
                );
                if let Some(t) = text_cell(
                    state,
                    &mut child,
                    RowKey::Prop(r.id),
                    &cur,
                    true,
                    &r.label,
                    None,
                ) {
                    commit(state, page, &ids, r.id, &r.label, PropValue::Text(t), None);
                }
            } else if let Some(t) =
                text_cell(state, ui, RowKey::Prop(r.id), &cur, false, &r.label, None)
            {
                commit(state, page, &ids, r.id, &r.label, PropValue::Text(t), None);
            }
        }
        EditorKind::Expression { type_class } => {
            let cur = match &val {
                Some(PropValue::Expression(s)) => s.clone(),
                Some(v) => editors::value_text(v),
                None => String::new(),
            };
            let shown = if visusys_model::props::expression_is_empty(&cur) {
                String::new()
            } else {
                cur.clone()
            };
            if mixed && !state.props.buffers.contains_key(&RowKey::Prop(r.id)) {
                ui.painter().text(
                    pos2(rect.left() + 2.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "(mixed)",
                    ui_font(12.0),
                    pal.text3,
                );
            }
            let filter = crate::symbols::filter_for_prop(r.id, type_class);
            let write = writes(&r.label);
            if let Some(t) = expr_cell(
                state,
                ui,
                RowKey::Prop(r.id),
                &shown,
                &r.label,
                filter,
                write,
                page,
            ) {
                commit(
                    state,
                    page,
                    &ids,
                    r.id,
                    &r.label,
                    PropValue::Expression(t.trim().to_string()),
                    None,
                );
            }
        }
        EditorKind::Color => color_editor(state, ui, r, page, rect, val.as_ref(), mixed),
        EditorKind::Font => font_editor(state, ui, r, page, rect, val.as_ref(), mixed),
        EditorKind::Points => points_editor(state, ui, r, page, val.as_ref(), mixed),
        EditorKind::Gradient => gradient_editor(state, ui, r, page, rect, val.as_ref(), mixed),
        EditorKind::Raw | EditorKind::Group => {
            ui.label(
                egui::RichText::new("(stored value)")
                    .size(12.0)
                    .color(pal.text3),
            )
            .on_hover_text("Unknown member: kept unchanged and written back as read.");
        }
    }
}

fn swatch(ui: &Ui, c: Color32, at: egui::Pos2, pal: &Pal) {
    let r = Rect::from_min_size(at, vec2(14.0, 14.0));
    // checkerboard hint for transparency
    if c.a() < 255 {
        ui.painter().rect_filled(r, 1.0, Color32::WHITE);
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(7.0, 7.0)),
            0.0,
            Color32::LIGHT_GRAY,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(r.min + vec2(7.0, 7.0), vec2(7.0, 7.0)),
            0.0,
            Color32::LIGHT_GRAY,
        );
    }
    ui.painter().rect(
        r,
        1.0,
        c,
        Stroke::new(1.0, pal.border_strong),
        StrokeKind::Inside,
    );
}

fn style_colors(state: &AppState) -> Vec<(String, u32)> {
    let name = state
        .project
        .as_ref()
        .and_then(|p| p.doc.settings.style.clone())
        .unwrap_or_else(|| "Flat style".into());
    state
        .schema
        .style(&name)
        .map(|s| s.colors.into_iter().collect())
        .unwrap_or_default()
}

/// Gradient: a preview swatch; the popup edits type, colours, angle,
/// centre and the one-colour mode. A popup session is one undo step.
fn gradient_editor(
    state: &mut AppState,
    ui: &mut Ui,
    r: &PanelRow,
    page: PageId,
    rect: Rect,
    val: Option<&PropValue>,
    mixed: bool,
) {
    use visusys_model::Gradient;
    let pal = state.pal.clone();
    let g = match val {
        Some(PropValue::Gradient(g)) => g.clone(),
        _ => Gradient::default(),
    };
    let style = style_colors(state);
    let lookup = |n: &str| {
        style
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(n))
            .map(|x| x.1)
    };
    let c1 = editors::color32(g.color1.resolve(&lookup));
    let c2 = editors::color32(if g.one_color {
        g.color_bright.resolve(&lookup)
    } else {
        g.color2.resolve(&lookup)
    });
    let resp = ui.interact(rect, ui.scope_id().with(("gradient", r.id)), Sense::click());
    label_widget(
        &resp,
        egui::Role::Button,
        true,
        &format!("Edit {}", r.label),
    );
    let p = ui.painter();
    if mixed {
        p.text(
            pos2(rect.left() + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
            "(mixed)",
            ui_font(12.0),
            pal.text3,
        );
    } else {
        // preview: a horizontal two-colour ramp
        let sw = Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.center().y - 7.0),
            vec2(40.0, 14.0),
        );
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(sw.left_top(), c1);
        mesh.colored_vertex(sw.right_top(), c2);
        mesh.colored_vertex(sw.right_bottom(), c2);
        mesh.colored_vertex(sw.left_bottom(), c1);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
        p.rect_stroke(
            sw,
            1.0,
            Stroke::new(1.0, pal.border_strong),
            StrokeKind::Inside,
        );
        let kind = match g.kind {
            1 => "radial",
            2 => "axial",
            _ => "linear",
        };
        p.text(
            pos2(sw.right() + 6.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{kind} · {}°", g.angle),
            ui_font(11.0),
            pal.text,
        );
    }
    let mut new: Option<Gradient> = None;
    let key_id = Id::unique(("gradient-key", r.id));
    Popup::from_toggle_button_response(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(270.0)
        .show(|ui| {
            let mut e = g.clone();
            ui.label(egui::RichText::new(&r.label).font(strong_font(12.0)));
            egui::Grid::new(("gradient-grid", r.id))
                .num_columns(2)
                .spacing(vec2(8.0, 6.0))
                .show(ui, |ui| {
                    ui.label("Type");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut e.kind, 0, "Linear");
                        ui.radio_value(&mut e.kind, 1, "Radial");
                        ui.radio_value(&mut e.kind, 2, "Axial");
                    });
                    ui.end_row();
                    ui.label("Colour 1");
                    let mut a = editors::color32(e.color1.resolve(&lookup));
                    if egui::color_picker::color_edit_button_srgba(
                        ui,
                        &mut a,
                        egui::color_picker::Alpha::OnlyBlend,
                    )
                    .changed()
                    {
                        e.color1 = ColorValue::Argb(editors::argb_of(a));
                    }
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.one_color, "One colour with brightness");
                    ui.end_row();
                    if e.one_color {
                        ui.label("Brightness");
                        ui.add(egui::Slider::new(&mut e.brightness, -100..=100));
                        ui.end_row();
                        ui.label("Brightness colour");
                        let mut b = editors::color32(e.color_bright.resolve(&lookup));
                        if egui::color_picker::color_edit_button_srgba(
                            ui,
                            &mut b,
                            egui::color_picker::Alpha::OnlyBlend,
                        )
                        .changed()
                        {
                            e.color_bright = ColorValue::Argb(editors::argb_of(b));
                        }
                        ui.end_row();
                    } else {
                        ui.label("Colour 2");
                        let mut b = editors::color32(e.color2.resolve(&lookup));
                        if egui::color_picker::color_edit_button_srgba(
                            ui,
                            &mut b,
                            egui::color_picker::Alpha::OnlyBlend,
                        )
                        .changed()
                        {
                            e.color2 = ColorValue::Argb(editors::argb_of(b));
                        }
                        ui.end_row();
                    }
                    ui.label("Angle");
                    let a = ui.add(
                        egui::DragValue::new(&mut e.angle)
                            .range(0..=359)
                            .suffix("°"),
                    );
                    label_widget(&a, egui::Role::SpinButton, true, "Gradient angle");
                    ui.end_row();
                    if e.kind == 1 {
                        ui.label("Centre X / Y");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut e.center_x)
                                    .range(0..=100)
                                    .suffix(" %"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut e.center_y)
                                    .range(0..=100)
                                    .suffix(" %"),
                            );
                        });
                        ui.end_row();
                    }
                });
            if e != g {
                new = Some(e);
            }
        });
    if !Popup::is_id_open(ui.ctx(), resp.id.with("popup")) && !Popup::is_any_open(ui.ctx()) {
        ui.data_mut(|d| d.remove::<String>(key_id));
    }
    if let Some(g2) = new {
        // one undo step per popup session
        let key = ui.data_mut(|d| {
            d.get_temp::<String>(key_id)
                .unwrap_or_else(|| format!("gradient-{}-{}", r.id, state.props.next_key()))
        });
        ui.data_mut(|d| d.insert_temp(key_id, key.clone()));
        let ids = r.present_in.clone();
        commit(
            state,
            page,
            &ids,
            r.id,
            &r.label,
            PropValue::Gradient(g2),
            Some(key),
        );
    }
}

fn color_editor(
    state: &mut AppState,
    ui: &mut Ui,
    r: &PanelRow,
    page: PageId,
    rect: Rect,
    val: Option<&PropValue>,
    mixed: bool,
) {
    let pal = state.pal.clone();
    let cv = match val {
        Some(PropValue::Color(c)) => Some(c.clone()),
        Some(PropValue::Int { value, .. }) => Some(ColorValue::Argb((*value & 0xFFFF_FFFF) as u32)),
        _ => None,
    };
    let style = style_colors(state);
    let lookup = |n: &str| {
        style
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(n))
            .map(|x| x.1)
    };
    let resp = ui.interact(rect, ui.scope_id().with(("color", r.id)), Sense::click());
    label_widget(&resp, egui::Role::ColorWell, true, &r.label);
    let p = ui.painter();
    match &cv {
        _ if mixed => {
            p.text(
                pos2(rect.left() + 2.0, rect.center().y),
                Align2::LEFT_CENTER,
                "(mixed)",
                ui_font(12.0),
                pal.text3,
            );
        }
        Some(ColorValue::Named { name, .. }) => {
            p.rect_filled(rect, CornerRadius::same(2), pal.style_token_subtle);
            let c = editors::color32(cv.as_ref().map_or(0, |c| c.resolve(&lookup)));
            swatch(ui, c, pos2(rect.left() + 2.0, rect.center().y - 7.0), &pal);
            icons::paint(
                p,
                Icon::StyleToken,
                pos2(rect.left() + 27.0, rect.center().y),
                14.0,
                pal.style_token_text,
            );
            p.text(
                pos2(rect.left() + 38.0, rect.center().y),
                Align2::LEFT_CENTER,
                name,
                strong_font(11.0),
                pal.style_token_text,
            );
        }
        Some(c) => {
            let v = c.argb();
            swatch(
                ui,
                editors::color32(v),
                pos2(rect.left() + 2.0, rect.center().y - 7.0),
                &pal,
            );
            p.text(
                pos2(rect.left() + 22.0, rect.center().y),
                Align2::LEFT_CENTER,
                editors::argb_hex(v),
                mono_font(11.0),
                pal.text,
            );
        }
        None => {}
    }
    let mut new: Option<ColorValue> = None;
    Popup::from_toggle_button_response(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(260.0)
        .show(|ui| {
            let cur = cv.as_ref().map_or(0xFF00_0000, |c| c.resolve(&lookup));
            let mut c32 = editors::color32(cur);
            ui.label(egui::RichText::new(&r.label).font(strong_font(12.0)));
            if egui::color_picker::color_picker_color32(
                ui,
                &mut c32,
                egui::color_picker::Alpha::OnlyBlend,
            ) {
                new = Some(ColorValue::Argb(editors::argb_of(c32)));
            }
            let id = Id::unique(("hex", r.id));
            let mut hex = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| editors::argb_hex(cur));
            ui.horizontal(|ui| {
                ui.label("ARGB hex");
                let t = ui.add(
                    egui::TextEdit::singleline(&mut hex)
                        .font(mono_font(12.0))
                        .desired_width(110.0),
                );
                if t.lost_focus()
                    && let Some(v) = editors::parse_hex(&hex)
                {
                    new = Some(ColorValue::Argb(v));
                }
            });
            ui.data_mut(|d| d.insert_temp(id, hex));
            ui.separator();
            ui.label(egui::RichText::new("Style colours").font(strong_font(12.0)));
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    for (name, v) in &style {
                        let resp = ui.horizontal(|ui| {
                            let (sr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            swatch(ui, editors::color32(*v), sr.min, &pal);
                            ui.add(egui::Button::selectable(
                                matches!(&cv, Some(ColorValue::Named { name: n, .. }) if n == name),
                                egui::RichText::new(name).size(12.0),
                            ))
                        });
                        if resp.inner.clicked() {
                            new = Some(ColorValue::Named {
                                name: name.clone(),
                                cached: *v,
                            });
                        }
                    }
                    if style.is_empty() {
                        ui.label(
                            egui::RichText::new("The active style has no named colours.")
                                .color(pal.text3),
                        );
                    }
                });
        });
    if let Some(c) = new {
        commit(
            state,
            page,
            &r.present_in,
            r.id,
            &r.label,
            PropValue::Color(c),
            Some(format!("color-{}", r.id)),
        );
    }
}

fn system_font_families() -> &'static [String] {
    static F: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut v: Vec<String> = db
            .faces()
            .filter_map(|f| f.families.first().map(|x| x.0.clone()))
            .collect();
        v.sort();
        v.dedup();
        v
    })
}

fn font_editor(
    state: &mut AppState,
    ui: &mut Ui,
    r: &PanelRow,
    page: PageId,
    rect: Rect,
    val: Option<&PropValue>,
    mixed: bool,
) {
    let pal = state.pal.clone();
    let fv = match val {
        Some(PropValue::Font(f)) => Some(f.clone()),
        _ => None,
    };
    let resp = ui.interact(rect, ui.scope_id().with(("font", r.id)), Sense::click());
    label_widget(&resp, egui::Role::Button, true, &r.label);
    let text = if mixed {
        "(mixed)".to_string()
    } else {
        fv.as_ref().map(editors::font_text).unwrap_or_default()
    };
    ui.painter().text(
        pos2(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        ui_font(12.0),
        if mixed { pal.text3 } else { pal.text },
    );
    let style_fonts: Vec<String> = {
        let name = state
            .project
            .as_ref()
            .and_then(|p| p.doc.settings.style.clone())
            .unwrap_or_else(|| "Flat style".into());
        state
            .schema
            .style(&name)
            .map(|s| s.fonts.keys().cloned().collect())
            .unwrap_or_default()
    };
    let mut new: Option<FontValue> = None;
    Popup::from_toggle_button_response(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(280.0)
        .show(|ui| {
            let mut f = fv.clone().unwrap_or(FontValue {
                style_name: None,
                family: "Arial".into(),
                size: 12,
                style: 0,
                additional_style: 0,
                color: ColorValue::Argb(0xFF00_0000),
                display_name: String::new(),
                script: 0,
                double_size: 0.0,
                legacy: false,
            });
            let before = f.clone();
            ui.label(egui::RichText::new(&r.label).font(strong_font(12.0)));
            egui::ComboBox::from_label("Style font")
                .selected_text(
                    f.style_name
                        .clone()
                        .unwrap_or_else(|| "(fixed font)".into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.style_name, None, "(fixed font)");
                    for s in &style_fonts {
                        ui.selectable_value(&mut f.style_name, Some(s.clone()), s);
                    }
                });
            ui.add_enabled_ui(f.style_name.is_none(), |ui| {
                egui::ComboBox::from_label("Family")
                    .selected_text(&f.family)
                    .height(300.0)
                    .show_ui(ui, |ui| {
                        for fam in system_font_families() {
                            ui.selectable_value(&mut f.family, fam.clone(), fam);
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label("Size (px)");
                    ui.add(egui::DragValue::new(&mut f.size).range(4..=400));
                });
                ui.horizontal(|ui| {
                    for (bit, l) in [
                        (1u32, "Bold"),
                        (2, "Italic"),
                        (4, "Underline"),
                        (8, "Strikeout"),
                    ] {
                        let mut on = f.style & bit != 0;
                        if ui.toggle_value(&mut on, l).changed() {
                            f.style = if on { f.style | bit } else { f.style & !bit };
                        }
                    }
                });
            });
            if f != before {
                new = Some(f);
            }
        });
    if let Some(f) = new {
        commit(
            state,
            page,
            &r.present_in,
            r.id,
            &r.label,
            PropValue::Font(f),
            Some(format!("font-{}", r.id)),
        );
    }
}

fn points_editor(
    state: &mut AppState,
    ui: &mut Ui,
    r: &PanelRow,
    page: PageId,
    val: Option<&PropValue>,
    mixed: bool,
) {
    let pal = state.pal.clone();
    let pts = match val {
        Some(PropValue::Points(p)) => p.clone(),
        _ => Vec::new(),
    };
    let label = if mixed {
        "(mixed)".to_string()
    } else {
        format!("{} points…", pts.len())
    };
    let resp = ui
        .add(egui::Button::new(egui::RichText::new(label).size(12.0).color(pal.text)).frame(false));
    label_widget(&resp, egui::Role::Button, true, &r.label);
    let mut new: Option<Vec<visusys_model::Point>> = None;
    Popup::from_toggle_button_response(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(220.0)
        .show(|ui| {
            let mut v = pts.clone();
            let mut remove = None;
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (i, p) in v.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{i}"));
                            ui.add(egui::DragValue::new(&mut p.x).prefix("X "));
                            ui.add(egui::DragValue::new(&mut p.y).prefix("Y "));
                            if ui.small_button("×").on_hover_text("Remove point").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                });
            if let Some(i) = remove
                && v.len() > 2
            {
                v.remove(i);
            }
            if ui.button("Add point").clicked() {
                let last = v.last().copied().unwrap_or_default();
                v.push(visusys_model::Point::new(last.x + 10, last.y));
            }
            if v != pts {
                new = Some(v);
            }
        });
    if let Some(v) = new {
        commit(
            state,
            page,
            &r.present_in,
            r.id,
            &r.label,
            PropValue::Points(v),
            Some(format!("points-{}", r.id)),
        );
    }
}
