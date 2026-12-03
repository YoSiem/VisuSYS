//! Generator dialogs (Generate menu) and Multiply Visu Element (array
//! duplicate) on `visusys-edit::generate` / `visusys-edit::duplicate`.
//!
//! Every generator is a modeless window: inputs on the left, a live
//! schematic preview of the elements the plan would insert, the plan
//! summary and validation messages on the right, and *Insert* / *Cancel* in
//! the footer. *Insert* applies the plan as one undo step
//! ([`AppState::apply_plan`]) and closes the window. Several generator
//! windows can be open at the same time (one per kind).

use std::sync::{Arc, OnceLock};

use egui::{
    Align, Align2, Color32, CornerRadius, Id, Key, Layout, Modifiers, RichText, Role, Sense,
    Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use visusys_edit::arrange::FillOrder;
use visusys_edit::duplicate::{self, ArraySpec, Rewrite, TextRewrite};
use visusys_edit::generate::faceplate::Look;
use visusys_edit::generate::{
    self, ArrayGrid, BarLayout, ButtonAction, ButtonPreset, CompositeButton, FaceplateField,
    FaceplateSpec, FieldKind, FrameLayout, FrameOptions, GridColumn, ValueInput, keys,
};
use visusys_edit::{EditResult, Op, Plan};
use visusys_model::geometry::{self, Point, Rect as MRect, ShapeKind};
use visusys_model::visusys_schema::Repository;
use visusys_model::{ColorValue, Document, ElemId, Element, PageId, PropValue, ids, props};
use visusys_symbols::model::DefKind;
use visusys_symbols::rewrite::Occurrence;
use visusys_symbols::{Elementary, ExprContext, SymbolIndex, Ty, TypeClass, TypeFilter, ValueType};

use crate::app::AppState;
use crate::commands::Cmd;
use crate::exec::edit_reason;
use crate::expr_edit::expr_field;
use crate::messages::ToastKind;
use crate::shell::widgets::label_widget;
use crate::theme::{Pal, mono_font, strong_font, ui_font};

/// Which generator window to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenKind {
    /// Faceplate from an FB/STRUCT type or an instance path (pre-filled).
    Faceplate(Option<String>),
    /// Composite button builder.
    CompositeButton,
    /// Button bar.
    ButtonBar,
    /// Navigation bar from the document's pages.
    NavigationBar,
    /// Array grid (pre-filled array path).
    ArrayGrid(Option<String>),
    /// Frames for instances.
    FramesForInstances,
    /// Multiply visu element / array duplicate of the selection.
    Multiply,
}

/// Open generator windows.
#[derive(Default)]
pub struct GenWindows {
    wins: Vec<GenWindow>,
    serial: u32,
}

impl GenWindows {
    /// Titles of the open windows (front-to-back order is egui's).
    pub fn open_titles(&self) -> Vec<&'static str> {
        self.wins.iter().map(|w| w.draft.title()).collect()
    }
}

struct GenWindow {
    draft: Draft,
    key: String,
    built: Built,
    raise: bool,
    serial: u32,
}

const LEFT_W: f32 = 470.0;
const RIGHT_W: f32 = 400.0;
const NO_SYMBOLS: &str = "Import the project variables first (Tools > Import Variables).";

// ====================================================================== open / show

/// Opens a generator window (or brings the open one of that kind to the
/// front, applying a pre-filled path).
pub fn open(state: &mut AppState, kind: GenKind) {
    let origin = placement(state);
    let tag = match &kind {
        GenKind::Faceplate(_) => "faceplate",
        GenKind::CompositeButton => "button",
        GenKind::ButtonBar => "bar",
        GenKind::NavigationBar => "nav",
        GenKind::ArrayGrid(_) => "grid",
        GenKind::FramesForInstances => "frames",
        GenKind::Multiply => "multiply",
    };
    if let Some(w) = state
        .tools
        .generators
        .wins
        .iter_mut()
        .find(|w| w.draft.tag() == tag)
    {
        w.raise = true;
        match (&mut w.draft, kind) {
            (Draft::Faceplate(d), GenKind::Faceplate(Some(s))) => {
                d.source = s;
                d.type_name = None;
            }
            (Draft::Grid(d), GenKind::ArrayGrid(Some(s))) => d.array = s,
            _ => {}
        }
        return;
    }
    let draft = match kind {
        GenKind::Faceplate(src) => Draft::Faceplate(Box::new(FaceDraft::new(src, origin))),
        GenKind::CompositeButton => Draft::Button(Box::new(ButtonDraft::new(origin))),
        GenKind::ButtonBar => Draft::Bar(Box::new(BarDraft::new(origin))),
        GenKind::NavigationBar => Draft::Nav(NavDraft::new(origin)),
        GenKind::ArrayGrid(src) => Draft::Grid(Box::new(GridDraft::new(src, origin))),
        GenKind::FramesForInstances => Draft::Frames(Box::new(FramesDraft::new(state, origin))),
        GenKind::Multiply => Draft::Multiply(Box::new(MulDraft::new(state))),
    };
    let g = &mut state.tools.generators;
    g.serial += 1;
    g.wins.push(GenWindow {
        draft,
        key: String::new(),
        built: Built::default(),
        raise: true,
        serial: g.serial,
    });
}

/// Shows the open generator windows.
pub fn show(state: &mut AppState, ctx: &egui::Context) {
    if state.tools.generators.wins.is_empty() {
        return;
    }
    let mut wins = std::mem::take(&mut state.tools.generators.wins);
    wins.retain_mut(|w| window(state, ctx, w));
    // windows opened while drawing (none today) are kept as well
    wins.append(&mut state.tools.generators.wins);
    state.tools.generators.wins = wins;
}

enum Act {
    Insert,
    Close,
    Place,
}

/// Draws one window; `false` = closed.
fn window(state: &mut AppState, ctx: &egui::Context, w: &mut GenWindow) -> bool {
    let pal = state.pal().clone();
    let id = Id::unique(("visusys-gen", w.draft.tag()));
    let mut open = true;
    let mut act: Option<Act> = None;
    let cascade = (w.serial % 6) as f32 * 24.0;
    let max_h = (ctx.content_rect().height() - 300.0).clamp(300.0, 720.0);
    let pos = ctx.content_rect().center() - vec2(450.0 - cascade, 330.0 - cascade);
    let frame = egui::Frame::window(&ctx.global_style())
        .fill(pal.overlay)
        .inner_margin(egui::Margin::same(12));
    if w.raise {
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
        w.raise = false;
    }
    egui::Window::new(
        RichText::new(w.draft.title())
            .font(strong_font(13.0))
            .color(pal.text),
    )
    .id(id)
    .open(&mut open)
    .collapsible(false)
    .resizable(false)
    .default_pos(pos)
    .frame(frame)
    .show(ctx, |ui| {
        ui.horizontal_top(|ui| {
            let left = ui
                .vertical(|ui| {
                    ui.set_width(LEFT_W);
                    egui::ScrollArea::vertical()
                        .id_salt("gen-inputs")
                        .max_height(max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| inputs(state, ui, &pal, &mut w.draft));
                })
                .response
                .rect;
            // a vertical divider as tall as the inputs (a Separator would
            // stretch the window to the screen height)
            let (div, _) = ui.allocate_exact_size(vec2(17.0, left.height()), Sense::hover());
            ui.painter().vline(
                div.center().x,
                div.y_range(),
                Stroke::new(1.0, pal.border_subtle),
            );
            // the preview follows this frame's edits
            let key = cache_key(state, &w.draft);
            if key != w.key {
                w.built = build(state, &w.draft);
                w.key = key;
            }
            ui.vertical(|ui| {
                ui.set_width(RIGHT_W);
                right_column(ui, &pal, &w.draft, &w.built);
            });
        });
        ui.add_space(8.0);
        ui.separator();
        act = footer(ui, &pal, &w.draft, &w.built);
    });
    match act {
        Some(Act::Close) => return false,
        Some(Act::Place) => {
            let o = placement(state);
            if let Some(origin) = w.draft.origin_mut() {
                *origin = o;
            }
        }
        Some(Act::Insert) if insert(state, &w.draft) => return false,
        Some(Act::Insert) | None => {}
    }
    open
}

fn footer(ui: &mut Ui, pal: &Pal, d: &Draft, b: &Built) -> Option<Act> {
    let mut act = None;
    ui.horizontal(|ui| {
        if d.has_origin() {
            let r = ui
                .add(egui::Button::new("Place at Selection").min_size(vec2(0.0, 28.0)))
                .on_hover_text(
                    "Move the insert position below the current selection \
                     (or to the visible canvas area)",
                );
            if r.clicked() {
                act = Some(Act::Place);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(egui::Button::new("Cancel").min_size(vec2(76.0, 28.0)))
                .on_hover_text("Close without changing the document")
                .clicked()
            {
                act = Some(Act::Close);
            }
            let ok = b.plan.is_some();
            let label = d.ok_label();
            let btn = egui::Button::new(
                RichText::new(label)
                    .font(strong_font(12.0))
                    .color(pal.text_on_accent),
            )
            .fill(pal.accent)
            .min_size(vec2(84.0, 28.0));
            let r = ui.add_enabled(ok, btn);
            let r = if ok {
                r.on_hover_text("Apply as one undo step and close")
            } else {
                r.on_disabled_hover_text(
                    b.error
                        .clone()
                        .unwrap_or_else(|| "Nothing to insert.".into()),
                )
            };
            if r.clicked() {
                act = Some(Act::Insert);
            }
        });
    });
    act
}

/// Applies the generator's plan; `true` = done (close the window).
fn insert(state: &mut AppState, d: &Draft) -> bool {
    let b = build(state, d);
    let Some(plan) = b.plan else {
        state.status = b.error.unwrap_or_else(|| "Nothing to insert.".into());
        return false;
    };
    let Some(applied) = state.apply_plan(Ok(plan), false) else {
        return false;
    };
    let ids: Vec<ElemId> = applied
        .inserted
        .iter()
        .skip(b.select_skip)
        .copied()
        .collect();
    if !ids.is_empty() && !matches!(d, Draft::Multiply(_)) {
        state.set_selection(ids);
    }
    if let Some(name) = b.new_page {
        state.toast(
            ToastKind::Success,
            "Faceplate created",
            format!("Visualization {name} was added to the project."),
            None,
        );
    }
    true
}

// ====================================================================== drafts

#[derive(Clone, Debug)]
enum Draft {
    Faceplate(Box<FaceDraft>),
    Button(Box<ButtonDraft>),
    Bar(Box<BarDraft>),
    Nav(NavDraft),
    Grid(Box<GridDraft>),
    Frames(Box<FramesDraft>),
    Multiply(Box<MulDraft>),
}

impl Draft {
    fn tag(&self) -> &'static str {
        match self {
            Draft::Faceplate(_) => "faceplate",
            Draft::Button(_) => "button",
            Draft::Bar(_) => "bar",
            Draft::Nav(_) => "nav",
            Draft::Grid(_) => "grid",
            Draft::Frames(_) => "frames",
            Draft::Multiply(_) => "multiply",
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Draft::Faceplate(_) => "Faceplate from Type",
            Draft::Button(_) => "Composite Button",
            Draft::Bar(_) => "Button Bar",
            Draft::Nav(_) => "Navigation Bar",
            Draft::Grid(_) => "Array Grid",
            Draft::Frames(_) => "Frames for Instances",
            Draft::Multiply(_) => "Multiply Visu Element",
        }
    }

    fn ok_label(&self) -> &'static str {
        match self {
            Draft::Faceplate(d) if d.frame_mode => "Create",
            Draft::Multiply(_) => "Apply",
            _ => "Insert",
        }
    }

    fn has_origin(&self) -> bool {
        !matches!(self, Draft::Multiply(_))
    }

    fn origin_mut(&mut self) -> Option<&mut (i32, i32)> {
        match self {
            Draft::Faceplate(d) => Some(&mut d.origin),
            Draft::Button(d) => Some(&mut d.origin),
            Draft::Bar(d) => Some(&mut d.origin),
            Draft::Nav(d) => Some(&mut d.origin),
            Draft::Grid(d) => Some(&mut d.origin),
            Draft::Frames(d) => Some(&mut d.origin),
            Draft::Multiply(_) => None,
        }
    }
}

/// Where new elements go: below the selection, else the top-left of the
/// visible canvas area (page coordinates).
fn placement(state: &AppState) -> (i32, i32) {
    let Some(p) = &state.project else {
        return (20, 20);
    };
    let Some(pid) = p.active else {
        return (20, 20);
    };
    let sel = state.selection();
    if let Some(b) = p
        .doc
        .page(pid)
        .and_then(|pg| pg.selection_bounds(&sel))
        .filter(|_| !sel.is_empty())
    {
        return (b.x0.round() as i32, b.y1.round() as i32 + 16);
    }
    let (off, zoom) = p
        .views
        .get(&pid)
        .map_or((egui::Vec2::ZERO, 1.0), |v| (v.offset, v.zoom.max(0.05)));
    let x = (-off.x / zoom).max(0.0) as i32 + 20;
    let y = (-off.y / zoom).max(0.0) as i32 + 20;
    (x, y)
}

fn page_names(state: &AppState) -> Vec<String> {
    state
        .project
        .as_ref()
        .map(|p| {
            p.doc
                .pages()
                .iter()
                .map(|pg| pg.name().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn active_page_name(state: &AppState) -> Option<String> {
    let p = state.project.as_ref()?;
    Some(p.doc.page(p.active?)?.name().to_string())
}

fn lines(s: &str) -> Vec<String> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

// ------------------------------------------------------------------ faceplate

#[derive(Clone, Debug)]
struct FaceRow {
    on: bool,
    member: String,
    label: String,
    unit: String,
    format: String,
    kind: FieldKind,
    type_name: String,
}

#[derive(Clone, Debug)]
struct FaceDraft {
    source: String,
    type_name: Option<String>,
    loaded_for: String,
    load_error: Option<String>,
    type_label: String,
    is_fb: bool,
    rows: Vec<FaceRow>,
    picker: bool,
    filter: String,
    columns: i32,
    row_height: i32,
    label_width: i32,
    value_width: i32,
    unit_width: i32,
    title_on: bool,
    title: String,
    look: Look,
    frame_mode: bool,
    visu_name: String,
    parameter: String,
    instances: String,
    frame_columns: i32,
    frame_gap: i32,
    auto: [String; 4],
    origin: (i32, i32),
}

impl FaceDraft {
    fn new(source: Option<String>, origin: (i32, i32)) -> Self {
        FaceDraft {
            source: source.unwrap_or_default(),
            type_name: None,
            loaded_for: String::new(),
            load_error: None,
            type_label: String::new(),
            is_fb: true,
            rows: Vec::new(),
            picker: false,
            filter: String::new(),
            columns: 1,
            row_height: 30,
            label_width: 180,
            value_width: 100,
            unit_width: 40,
            title_on: true,
            title: String::new(),
            look: Look::Clean,
            frame_mode: false,
            visu_name: String::new(),
            parameter: String::new(),
            instances: String::new(),
            frame_columns: 3,
            frame_gap: 10,
            auto: Default::default(),
            origin,
        }
    }
}

// ------------------------------------------------------------------ buttons

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActKind {
    None,
    Tap,
    Toggle,
    Write,
    ChangeVisu,
    OpenDialog,
    ExecuteSt,
}

impl ActKind {
    const ALL: [ActKind; 7] = [
        ActKind::None,
        ActKind::Tap,
        ActKind::Toggle,
        ActKind::Write,
        ActKind::ChangeVisu,
        ActKind::OpenDialog,
        ActKind::ExecuteSt,
    ];
    const BAR: [ActKind; 5] = [
        ActKind::None,
        ActKind::Tap,
        ActKind::Toggle,
        ActKind::ChangeVisu,
        ActKind::OpenDialog,
    ];

    fn label(self) -> &'static str {
        match self {
            ActKind::None => "No action",
            ActKind::Tap => "Tap variable",
            ActKind::Toggle => "Toggle variable",
            ActKind::Write => "Write variable",
            ActKind::ChangeVisu => "Change visualization",
            ActKind::OpenDialog => "Open dialog",
            ActKind::ExecuteSt => "Execute ST code",
        }
    }

    fn needs_variable(self) -> bool {
        matches!(self, ActKind::Tap | ActKind::Toggle | ActKind::Write)
    }

    fn needs_page(self) -> bool {
        matches!(self, ActKind::ChangeVisu | ActKind::OpenDialog)
    }

    fn action(self, arg: &str, numpad: bool) -> ButtonAction {
        let a = arg.trim().to_string();
        match self {
            ActKind::None => ButtonAction::None,
            ActKind::Tap => ButtonAction::Tap(a),
            ActKind::Toggle => ButtonAction::Toggle(a),
            ActKind::Write => ButtonAction::Write {
                variable: a,
                numpad,
            },
            ActKind::ChangeVisu => ButtonAction::ChangeVisu(a),
            ActKind::OpenDialog => ButtonAction::OpenDialog(a),
            ActKind::ExecuteSt => ButtonAction::ExecuteSt(arg.to_string()),
        }
    }
}

const PRESETS: [(ButtonPreset, &str); 4] = [
    (ButtonPreset::Primary, "Primary"),
    (ButtonPreset::Secondary, "Secondary"),
    (ButtonPreset::Danger, "Danger"),
    (ButtonPreset::Outline, "Outline"),
];

#[derive(Clone, Debug)]
struct ButtonDraft {
    caption: String,
    preset: ButtonPreset,
    act: ActKind,
    variable: String,
    numpad: bool,
    target: String,
    code: String,
    width: i32,
    height: i32,
    radius: i32,
    font_size: i32,
    bold: bool,
    disabled_on: bool,
    disabled: String,
    origin: (i32, i32),
}

impl ButtonDraft {
    fn new(origin: (i32, i32)) -> Self {
        ButtonDraft {
            caption: "Start".into(),
            preset: ButtonPreset::Primary,
            act: ActKind::Tap,
            variable: String::new(),
            numpad: true,
            target: String::new(),
            code: String::new(),
            width: 140,
            height: 44,
            radius: 6,
            font_size: 0,
            bold: true,
            disabled_on: false,
            disabled: String::new(),
            origin,
        }
    }
}

#[derive(Clone, Debug)]
struct BarItem {
    caption: String,
    act: ActKind,
    arg: String,
}

#[derive(Clone, Debug)]
struct BarDraft {
    items: Vec<BarItem>,
    preset: ButtonPreset,
    width: i32,
    height: i32,
    gap: i32,
    vertical: bool,
    origin: (i32, i32),
}

impl BarDraft {
    fn new(origin: (i32, i32)) -> Self {
        let items = ["Start", "Stop", "Reset"]
            .iter()
            .map(|c| BarItem {
                caption: (*c).to_string(),
                act: ActKind::Tap,
                arg: String::new(),
            })
            .collect();
        BarDraft {
            items,
            preset: ButtonPreset::Secondary,
            width: 120,
            height: 40,
            gap: 8,
            vertical: false,
            origin,
        }
    }
}

#[derive(Clone, Debug)]
struct NavDraft {
    width: i32,
    height: i32,
    gap: i32,
    vertical: bool,
    origin: (i32, i32),
}

impl NavDraft {
    fn new(origin: (i32, i32)) -> Self {
        NavDraft {
            width: 120,
            height: 40,
            gap: 8,
            vertical: false,
            origin,
        }
    }
}

// ------------------------------------------------------------------ array grid

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InKind {
    None,
    Numpad,
    Keypad,
}

impl InKind {
    fn label(self) -> &'static str {
        match self {
            InKind::None => "Display",
            InKind::Numpad => "Numpad",
            InKind::Keypad => "Keyboard",
        }
    }

    fn input(self) -> ValueInput {
        match self {
            InKind::None => ValueInput::None,
            InKind::Numpad => ValueInput::Numpad {
                min: String::new(),
                max: String::new(),
            },
            InKind::Keypad => ValueInput::Keypad,
        }
    }
}

#[derive(Clone, Debug)]
struct GridCol {
    on: bool,
    member: String,
    header: String,
    format: String,
    width: i32,
    input: InKind,
}

#[derive(Clone, Debug)]
struct GridDraft {
    array: String,
    loaded_for: String,
    load_error: Option<String>,
    bounds: Option<(i64, i64)>,
    first: i32,
    last: i32,
    cols: Vec<GridCol>,
    header: bool,
    index_on: bool,
    index_width: i32,
    row_height: i32,
    gap: i32,
    origin: (i32, i32),
}

impl GridDraft {
    fn new(array: Option<String>, origin: (i32, i32)) -> Self {
        GridDraft {
            array: array.unwrap_or_default(),
            loaded_for: String::new(),
            load_error: None,
            bounds: None,
            first: 1,
            last: 3,
            cols: Vec::new(),
            header: true,
            index_on: true,
            index_width: 30,
            row_height: 28,
            gap: 4,
            origin,
        }
    }
}

// ------------------------------------------------------------------ frames

#[derive(Clone, Debug)]
struct FramesDraft {
    visu: String,
    instances: String,
    columns: i32,
    gap_x: i32,
    gap_y: i32,
    size_on: bool,
    width: i32,
    height: i32,
    origin: (i32, i32),
}

impl FramesDraft {
    fn new(state: &AppState, origin: (i32, i32)) -> Self {
        let visu = frame_targets(state)
            .into_iter()
            .next()
            .map(|t| t.0)
            .unwrap_or_default();
        FramesDraft {
            visu,
            instances: String::new(),
            columns: 3,
            gap_x: 10,
            gap_y: 10,
            size_on: false,
            width: 300,
            height: 200,
            origin,
        }
    }
}

/// Pages usable as frame targets: `(name, parameters)`.
fn frame_targets(state: &AppState) -> Vec<(String, Vec<visusys_model::frames::FrameParameter>)> {
    let Some(p) = &state.project else {
        return Vec::new();
    };
    p.doc
        .pages()
        .iter()
        .filter(|pg| Some(pg.id()) != p.active)
        .filter_map(|pg| {
            let params = visusys_model::frames::interface_frame_parameters(pg.interface());
            (!params.is_empty()).then(|| (pg.name().to_string(), params))
        })
        .collect()
}

// ------------------------------------------------------------------ multiply

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RwKind {
    None,
    Indices,
    Suffix,
    Substitute,
    Placeholders,
}

impl RwKind {
    const ALL: [RwKind; 5] = [
        RwKind::None,
        RwKind::Indices,
        RwKind::Suffix,
        RwKind::Substitute,
        RwKind::Placeholders,
    ];

    fn label(self) -> &'static str {
        match self {
            RwKind::None => "Keep bindings",
            RwKind::Indices => "Increment array indices",
            RwKind::Suffix => "Increment name suffix",
            RwKind::Substitute => "Substitute instance paths",
            RwKind::Placeholders => "Replace $FIRSTDIM$ / $SECONDDIM$",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TxKind {
    None,
    Counter,
    LastNumber,
}

impl TxKind {
    fn label(self) -> &'static str {
        match self {
            TxKind::None => "Keep texts",
            TxKind::Counter => "Replace a counter token",
            TxKind::LastNumber => "Increment the last number",
        }
    }
}

#[derive(Clone, Debug)]
struct MulDraft {
    rows: i32,
    cols: i32,
    gap_x: i32,
    gap_y: i32,
    order: FillOrder,
    rw: RwKind,
    under: String,
    occurrence: Occurrence,
    dim: i32,
    step: i32,
    suffix_path: String,
    sub_from: String,
    sub_to: String,
    ph_start: i32,
    tx: TxKind,
    token: String,
    t_start: i32,
    t_step: i32,
    t_width: i32,
}

impl MulDraft {
    fn new(state: &AppState) -> Self {
        // pick a sensible rewrite from the selection's bindings
        let mut rw = RwKind::None;
        let mut texts = Vec::new();
        if let Some(p) = &state.project
            && let Some(pg) = p.active.and_then(|a| p.doc.page(a))
        {
            for id in state.selection() {
                if let Ok(e) = pg.extract(id) {
                    texts.extend(
                        visusys_edit::bindings::bindings(p.doc.repo(), &e)
                            .into_iter()
                            .map(|b| b.text),
                    );
                }
            }
        }
        if texts.iter().any(|t| t.contains("$FIRSTDIM$")) {
            rw = RwKind::Placeholders;
        } else if texts.iter().any(|t| t.contains('[')) {
            rw = RwKind::Indices;
        }
        MulDraft {
            rows: 1,
            cols: 3,
            gap_x: 10,
            gap_y: 10,
            order: FillOrder::RowMajor,
            rw,
            under: String::new(),
            occurrence: Occurrence::First,
            dim: 0,
            step: 1,
            suffix_path: String::new(),
            sub_from: String::new(),
            sub_to: String::new(),
            ph_start: 1,
            tx: TxKind::None,
            token: "{n}".into(),
            t_start: 1,
            t_step: 1,
            t_width: 1,
        }
    }
}

// ====================================================================== building

#[derive(Clone, Debug)]
enum PShape {
    Rect { radius: f32 },
    Ellipse,
    Frame,
    Ghost,
    Original,
    Image,
}

#[derive(Clone, Debug)]
struct PItem {
    r: MRect,
    shape: PShape,
    fill: Option<Color32>,
    stroke: Option<Color32>,
    text: String,
    text_color: Color32,
    font_px: f32,
    align: Align2,
}

impl PItem {
    fn plain(r: MRect, shape: PShape, text: String) -> PItem {
        PItem {
            r,
            shape,
            fill: None,
            stroke: None,
            text,
            text_color: Color32::from_rgb(0x20, 0x21, 0x24),
            font_px: 12.0,
            align: Align2::CENTER_CENTER,
        }
    }
}

#[derive(Clone, Debug)]
struct Note {
    err: bool,
    text: String,
}

#[derive(Clone, Debug)]
struct CopyRow {
    n: usize,
    cell: String,
    pos: (i32, i32),
    bindings: Vec<(String, Vec<String>)>,
    texts: Vec<String>,
}

#[derive(Default)]
struct Built {
    plan: Option<Plan>,
    error: Option<String>,
    items: Vec<PItem>,
    context: Vec<MRect>,
    notes: Vec<Note>,
    copies: Vec<CopyRow>,
    select_skip: usize,
    new_page: Option<String>,
    caption: String,
}

impl Built {
    fn fail(msg: impl Into<String>) -> Built {
        Built {
            error: Some(msg.into()),
            ..Built::default()
        }
    }
}

struct Env<'a> {
    doc: &'a Document,
    page: PageId,
    index: Option<Arc<SymbolIndex>>,
    sel: Vec<ElemId>,
    page_name: String,
}

fn env(state: &AppState) -> Result<Env<'_>, String> {
    let p = state
        .project
        .as_ref()
        .ok_or_else(|| "Open or create a project first.".to_string())?;
    let page = p
        .active
        .filter(|a| p.doc.page(*a).is_some())
        .ok_or_else(|| "Open a visualization first.".to_string())?;
    let page_name = p
        .doc
        .page(page)
        .map(|pg| pg.name().to_string())
        .unwrap_or_default();
    Ok(Env {
        doc: &p.doc,
        page,
        index: state.symbols.index(),
        sel: state.selection(),
        page_name,
    })
}

fn cache_key(state: &AppState, d: &Draft) -> String {
    let (rev, page) = state
        .project
        .as_ref()
        .map_or((0, None), |p| (p.doc.revision(), p.active));
    let ix = state
        .symbols
        .index
        .as_ref()
        .map_or(0, |i| Arc::as_ptr(i) as usize);
    format!("{d:?}|{rev}|{page:?}|{:?}|{ix}", state.selection())
}

fn build(state: &AppState, d: &Draft) -> Built {
    let env = match env(state) {
        Ok(e) => e,
        Err(e) => return Built::fail(e),
    };
    match d {
        Draft::Faceplate(d) => build_faceplate(&env, d),
        Draft::Button(d) => build_button(&env, d),
        Draft::Bar(d) => build_bar(&env, d),
        Draft::Nav(d) => build_nav(&env, d),
        Draft::Grid(d) => build_grid(&env, d),
        Draft::Frames(d) => build_frames(&env, d),
        Draft::Multiply(d) => build_multiply(&env, d),
    }
}

/// Common tail: plan → preview items of the inserted elements.
fn finish(env: &Env<'_>, plan: EditResult<Plan>, notes: Vec<Note>) -> Built {
    match plan {
        Err(e) => Built {
            error: Some(edit_reason(&e)),
            notes,
            ..Built::default()
        },
        Ok(plan) => {
            let mut items = Vec::new();
            for op in &plan.ops {
                if let Op::Insert { elements, .. } | Op::AddPage { elements, .. } = op {
                    for e in elements {
                        element_items(env.doc.repo(), e, (0, 0), &mut items);
                    }
                }
            }
            Built {
                caption: plan.summary().describe(),
                plan: Some(plan),
                items,
                context: page_context(env),
                notes,
                ..Built::default()
            }
        }
    }
}

fn page_context(env: &Env<'_>) -> Vec<MRect> {
    env.doc
        .page(env.page)
        .map(|pg| {
            pg.roots()
                .iter()
                .filter_map(|&id| pg.absolute_frame(id))
                .collect()
        })
        .unwrap_or_default()
}

fn validate_note(
    index: Option<&SymbolIndex>,
    what: &str,
    text: &str,
    filter: TypeFilter,
    write: bool,
) -> Option<Note> {
    let ix = index?;
    let (err, msg) = crate::symbols::validate(ix, text, filter, write)?;
    Some(Note {
        err,
        text: format!("{what}: {msg}"),
    })
}

// ------------------------------------------------------------------ faceplate build

fn resolve_type(ix: &SymbolIndex, source: &str, type_name: Option<&str>) -> Result<usize, String> {
    let app = ix.app();
    if let Some(t) = type_name {
        return app
            .registry
            .by_name(t.trim())
            .first()
            .copied()
            .ok_or_else(|| format!("Type {t} is not in the project variables."));
    }
    if source.trim().is_empty() {
        return Err("Pick a function block or structure instance.".into());
    }
    let a = ix.analyze(source.trim(), &ExprContext::default());
    let ValueType::Ty(t) = &a.value_type else {
        return Err(a.diagnostics.first().map_or_else(
            || format!("Cannot resolve {}.", source.trim()),
            |d| format!("{}.", d.message.trim_end_matches('.')),
        ));
    };
    let mut cur = app.unalias(t);
    for _ in 0..8 {
        match cur {
            Ty::Reference(x) | Ty::Pointer(x) => cur = app.unalias(x),
            _ => break,
        }
    }
    match cur {
        Ty::Def(id) => Ok(*id),
        _ => Err(format!(
            "{} is a {}, not a function block or structure.",
            source.trim(),
            a.type_name
        )),
    }
}

fn unique_page_name(doc: &Document, base: &str) -> String {
    if doc.page_by_name(base).is_none() {
        return base.to_string();
    }
    (2..1000)
        .map(|k| format!("{base}_{k}"))
        .find(|n| doc.page_by_name(n).is_none())
        .unwrap_or_else(|| format!("{base}_new"))
}

/// Re-reads the member rows of the faceplate source.
fn reload_face_rows(doc: &Document, ix: &SymbolIndex, d: &mut FaceDraft) {
    d.rows.clear();
    d.load_error = None;
    let src = d.source.trim().to_string();
    // a type name instead of an instance: frame mode
    if d.type_name.is_none()
        && !src.is_empty()
        && ix.find(&src).is_none()
        && !ix.app().registry.by_name(&src).is_empty()
    {
        d.type_name = Some(src.clone());
        d.source.clear();
        d.frame_mode = true;
    }
    let src = d.source.trim().to_string();
    if src.is_empty() && d.type_name.is_none() {
        return;
    }
    let tid = match resolve_type(ix, &src, d.type_name.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            d.load_error = Some(e);
            return;
        }
    };
    let app = ix.app();
    let def = app.registry.get(tid);
    d.type_label = def.name.clone();
    d.is_fb = !matches!(def.kind, DefKind::Struct | DefKind::Union);
    let names: Vec<String> = app
        .all_members(tid)
        .iter()
        .filter(|m| m.is_bindable() && !m.hidden && m.property.is_none())
        .map(|m| m.name.clone())
        .collect();
    let probe = |members: Option<Vec<String>>| FaceplateSpec {
        instance: src.clone(),
        type_name: d.type_name.clone(),
        members,
        frame: Some(FrameOptions {
            visu_name: "__visusys_probe__".into(),
            parameter: "p".into(),
        }),
        ..FaceplateSpec::default()
    };
    let defaults: Vec<String> = generate::faceplate(doc, None, ix, &probe(None))
        .map(|f| f.fields.into_iter().map(|f| f.member).collect())
        .unwrap_or_default();
    match generate::faceplate(doc, None, ix, &probe(Some(names))) {
        Ok(f) => {
            d.rows = f
                .fields
                .into_iter()
                .map(|f| FaceRow {
                    on: defaults.iter().any(|m| m.eq_ignore_ascii_case(&f.member)),
                    unit: f.unit.clone().unwrap_or_default(),
                    label: f.label,
                    format: f.format,
                    kind: f.kind,
                    type_name: f.type_name,
                    member: f.member,
                })
                .collect();
        }
        Err(e) => d.load_error = Some(edit_reason(&e)),
    }
    // defaults that follow the source until the user edits them
    let short = d
        .type_label
        .trim_start_matches("FB_")
        .trim_start_matches("ST_")
        .to_string();
    let title = if src.is_empty() {
        short.clone()
    } else {
        ix.find(&src)
            .and_then(|id| ix.entry(id).doc.clone())
            .map(|doc| generate::faceplate::label_and_unit(&doc).0)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| src.rsplit('.').next().unwrap_or(&src).to_string())
    };
    let visu = unique_page_name(doc, &format!("Faceplate_{short}"));
    let param = format!("{}{short}", if d.is_fb { "fb" } else { "st" });
    let fresh = [title, visu, param, src.clone()];
    let cur = [
        &mut d.title,
        &mut d.visu_name,
        &mut d.parameter,
        &mut d.instances,
    ];
    for (k, slot) in cur.into_iter().enumerate() {
        if slot.trim().is_empty() || *slot == d.auto[k] {
            slot.clone_from(&fresh[k]);
        }
    }
    d.auto = fresh;
}

/// Applies the edited labels, formats and units of the member table to the
/// generated elements (rows are laid out exactly like
/// `generate::faceplate`: optional title, then per field the label, the
/// value and the unit — or the label and the toggle/lamp).
fn apply_overrides(
    repo: &Repository,
    spec: &FaceplateSpec,
    fields: &[FaceplateField],
    rows: &[&FaceRow],
    elements: &mut Vec<Element>,
) -> EditResult<()> {
    let text = |e: &Element| e.member_str(ids::TEXT).unwrap_or_default().to_string();
    let mut i = usize::from(spec.title.is_some());
    let mut remove = Vec::new();
    let mut add: Vec<(usize, Element)> = Vec::new();
    for f in fields {
        let Some(row) = rows
            .iter()
            .find(|r| r.member.eq_ignore_ascii_case(&f.member))
        else {
            return Ok(());
        };
        let has_label = f.kind != FieldKind::Value || spec.label_width > 0;
        if has_label {
            let Some(l) = elements.get_mut(i) else {
                return Ok(());
            };
            if text(l) != f.label {
                return Ok(()); // layout differs from what we expect: leave as generated
            }
            if row.label != f.label {
                generate::set_text(repo, l, &row.label)?;
            }
            i += 1;
        }
        if f.kind != FieldKind::Value {
            i += 1;
            continue;
        }
        let Some(v) = elements.get_mut(i) else {
            return Ok(());
        };
        if text(v) != f.format {
            return Ok(());
        }
        if !row.format.trim().is_empty() && row.format != f.format {
            generate::set_text(repo, v, row.format.trim())?;
        }
        let vr = geometry::frame(v);
        i += 1;
        let gen_unit = f.unit.clone().unwrap_or_default();
        let want = row.unit.trim();
        if !gen_unit.is_empty() && spec.unit_width > 0 {
            if want.is_empty() {
                remove.push(i);
            } else if want != gen_unit
                && let Some(u) = elements.get_mut(i)
            {
                generate::set_text(repo, u, want)?;
            }
            i += 1;
        } else if !want.is_empty() && spec.unit_width > 0 {
            let r = MRect::new(vr.x + vr.w + 4, vr.y, spec.unit_width, vr.h);
            let mut u = generate::placed(keys::LABEL, r)?;
            generate::set_text(repo, &mut u, want)?;
            generate::set_h_align(repo, &mut u, "LEFT")?;
            add.push((i, u));
        }
    }
    // indexes refer to the original list: apply from the back
    let mut edits: Vec<(usize, Option<Element>)> = remove.into_iter().map(|k| (k, None)).collect();
    edits.extend(add.into_iter().map(|(k, e)| (k, Some(e))));
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    for (k, e) in edits {
        match e {
            None if k < elements.len() => {
                elements.remove(k);
            }
            Some(e) => elements.insert(k.min(elements.len()), e),
            None => {}
        }
    }
    Ok(())
}

fn build_faceplate(env: &Env<'_>, d: &FaceDraft) -> Built {
    let Some(ix) = env.index.as_deref() else {
        return Built::fail(NO_SYMBOLS);
    };
    if d.rows.is_empty() {
        return Built::fail(
            d.load_error
                .clone()
                .unwrap_or_else(|| "Pick a function block or structure instance.".into()),
        );
    }
    let chosen: Vec<&FaceRow> = d.rows.iter().filter(|r| r.on).collect();
    if chosen.is_empty() {
        return Built::fail("Select at least one member to show.");
    }
    let mut notes = Vec::new();
    if let Some(n) = validate_note(Some(ix), "Instance", &d.source, TypeFilter::Any, false) {
        notes.push(n);
    }
    let instances = if d.frame_mode {
        lines(&d.instances)
    } else {
        Vec::new()
    };
    let spec = FaceplateSpec {
        instance: d.source.trim().to_string(),
        type_name: d.type_name.clone(),
        members: Some(chosen.iter().map(|r| r.member.clone()).collect()),
        origin: if d.frame_mode {
            Point::new(10, 10)
        } else {
            Point::new(d.origin.0, d.origin.1)
        },
        columns: d.columns.max(1) as u32,
        row_height: d.row_height,
        label_width: d.label_width,
        value_width: d.value_width,
        unit_width: d.unit_width,
        title: (d.title_on && !d.title.trim().is_empty()).then(|| d.title.trim().to_string()),
        look: d.look,
        frame: d.frame_mode.then(|| FrameOptions {
            visu_name: d.visu_name.trim().to_string(),
            parameter: d.parameter.trim().to_string(),
        }),
        frame_instances: instances.clone(),
        frame_layout: FrameLayout {
            origin: Some(Point::new(d.origin.0, d.origin.1)),
            size: None,
            columns: d.frame_columns.max(1) as u32,
            gap_x: d.frame_gap,
            gap_y: d.frame_gap,
        },
        ..FaceplateSpec::default()
    };
    let mut fp = match generate::faceplate(env.doc, Some(env.page), ix, &spec) {
        Ok(f) => f,
        Err(e) => {
            return Built {
                error: Some(edit_reason(&e)),
                notes,
                ..Built::default()
            };
        }
    };
    if let Err(e) = apply_overrides(env.doc.repo(), &spec, &fp.fields, &chosen, &mut fp.elements) {
        return Built::fail(edit_reason(&e));
    }
    let mut plan = fp.plan;
    if let Some(Op::Insert { elements, .. } | Op::AddPage { elements, .. }) = plan.ops.first_mut() {
        elements.clone_from(&fp.elements);
    }
    if d.frame_mode {
        for inst in &instances {
            let f = TypeFilter::Named(d.type_label.clone());
            notes.extend(validate_note(Some(ix), inst, inst, f, false));
        }
        let name = d.visu_name.trim().to_string();
        let mut items = Vec::new();
        for e in &fp.elements {
            element_items(env.doc.repo(), e, (0, 0), &mut items);
        }
        notes.push(Note {
            err: false,
            text: format!(
                "Creates visualization {name} with VAR_IN_OUT {} : {}; {} frame(s) on {}.",
                d.parameter.trim(),
                d.type_label,
                fp.frames.len(),
                env.page_name
            ),
        });
        return Built {
            caption: plan.summary().describe(),
            plan: Some(plan),
            items,
            context: Vec::new(),
            notes,
            select_skip: fp.elements.len(),
            new_page: Some(name),
            ..Built::default()
        };
    }
    finish(env, Ok(plan), notes)
}

// ------------------------------------------------------------------ other builds

fn button_notes(env: &Env<'_>, what: &str, act: ActKind, arg: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    if act.needs_variable() {
        if arg.trim().is_empty() {
            notes.push(Note {
                err: false,
                text: format!("{what}: the action has no variable yet."),
            });
        } else {
            let f = if act == ActKind::Write {
                TypeFilter::Any
            } else {
                TypeFilter::Bool
            };
            notes.extend(validate_note(env.index.as_deref(), what, arg, f, true));
        }
    }
    if act.needs_page() {
        if arg.trim().is_empty() {
            notes.push(Note {
                err: false,
                text: format!("{what}: choose the target visualization."),
            });
        } else if env.doc.page_by_name(arg.trim()).is_none() {
            notes.push(Note {
                err: false,
                text: format!(
                    "{what}: {} is not a visualization of this project.",
                    arg.trim()
                ),
            });
        }
    }
    notes
}

fn build_button(env: &Env<'_>, d: &ButtonDraft) -> Built {
    let arg = match d.act {
        ActKind::ChangeVisu | ActKind::OpenDialog => &d.target,
        ActKind::ExecuteSt => &d.code,
        _ => &d.variable,
    };
    let mut b = CompositeButton::preset(
        d.preset,
        &d.caption,
        MRect::new(d.origin.0, d.origin.1, d.width, d.height),
        d.act.action(arg, d.numpad),
    );
    b.radius = d.radius.max(0);
    b.bold = d.bold;
    b.font_size = (d.font_size > 0).then_some(d.font_size);
    b.disabled_expr =
        (d.disabled_on && !d.disabled.trim().is_empty()).then(|| d.disabled.trim().to_string());
    let mut notes = button_notes(env, "Action", d.act, arg);
    if d.caption.trim().is_empty() {
        notes.push(Note {
            err: false,
            text: "The caption is empty.".into(),
        });
    }
    if d.disabled_on {
        notes.extend(validate_note(
            env.index.as_deref(),
            "Disabled when",
            &d.disabled,
            TypeFilter::Bool,
            false,
        ));
    }
    finish(
        env,
        generate::composite_button(env.doc, env.page, &b),
        notes,
    )
}

fn bar_layout(origin: (i32, i32), w: i32, h: i32, gap: i32, vertical: bool) -> BarLayout {
    BarLayout {
        origin: Point::new(origin.0, origin.1),
        width: w,
        height: h,
        gap,
        vertical,
    }
}

fn build_bar(env: &Env<'_>, d: &BarDraft) -> Built {
    let items: Vec<(String, ButtonAction)> = d
        .items
        .iter()
        .map(|i| (i.caption.clone(), i.act.action(&i.arg, true)))
        .collect();
    let mut notes = Vec::new();
    for (k, i) in d.items.iter().enumerate() {
        notes.extend(button_notes(
            env,
            &format!("Button {}", k + 1),
            i.act,
            &i.arg,
        ));
    }
    let layout = bar_layout(d.origin, d.width, d.height, d.gap, d.vertical);
    finish(
        env,
        generate::button_bar(env.doc, env.page, &items, &layout, d.preset),
        notes,
    )
}

fn build_nav(env: &Env<'_>, d: &NavDraft) -> Built {
    let layout = bar_layout(d.origin, d.width, d.height, d.gap, d.vertical);
    finish(
        env,
        generate::navigation_bar(env.doc, env.page, &layout),
        Vec::new(),
    )
}

/// Bounds and scalar members of an array's element type.
type ArrayInfo = (Option<(i64, i64)>, Vec<(String, String, String)>);

fn array_info(ix: &SymbolIndex, path: &str) -> Result<ArrayInfo, String> {
    let a = ix.analyze(path.trim(), &ExprContext::default());
    let ValueType::Ty(t) = &a.value_type else {
        return Err(a.diagnostics.first().map_or_else(
            || format!("Cannot resolve {}.", path.trim()),
            |d| format!("{}.", d.message.trim_end_matches('.')),
        ));
    };
    let app = ix.app();
    let Ty::Array { dims, elem } = app.unalias(t) else {
        return Err(format!(
            "{} is a {}, not an array.",
            path.trim(),
            a.type_name
        ));
    };
    let bounds = dims.first().and_then(|d| Some((d.lo?, d.hi?)));
    let et = app.unalias(elem);
    let info = |ty: &Ty, class: TypeClass| {
        let elementary: Option<Elementary> = match app.unalias(ty) {
            Ty::Elem(e) => Some(*e),
            Ty::Subrange { base, .. } => Some(*base),
            _ => None,
        };
        visusys_symbols::format::default_format(
            visusys_symbols::format::VarTypeInfo { class, elementary },
            false,
        )
    };
    let class = app.class_of(et);
    let mut members = Vec::new();
    if class.is_scalar() {
        members.push((String::new(), "Value".to_string(), info(et, class)));
    } else if let Ty::Def(id) = et {
        for m in app.all_members(*id) {
            if !m.is_bindable() || m.hidden || m.property.is_some() {
                continue;
            }
            let c = app.class_of(&m.ty);
            if !c.is_scalar() {
                continue;
            }
            let header = m
                .doc
                .as_deref()
                .map(|d| generate::faceplate::label_and_unit(d).0)
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| m.name.clone());
            members.push((m.name.clone(), header, info(&m.ty, c)));
        }
    }
    Ok((bounds, members))
}

fn reload_grid(ix: &SymbolIndex, d: &mut GridDraft) {
    d.load_error = None;
    if d.array.trim().is_empty() {
        return;
    }
    match array_info(ix, &d.array) {
        Ok((bounds, members)) => {
            d.bounds = bounds;
            if let Some((lo, hi)) = bounds {
                d.first = lo as i32;
                d.last = hi.min(lo + 99) as i32;
            }
            d.cols = members
                .into_iter()
                .enumerate()
                .map(|(k, (member, header, format))| GridCol {
                    on: k < 6,
                    member,
                    header,
                    format,
                    width: 90,
                    input: InKind::None,
                })
                .collect();
        }
        Err(e) => {
            d.bounds = None;
            d.load_error = Some(e);
        }
    }
}

fn build_grid(env: &Env<'_>, d: &GridDraft) -> Built {
    let mut notes = Vec::new();
    if d.array.trim().is_empty() {
        return Built::fail("Enter the array variable.");
    }
    if let Some(e) = &d.load_error {
        notes.push(Note {
            err: true,
            text: e.clone(),
        });
    }
    if let Some((lo, hi)) = d.bounds
        && (i64::from(d.first) < lo || i64::from(d.last) > hi)
    {
        notes.push(Note {
            err: false,
            text: format!("The index range is outside the array bounds [{lo}..{hi}]."),
        });
    }
    let columns: Vec<GridColumn> = if d.cols.is_empty() {
        // no symbols: one column over the array elements themselves
        vec![GridColumn {
            header: "Value".into(),
            member: String::new(),
            format: "%s".into(),
            width: 90,
            input: ValueInput::None,
        }]
    } else {
        d.cols
            .iter()
            .filter(|c| c.on)
            .map(|c| GridColumn {
                header: c.header.clone(),
                member: c.member.clone(),
                format: c.format.clone(),
                width: c.width.max(1),
                input: c.input.input(),
            })
            .collect()
    };
    let g = ArrayGrid {
        array: d.array.trim().to_string(),
        first: i64::from(d.first),
        last: i64::from(d.last),
        columns,
        origin: Point::new(d.origin.0, d.origin.1),
        row_height: d.row_height,
        gap: d.gap,
        header: d.header,
        index_width: if d.index_on { d.index_width } else { 0 },
    };
    finish(env, generate::array_grid(env.doc, env.page, &g), notes)
}

fn build_frames(env: &Env<'_>, d: &FramesDraft) -> Built {
    let instances = lines(&d.instances);
    let mut notes = Vec::new();
    let ty = env
        .doc
        .page_by_name(d.visu.trim())
        .and_then(|p| {
            visusys_model::frames::interface_frame_parameters(p.interface())
                .into_iter()
                .find(|p| p.scope == visusys_model::frames::ParamScope::VarInOut)
        })
        .map(|p| p.iec_type);
    for i in &instances {
        let f = ty.clone().map_or(TypeFilter::Any, TypeFilter::Named);
        notes.extend(validate_note(env.index.as_deref(), i, i, f, false));
    }
    let layout = FrameLayout {
        origin: Some(Point::new(d.origin.0, d.origin.1)),
        size: d.size_on.then_some((d.width, d.height)),
        columns: d.columns.max(1) as u32,
        gap_x: d.gap_x,
        gap_y: d.gap_y,
    };
    finish(
        env,
        generate::frames_for_instances(env.doc, env.page, d.visu.trim(), &instances, &layout),
        notes,
    )
}

fn mul_spec(d: &MulDraft) -> ArraySpec {
    let opt = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    ArraySpec {
        rows: d.rows.max(1) as u32,
        cols: d.cols.max(1) as u32,
        gap_x: d.gap_x,
        gap_y: d.gap_y,
        order: d.order,
        rewrite: match d.rw {
            RwKind::None => Rewrite::None,
            RwKind::Indices => Rewrite::IncrementIndices {
                under: opt(&d.under),
                occurrence: d.occurrence,
                dim: (d.dim > 0).then(|| (d.dim - 1) as usize),
                step: i64::from(d.step),
            },
            RwKind::Suffix => Rewrite::IncrementNameSuffix {
                path: d.suffix_path.trim().to_string(),
                step: i64::from(d.step),
            },
            RwKind::Substitute => Rewrite::Substitute {
                from: d.sub_from.trim().to_string(),
                to: lines(&d.sub_to),
            },
            RwKind::Placeholders => Rewrite::Placeholders {
                start: i64::from(d.ph_start),
            },
        },
        text: match d.tx {
            TxKind::None => TextRewrite::None,
            TxKind::Counter => TextRewrite::Counter {
                token: d.token.clone(),
                start: i64::from(d.t_start),
                step: i64::from(d.t_step),
                width: d.t_width.max(0) as usize,
            },
            TxKind::LastNumber => TextRewrite::IncrementLastNumber {
                step: i64::from(d.t_step),
            },
        },
    }
}

fn build_multiply(env: &Env<'_>, d: &MulDraft) -> Built {
    if env.sel.is_empty() {
        return Built::fail("Select the element(s) to multiply first.");
    }
    let spec = mul_spec(d);
    let (plan, preview) = match duplicate::array_duplicate(
        env.doc,
        env.page,
        &env.sel,
        &spec,
        env.index.as_deref(),
    ) {
        Ok(x) => x,
        Err(e) => return Built::fail(edit_reason(&e)),
    };
    let Some(pg) = env.doc.page(env.page) else {
        return Built::fail("Open a visualization first.");
    };
    let tops = pg.top_level_of(&env.sel);
    let frames: Vec<MRect> = tops
        .iter()
        .filter_map(|&id| pg.absolute_frame(id))
        .collect();
    let origin = pg
        .selection_bounds(&env.sel)
        .map_or((0, 0), |b| (b.x0.round() as i32, b.y0.round() as i32));
    let mut items = Vec::new();
    for (k, f) in frames.iter().enumerate() {
        items.push(PItem::plain(
            *f,
            PShape::Original,
            if k == 0 { "#0".into() } else { String::new() },
        ));
    }
    let mut copies = Vec::new();
    for c in &preview.copies {
        if c.n > 0 {
            for (k, f) in frames.iter().enumerate() {
                items.push(PItem::plain(
                    f.translated(c.offset.0, c.offset.1),
                    PShape::Ghost,
                    if k == 0 {
                        format!("#{}", c.n)
                    } else {
                        String::new()
                    },
                ));
            }
        }
        copies.push(CopyRow {
            n: c.n,
            cell: format!("{}, {}", c.row + 1, c.col + 1),
            pos: (origin.0 + c.offset.0, origin.1 + c.offset.1),
            bindings: c
                .bindings
                .iter()
                .map(|b| (b.after.clone(), b.problems.clone()))
                .collect(),
            texts: c.texts.iter().map(|t| t.1.clone()).collect(),
        });
    }
    let mut notes = Vec::new();
    if preview.problems > 0 {
        notes.push(Note {
            err: true,
            text: format!(
                "{} rewritten binding(s) do not resolve; they are marked in the table.",
                preview.problems
            ),
        });
    }
    if !preview.validated {
        notes.push(Note {
            err: false,
            text: "Import the project variables to validate the rewritten bindings.".into(),
        });
    }
    let context = page_context(env)
        .into_iter()
        .filter(|r| !frames.contains(r))
        .collect();
    Built {
        caption: plan.summary().describe(),
        plan: Some(plan),
        items,
        context,
        notes,
        copies,
        ..Built::default()
    }
}

// ====================================================================== preview

struct TypeNames {
    label: String,
    lamp: String,
    image: String,
    frame: String,
    invisible: String,
}

fn types() -> &'static TypeNames {
    static T: OnceLock<TypeNames> = OnceLock::new();
    T.get_or_init(|| {
        let tn = |k: &str| {
            generate::template(k)
                .map(|e| e.type_name().to_string())
                .unwrap_or_default()
        };
        TypeNames {
            label: tn(keys::LABEL),
            lamp: tn(keys::LAMP),
            image: tn(keys::IMAGE),
            frame: tn(keys::FRAME),
            invisible: tn(keys::INVISIBLE_INPUT),
        }
    })
}

fn argb(c: &ColorValue) -> Option<Color32> {
    let v = c.argb();
    let a = (v >> 24) as u8;
    (a > 0).then(|| Color32::from_rgba_unmultiplied((v >> 16) as u8, (v >> 8) as u8, v as u8, a))
}

fn prop_color(repo: &Repository, e: &Element, id: u32) -> Option<Color32> {
    match props::get(repo, e, id) {
        PropValue::Color(c) => argb(&c),
        _ => None,
    }
}

/// Schematic items of a detached element (page coordinates; `off` = the
/// parent group's position).
fn element_items(repo: &Repository, e: &Element, off: (i32, i32), out: &mut Vec<PItem>) {
    let f = geometry::frame(e);
    let r = MRect::new(f.x + off.0, f.y + off.1, f.w, f.h);
    if e.is_group() {
        for c in e.children() {
            element_items(repo, &c, (r.x, r.y), out);
        }
        return;
    }
    let t = types();
    let tn = e.type_name();
    if tn == t.invisible {
        return;
    }
    if let PropValue::Expression(x) = props::get(repo, e, ids::INVISIBLE)
        && !props::expression_is_empty(&x)
    {
        return; // state overlays (pressed / disabled)
    }
    if tn == t.frame {
        let refs = visusys_model::frames::frame_references(e);
        let text = refs
            .first()
            .map(|r| {
                let inst = r
                    .parameters
                    .iter()
                    .find_map(|p| p.value_expression.clone().filter(|v| !v.trim().is_empty()))
                    .unwrap_or_default();
                format!("{}\n{inst}", r.visu_name)
            })
            .unwrap_or_default();
        out.push(PItem::plain(r, PShape::Frame, text));
        return;
    }
    if tn == t.image {
        out.push(PItem::plain(r, PShape::Image, String::new()));
        return;
    }
    let shape = if tn == t.lamp {
        PShape::Ellipse
    } else {
        match geometry::shape_kind(e) {
            ShapeKind::Ellipse => PShape::Ellipse,
            ShapeKind::RoundedRectangle { radius } => PShape::Rect {
                radius: radius as f32,
            },
            _ => PShape::Rect { radius: 0.0 },
        }
    };
    let flag = |id: u32| match props::get(repo, e, id) {
        PropValue::Enum(s) | PropValue::Text(s) => s.trim().to_string(),
        _ => String::new(),
    };
    let mut fill = if flag(ids::FILL_FLAGS) == "BS_HOLLOW" {
        None
    } else {
        prop_color(repo, e, ids::FILL_COLOR)
    };
    let hollow = matches!(flag(ids::LINE_STYLE).as_str(), "PS_HOLLOW" | "PS_NULL");
    let mut stroke = if hollow {
        None
    } else {
        prop_color(repo, e, ids::FRAME_COLOR)
    };
    if tn == t.label {
        // labels draw their text only
        fill = None;
        stroke = None;
    } else if tn == t.lamp {
        fill = Some(Color32::from_rgb(0x9E, 0xA4, 0xAB));
        stroke = Some(Color32::from_rgb(0x5F, 0x66, 0x6D));
    }
    let (text_color, font_px) = match props::get(repo, e, ids::FONT) {
        PropValue::Font(fv) => (
            argb(&fv.color).unwrap_or(Color32::BLACK),
            if fv.size > 0 { fv.size as f32 } else { 12.0 },
        ),
        _ => (Color32::BLACK, 12.0),
    };
    let align = match props::get(repo, e, ids::H_ALIGN) {
        PropValue::Enum(s) if s == "LEFT" => Align2::LEFT_CENTER,
        PropValue::Enum(s) if s == "RIGHT" => Align2::RIGHT_CENTER,
        _ => Align2::CENTER_CENTER,
    };
    out.push(PItem {
        r,
        shape,
        fill,
        stroke,
        text: e.member_str(ids::TEXT).unwrap_or_default().to_string(),
        text_color,
        font_px,
        align,
    });
}

fn union(items: &[PItem]) -> Option<MRect> {
    let mut it = items.iter().map(|i| i.r);
    let first = it.next()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x + first.w, first.y + first.h);
    for r in it {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
    }
    Some(MRect::new(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)))
}

fn paint_preview(ui: &mut Ui, pal: &Pal, b: &Built, size: egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    label_widget(&resp, Role::Image, true, "Generator preview");
    let p = ui.painter().with_clip_rect(rect);
    // a visualization page is light in CODESYS whatever the editor theme
    p.rect(
        rect,
        CornerRadius::same(4),
        Color32::from_rgb(0xF7, 0xF8, 0xFA),
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    let Some(bounds) = union(&b.items) else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Nothing to preview",
            ui_font(12.0),
            Color32::from_gray(0x80),
        );
        return;
    };
    let m = 20.0;
    let (bw, bh) = (bounds.w as f32, bounds.h as f32);
    let s = ((rect.width() - 2.0 * m) / bw)
        .min((rect.height() - 2.0 * m) / bh)
        .min(2.0);
    let ox = rect.center().x - (bounds.x as f32 + bw / 2.0) * s;
    let oy = rect.center().y - (bounds.y as f32 + bh / 2.0) * s;
    let map = |r: &MRect| {
        egui::Rect::from_min_size(
            pos2(ox + r.x as f32 * s, oy + r.y as f32 * s),
            vec2(r.w as f32 * s, r.h as f32 * s),
        )
    };
    for c in &b.context {
        p.rect(
            map(c),
            CornerRadius::same(1),
            Color32::from_rgba_unmultiplied(0, 0, 0, 8),
            Stroke::new(1.0, Color32::from_gray(0xD4)),
            StrokeKind::Inside,
        );
    }
    for it in &b.items {
        let r = map(&it.r);
        let stroke = it.stroke.map_or(Stroke::NONE, |c| Stroke::new(1.0, c));
        let fill = it.fill.unwrap_or(Color32::TRANSPARENT);
        match it.shape {
            PShape::Rect { radius } => {
                let cr = (radius * s).clamp(0.0, 255.0) as u8;
                p.rect(r, CornerRadius::same(cr), fill, stroke, StrokeKind::Inside);
            }
            PShape::Ellipse => {
                p.circle(
                    r.center(),
                    r.width().min(r.height()) / 2.0 - 0.5,
                    fill,
                    stroke,
                );
            }
            PShape::Frame => {
                p.rect_filled(r, CornerRadius::same(2), pal.accent.gamma_multiply(0.08));
                let pts = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                p.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.0, pal.accent),
                    5.0,
                    3.0,
                ));
            }
            PShape::Ghost => {
                p.rect(
                    r,
                    CornerRadius::same(2),
                    pal.accent.gamma_multiply(0.14),
                    Stroke::new(1.0, pal.accent),
                    StrokeKind::Inside,
                );
            }
            PShape::Original => {
                p.rect(
                    r,
                    CornerRadius::same(2),
                    pal.sel.gamma_multiply(0.12),
                    Stroke::new(1.5, pal.sel),
                    StrokeKind::Inside,
                );
            }
            PShape::Image => {
                p.rect(
                    r,
                    CornerRadius::same(2),
                    Color32::from_gray(0xE2),
                    Stroke::new(1.0, Color32::from_gray(0xB0)),
                    StrokeKind::Inside,
                );
                p.line_segment(
                    [r.left_top(), r.right_bottom()],
                    Stroke::new(1.0, Color32::from_gray(0xB0)),
                );
                p.line_segment(
                    [r.right_top(), r.left_bottom()],
                    Stroke::new(1.0, Color32::from_gray(0xB0)),
                );
            }
        }
        if !it.text.is_empty() {
            let fs = (it.font_px * s).clamp(7.0, 18.0);
            let (pos, color) = match it.shape {
                PShape::Frame | PShape::Ghost | PShape::Original => (r.center(), pal.text_accent),
                _ => {
                    let pad = 3.0 * s;
                    let x = match it.align.x() {
                        Align::Min => r.left() + pad,
                        Align::Max => r.right() - pad,
                        Align::Center => r.center().x,
                    };
                    (pos2(x, r.center().y), it.text_color)
                }
            };
            let align = match it.shape {
                PShape::Frame | PShape::Ghost | PShape::Original => Align2::CENTER_CENTER,
                _ => it.align,
            };
            p.with_clip_rect(r.intersect(rect))
                .text(pos, align, &it.text, ui_font(fs), color);
        }
    }
    p.text(
        rect.right_bottom() - vec2(6.0, 4.0),
        Align2::RIGHT_BOTTOM,
        format!("{:.0} %", s * 100.0),
        ui_font(10.5),
        Color32::from_gray(0x90),
    );
}

fn right_column(ui: &mut Ui, pal: &Pal, d: &Draft, b: &Built) {
    section(ui, pal, "Preview");
    paint_preview(ui, pal, b, vec2(RIGHT_W, 280.0));
    ui.add_space(6.0);
    if !b.caption.is_empty() {
        ui.label(
            RichText::new(&b.caption)
                .font(ui_font(12.0))
                .color(pal.text2),
        );
    }
    if let Some(e) = &b.error {
        note_row(ui, pal, true, e);
    }
    for n in b.notes.iter().take(8) {
        note_row(ui, pal, n.err, &n.text);
    }
    if b.notes.len() > 8 {
        ui.label(
            RichText::new(format!("… and {} more", b.notes.len() - 8))
                .font(ui_font(11.5))
                .color(pal.text3),
        );
    }
    if let Draft::Multiply(_) = d
        && !b.copies.is_empty()
    {
        section(ui, pal, "Copies");
        copies_table(ui, pal, &b.copies);
    }
}

fn note_row(ui: &mut Ui, pal: &Pal, err: bool, text: &str) {
    let (icon, col) = if err {
        (visusys_assets::Icon::Error, pal.error)
    } else {
        (visusys_assets::Icon::Warning, pal.warning)
    };
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        crate::icons::paint(ui.painter(), icon, r.center(), 13.0, col);
        ui.label(RichText::new(text).font(ui_font(12.0)).color(pal.text));
    });
}

fn copies_table(ui: &mut Ui, pal: &Pal, rows: &[CopyRow]) {
    egui::ScrollArea::vertical()
        .id_salt("gen-copies")
        .max_height(200.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("gen-copies-grid")
                .num_columns(4)
                .striped(true)
                .spacing(vec2(10.0, 3.0))
                .show(ui, |ui| {
                    for h in ["#", "Cell", "Position", "Bindings / texts"] {
                        ui.label(RichText::new(h).font(strong_font(11.5)).color(pal.text2));
                    }
                    ui.end_row();
                    for c in rows {
                        ui.label(RichText::new(c.n.to_string()).font(mono_font(11.5)));
                        ui.label(RichText::new(&c.cell).font(ui_font(11.5)));
                        ui.label(
                            RichText::new(format!("{}, {}", c.pos.0, c.pos.1))
                                .font(mono_font(11.5)),
                        );
                        ui.vertical(|ui| {
                            if c.bindings.is_empty() && c.texts.is_empty() {
                                ui.label(RichText::new("—").color(pal.text3));
                            }
                            for (after, problems) in &c.bindings {
                                let col = if problems.is_empty() {
                                    pal.binding_text
                                } else {
                                    pal.error
                                };
                                let r =
                                    ui.label(RichText::new(after).font(mono_font(11.5)).color(col));
                                if !problems.is_empty() {
                                    r.on_hover_text(problems.join("\n"));
                                }
                            }
                            for t in &c.texts {
                                ui.label(
                                    RichText::new(format!("“{t}”"))
                                        .font(ui_font(11.5))
                                        .color(pal.text2),
                                );
                            }
                        });
                        ui.end_row();
                    }
                });
        });
}

// ====================================================================== input widgets

fn section(ui: &mut Ui, pal: &Pal, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(strong_font(12.5)).color(pal.text));
    ui.add_space(2.0);
}

fn cap(ui: &mut Ui, pal: &Pal, text: &str) {
    ui.label(RichText::new(text).font(ui_font(12.0)).color(pal.text2));
}

/// A small integer field (typing, ↑/↓ steps); `access` is the accessible name.
fn int_field(ui: &mut Ui, access: &str, v: &mut i32, lo: i32, hi: i32) -> bool {
    let id = ui.make_persistent_id(("gen-int", access));
    let buf_id = id.with("buf");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut buf = if focused {
        ui.data(|d| d.get_temp::<String>(buf_id))
            .unwrap_or_else(|| v.to_string())
    } else {
        v.to_string()
    };
    let r = ui.add(
        TextEdit::singleline(&mut buf)
            .id(id)
            .desired_width(52.0)
            .min_size(vec2(52.0, 0.0))
            .font(mono_font(12.0)),
    );
    label_widget(&r, Role::TextInput, true, access);
    let mut changed = false;
    if r.has_focus() {
        let (up, down) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
            )
        });
        if up || down {
            let nv = (*v + if up { 1 } else { -1 }).clamp(lo, hi);
            changed |= nv != *v;
            *v = nv;
            buf = v.to_string();
        }
    }
    if r.changed()
        && let Ok(n) = buf.trim().parse::<i64>()
    {
        let n = n.clamp(i64::from(lo), i64::from(hi)) as i32;
        changed |= n != *v;
        *v = n;
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(buf_id, buf));
    } else {
        ui.data_mut(|d| d.remove::<String>(buf_id));
    }
    r.on_hover_text(format!("{lo} … {hi} (↑ / ↓ to step)"));
    changed
}

fn text_field(ui: &mut Ui, access: &str, s: &mut String, width: f32) -> egui::Response {
    let r = ui.add(
        TextEdit::singleline(s)
            .id_salt(("gen-text", access))
            .desired_width(width)
            .min_size(vec2(width, 0.0))
            .font(ui_font(12.0)),
    );
    label_widget(&r, Role::TextInput, true, access);
    r
}

struct ExprCx<'a> {
    pal: &'a Pal,
    index: Option<Arc<SymbolIndex>>,
    page: Option<String>,
}

fn expr_input(
    ui: &mut Ui,
    cx: &ExprCx<'_>,
    key: &str,
    text: &mut String,
    filter: TypeFilter,
    write: bool,
    width: f32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(3),
        cx.pal.raised,
        Stroke::new(1.0, cx.pal.border),
        StrokeKind::Inside,
    );
    let ix = cx.index.as_deref();
    let validation = ix.and_then(|ix| crate::symbols::validate(ix, text, filter.clone(), write));
    let cctx = crate::symbols::completion_context(filter, write, cx.page.as_deref());
    expr_field(
        ui,
        cx.pal,
        ix,
        Id::unique(("visusys-gen-expr", key)),
        rect.shrink(1.0),
        text,
        &cctx,
        key,
        validation.as_ref(),
    );
}

fn page_combo(ui: &mut Ui, salt: &str, pages: &[String], target: &mut String, width: f32) {
    let shown = if target.is_empty() {
        "Choose…".to_string()
    } else {
        target.clone()
    };
    egui::ComboBox::from_id_salt(("gen-page", salt))
        .selected_text(shown)
        .width(width)
        .show_ui(ui, |ui| {
            for p in pages {
                ui.selectable_value(target, p.clone(), p);
            }
        });
}

fn origin_rows(ui: &mut Ui, pal: &Pal, tag: &str, origin: &mut (i32, i32)) {
    cap(ui, pal, "Position (X, Y)");
    ui.horizontal(|ui| {
        int_field(ui, &format!("{tag} X"), &mut origin.0, -10_000, 100_000);
        int_field(ui, &format!("{tag} Y"), &mut origin.1, -10_000, 100_000);
    });
    ui.end_row();
}

fn preset_chips(ui: &mut Ui, pal: &Pal, preset: &mut ButtonPreset) {
    ui.horizontal(|ui| {
        for (p, name) in PRESETS {
            let b = CompositeButton::preset(p, name, MRect::new(0, 0, 1, 1), ButtonAction::None);
            let (rect, resp) = ui.allocate_exact_size(vec2(84.0, 28.0), Sense::click());
            label_widget(&resp, Role::Button, true, name);
            let on = *preset == p;
            let painter = ui.painter();
            if on {
                painter.rect_stroke(
                    rect.expand(2.0),
                    CornerRadius::same(6),
                    Stroke::new(2.0, pal.focus_ring),
                    StrokeKind::Outside,
                );
            }
            let fill = argb(&b.fill).unwrap_or(Color32::TRANSPARENT);
            let frame = argb(&b.frame).unwrap_or(Color32::TRANSPARENT);
            let text = argb(&b.text_color).unwrap_or(Color32::BLACK);
            painter.rect(
                rect,
                CornerRadius::same(5),
                fill,
                Stroke::new(1.0, frame),
                StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                name,
                strong_font(11.5),
                text,
            );
            if resp.on_hover_text(format!("{name} colours")).clicked() {
                *preset = p;
            }
        }
    });
}

fn act_combo(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    kinds: &[ActKind],
    act: &mut ActKind,
    width: f32,
) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(act.label())
        .width(width)
        .show_ui(ui, |ui| {
            for k in kinds {
                ui.selectable_value(act, *k, k.label());
            }
        });
}

fn import_hint(state: &mut AppState, ui: &mut Ui, pal: &Pal, what: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!("{what} needs the PLC variables of the project."))
            .font(ui_font(12.0))
            .color(pal.text2),
    );
    let avail = state.availability(Cmd::ImportVariables);
    let r = ui.add_enabled(avail.is_ok(), egui::Button::new("Import Variables…"));
    let r = match &avail {
        Err(why) => r.on_disabled_hover_text(why.as_str()),
        Ok(()) => r.on_hover_text("Load symbols.json or a cds-text-sync folder"),
    };
    if r.clicked() {
        state.pending.push(Cmd::ImportVariables);
    }
}

// ====================================================================== inputs

fn inputs(state: &mut AppState, ui: &mut Ui, pal: &Pal, d: &mut Draft) {
    let cx = ExprCx {
        pal,
        index: state.symbols.index(),
        page: active_page_name(state),
    };
    match d {
        Draft::Faceplate(d) => faceplate_inputs(state, ui, pal, &cx, d),
        Draft::Button(d) => button_inputs(state, ui, pal, &cx, d),
        Draft::Bar(d) => bar_inputs(state, ui, pal, &cx, d),
        Draft::Nav(d) => nav_inputs(state, ui, pal, d),
        Draft::Grid(d) => grid_inputs(state, ui, pal, &cx, d),
        Draft::Frames(d) => frames_inputs(state, ui, pal, &cx, d),
        Draft::Multiply(d) => multiply_inputs(state, ui, pal, &cx, d),
    }
}

#[allow(clippy::too_many_lines)]
fn faceplate_inputs(
    state: &mut AppState,
    ui: &mut Ui,
    pal: &Pal,
    cx: &ExprCx<'_>,
    d: &mut FaceDraft,
) {
    section(ui, pal, "Source");
    let Some(ix) = cx.index.clone() else {
        import_hint(state, ui, pal, "The faceplate generator");
        return;
    };
    let key = format!(
        "{}|{:?}|{}",
        d.source.trim(),
        d.type_name,
        Arc::as_ptr(&ix) as usize
    );
    if d.loaded_for != key {
        if let Some(p) = &state.project {
            reload_face_rows(&p.doc, &ix, d);
        }
        d.loaded_for = format!(
            "{}|{:?}|{}",
            d.source.trim(),
            d.type_name,
            Arc::as_ptr(&ix) as usize
        );
    }
    ui.horizontal(|ui| {
        cap(ui, pal, "Instance");
        expr_input(
            ui,
            cx,
            "Faceplate instance",
            &mut d.source,
            TypeFilter::Any,
            false,
            300.0,
        );
        let label = if d.picker { "Hide List" } else { "Browse…" };
        if ui
            .button(label)
            .on_hover_text("List the function block and structure instances")
            .clicked()
        {
            d.picker = !d.picker;
        }
    });
    if let Some(t) = d.type_name.clone() {
        ui.horizontal(|ui| {
            cap(ui, pal, &format!("Type {t} (no instance)"));
            if ui
                .small_button("Use an Instance")
                .on_hover_text("Generate for an instance path instead of the type")
                .clicked()
            {
                d.type_name = None;
            }
        });
    } else if !d.type_label.is_empty() && d.load_error.is_none() {
        cap(ui, pal, &format!("Type: {}", d.type_label));
    }
    if d.picker {
        ui.horizontal(|ui| {
            cap(ui, pal, "Filter");
            text_field(ui, "Instance filter", &mut d.filter, 240.0);
        });
        let f = d.filter.to_ascii_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("gen-instances")
            .max_height(140.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut shown = 0;
                for e in ix.entries() {
                    if !matches!(e.class, TypeClass::FunctionBlock | TypeClass::Struct)
                        || !e.insertable
                        || e.visu.is_some()
                        || (!f.is_empty() && !e.path.to_ascii_lowercase().contains(&f))
                    {
                        continue;
                    }
                    shown += 1;
                    if shown > 200 {
                        break;
                    }
                    let r = ui.selectable_label(
                        d.source.trim() == e.path,
                        RichText::new(format!("{}   {}", e.path, e.type_name))
                            .font(mono_font(11.5)),
                    );
                    label_widget(&r, Role::ListItem, true, &e.path);
                    if r.clicked() {
                        d.source.clone_from(&e.path);
                        d.type_name = None;
                        d.picker = false;
                    }
                }
                if shown == 0 {
                    cap(ui, pal, "No matching instances.");
                }
            });
    }
    if let Some(e) = &d.load_error {
        note_row(ui, pal, true, e);
    }
    if d.rows.is_empty() {
        return;
    }
    section(ui, pal, "Members");
    ui.horizontal(|ui| {
        if ui
            .small_button("All")
            .on_hover_text("Show every member")
            .clicked()
        {
            d.rows.iter_mut().for_each(|r| r.on = true);
        }
        if ui
            .small_button("None")
            .on_hover_text("Hide every member")
            .clicked()
        {
            d.rows.iter_mut().for_each(|r| r.on = false);
        }
        if ui
            .small_button("Defaults")
            .on_hover_text("Re-read labels, units and formats from the declaration")
            .clicked()
        {
            d.loaded_for.clear();
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("gen-members")
        .max_height(230.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("gen-members-grid")
                .num_columns(6)
                .striped(true)
                .spacing(vec2(6.0, 3.0))
                .show(ui, |ui| {
                    for h in ["", "Member", "Label", "Format", "Unit", "Kind"] {
                        ui.label(RichText::new(h).font(strong_font(11.5)).color(pal.text2));
                    }
                    ui.end_row();
                    for r in &mut d.rows {
                        let c = ui.checkbox(&mut r.on, "");
                        label_widget(&c, Role::CheckBox, true, &format!("Show {}", r.member));
                        ui.label(RichText::new(&r.member).font(mono_font(11.5)))
                            .on_hover_text(&r.type_name);
                        text_field(ui, &format!("Label {}", r.member), &mut r.label, 130.0);
                        let value = r.kind == FieldKind::Value;
                        ui.add_enabled_ui(value, |ui| {
                            let f = text_field(
                                ui,
                                &format!("Format {}", r.member),
                                &mut r.format,
                                52.0,
                            );
                            let u =
                                text_field(ui, &format!("Unit {}", r.member), &mut r.unit, 36.0);
                            if !value {
                                let why = "Toggle and lamp rows show no value text";
                                f.on_disabled_hover_text(why);
                                u.on_disabled_hover_text(why);
                            }
                        });
                        ui.label(
                            RichText::new(match r.kind {
                                FieldKind::Value => "Value",
                                FieldKind::Toggle => "Toggle",
                                FieldKind::Lamp => "Lamp",
                            })
                            .font(ui_font(11.5))
                            .color(pal.text2),
                        );
                        ui.end_row();
                    }
                });
        });
    section(ui, pal, "Layout");
    egui::Grid::new("gen-face-layout")
        .num_columns(2)
        .spacing(vec2(10.0, 4.0))
        .show(ui, |ui| {
            cap(ui, pal, "Title");
            ui.horizontal(|ui| {
                let c = ui.checkbox(&mut d.title_on, "");
                label_widget(&c, Role::CheckBox, true, "Faceplate title row");
                ui.add_enabled_ui(d.title_on, |ui| {
                    text_field(ui, "Faceplate title", &mut d.title, 220.0)
                        .on_disabled_hover_text("Turn the title row on first");
                });
            });
            ui.end_row();
            cap(ui, pal, "Columns");
            int_field(ui, "Faceplate columns", &mut d.columns, 1, 6);
            ui.end_row();
            cap(ui, pal, "Row height");
            int_field(ui, "Faceplate row height", &mut d.row_height, 12, 200);
            ui.end_row();
            cap(ui, pal, "Widths (label, value, unit)");
            ui.horizontal(|ui| {
                int_field(ui, "Faceplate label width", &mut d.label_width, 0, 1000);
                int_field(ui, "Faceplate value width", &mut d.value_width, 10, 1000);
                int_field(ui, "Faceplate unit width", &mut d.unit_width, 0, 400);
            });
            ui.end_row();
            cap(ui, pal, "Look");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.look, Look::Clean, "Clean")
                    .on_hover_text("White value boxes with a light frame");
                ui.selectable_value(&mut d.look, Look::Codesys, "CODESYS")
                    .on_hover_text("The toolbox defaults of the project style");
            });
            ui.end_row();
            if !d.frame_mode {
                origin_rows(ui, pal, "Faceplate", &mut d.origin);
            }
        });
    section(ui, pal, "Frame visualization");
    let c = ui.checkbox(
        &mut d.frame_mode,
        "Generate as frame visualization (VAR_IN_OUT) and stamp frames for instances",
    );
    label_widget(&c, Role::CheckBox, true, "Faceplate as frame visualization");
    if d.frame_mode {
        egui::Grid::new("gen-face-frame")
            .num_columns(2)
            .spacing(vec2(10.0, 4.0))
            .show(ui, |ui| {
                cap(ui, pal, "Visualization name");
                text_field(ui, "Faceplate visualization name", &mut d.visu_name, 220.0);
                ui.end_row();
                cap(ui, pal, "VAR_IN_OUT name");
                text_field(ui, "Faceplate parameter name", &mut d.parameter, 220.0);
                ui.end_row();
                cap(ui, pal, "Frames per row, gap");
                ui.horizontal(|ui| {
                    int_field(ui, "Faceplate frames per row", &mut d.frame_columns, 1, 20);
                    int_field(ui, "Faceplate frame gap", &mut d.frame_gap, 0, 400);
                });
                ui.end_row();
                origin_rows(ui, pal, "Faceplate frames", &mut d.origin);
            });
        ui.horizontal(|ui| {
            cap(ui, pal, "Instances (one per line)");
            let ty = d.type_label.clone();
            let r = ui
                .add_enabled(!ty.is_empty(), egui::Button::new("Add All Instances"))
                .on_disabled_hover_text("The type is not resolved yet");
            let r = r.on_hover_text(format!("Add every instance of {ty} from the variables"));
            if r.clicked() {
                let mut have = lines(&d.instances);
                for e in ix.entries() {
                    if e.type_name.eq_ignore_ascii_case(&ty)
                        && e.insertable
                        && e.visu.is_none()
                        && !have.contains(&e.path)
                    {
                        have.push(e.path.clone());
                    }
                }
                d.instances = have.join("\n");
            }
        });
        let r = ui.add(
            TextEdit::multiline(&mut d.instances)
                .font(mono_font(12.0))
                .desired_rows(3)
                .desired_width(LEFT_W - 20.0),
        );
        label_widget(&r, Role::MultilineTextInput, true, "Faceplate instances");
    }
}

fn button_inputs(
    state: &mut AppState,
    ui: &mut Ui,
    pal: &Pal,
    cx: &ExprCx<'_>,
    d: &mut ButtonDraft,
) {
    let pages = page_names(state);
    section(ui, pal, "Look");
    preset_chips(ui, pal, &mut d.preset);
    ui.add_space(4.0);
    egui::Grid::new("gen-button")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "Caption");
            text_field(ui, "Button caption", &mut d.caption, 240.0);
            ui.end_row();
            cap(ui, pal, "Size (W, H)");
            ui.horizontal(|ui| {
                int_field(ui, "Button width", &mut d.width, 4, 2000);
                int_field(ui, "Button height", &mut d.height, 4, 2000);
            });
            ui.end_row();
            cap(ui, pal, "Corner radius");
            int_field(ui, "Button corner radius", &mut d.radius, 0, 100);
            ui.end_row();
            cap(ui, pal, "Caption font");
            ui.horizontal(|ui| {
                int_field(ui, "Button font size", &mut d.font_size, 0, 200);
                cap(ui, pal, "px (0 = style)");
                ui.checkbox(&mut d.bold, "Bold");
            });
            ui.end_row();
            origin_rows(ui, pal, "Button", &mut d.origin);
        });
    section(ui, pal, "Action");
    egui::Grid::new("gen-button-action")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "On click");
            act_combo(ui, "gen-button-act", &ActKind::ALL, &mut d.act, 220.0);
            ui.end_row();
            match d.act {
                ActKind::Tap | ActKind::Toggle | ActKind::Write => {
                    cap(ui, pal, "Variable");
                    let f = if d.act == ActKind::Write {
                        TypeFilter::Any
                    } else {
                        TypeFilter::Bool
                    };
                    expr_input(ui, cx, "Button variable", &mut d.variable, f, true, 300.0);
                    ui.end_row();
                    if d.act == ActKind::Write {
                        cap(ui, pal, "Input");
                        ui.checkbox(&mut d.numpad, "Numeric keypad");
                        ui.end_row();
                    }
                }
                ActKind::ChangeVisu | ActKind::OpenDialog => {
                    cap(ui, pal, "Visualization");
                    page_combo(ui, "button", &pages, &mut d.target, 220.0);
                    ui.end_row();
                }
                ActKind::ExecuteSt => {
                    cap(ui, pal, "ST code");
                    let r = ui.add(
                        TextEdit::multiline(&mut d.code)
                            .font(mono_font(12.0))
                            .desired_rows(3)
                            .desired_width(300.0),
                    );
                    label_widget(&r, Role::MultilineTextInput, true, "Button ST code");
                    ui.end_row();
                }
                ActKind::None => {}
            }
            cap(ui, pal, "Disabled when");
            ui.horizontal(|ui| {
                let c = ui.checkbox(&mut d.disabled_on, "");
                label_widget(&c, Role::CheckBox, true, "Button can be disabled");
                if d.disabled_on {
                    expr_input(
                        ui,
                        cx,
                        "Button disabled expression",
                        &mut d.disabled,
                        TypeFilter::Bool,
                        false,
                        270.0,
                    );
                } else {
                    cap(ui, pal, "always enabled");
                }
            });
            ui.end_row();
        });
}

fn bar_inputs(state: &mut AppState, ui: &mut Ui, pal: &Pal, cx: &ExprCx<'_>, d: &mut BarDraft) {
    let pages = page_names(state);
    section(ui, pal, "Buttons");
    let mut remove = None;
    egui::Grid::new("gen-bar-items")
        .num_columns(4)
        .spacing(vec2(6.0, 4.0))
        .show(ui, |ui| {
            for h in ["Caption", "Action", "Variable / target", ""] {
                ui.label(RichText::new(h).font(strong_font(11.5)).color(pal.text2));
            }
            ui.end_row();
            for (k, it) in d.items.iter_mut().enumerate() {
                text_field(
                    ui,
                    &format!("Button {} caption", k + 1),
                    &mut it.caption,
                    100.0,
                );
                act_combo(ui, ("gen-bar-act", k), &ActKind::BAR, &mut it.act, 130.0);
                if it.act.needs_variable() {
                    expr_input(
                        ui,
                        cx,
                        &format!("Button {} variable", k + 1),
                        &mut it.arg,
                        TypeFilter::Bool,
                        true,
                        160.0,
                    );
                } else if it.act.needs_page() {
                    page_combo(ui, &format!("bar{k}"), &pages, &mut it.arg, 150.0);
                } else {
                    cap(ui, pal, "—");
                }
                if ui
                    .small_button("✕")
                    .on_hover_text(format!("Remove button {}", k + 1))
                    .clicked()
                {
                    remove = Some(k);
                }
                ui.end_row();
            }
        });
    if let Some(k) = remove {
        d.items.remove(k);
    }
    ui.horizontal(|ui| {
        if ui
            .button("Add Button")
            .on_hover_text("Append a button")
            .clicked()
        {
            d.items.push(BarItem {
                caption: format!("Button {}", d.items.len() + 1),
                act: ActKind::Tap,
                arg: String::new(),
            });
        }
        let r = ui
            .add_enabled(
                !pages.is_empty(),
                egui::Button::new("One per Visualization"),
            )
            .on_disabled_hover_text("The project has no visualizations");
        if r.on_hover_text("Replace the buttons with one Change-visualization button per page")
            .clicked()
        {
            d.items = pages
                .iter()
                .map(|p| BarItem {
                    caption: p.clone(),
                    act: ActKind::ChangeVisu,
                    arg: p.clone(),
                })
                .collect();
        }
    });
    section(ui, pal, "Look and layout");
    preset_chips(ui, pal, &mut d.preset);
    ui.add_space(4.0);
    bar_layout_grid(
        ui,
        pal,
        "Bar",
        &mut d.width,
        &mut d.height,
        &mut d.gap,
        &mut d.vertical,
        &mut d.origin,
    );
}

#[allow(clippy::too_many_arguments)]
fn bar_layout_grid(
    ui: &mut Ui,
    pal: &Pal,
    tag: &str,
    w: &mut i32,
    h: &mut i32,
    gap: &mut i32,
    vertical: &mut bool,
    origin: &mut (i32, i32),
) {
    egui::Grid::new(("gen-bar-layout", tag))
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "Button size (W, H)");
            ui.horizontal(|ui| {
                int_field(ui, &format!("{tag} button width"), w, 4, 2000);
                int_field(ui, &format!("{tag} button height"), h, 4, 2000);
            });
            ui.end_row();
            cap(ui, pal, "Gap");
            int_field(ui, &format!("{tag} gap"), gap, 0, 500);
            ui.end_row();
            cap(ui, pal, "Direction");
            ui.horizontal(|ui| {
                ui.selectable_value(vertical, false, "Horizontal");
                ui.selectable_value(vertical, true, "Vertical");
            });
            ui.end_row();
            origin_rows(ui, pal, tag, origin);
        });
}

fn nav_inputs(state: &mut AppState, ui: &mut Ui, pal: &Pal, d: &mut NavDraft) {
    section(ui, pal, "Pages");
    cap(
        ui,
        pal,
        "One button per visualization (dialogs, numpads and login pages are skipped); \
         the current page uses the Primary colours.",
    );
    let current = state.active_page();
    if let Some(p) = &state.project {
        egui::ScrollArea::vertical()
            .id_salt("gen-nav-pages")
            .max_height(160.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for pg in p.doc.pages() {
                    let vis = pg.usage_type() == visusys_model::UsageType::Visualization;
                    let mut t = pg.name().to_string();
                    if Some(pg.id()) == current {
                        t.push_str("  (current)");
                    }
                    let col = if vis { pal.text } else { pal.text_disabled };
                    let r = ui.label(RichText::new(t).font(ui_font(12.0)).color(col));
                    if !vis {
                        r.on_hover_text("Not a visualization page: no button");
                    }
                }
            });
    }
    section(ui, pal, "Layout");
    bar_layout_grid(
        ui,
        pal,
        "Navigation",
        &mut d.width,
        &mut d.height,
        &mut d.gap,
        &mut d.vertical,
        &mut d.origin,
    );
}

fn grid_inputs(state: &mut AppState, ui: &mut Ui, pal: &Pal, cx: &ExprCx<'_>, d: &mut GridDraft) {
    section(ui, pal, "Array");
    ui.horizontal(|ui| {
        cap(ui, pal, "Variable");
        expr_input(
            ui,
            cx,
            "Grid array",
            &mut d.array,
            TypeFilter::Any,
            false,
            330.0,
        );
    });
    let key = format!(
        "{}|{}",
        d.array.trim(),
        cx.index.as_ref().map_or(0, |i| Arc::as_ptr(i) as usize)
    );
    if d.loaded_for != key {
        if let Some(ix) = cx.index.as_deref() {
            reload_grid(ix, d);
        }
        d.loaded_for = key;
    }
    if cx.index.is_none() {
        import_hint(state, ui, pal, "Reading the array bounds and members");
    }
    egui::Grid::new("gen-grid-range")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "Index range");
            ui.horizontal(|ui| {
                int_field(ui, "Grid first index", &mut d.first, -100_000, 100_000);
                cap(ui, pal, "…");
                int_field(ui, "Grid last index", &mut d.last, -100_000, 100_000);
                if let Some((lo, hi)) = d.bounds {
                    cap(ui, pal, &format!("array [{lo}..{hi}]"));
                }
            });
            ui.end_row();
            cap(ui, pal, "Rows");
            ui.horizontal(|ui| {
                ui.checkbox(&mut d.header, "Header row");
                let c = ui.checkbox(&mut d.index_on, "Index column");
                label_widget(&c, Role::CheckBox, true, "Index column");
                ui.add_enabled_ui(d.index_on, |ui| {
                    int_field(ui, "Grid index width", &mut d.index_width, 8, 400);
                });
            });
            ui.end_row();
            cap(ui, pal, "Row height, gap");
            ui.horizontal(|ui| {
                int_field(ui, "Grid row height", &mut d.row_height, 10, 200);
                int_field(ui, "Grid gap", &mut d.gap, 0, 100);
            });
            ui.end_row();
            origin_rows(ui, pal, "Grid", &mut d.origin);
        });
    if d.cols.is_empty() {
        return;
    }
    section(ui, pal, "Columns");
    egui::Grid::new("gen-grid-cols")
        .num_columns(6)
        .striped(true)
        .spacing(vec2(6.0, 3.0))
        .show(ui, |ui| {
            for h in ["", "Member", "Header", "Format", "Width", "Input"] {
                ui.label(RichText::new(h).font(strong_font(11.5)).color(pal.text2));
            }
            ui.end_row();
            for (k, c) in d.cols.iter_mut().enumerate() {
                let name = if c.member.is_empty() {
                    "value".to_string()
                } else {
                    c.member.clone()
                };
                let r = ui.checkbox(&mut c.on, "");
                label_widget(&r, Role::CheckBox, true, &format!("Column {name}"));
                ui.label(RichText::new(&name).font(mono_font(11.5)));
                text_field(ui, &format!("Header {name}"), &mut c.header, 110.0);
                text_field(ui, &format!("Column format {name}"), &mut c.format, 50.0);
                int_field(ui, &format!("Column width {name}"), &mut c.width, 8, 1000);
                egui::ComboBox::from_id_salt(("gen-grid-input", k))
                    .selected_text(c.input.label())
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for i in [InKind::None, InKind::Numpad, InKind::Keypad] {
                            ui.selectable_value(&mut c.input, i, i.label());
                        }
                    });
                ui.end_row();
            }
        });
}

fn frames_inputs(
    state: &mut AppState,
    ui: &mut Ui,
    pal: &Pal,
    cx: &ExprCx<'_>,
    d: &mut FramesDraft,
) {
    let targets = frame_targets(state);
    section(ui, pal, "Visualization");
    if targets.is_empty() {
        cap(
            ui,
            pal,
            "No visualization of this project has a VAR_IN_OUT / VAR_INPUT interface. \
             Create one with Faceplate from Type (frame visualization).",
        );
        if ui
            .button("Faceplate from Type…")
            .on_hover_text("Open the faceplate generator")
            .clicked()
        {
            state.pending.push(Cmd::GenFaceplate);
        }
        return;
    }
    egui::ComboBox::from_id_salt("gen-frames-visu")
        .selected_text(if d.visu.is_empty() {
            "Choose…"
        } else {
            &d.visu
        })
        .width(260.0)
        .show_ui(ui, |ui| {
            for (n, _) in &targets {
                ui.selectable_value(&mut d.visu, n.clone(), n);
            }
        });
    let params = targets
        .iter()
        .find(|t| t.0 == d.visu)
        .map(|t| t.1.clone())
        .unwrap_or_default();
    for p in &params {
        cap(
            ui,
            pal,
            &format!("{:?}  {} : {}", p.scope, p.name, p.iec_type),
        );
    }
    let ty = params
        .iter()
        .find(|p| p.scope == visusys_model::frames::ParamScope::VarInOut)
        .or(params.first())
        .map(|p| p.iec_type.clone())
        .unwrap_or_default();
    section(ui, pal, "Instances");
    ui.horizontal(|ui| {
        cap(ui, pal, "One instance path per line");
        let ok = cx.index.is_some() && !ty.is_empty();
        let r = ui
            .add_enabled(ok, egui::Button::new("Fill from Variables"))
            .on_disabled_hover_text(if cx.index.is_none() {
                NO_SYMBOLS
            } else {
                "The visualization has no parameter type"
            });
        if r.on_hover_text(format!("Every instance of {ty}")).clicked()
            && let Some(ix) = cx.index.as_deref()
        {
            let mut have = lines(&d.instances);
            for e in ix.entries() {
                if e.type_name.eq_ignore_ascii_case(&ty)
                    && e.insertable
                    && e.visu.is_none()
                    && !have.contains(&e.path)
                {
                    have.push(e.path.clone());
                }
            }
            d.instances = have.join("\n");
        }
    });
    let r = ui.add(
        TextEdit::multiline(&mut d.instances)
            .font(mono_font(12.0))
            .desired_rows(4)
            .desired_width(LEFT_W - 20.0),
    );
    label_widget(&r, Role::MultilineTextInput, true, "Frame instances");
    section(ui, pal, "Layout");
    egui::Grid::new("gen-frames-layout")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "Frames per row");
            int_field(ui, "Frames per row", &mut d.columns, 1, 50);
            ui.end_row();
            cap(ui, pal, "Gap (X, Y)");
            ui.horizontal(|ui| {
                int_field(ui, "Frames gap X", &mut d.gap_x, 0, 1000);
                int_field(ui, "Frames gap Y", &mut d.gap_y, 0, 1000);
            });
            ui.end_row();
            cap(ui, pal, "Frame size");
            ui.horizontal(|ui| {
                let c = ui.checkbox(&mut d.size_on, "");
                label_widget(&c, Role::CheckBox, true, "Custom frame size");
                if d.size_on {
                    int_field(ui, "Frame width", &mut d.width, 4, 4000);
                    int_field(ui, "Frame height", &mut d.height, 4, 4000);
                } else {
                    cap(ui, pal, "size of the visualization");
                }
            });
            ui.end_row();
            origin_rows(ui, pal, "Frames", &mut d.origin);
        });
}

#[allow(clippy::too_many_lines)]
fn multiply_inputs(
    state: &mut AppState,
    ui: &mut Ui,
    pal: &Pal,
    cx: &ExprCx<'_>,
    d: &mut MulDraft,
) {
    let n = state.selection().len();
    section(ui, pal, "Selection");
    cap(
        ui,
        pal,
        &if n == 0 {
            "Nothing selected: select the element(s) to multiply on the canvas.".to_string()
        } else {
            format!("{n} element(s) form cell #0 (top-left).")
        },
    );
    section(ui, pal, "Arrangement");
    egui::Grid::new("gen-mul-grid")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| {
            cap(ui, pal, "Rows × columns");
            ui.horizontal(|ui| {
                int_field(ui, "Multiply rows", &mut d.rows, 1, 100);
                cap(ui, pal, "×");
                int_field(ui, "Multiply columns", &mut d.cols, 1, 100);
                cap(
                    ui,
                    pal,
                    &format!("= {} copies", (d.rows * d.cols - 1).max(0)),
                );
            });
            ui.end_row();
            cap(ui, pal, "Gap (X, Y)");
            ui.horizontal(|ui| {
                int_field(ui, "Multiply gap X", &mut d.gap_x, -1000, 1000);
                int_field(ui, "Multiply gap Y", &mut d.gap_y, -1000, 1000);
            });
            ui.end_row();
            cap(ui, pal, "Numbering");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.order, FillOrder::RowMajor, "Row by row");
                ui.selectable_value(&mut d.order, FillOrder::ColumnMajor, "Column by column");
            });
            ui.end_row();
        });
    section(ui, pal, "Bindings");
    egui::ComboBox::from_id_salt("gen-mul-rw")
        .selected_text(d.rw.label())
        .width(280.0)
        .show_ui(ui, |ui| {
            for k in RwKind::ALL {
                ui.selectable_value(&mut d.rw, k, k.label());
            }
        });
    egui::Grid::new("gen-mul-rw-grid")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| match d.rw {
            RwKind::None => {}
            RwKind::Indices => {
                cap(ui, pal, "Only below path");
                expr_input(
                    ui,
                    cx,
                    "Multiply index path",
                    &mut d.under,
                    TypeFilter::Any,
                    false,
                    280.0,
                );
                ui.end_row();
                cap(ui, pal, "Index occurrence");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut d.occurrence, Occurrence::First, "First");
                    ui.selectable_value(&mut d.occurrence, Occurrence::Last, "Last");
                    ui.selectable_value(&mut d.occurrence, Occurrence::All, "All");
                });
                ui.end_row();
                cap(ui, pal, "Dimension (0 = all)");
                int_field(ui, "Multiply dimension", &mut d.dim, 0, 3);
                ui.end_row();
                cap(ui, pal, "Step per copy");
                int_field(ui, "Multiply step", &mut d.step, -1000, 1000);
                ui.end_row();
            }
            RwKind::Suffix => {
                cap(ui, pal, "Instance path");
                expr_input(
                    ui,
                    cx,
                    "Multiply suffix path",
                    &mut d.suffix_path,
                    TypeFilter::Any,
                    false,
                    280.0,
                );
                ui.end_row();
                cap(ui, pal, "Step per copy");
                int_field(ui, "Multiply step", &mut d.step, -1000, 1000);
                ui.end_row();
            }
            RwKind::Substitute => {
                cap(ui, pal, "Replace path");
                expr_input(
                    ui,
                    cx,
                    "Multiply substitute from",
                    &mut d.sub_from,
                    TypeFilter::Any,
                    false,
                    280.0,
                );
                ui.end_row();
                cap(ui, pal, "With (one per copy)");
                let r = ui.add(
                    TextEdit::multiline(&mut d.sub_to)
                        .font(mono_font(12.0))
                        .desired_rows(3)
                        .desired_width(280.0),
                );
                label_widget(
                    &r,
                    Role::MultilineTextInput,
                    true,
                    "Multiply substitute paths",
                );
                ui.end_row();
            }
            RwKind::Placeholders => {
                cap(ui, pal, "Index of cell #0");
                int_field(
                    ui,
                    "Multiply placeholder start",
                    &mut d.ph_start,
                    -100_000,
                    100_000,
                );
                ui.end_row();
            }
        });
    section(ui, pal, "Texts");
    egui::ComboBox::from_id_salt("gen-mul-tx")
        .selected_text(d.tx.label())
        .width(280.0)
        .show_ui(ui, |ui| {
            for k in [TxKind::None, TxKind::Counter, TxKind::LastNumber] {
                ui.selectable_value(&mut d.tx, k, k.label());
            }
        });
    egui::Grid::new("gen-mul-tx-grid")
        .num_columns(2)
        .spacing(vec2(10.0, 5.0))
        .show(ui, |ui| match d.tx {
            TxKind::None => {}
            TxKind::Counter => {
                cap(ui, pal, "Token");
                text_field(ui, "Multiply counter token", &mut d.token, 80.0);
                ui.end_row();
                cap(ui, pal, "Start, step, digits");
                ui.horizontal(|ui| {
                    int_field(
                        ui,
                        "Multiply counter start",
                        &mut d.t_start,
                        -100_000,
                        100_000,
                    );
                    int_field(ui, "Multiply counter step", &mut d.t_step, -1000, 1000);
                    int_field(ui, "Multiply counter digits", &mut d.t_width, 0, 12);
                });
                ui.end_row();
            }
            TxKind::LastNumber => {
                cap(ui, pal, "Step per copy");
                int_field(ui, "Multiply text step", &mut d.t_step, -1000, 1000);
                ui.end_row();
            }
        });
}
