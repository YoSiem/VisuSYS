//! The visualization editor: upper strip (Interface Editor / Hotkeys
//! Configuration / Element List), the canvas with its tools and gestures,
//! the zoom box.
//!
//! Pipeline per frame: backend paints the page (GDI+ texture) → grid →
//! overlay (selection, handles, guides, marquee) → in-place text editor →
//! zoom box. Every document change goes through `crate::edit` / model ops;
//! a gesture is one undo step (moves are transient until release, resizes
//! and rotations coalesce under a per-gesture key and are undone on Esc).

pub mod backend;
pub mod overlay;

use egui::{
    Align2, CornerRadius, CursorIcon, Id, Key, PointerButton, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};
use visusys_assets::Icon;
use visusys_model::geometry::{self, PointF, Rect as IRect, RectF};
use visusys_model::{ElemId, PageId, PickMode, PropValue, TemplateStore, access, ids};

use crate::app::AppState;
use crate::commands::Cmd;
use crate::edit;
use crate::icons;
use crate::project::{Project, Strip};
use crate::shell::dock::Tab;
use crate::shell::widgets;
use crate::theme::{mono_font, ui_font};

use self::backend::PaintRequest;
use std::sync::Arc;
use visusys_edit::snap::{Handle, SnapIndex, SnapResult, SnapSettings};

/// Snapping state of a gesture (`visusys-edit` engine, index built once
/// per drag).
#[derive(Clone, Debug, Default)]
pub struct SnapState {
    index: Option<Arc<SnapIndex>>,
    /// The last result (guides, distance labels, same-size hints).
    pub result: Option<SnapResult>,
}

/// Page ↔ screen transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewXf {
    /// Screen position of the page origin.
    pub origin: Pos2,
    /// Zoom.
    pub zoom: f32,
}

impl ViewXf {
    /// Page → screen.
    pub fn to_screen(&self, x: f64, y: f64) -> Pos2 {
        pos2(
            self.origin.x + (x as f32) * self.zoom,
            self.origin.y + (y as f32) * self.zoom,
        )
    }
    /// Screen → page.
    pub fn to_page(&self, p: Pos2) -> (f64, f64) {
        (
            f64::from((p.x - self.origin.x) / self.zoom),
            f64::from((p.y - self.origin.y) / self.zoom),
        )
    }
    /// Page rectangle → screen.
    pub fn rect_to_screen(&self, r: RectF) -> Rect {
        Rect::from_min_max(self.to_screen(r.x0, r.y0), self.to_screen(r.x1, r.y1))
    }
}

/// Canvas tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Select / move / resize.
    Select,
    /// Pan.
    Pan,
    /// Click to place a label and type.
    Text,
    /// Click points to draw a polyline (Enter / double-click finishes).
    Pen,
    /// Armed creation tool from the toolbox (template key).
    Create(String),
    /// Format painter: copies the look of element `.0` to clicked elements.
    FormatPainter(u64),
}

/// What a press hit.
#[derive(Clone, Debug, PartialEq)]
enum PressTarget {
    Handle(ElemId, usize),
    Rotate(ElemId),
    Element,
    Empty,
}

#[derive(Clone, Debug, Default)]
enum Gesture {
    #[default]
    None,
    Marquee {
        start: (f64, f64),
        cur: (f64, f64),
        base: Vec<ElemId>,
        additive: bool,
    },
    Move {
        start: (f64, f64),
        ids: Vec<ElemId>,
        delta: (i32, i32),
        snap: SnapState,
        base: IRect,
    },
    Resize {
        id: ElemId,
        handle: usize,
        start_abs: IRect,
        parent_off: (i32, i32),
        start: (f64, f64),
        angle: f64,
        key: String,
        changed: bool,
        snap: SnapState,
        current: IRect,
    },
    Rotate {
        ids: Vec<(ElemId, i64)>,
        pivot: PointF,
        start_angle: f64,
        key: String,
        changed: bool,
        current: i64,
    },
    Pan {
        start_offset: Vec2,
        start: Pos2,
    },
    Create {
        key: String,
        start: (f64, f64),
        cur: (f64, f64),
    },
}

/// In-place text editing state.
#[derive(Clone, Debug)]
pub struct TextEditState {
    /// Page.
    pub page: PageId,
    /// Element.
    pub id: ElemId,
    /// Edited text.
    pub text: String,
    first_frame: bool,
}

/// Toolbox drag payload.
#[derive(Clone, Debug)]
pub struct TemplateDrag(pub String);

/// Canvas interaction state (shared by all pages).
#[derive(Default)]
pub struct CanvasState {
    /// Active tool.
    pub tool: ToolHolder,
    gesture: Gesture,
    press: Option<(PressTarget, (f64, f64))>,
    hover: Option<ElemId>,
    /// Pointer position in page coordinates (status bar).
    pub cursor_page: Option<(f64, f64)>,
    /// The canvas rectangle of the last frame (screen).
    pub last_canvas_rect: Option<Rect>,
    last_view: Option<(PageId, ViewXf)>,
    /// In-place text editor.
    pub text_edit: Option<TextEditState>,
    pen: Vec<(i32, i32)>,
    /// Panel menu (chevron) request.
    pub panel_menu: Option<(Tab, Pos2)>,
    /// Auto-hide strip buttons (clicks there do not close the overlay).
    pub strip_rects: Vec<Rect>,
    /// Last failed clipboard operation (`true` = copy) for "Retry".
    pub last_clip_op: Option<bool>,
    gesture_seq: u64,
    zoom_menu: bool,
    /// Arrange command under the pointer (menu / toolbar): its plan is
    /// previewed on the canvas.
    pub preview: Option<Cmd>,
    /// Ambiguous variable drop: choose what to bind.
    pub bind_chooser: Option<BindChooser>,
}

/// The chooser popup after an ambiguous variable drop.
#[derive(Clone, Debug)]
pub struct BindChooser {
    /// Page.
    pub page: PageId,
    /// Element.
    pub element: ElemId,
    /// Variable.
    pub var: crate::binding::VarDrag,
    /// Screen position.
    pub at: Pos2,
    /// Options.
    pub targets: Vec<crate::binding::BindTarget>,
}

/// Wrapper so `CanvasState::tool` compares with [`Tool`] directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolHolder(pub Tool);

impl Default for ToolHolder {
    fn default() -> Self {
        ToolHolder(Tool::Select)
    }
}

impl std::ops::Deref for ToolHolder {
    type Target = Tool;
    fn deref(&self) -> &Tool {
        &self.0
    }
}

impl PartialEq<Tool> for ToolHolder {
    fn eq(&self, o: &Tool) -> bool {
        self.0 == *o
    }
}

impl CanvasState {
    /// Sets the tool (Esc returns to Select).
    pub fn set_tool(&mut self, t: Tool) {
        self.tool = ToolHolder(t);
        self.pen.clear();
        self.gesture = Gesture::None;
    }

    /// `true` while a gesture is in progress.
    pub fn busy(&self) -> bool {
        !matches!(self.gesture, Gesture::None)
    }

    fn next_key(&mut self, what: &str) -> String {
        self.gesture_seq += 1;
        format!("{what}-gesture-{}", self.gesture_seq)
    }

    /// Where pasted elements go: the cursor if it is over the canvas, else
    /// the centre of the visible page area (top-left of the pasted bounds).
    pub fn paste_anchor(&self, page: PageId, bounds: &RectF) -> Option<(i32, i32)> {
        let (vp, xf) = self.last_view?;
        if vp != page {
            return None;
        }
        if let Some(c) = self.cursor_page {
            return Some((c.0.round() as i32, c.1.round() as i32));
        }
        let r = self.last_canvas_rect?;
        let (cx, cy) = xf.to_page(r.center());
        let w = bounds.x1 - bounds.x0;
        let h = bounds.y1 - bounds.y0;
        Some((
            (cx - w / 2.0).max(0.0).round() as i32,
            (cy - h / 2.0).max(0.0).round() as i32,
        ))
    }

    /// Top-left of the visible page area (+20 px), for double-click inserts.
    pub fn visible_top_left(&self, page: PageId) -> Option<(i32, i32)> {
        let (vp, xf) = self.last_view?;
        if vp != page {
            return None;
        }
        let r = self.last_canvas_rect?;
        let (x, y) = xf.to_page(r.min);
        Some((
            (x.max(0.0) + 20.0).round() as i32,
            (y.max(0.0) + 20.0).round() as i32,
        ))
    }

    /// Zooms to the next / previous CODESYS zoom step (25 … 800 %),
    /// keeping the page's top-left corner where it is (CODESYS behaviour).
    pub fn zoom_step(&mut self, project: Option<&mut Project>, f: f32) {
        const STEPS: [f32; 10] = [0.1, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0, 8.0, 16.0];
        let Some(p) = project else { return };
        let Some(pid) = p.active else { return };
        let v = p.view(pid);
        let new = if f > 1.0 {
            STEPS
                .iter()
                .copied()
                .find(|s| *s > v.zoom + 1e-3)
                .unwrap_or(32.0)
        } else {
            STEPS
                .iter()
                .rev()
                .copied()
                .find(|s| *s < v.zoom - 1e-3)
                .unwrap_or(0.1)
        };
        let anchor = v.offset;
        zoom_at(v, anchor, new);
    }

    /// Sets an absolute zoom (anchored at the canvas centre; 100 % resets to
    /// the top-left anchored page).
    pub fn zoom_to(&mut self, project: Option<&mut Project>, z: f32) {
        let Some(p) = project else { return };
        let Some(pid) = p.active else { return };
        let v = p.view(pid);
        if (z - 1.0).abs() < 1e-6 {
            v.zoom = 1.0;
            v.offset = vec2(8.0, 8.0);
        } else if let Some(r) = self.last_canvas_rect {
            zoom_at(v, r.center() - r.min, z);
        } else {
            v.zoom = z;
        }
    }

    /// Fits the page (or the selection) into the canvas.
    pub fn zoom_fit(&mut self, project: Option<&mut Project>, selection: bool) {
        let Some(p) = project else { return };
        let Some(pid) = p.active else { return };
        let Some(r) = self.last_canvas_rect else {
            return;
        };
        let Some(pg) = p.doc.page(pid) else { return };
        let b = if selection {
            match pg.selection_bounds(p.selection(pid)) {
                Some(b) => b,
                None => return,
            }
        } else {
            let (w, h) = pg.size().unwrap_or((800, 480));
            RectF::new(0.0, 0.0, f64::from(w), f64::from(h))
        };
        let bw = (b.x1 - b.x0).max(1.0) as f32;
        let bh = (b.y1 - b.y0).max(1.0) as f32;
        let margin = 16.0;
        let z = ((r.width() - 2.0 * margin) / bw)
            .min((r.height() - 2.0 * margin) / bh)
            .clamp(0.1, 32.0);
        let v = p.view(pid);
        v.zoom = z;
        let content = vec2(bw * z, bh * z);
        let left = (r.width() - content.x) / 2.0;
        let top = (r.height() - content.y) / 2.0;
        v.offset = vec2(left - b.x0 as f32 * z, top - b.y0 as f32 * z);
    }

    /// `true` if the primary selected element has a static text.
    pub fn can_edit_text(&self, state: &AppState) -> bool {
        let Some(p) = &state.project else {
            return false;
        };
        let Some((pid, sel)) = p.active_selection() else {
            return false;
        };
        let Some(e) = sel.first().and_then(|&i| p.doc.page(pid)?.element(i)) else {
            return false;
        };
        visusys_model::ops::element_has_property(&state.schema.repository, e, ids::TEXT)
    }

    /// Starts editing the static text of an element.
    pub fn begin_text_edit(&mut self, project: Option<&Project>, page: PageId, id: ElemId) {
        let text = project
            .and_then(|p| p.doc.page(page))
            .and_then(|p| p.element(id))
            .and_then(access::text)
            .unwrap_or("")
            .to_string();
        self.text_edit = Some(TextEditState {
            page,
            id,
            text,
            first_frame: true,
        });
    }
}

fn zoom_at(v: &mut crate::project::PageView, anchor: Vec2, new: f32) {
    let k = new / v.zoom;
    v.offset = anchor - (anchor - v.offset) * k;
    v.zoom = new;
}

// ------------------------------------------------------------------ editor tab

/// The editor of one page (document tab body).
pub fn editor_ui(state: &mut AppState, ui: &mut Ui, page: PageId) {
    let full = ui.max_rect();
    let pal = state.pal.clone();
    if state
        .project
        .as_ref()
        .and_then(|p| p.doc.page(page))
        .is_none()
    {
        ui.painter().rect_filled(full, 0.0, pal.panel);
        return;
    }
    // upper strip header (22, collapsed by default)
    let header = Rect::from_min_size(full.min, vec2(full.width(), 22.0));
    let strip = state
        .project
        .as_mut()
        .map(|p| p.view(page).strip)
        .unwrap_or_default();
    ui.painter().rect_filled(header, 0.0, pal.panel);
    ui.painter().hline(
        header.x_range(),
        header.bottom() - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    let mut x = header.left() + 8.0;
    let items = [
        ("Interface Editor", Strip::Interface),
        ("Hotkeys Configuration", Strip::Hotkeys),
        ("Element List", Strip::ElementList),
    ];
    for (i, (label, s)) in items.iter().enumerate() {
        let tw = widgets::text_width(ui, label, 11.0, false);
        let r = Rect::from_min_size(pos2(x - 2.0, header.top() + 2.0), vec2(tw + 20.0, 18.0));
        let resp = ui.interact(r, ui.scope_id().with(("strip-hdr", i)), Sense::click());
        widgets::label_widget(&resp, egui::Role::Button, true, label);
        let on = strip == Some(*s);
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(2), pal.raised_hover);
        }
        icons::paint(
            ui.painter(),
            if on {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            pos2(x + 4.0, header.center().y),
            12.0,
            pal.text2,
        );
        ui.painter().text(
            pos2(x + 14.0, header.center().y),
            Align2::LEFT_CENTER,
            *label,
            ui_font(11.0),
            if on { pal.text } else { pal.text2 },
        );
        if resp.clicked()
            && let Some(p) = state.project.as_mut()
        {
            let v = p.view(page);
            v.strip = if on { None } else { Some(*s) };
        }
        x += tw + 30.0;
        if i < 2 {
            ui.painter().vline(
                x - 9.0,
                (header.top() + 5.0)..=(header.top() + 17.0),
                Stroke::new(1.0, pal.border),
            );
        }
    }
    let mut top = header.bottom();
    if let Some(s) = strip {
        let h = state
            .project
            .as_mut()
            .map_or(180.0, |p| p.view(page).strip_height)
            .clamp(80.0, (full.height() - 120.0).max(80.0));
        let pane = Rect::from_min_size(pos2(full.left(), top), vec2(full.width(), h));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(pane)
                .id_salt(("strip", page.0)),
        );
        child.set_clip_rect(pane.intersect(ui.clip_rect()));
        child.painter().rect_filled(pane, 0.0, pal.panel);
        match s {
            Strip::Interface => crate::panels::interface::ui(state, &mut child, page),
            Strip::Hotkeys => crate::panels::interface::hotkeys_ui(state, &mut child),
            Strip::ElementList => crate::panels::element_list::ui(state, &mut child, page),
        }
        // splitter
        let sp = Rect::from_min_size(
            pos2(full.left(), pane.bottom() - 2.0),
            vec2(full.width(), 5.0),
        );
        let sresp = ui.interact(
            sp,
            ui.scope_id().with(("strip-split", page.0)),
            Sense::drag(),
        );
        if sresp.hovered() || sresp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if sresp.dragged()
            && let Some(p) = state.project.as_mut()
        {
            p.view(page).strip_height = (h + sresp.drag_delta().y).max(80.0);
        }
        ui.painter()
            .hline(full.x_range(), pane.bottom(), Stroke::new(1.0, pal.border));
        top = pane.bottom() + 1.0;
    }
    let area = Rect::from_min_max(pos2(full.left(), top), full.max);
    canvas_ui(state, ui, page, area);
}

fn element_insert_key(rect: Option<IRect>) -> String {
    format!("{rect:?}")
}

/// Inserts a template element; `rect` = frame in page coordinates, or the
/// template size at `at`.
pub fn insert_template(
    state: &mut AppState,
    page: PageId,
    key: &str,
    at: (i32, i32),
    rect: Option<IRect>,
) -> Option<ElemId> {
    let _ = element_insert_key(rect);
    let tpl = TemplateStore::builtin().get(key)?;
    let mut e = match tpl.element() {
        Ok(e) => e,
        Err(err) => {
            state.error(
                crate::messages::Source::Import,
                format!("Template {key}: {err}"),
            );
            return None;
        }
    };
    let f = geometry::frame(&e);
    let target = rect.unwrap_or(IRect::new(at.0, at.1, f.w, f.h));
    let proj = state.project.as_mut()?;
    let entered = proj.views.get(&page).and_then(|v| v.entered);
    let off = entered
        .and_then(|g| proj.doc.page(page)?.absolute_frame(g))
        .map_or((0, 0), |r| (r.x, r.y));
    let local = IRect::new(
        target.x - off.0,
        target.y - off.1,
        target.w.max(1),
        target.h.max(1),
    );
    if rect.is_some() {
        geometry::set_frame(&mut e, local);
    } else {
        geometry::translate(&mut e, local.x - f.x, local.y - f.y);
    }
    let r = proj.doc.insert_elements(page, vec![e], entered, None);
    let ids = state.apply_result(r, "Insert")?;
    let id = ids.first().copied()?;
    state.set_selection(vec![id]);
    let name = tpl.display_name(&state.schema.repository, "en");
    state.status = format!("Inserted {name}");
    Some(id)
}

#[allow(clippy::too_many_lines)]
fn canvas_ui(state: &mut AppState, ui: &mut Ui, page: PageId, area: Rect) {
    let pal = state.pal.clone();
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let rulers = state.settings.rulers;
    let canvas = if rulers {
        Rect::from_min_max(area.min + vec2(18.0, 18.0), area.max)
    } else {
        area
    };
    state.canvas.last_canvas_rect = Some(canvas);
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, pal.backdrop);

    let (zoom, offset) = {
        let v = state.project.as_mut().expect("checked").view(page);
        (v.zoom, v.offset)
    };
    let origin = canvas.min + offset;
    let origin = pos2(
        (origin.x * ppp).round() / ppp,
        (origin.y * ppp).round() / ppp,
    );
    let xf = ViewXf { origin, zoom };
    state.canvas.last_view = Some((page, xf));

    // ---------------------------------------------------------------- input
    let id = Id::unique(("canvas", page.0));
    let resp = ui.interact(canvas, id, Sense::click_and_drag());
    widgets::label_widget(&resp, egui::Role::Canvas, true, "Visualization canvas");
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let over = pointer.is_some_and(|p| canvas.contains(p)) && resp.contains_pointer();
    state.canvas.cursor_page = if over {
        pointer.map(|p| xf.to_page(p))
    } else {
        None
    };
    let text_focus = crate::app::text_input_focused(&ctx);
    let space = !text_focus && ctx.input(|i| i.key_down(Key::Space));
    let mods = ctx.input(|i| i.modifiers);

    // wheel: ctrl = zoom at cursor, else scroll
    if over {
        let (zd, scroll) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta()));
        if let Some(pos) = pointer {
            let v = state.project.as_mut().expect("checked").view(page);
            if (zd - 1.0).abs() > 1e-4 {
                let new = (v.zoom * zd).clamp(0.1, 32.0);
                zoom_at(v, pos - canvas.min, new);
            } else if scroll != Vec2::ZERO {
                v.offset += scroll;
            }
        }
    }

    // page geometry for clamping/drawing
    let (pw, ph, sel, entered) = {
        let p = state.project.as_ref().expect("checked");
        let pg = p.doc.page(page).expect("checked");
        let (w, h) = pg.size().unwrap_or((800, 480));
        let v = p.views.get(&page).cloned().unwrap_or_default();
        (w, h, v.selection, v.entered)
    };
    // pan gestures (middle button / space+drag / pan tool)
    let pan_mode = space || state.canvas.tool == Tool::Pan;
    if matches!(state.canvas.gesture, Gesture::None)
        && (resp.drag_started_by(PointerButton::Middle)
            || (pan_mode && resp.drag_started_by(PointerButton::Primary)))
        && let Some(p) = pointer
    {
        state.canvas.gesture = Gesture::Pan {
            start_offset: offset,
            start: p,
        };
    }

    let tool = state.canvas.tool.0.clone();
    let tol_screen = 4.0;
    let tol = f64::from(tol_screen / zoom);
    let pick_mode = match entered {
        Some(g) => PickMode::EnterGroup(g),
        None => PickMode::Outermost,
    };

    // press: decide target (handles first, in screen space)
    let primary_pressed = ctx.input(|i| i.pointer.primary_pressed());
    if primary_pressed
        && over
        && !pan_mode
        && matches!(state.canvas.gesture, Gesture::None)
        && state.canvas.text_edit.is_none()
        && let Some(pos) = pointer
    {
        let pp = xf.to_page(pos);
        match &tool {
            Tool::FormatPainter(_) => {}
            Tool::Select => {
                let target = press_target(state, page, &sel, &xf, pos, pick_mode, tol);
                state.canvas.press = Some((target.0.clone(), pp));
                if target.0 == PressTarget::Element
                    && let Some(hit) = target.1
                {
                    let mut s = sel.clone();
                    if mods.shift || mods.command {
                        if let Some(i) = s.iter().position(|x| *x == hit) {
                            s.remove(i);
                            state.canvas.press = None;
                        } else {
                            s.push(hit);
                        }
                    } else if !s.contains(&hit) {
                        s = vec![hit];
                    } else if s[0] != hit {
                        // clicking a selected element makes it the primary one
                        s.retain(|x| *x != hit);
                        s.insert(0, hit);
                    }
                    state.set_selection(s);
                }
            }
            Tool::Create(_) | Tool::Text | Tool::Pen => {
                state.canvas.press = Some((PressTarget::Empty, pp));
            }
            Tool::Pan => {}
        }
    }

    // drag start → gesture
    if resp.drag_started_by(PointerButton::Primary)
        && matches!(state.canvas.gesture, Gesture::None)
        && !pan_mode
        && let Some((target, start)) = state.canvas.press.clone()
    {
        match (&tool, target) {
            (Tool::Select, PressTarget::Handle(id, k)) => {
                if let Some(g) = start_resize(state, page, id, k, start) {
                    state.canvas.gesture = g;
                }
            }
            (Tool::Select, PressTarget::Rotate(_)) => {
                if let Some(g) = start_rotate(state, page, start) {
                    state.canvas.gesture = g;
                }
            }
            (Tool::Select, PressTarget::Element) => {
                let ids = state.selection();
                let movable: Vec<ElemId> = {
                    let p = state.project.as_ref().expect("checked");
                    let pg = p.doc.page(page).expect("checked");
                    pg.top_level_of(&ids)
                        .into_iter()
                        .filter(|i| pg.element(*i).is_some_and(|e| !e.editor.locked))
                        .collect()
                };
                if !movable.is_empty() {
                    let p = state.project.as_ref().expect("checked");
                    let pg = p.doc.page(page).expect("checked");
                    let base = pg
                        .selection_bounds(&movable)
                        .map(|b| b.to_rect())
                        .unwrap_or_default();
                    let index = Arc::new(SnapIndex::build(pg, &movable, None));
                    state.canvas.gesture = Gesture::Move {
                        start,
                        ids: movable,
                        delta: (0, 0),
                        snap: SnapState {
                            index: Some(index),
                            result: None,
                        },
                        base,
                    };
                }
            }
            (Tool::Select, PressTarget::Empty) => {
                let additive = mods.shift || mods.command;
                state.canvas.gesture = Gesture::Marquee {
                    start,
                    cur: start,
                    base: if additive { sel.clone() } else { Vec::new() },
                    additive,
                };
                if !additive {
                    state.set_selection(Vec::new());
                }
            }
            (Tool::Create(key), _) => {
                state.canvas.gesture = Gesture::Create {
                    key: key.clone(),
                    start,
                    cur: start,
                };
            }
            _ => {}
        }
    }

    // gesture update
    if let Some(pos) = pointer.or_else(|| ctx.input(|i| i.pointer.interact_pos())) {
        update_gesture(state, page, &xf, pos, mods.shift, mods.alt);
    }

    // release
    let released = ctx.input(|i| i.pointer.any_released());
    if released {
        finish_gesture(state, page);
        state.canvas.press = None;
    }

    // clicks
    if resp.clicked_by(PointerButton::Primary)
        && let Some(pos) = pointer
    {
        let pp = xf.to_page(pos);
        let at = (pp.0.round() as i32, pp.1.round() as i32);
        let at = snap_point(state, at);
        match tool.clone() {
            Tool::FormatPainter(src) => {
                let hit = state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(page))
                    .and_then(|pg| pick(pg, PointF::new(pp.0, pp.1), tol, PickMode::Deepest));
                match (hit, state.project.as_ref()) {
                    (Some(h), Some(p)) if h != ElemId(src) => {
                        let plan = visusys_edit::style::copy_look(
                            &p.doc,
                            page,
                            ElemId(src),
                            &[h],
                            visusys_edit::style::LookParts::default(),
                        );
                        state.apply_plan(plan, false);
                    }
                    _ => state.canvas.set_tool(Tool::Select),
                }
            }
            Tool::Select => {
                let hit = state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(page))
                    .and_then(|pg| pick(pg, PointF::new(pp.0, pp.1), tol, pick_mode));
                if hit.is_none() && !(mods.shift || mods.command) {
                    state.set_selection(Vec::new());
                    // clicking outside the entered group leaves it
                    if let Some(p) = state.project.as_mut() {
                        p.view(page).entered = None;
                    }
                }
            }
            Tool::Create(key) => {
                insert_template(state, page, &key, at, None);
                state.canvas.set_tool(Tool::Select);
            }
            Tool::Text => {
                if let Some(id) = insert_template(
                    state,
                    page,
                    "Allgemeine_Steuerelemente/Beschriftung",
                    at,
                    None,
                ) {
                    state
                        .canvas
                        .begin_text_edit(state.project.as_ref(), page, id);
                    if let Some(t) = state.canvas.text_edit.as_mut() {
                        t.text.clear();
                    }
                }
                state.canvas.set_tool(Tool::Select);
            }
            Tool::Pen => {
                state.canvas.pen.push(at);
            }
            Tool::Pan => {}
        }
    }
    if resp.double_clicked_by(PointerButton::Primary)
        && let Some(pos) = pointer
    {
        let pp = xf.to_page(pos);
        if tool == Tool::Pen {
            finish_pen(state, page);
        } else if tool == Tool::Select {
            double_click(state, page, PointF::new(pp.0, pp.1), tol);
        }
    }
    if resp.secondary_clicked()
        && let Some(pos) = pointer
        && tool == Tool::Select
    {
        let pp = xf.to_page(pos);
        let hit = state
            .project
            .as_ref()
            .and_then(|p| p.doc.page(page))
            .and_then(|pg| pick(pg, PointF::new(pp.0, pp.1), tol, pick_mode));
        if let Some(h) = hit
            && !state.selection().contains(&h)
        {
            state.set_selection(vec![h]);
        }
    }
    resp.context_menu(|ui| canvas_context_menu(state, ui));

    // keyboard (canvas has focus or nothing else wants keys)
    if !text_focus && state.canvas.text_edit.is_none() && state.modal.is_none() {
        keyboard(state, &ctx, page);
    }

    // toolbox drop
    // (take_payload removes a payload of any type: check the type first)
    if egui::DragAndDrop::has_payload_of_type::<TemplateDrag>(&ctx)
        && let Some(payload) = resp.dnd_release_payload::<TemplateDrag>()
        && let Some(pos) = pointer
    {
        let pp = xf.to_page(pos);
        let at = snap_point(state, (pp.0.round() as i32, pp.1.round() as i32));
        insert_template(state, page, &payload.0, at, None);
    }

    // variable drop: bind to the element under the pointer, or insert a value row
    if egui::DragAndDrop::has_payload_of_type::<crate::binding::VarDrag>(&ctx)
        && let Some(v) = resp.dnd_release_payload::<crate::binding::VarDrag>()
        && let Some(pos) = pointer
    {
        let pp = xf.to_page(pos);
        let hit = state
            .project
            .as_ref()
            .and_then(|p| p.doc.page(page))
            .and_then(|pg| pick(pg, PointF::new(pp.0, pp.1), tol, pick_mode));
        let alt = ctx.input(|i| i.modifiers.alt);
        match hit {
            Some(h) => {
                let (targets, primary) = state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(page))
                    .and_then(|pg| pg.element(h))
                    .map(|e| crate::binding::targets(&state.schema.repository, e, &v))
                    .unwrap_or_default();
                match (targets.len(), primary) {
                    (0, _) => {
                        state.status = format!(
                            "{} ({}) cannot be bound to this element",
                            v.path, v.type_name
                        );
                    }
                    (_, Some(i)) if !alt => {
                        let t = targets[i].clone();
                        crate::binding::apply(state, page, h, &v, &t);
                    }
                    _ => {
                        state.set_selection(vec![h]);
                        state.canvas.bind_chooser = Some(BindChooser {
                            page,
                            element: h,
                            var: (*v).clone(),
                            at: pos,
                            targets,
                        });
                    }
                }
            }
            None => {
                let at = snap_point(state, (pp.0.round() as i32, pp.1.round() as i32));
                crate::binding::insert_value_row(state, page, &v, at);
            }
        }
    }
    bind_chooser(state, &ctx);

    // hover
    state.canvas.hover =
        if over && matches!(state.canvas.gesture, Gesture::None) && tool == Tool::Select {
            pointer.and_then(|pos| {
                let pp = xf.to_page(pos);
                state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(page))
                    .and_then(|pg| pick(pg, PointF::new(pp.0, pp.1), tol, pick_mode))
            })
        } else {
            None
        };

    // cursor icon
    if over {
        let icon = cursor_for(state, page, &xf, pointer, pan_mode, &tool, pick_mode, tol);
        ctx.set_cursor_icon(icon);
    }

    // ---------------------------------------------------------------- paint
    let (zoom, offset) = {
        let v = state.project.as_mut().expect("checked").view(page);
        (v.zoom, v.offset)
    };
    let origin = canvas.min + offset;
    let origin = pos2(
        (origin.x * ppp).round() / ppp,
        (origin.y * ppp).round() / ppp,
    );
    let xf = ViewXf { origin, zoom };
    state.canvas.last_view = Some((page, xf));
    let page_rect = xf.rect_to_screen(RectF::new(0.0, 0.0, f64::from(pw), f64::from(ph)));
    let cpainter = painter.with_clip_rect(canvas.intersect(ui.clip_rect()));
    // shadow
    cpainter.rect_filled(page_rect.translate(vec2(1.0, 2.0)), 0.0, pal.page_shadow);
    let drag = match &state.canvas.gesture {
        Gesture::Move { ids, delta, .. } if *delta != (0, 0) || !ids.is_empty() => {
            Some((ids.clone(), vec2(delta.0 as f32, delta.1 as f32)))
        }
        _ => None,
    };
    let dirty = state.dirty.remove(&page).unwrap_or(Some(Vec::new()));
    if let (Some(backend), Some(p)) = (state.backend.as_mut(), state.project.as_ref())
        && let Some(pg) = p.doc.page(page)
    {
        let style = p
            .doc
            .settings
            .style
            .clone()
            .unwrap_or_else(|| "Flat style".into());
        let req = PaintRequest {
            page: pg,
            page_id: page,
            revision: p.doc.revision(),
            dirty,
            xf,
            clip: canvas,
            ppp,
            drag: drag.as_ref().map(|(ids, off)| (ids.as_slice(), *off)),
            style: &style,
            schema: &state.schema,
        };
        backend.paint(&cpainter, &req, &pal);
        if backend.busy() {
            ctx.request_repaint();
        }
    }
    if state.settings.grid {
        overlay::grid(
            &cpainter,
            page_rect,
            canvas,
            &xf,
            f64::from(state.settings.grid_size),
            &pal,
        );
    }
    // overlay
    if let Some(p) = state.project.as_ref()
        && let Some(pg) = p.doc.page(page)
    {
        let sel = p.selection(page).to_vec();
        if let Some(h) = state.canvas.hover
            && !sel.contains(&h)
        {
            overlay::hover(&cpainter, pg, h, &xf, &pal);
        }
        if let Some(g) = entered
            && let Some((c, _, _)) = overlay::frame_corners(pg, g)
        {
            let pts: Vec<Pos2> = c.iter().map(|q| xf.to_screen(q.x, q.y)).collect();
            let mut closed = pts.clone();
            closed.push(pts[0]);
            overlay::haloed_line(&cpainter, closed, pal.guide, &pal);
        }
        match &state.canvas.gesture {
            Gesture::Move {
                ids, delta, snap, ..
            } => {
                let off = vec2(delta.0 as f32, delta.1 as f32) * zoom;
                let moved = cpainter.clone();
                for id in ids {
                    if let Some((c, _, _)) = overlay::frame_corners(pg, *id) {
                        let pts: Vec<Pos2> =
                            c.iter().map(|q| xf.to_screen(q.x, q.y) + off).collect();
                        overlay::dotted_outline(&moved, &pts, &pal);
                    }
                }
                overlay::snap_result(&cpainter, pg, snap.result.as_ref(), &xf, &pal);
                if let (Some(b), Some(pos)) = (pg.selection_bounds(ids), pointer) {
                    overlay::pill(
                        &cpainter,
                        pos,
                        &format!(
                            "X {} Y {}",
                            (b.x0 as i32) + delta.0,
                            (b.y0 as i32) + delta.1
                        ),
                        &pal,
                    );
                }
            }
            Gesture::Resize { snap, current, .. } => {
                overlay::selection(&cpainter, pg, &sel, &xf, &pal, true);
                overlay::snap_result(&cpainter, pg, snap.result.as_ref(), &xf, &pal);
                if let Some(pos) = pointer {
                    overlay::pill(
                        &cpainter,
                        pos,
                        &format!("W {} H {}", current.w, current.h),
                        &pal,
                    );
                }
            }
            Gesture::Rotate { current, .. } => {
                overlay::selection(&cpainter, pg, &sel, &xf, &pal, true);
                if let Some(pos) = pointer {
                    overlay::pill(&cpainter, pos, &format!("{current}°"), &pal);
                }
            }
            Gesture::Marquee { start, cur, .. } => {
                overlay::selection(&cpainter, pg, &sel, &xf, &pal, false);
                let r =
                    Rect::from_two_pos(xf.to_screen(start.0, start.1), xf.to_screen(cur.0, cur.1));
                overlay::marquee(&cpainter, r, &pal);
            }
            Gesture::Create { start, cur, .. } => {
                let r =
                    Rect::from_two_pos(xf.to_screen(start.0, start.1), xf.to_screen(cur.0, cur.1));
                cpainter.rect_stroke(r, 0.0, Stroke::new(1.0, pal.sel), StrokeKind::Inside);
                if let Some(pos) = pointer {
                    overlay::pill(
                        &cpainter,
                        pos,
                        &format!(
                            "W {} H {}",
                            (r.width() / zoom).round(),
                            (r.height() / zoom).round()
                        ),
                        &pal,
                    );
                }
            }
            Gesture::Pan { .. } | Gesture::None => {
                overlay::selection(
                    &cpainter,
                    pg,
                    &sel,
                    &xf,
                    &pal,
                    state.canvas.text_edit.is_none(),
                );
            }
        }
        // arrange preview (hovered toolbar / menu command)
        if let Some(cmd) = state.canvas.preview
            && let Some(Ok(plan)) = state.arrange_plan(cmd)
        {
            for g in plan
                .geometry_preview(&p.doc)
                .iter()
                .filter(|g| g.page == page)
            {
                let r = xf.rect_to_screen(g.after.to_f());
                let pts = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                cpainter.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.5, pal.accent),
                    4.0,
                    3.0,
                ));
            }
        }
        // pen preview
        if tool == Tool::Pen && !state.canvas.pen.is_empty() {
            let mut pts: Vec<Pos2> = state
                .canvas
                .pen
                .iter()
                .map(|p| xf.to_screen(f64::from(p.0), f64::from(p.1)))
                .collect();
            if let Some(pos) = pointer {
                pts.push(pos);
            }
            overlay::haloed_line(&cpainter, pts, pal.sel, &pal);
        }
        // variable drag: highlight the element that would be bound
        if resp
            .dnd_hover_payload::<crate::binding::VarDrag>()
            .is_some()
            && let Some(pos) = pointer
        {
            let pp = xf.to_page(pos);
            let target = state
                .project
                .as_ref()
                .and_then(|p| p.doc.page(page))
                .and_then(|pg| {
                    pick(pg, PointF::new(pp.0, pp.1), tol, pick_mode)
                        .and_then(|h| pg.element(h))
                        .map(geometry::frame)
                });
            if let Some(f) = target {
                let a = xf.to_screen(f64::from(f.x), f64::from(f.y));
                let b = xf.to_screen(f64::from(f.x + f.w), f64::from(f.y + f.h));
                let r = Rect::from_two_pos(a, b).expand(2.0);
                cpainter.rect_stroke(
                    r,
                    2.0,
                    Stroke::new(2.0, pal.binding_text),
                    StrokeKind::Outside,
                );
            }
        }
        // toolbox drag preview
        if let Some(payload) = resp.dnd_hover_payload::<TemplateDrag>()
            && let Some(pos) = pointer
            && let Some(t) = TemplateStore::builtin().get(&payload.0)
        {
            let r = Rect::from_min_size(
                pos,
                vec2(t.record.width as f32, t.record.height as f32) * zoom,
            );
            cpainter.rect_stroke(r, 0.0, Stroke::new(1.0, pal.sel), StrokeKind::Inside);
            cpainter.rect_filled(r, 0.0, pal.marquee_fill);
        }
    }
    // in-place text editor
    text_editor(state, ui, page, &xf);
    // rulers
    if rulers {
        overlay::rulers(&painter, area, &xf, state.canvas.cursor_page, &pal);
    }
    scrollbars(state, ui, page, canvas, page_rect);
    zoom_box(state, ui, page, canvas);
    if !matches!(state.canvas.gesture, Gesture::None) {
        ctx.request_repaint();
    }
}

fn pick(pg: &visusys_model::Page, p: PointF, tol: f64, mode: PickMode) -> Option<ElemId> {
    let hit = pg.pick(p, tol, mode)?;
    // locked elements cannot be picked on the canvas
    if pg.element(hit).is_some_and(|e| e.editor.locked) {
        return None;
    }
    Some(hit)
}

fn press_target(
    state: &AppState,
    page: PageId,
    sel: &[ElemId],
    xf: &ViewXf,
    pos: Pos2,
    mode: PickMode,
    tol: f64,
) -> (PressTarget, Option<ElemId>) {
    let Some(pg) = state.project.as_ref().and_then(|p| p.doc.page(page)) else {
        return (PressTarget::Empty, None);
    };
    // handles of the selected elements (screen space, 13 px hit area)
    for &id in sel {
        if pg.element(id).is_some_and(|e| e.editor.locked) {
            continue;
        }
        let Some((c, _, _)) = overlay::frame_corners(pg, id) else {
            continue;
        };
        for k in 0..8 {
            let h = overlay::handle_pos(&c, k);
            if Rect::from_center_size(xf.to_screen(h.x, h.y), vec2(13.0, 13.0)).contains(pos) {
                return (PressTarget::Handle(id, k), Some(id));
            }
        }
    }
    // rotation zone just outside the corner handles of the primary element
    if let Some(&id) = sel.first()
        && let Some((c, _, _)) = overlay::frame_corners(pg, id)
    {
        for k in [0usize, 2, 5, 7] {
            let h = overlay::handle_pos(&c, k);
            let hs = xf.to_screen(h.x, h.y);
            let d = hs.distance(pos);
            if d > 7.0 && d <= 7.0 + 14.0 {
                let q: [Pos2; 4] = [0, 1, 2, 3].map(|i| xf.to_screen(c[i].x, c[i].y));
                if !overlay::quad_contains(&q, pos) {
                    return (PressTarget::Rotate(id), Some(id));
                }
            }
        }
    }
    let pp = xf.to_page(pos);
    match pick(pg, PointF::new(pp.0, pp.1), tol, mode) {
        Some(h) => (PressTarget::Element, Some(h)),
        None => (PressTarget::Empty, None),
    }
}

#[allow(clippy::too_many_arguments)]
fn cursor_for(
    state: &AppState,
    page: PageId,
    xf: &ViewXf,
    pointer: Option<Pos2>,
    pan: bool,
    tool: &Tool,
    mode: PickMode,
    tol: f64,
) -> CursorIcon {
    if let Gesture::Pan { .. } = state.canvas.gesture {
        return CursorIcon::Grabbing;
    }
    if pan {
        return CursorIcon::Grab;
    }
    match tool {
        Tool::Create(_) | Tool::Pen => return CursorIcon::Crosshair,
        Tool::FormatPainter(_) => return CursorIcon::Copy,
        Tool::Text => return CursorIcon::Text,
        _ => {}
    }
    match &state.canvas.gesture {
        Gesture::Move { .. } => return CursorIcon::Move,
        Gesture::Rotate { .. } => return CursorIcon::Grabbing,
        Gesture::Resize { handle, .. } => return resize_cursor(*handle),
        _ => {}
    }
    let Some(pos) = pointer else {
        return CursorIcon::Default;
    };
    let sel = state.selection();
    match press_target(state, page, &sel, xf, pos, mode, tol) {
        (PressTarget::Handle(_, k), _) => resize_cursor(k),
        (PressTarget::Rotate(_), _) => CursorIcon::Grab,
        (PressTarget::Element, Some(h)) if sel.contains(&h) => CursorIcon::Move,
        _ => CursorIcon::Default,
    }
}

fn resize_cursor(k: usize) -> CursorIcon {
    match k {
        0 | 7 => CursorIcon::ResizeNwSe,
        2 | 5 => CursorIcon::ResizeNeSw,
        1 | 6 => CursorIcon::ResizeVertical,
        _ => CursorIcon::ResizeHorizontal,
    }
}

fn snap_point(state: &AppState, p: (i32, i32)) -> (i32, i32) {
    if !state.settings.snap {
        return p;
    }
    let g = state.settings.grid_size.max(1) as i32;
    (
        (p.0 as f32 / g as f32).round() as i32 * g,
        (p.1 as f32 / g as f32).round() as i32 * g,
    )
}

fn start_resize(
    state: &mut AppState,
    page: PageId,
    id: ElemId,
    handle: usize,
    start: (f64, f64),
) -> Option<Gesture> {
    let key = state.canvas.next_key("resize");
    let pg = state.project.as_ref()?.doc.page(page)?;
    let e = pg.element(id)?;
    let abs = pg.absolute_frame(id)?;
    let off = pg.offset_of(id);
    Some(Gesture::Resize {
        id,
        handle,
        start_abs: abs,
        parent_off: (off.x.round() as i32, off.y.round() as i32),
        start,
        angle: geometry::angle(e) as f64,
        key,
        changed: false,
        snap: SnapState {
            index: Some(Arc::new(SnapIndex::build(pg, &[id], None))),
            result: None,
        },
        current: abs,
    })
}

fn start_rotate(state: &mut AppState, page: PageId, start: (f64, f64)) -> Option<Gesture> {
    let key = state.canvas.next_key("rotate");
    let sel = state.selection();
    let pg = state.project.as_ref()?.doc.page(page)?;
    let top = pg.top_level_of(&sel);
    let (_, pivot, _) = overlay::frame_corners(pg, *sel.first()?)?;
    let ids: Vec<(ElemId, i64)> = top
        .iter()
        .filter_map(|&i| pg.element(i).map(|e| (i, geometry::angle(e))))
        .collect();
    let start_angle = (start.1 - pivot.y).atan2(start.0 - pivot.x).to_degrees();
    let current = ids.first().map_or(0, |x| x.1);
    Some(Gesture::Rotate {
        ids,
        pivot,
        start_angle,
        key,
        changed: false,
        current,
    })
}

#[allow(clippy::too_many_lines)]
fn update_gesture(
    state: &mut AppState,
    page: PageId,
    xf: &ViewXf,
    pos: Pos2,
    shift: bool,
    alt: bool,
) {
    let pp = xf.to_page(pos);
    let settings = SnapSettings {
        tolerance_px: f64::from(state.theme.size.snap_threshold),
        zoom: f64::from(xf.zoom),
        grid: state
            .settings
            .snap
            .then_some(state.settings.grid_size.max(1) as i32),
        elements: state.settings.snap_elements,
        page: state.settings.snap_elements,
        ..SnapSettings::default()
    };
    let mut gesture = std::mem::take(&mut state.canvas.gesture);
    match &mut gesture {
        Gesture::None => {}
        Gesture::Pan {
            start_offset,
            start,
        } => {
            if let Some(p) = state.project.as_mut() {
                p.view(page).offset = *start_offset + (pos - *start);
            }
        }
        Gesture::Marquee {
            start,
            cur,
            base,
            additive,
        } => {
            *cur = pp;
            if let Some(p) = state.project.as_ref()
                && let Some(pg) = p.doc.page(page)
            {
                let r = RectF::new(start.0, start.1, cur.0, cur.1);
                // left→right drag: fully inside; right→left: touching (CAD convention)
                let contained = cur.0 >= start.0;
                let within = p.views.get(&page).and_then(|v| v.entered);
                let hits = pg.marquee(r, contained, within);
                let mut s = base.clone();
                for h in hits {
                    if !s.contains(&h) {
                        s.push(h);
                    }
                }
                let _ = additive;
                if let Some(pm) = state.project.as_mut() {
                    pm.view(page).selection = s;
                }
            }
        }
        Gesture::Move {
            start,
            delta,
            snap,
            base,
            ..
        } => {
            let mut dx = (pp.0 - start.0).round() as i32;
            let mut dy = (pp.1 - start.1).round() as i32;
            if shift {
                // constrain to the dominant axis
                if dx.abs() > dy.abs() {
                    dy = 0;
                } else {
                    dx = 0;
                }
            }
            snap.result = None;
            if !alt && let Some(index) = &snap.index {
                let r = index.snap_move(base.translated(dx, dy), &settings);
                if !shift || dy == 0 {
                    dx += r.dx;
                }
                if !shift || dx == 0 {
                    dy += r.dy;
                }
                snap.result = Some(r);
            }
            *delta = (dx, dy);
        }
        Gesture::Resize {
            id,
            handle,
            start_abs,
            parent_off,
            start,
            angle,
            key,
            changed,
            snap,
            current,
        } => {
            let (mut dx, mut dy) = (pp.0 - start.0, pp.1 - start.1);
            if *angle != 0.0 {
                let a = (-*angle).to_radians();
                let (s, c) = a.sin_cos();
                let (rx, ry) = (dx * c - dy * s, dx * s + dy * c);
                dx = rx;
                dy = ry;
            }
            let (fx, fy) = overlay::HANDLES[*handle];
            let mut x0 = f64::from(start_abs.x);
            let mut y0 = f64::from(start_abs.y);
            let mut x1 = x0 + f64::from(start_abs.w);
            let mut y1 = y0 + f64::from(start_abs.h);
            if fx == 0.0 {
                x0 += dx;
            } else if fx == 1.0 {
                x1 += dx;
            }
            if fy == 0.0 {
                y0 += dy;
            } else if fy == 1.0 {
                y1 += dy;
            }
            snap.result = None;
            if !alt
                && *angle == 0.0
                && !shift
                && x1 > x0
                && y1 > y0
                && let Some(index) = &snap.index
            {
                let h = match *handle {
                    0 => Handle::NW,
                    1 => Handle::N,
                    2 => Handle::NE,
                    3 => Handle::W,
                    4 => Handle::E,
                    5 => Handle::SW,
                    6 => Handle::S,
                    _ => Handle::SE,
                };
                let prop = IRect::new(
                    x0.round() as i32,
                    y0.round() as i32,
                    (x1 - x0).round() as i32,
                    (y1 - y0).round() as i32,
                );
                let r = index.snap_resize(prop, h, &settings);
                x0 = f64::from(r.rect.x);
                y0 = f64::from(r.rect.y);
                x1 = f64::from(r.rect.x + r.rect.w);
                y1 = f64::from(r.rect.y + r.rect.h);
                snap.result = Some(r);
            }
            // Shift keeps the aspect ratio (corner handles)
            if shift && fx != 0.5 && fy != 0.5 && start_abs.w > 0 && start_abs.h > 0 {
                let ratio = f64::from(start_abs.w) / f64::from(start_abs.h);
                let w = (x1 - x0).abs();
                let h = (y1 - y0).abs();
                let (nw, nh) = if w / ratio > h {
                    (w, w / ratio)
                } else {
                    (h * ratio, h)
                };
                if fx == 0.0 {
                    x0 = x1 - nw;
                } else {
                    x1 = x0 + nw;
                }
                if fy == 0.0 {
                    y0 = y1 - nh;
                } else {
                    y1 = y0 + nh;
                }
            }
            let (ax, bx) = (x0.min(x1), x0.max(x1));
            let (ay, by) = (y0.min(y1), y0.max(y1));
            let nr = IRect::new(
                ax.round() as i32,
                ay.round() as i32,
                ((bx - ax).round() as i32).max(1),
                ((by - ay).round() as i32).max(1),
            );
            if nr != *current {
                *current = nr;
                let local = IRect::new(nr.x - parent_off.0, nr.y - parent_off.1, nr.w, nr.h);
                if let Some(p) = state.project.as_mut() {
                    let name = p
                        .doc
                        .page(page)
                        .map(|pg| edit::describe_elements(pg, &[*id]))
                        .unwrap_or_default();
                    let r = edit::set_frames(
                        &mut p.doc,
                        page,
                        &[(*id, local)],
                        &format!("Resize {name}"),
                        Some(key.clone()),
                    )
                    .map(|r| ((), r));
                    if state.apply_result(r, "Resize").is_some() {
                        *changed = true;
                    }
                }
            }
        }
        Gesture::Rotate {
            ids,
            pivot,
            start_angle,
            key,
            changed,
            current,
        } => {
            let a = (pp.1 - pivot.y).atan2(pp.0 - pivot.x).to_degrees();
            let mut d = a - *start_angle;
            if shift {
                d = (d / 15.0).round() * 15.0;
            }
            let d = d.round() as i64;
            let first = ids.first().map_or(0, |x| x.1);
            let target = (first + d).rem_euclid(360);
            if target != *current {
                *current = target;
                let angles: Vec<(ElemId, i64)> = ids.iter().map(|(i, a0)| (*i, a0 + d)).collect();
                if let Some(p) = state.project.as_mut() {
                    let r = edit::rotate_to(&mut p.doc, page, &angles, Some(key.clone()))
                        .map(|r| ((), r));
                    if state.apply_result(r, "Rotate").is_some() {
                        *changed = true;
                    }
                }
            }
        }
        Gesture::Create { cur, .. } => {
            *cur = pp;
        }
    }
    state.canvas.gesture = gesture;
}

fn finish_gesture(state: &mut AppState, page: PageId) {
    let g = std::mem::take(&mut state.canvas.gesture);
    match g {
        Gesture::Move { ids, delta, .. } if delta != (0, 0) => {
            if let Some(p) = state.project.as_mut() {
                let r =
                    edit::move_by(&mut p.doc, page, &ids, delta.0, delta.1, None).map(|r| ((), r));
                state.apply_result(r, "Move");
            }
        }
        Gesture::Create { key, start, cur } => {
            let x0 = start.0.min(cur.0).round() as i32;
            let y0 = start.1.min(cur.1).round() as i32;
            let w = (cur.0 - start.0).abs().round() as i32;
            let h = (cur.1 - start.1).abs().round() as i32;
            let (x0, y0) = snap_point(state, (x0, y0));
            if w >= 3 && h >= 3 {
                insert_template(state, page, &key, (x0, y0), Some(IRect::new(x0, y0, w, h)));
            } else {
                insert_template(state, page, &key, (x0, y0), None);
            }
            state.canvas.set_tool(Tool::Select);
        }
        _ => {}
    }
}

fn cancel_gesture(state: &mut AppState) -> bool {
    let g = std::mem::take(&mut state.canvas.gesture);
    match g {
        Gesture::None => false,
        Gesture::Resize { changed: true, .. } | Gesture::Rotate { changed: true, .. } => {
            if let Some(p) = state.project.as_mut() {
                let _ = p.doc.undo();
            }
            state.changed_all();
            state.status = "Cancelled".into();
            true
        }
        Gesture::Marquee { base, .. } => {
            state.set_selection(base);
            true
        }
        _ => {
            state.status = "Cancelled".into();
            true
        }
    }
}

fn double_click(state: &mut AppState, page: PageId, p: PointF, tol: f64) {
    let Some(proj) = state.project.as_ref() else {
        return;
    };
    let Some(pg) = proj.doc.page(page) else {
        return;
    };
    let entered = proj.views.get(&page).and_then(|v| v.entered);
    let mode = match entered {
        Some(g) => PickMode::EnterGroup(g),
        None => PickMode::Outermost,
    };
    let Some(hit) = pick(pg, p, tol, mode) else {
        return;
    };
    if pg
        .element(hit)
        .is_some_and(visusys_model::Element::is_group)
    {
        // enter the group, select the child under the pointer
        let child = pg.pick(p, tol, PickMode::EnterGroup(hit));
        if let Some(pm) = state.project.as_mut() {
            let v = pm.view(page);
            v.entered = Some(hit);
            v.selection = child.into_iter().collect();
        }
        state.props.on_selection_changed();
        state.status = "Inside group (Esc leaves it)".into();
    } else {
        state.set_selection(vec![hit]);
        if state.canvas.can_edit_text(state) {
            state
                .canvas
                .begin_text_edit(state.project.as_ref(), page, hit);
        }
    }
}

fn finish_pen(state: &mut AppState, page: PageId) {
    let mut pts = std::mem::take(&mut state.canvas.pen);
    pts.dedup();
    if pts.len() < 2 {
        state.canvas.set_tool(Tool::Select);
        return;
    }
    let Some(tpl) = TemplateStore::builtin().get("Basis/Linienzug") else {
        return;
    };
    let Ok(mut e) = tpl.element() else { return };
    let points: Vec<visusys_model::Point> = pts
        .iter()
        .map(|p| visusys_model::Point::new(p.0, p.1))
        .collect();
    geometry::set_points(&mut e, &points);
    if let Some(p) = state.project.as_mut() {
        let r = p.doc.insert_elements(page, vec![e], None, None);
        if let Some(ids) = state.apply_result(r, "Insert polyline") {
            state.set_selection(ids);
        }
    }
    state.canvas.set_tool(Tool::Select);
}

fn keyboard(state: &mut AppState, ctx: &egui::Context, page: PageId) {
    let (esc, enter, arrows, big) = ctx.input(|i| {
        let d = |k| i.key_pressed(k);
        let mut v = (0, 0);
        if d(Key::ArrowLeft) {
            v.0 -= 1;
        }
        if d(Key::ArrowRight) {
            v.0 += 1;
        }
        if d(Key::ArrowUp) {
            v.1 -= 1;
        }
        if d(Key::ArrowDown) {
            v.1 += 1;
        }
        (d(Key::Escape), d(Key::Enter), v, i.modifiers.shift)
    });
    let cmd_mod = ctx.input(|i| i.modifiers.command || i.modifiers.alt);
    if arrows != (0, 0) && !cmd_mod {
        let sel = state.selection();
        if !sel.is_empty() {
            let step = if big { state.settings.big_nudge } else { 1 };
            let key = format!(
                "nudge-{}",
                sel.iter()
                    .map(|i| i.0.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if let Some(p) = state.project.as_mut() {
                let r = edit::move_by(
                    &mut p.doc,
                    page,
                    &sel,
                    arrows.0 * step,
                    arrows.1 * step,
                    Some(key),
                )
                .map(|r| ((), r));
                state.apply_result(r, "Move");
            }
        }
    }
    if enter && state.canvas.tool == Tool::Pen {
        finish_pen(state, page);
    }
    if esc {
        if cancel_gesture(state) {
            return;
        }
        if state.canvas.tool != Tool::Select {
            state.canvas.set_tool(Tool::Select);
            return;
        }
        let entered = state
            .project
            .as_ref()
            .and_then(|p| p.views.get(&page))
            .and_then(|v| v.entered);
        if entered.is_some() {
            state.pending.push(Cmd::SelectParent);
        } else {
            state.set_selection(Vec::new());
        }
    }
}

fn canvas_context_menu(state: &mut AppState, ui: &mut Ui) {
    use widgets::{menu_item, menu_separator};
    let pal = state.pal.clone();
    for c in [
        Cmd::Cut,
        Cmd::CopyForCodesys,
        Cmd::PasteFromCodesys,
        Cmd::Duplicate,
        Cmd::Delete,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    ui.menu_button("Order", |ui| {
        for c in [
            Cmd::BringToFront,
            Cmd::BringForward,
            Cmd::SendBackward,
            Cmd::SendToBack,
        ] {
            menu_item(ui, state, c, None);
        }
    });
    ui.menu_button("Alignment", |ui| {
        for c in [
            Cmd::AlignLeft,
            Cmd::AlignCenterH,
            Cmd::AlignRight,
            Cmd::AlignTop,
            Cmd::AlignMiddleV,
            Cmd::AlignBottom,
            Cmd::SameWidth,
            Cmd::SameHeight,
            Cmd::SameSize,
            Cmd::SpaceH,
            Cmd::SpaceV,
            Cmd::DistributeH,
            Cmd::DistributeV,
            Cmd::CenterOnPage,
        ] {
            menu_item(ui, state, c, None);
        }
    });
    menu_item(ui, state, Cmd::Group, None);
    menu_item(ui, state, Cmd::Ungroup, None);
    menu_separator(ui, &pal);
    for c in [
        Cmd::EditText,
        Cmd::InputConfiguration,
        Cmd::ToggleLock,
        Cmd::ToggleHide,
        Cmd::RotateCw,
    ] {
        menu_item(ui, state, c, None);
    }
    menu_separator(ui, &pal);
    menu_item(ui, state, Cmd::SelectAll, None);
    menu_item(ui, state, Cmd::PageProperties, None);
}

fn text_editor(state: &mut AppState, ui: &mut Ui, page: PageId, xf: &ViewXf) {
    let Some(te) = state.canvas.text_edit.as_mut() else {
        return;
    };
    if te.page != page {
        return;
    }
    let Some(pg) = state.project.as_ref().and_then(|p| p.doc.page(page)) else {
        state.canvas.text_edit = None;
        return;
    };
    let Some(b) = pg.absolute_bounds(te.id) else {
        state.canvas.text_edit = None;
        return;
    };
    let size = pg
        .element(te.id)
        .and_then(|e| access::text_properties(&state.schema.repository, e).font)
        .map_or(12.0, |f| f.size.max(8) as f32);
    let r = xf.rect_to_screen(b).expand(2.0);
    let r = Rect::from_min_size(r.min, vec2(r.width().max(80.0), r.height().max(22.0)));
    let pal = state.pal.clone();
    let te = state.canvas.text_edit.as_mut().expect("checked");
    let first = te.first_frame;
    te.first_frame = false;
    let out = egui::TextEdit::multiline(&mut te.text)
        .id(Id::unique("canvas-text-edit"))
        .font(ui_font((size * xf.zoom).clamp(9.0, 64.0)))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::same(2))
        .desired_width(r.width() - 4.0)
        .return_key(Some(egui::KeyboardShortcut::new(
            egui::Modifiers::SHIFT,
            Key::Enter,
        )));
    ui.painter().rect(
        r,
        0.0,
        pal.raised,
        Stroke::new(1.0, pal.border_focus),
        StrokeKind::Outside,
    );
    let resp = ui.put(r, out);
    widgets::label_widget(&resp, egui::Role::TextInput, true, "Element text");
    if first {
        resp.request_focus();
        if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
            let n = te_len(state);
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(n),
            )));
            s.store(ui.ctx(), resp.id);
        }
    }
    let (enter, esc) = ui.input(|i| {
        (
            i.key_pressed(Key::Enter) && !i.modifiers.shift,
            i.key_pressed(Key::Escape),
        )
    });
    if esc {
        state.canvas.text_edit = None;
        return;
    }
    if enter || (resp.lost_focus() && !first) {
        let te = state.canvas.text_edit.take().expect("checked");
        let text = te.text.trim_end_matches('\n').to_string();
        if let Some(p) = state.project.as_mut() {
            let cur = p
                .doc
                .page(page)
                .and_then(|pg| pg.element(te.id))
                .and_then(access::text)
                .unwrap_or("")
                .to_string();
            if cur != text {
                let r = edit::set_property(
                    &mut p.doc,
                    page,
                    &[te.id],
                    ids::TEXT,
                    &PropValue::Text(text),
                    "Edit Text",
                    None,
                )
                .map(|r| ((), r));
                state.apply_result(r, "Edit Text");
            }
        }
    }
}

fn te_len(state: &AppState) -> usize {
    state
        .canvas
        .text_edit
        .as_ref()
        .map_or(0, |t| t.text.chars().count())
}

fn scrollbars(state: &mut AppState, ui: &mut Ui, page: PageId, canvas: Rect, page_rect: Rect) {
    let pal = state.pal.clone();
    // content = page with margins, united with the view
    let content = Rect::from_min_max(
        page_rect.min - vec2(8.0, 8.0),
        page_rect.max + vec2(40.0, 40.0),
    )
    .union(canvas);
    let t = 6.0;
    for vertical in [false, true] {
        let (len_c, len_v, pos_v) = if vertical {
            (
                content.height(),
                canvas.height(),
                canvas.top() - content.top(),
            )
        } else {
            (
                content.width(),
                canvas.width(),
                canvas.left() - content.left(),
            )
        };
        if len_c <= len_v + 1.0 {
            continue;
        }
        let track = if vertical {
            Rect::from_min_max(
                pos2(canvas.right() - t - 2.0, canvas.top() + 2.0),
                pos2(canvas.right() - 2.0, canvas.bottom() - 12.0),
            )
        } else {
            Rect::from_min_max(
                pos2(canvas.left() + 2.0, canvas.bottom() - t - 2.0),
                pos2(canvas.right() - 100.0, canvas.bottom() - 2.0),
            )
        };
        let tl = if vertical {
            track.height()
        } else {
            track.width()
        };
        let th = (tl * len_v / len_c).max(24.0);
        let tp = (tl - th) * (pos_v / (len_c - len_v)).clamp(0.0, 1.0);
        let thumb = if vertical {
            Rect::from_min_size(pos2(track.left(), track.top() + tp), vec2(t, th))
        } else {
            Rect::from_min_size(pos2(track.left() + tp, track.top()), vec2(th, t))
        };
        let resp = ui.interact(
            thumb.expand(2.0),
            ui.scope_id().with(("scroll", page.0, vertical)),
            Sense::drag(),
        );
        let col = if resp.hovered() || resp.dragged() {
            pal.border_strong
        } else {
            pal.border
        };
        ui.painter().rect_filled(thumb, CornerRadius::same(3), col);
        if resp.dragged() {
            let d = if vertical {
                resp.drag_delta().y
            } else {
                resp.drag_delta().x
            };
            let k = (len_c - len_v) / (tl - th).max(1.0);
            if let Some(p) = state.project.as_mut() {
                let v = p.view(page);
                if vertical {
                    v.offset.y -= d * k;
                } else {
                    v.offset.x -= d * k;
                }
            }
        }
    }
}

fn zoom_box(state: &mut AppState, ui: &mut Ui, page: PageId, canvas: Rect) {
    let pal = state.pal.clone();
    let zoom = state.project.as_mut().map_or(1.0, |p| p.view(page).zoom);
    let field = Rect::from_min_size(
        pos2(canvas.right() - 82.0, canvas.bottom() - 28.0),
        vec2(52.0, 20.0),
    );
    let resp = ui.interact(
        field,
        ui.scope_id().with(("zoom-field", page.0)),
        Sense::click(),
    );
    widgets::label_widget(&resp, egui::Role::ComboBox, true, "Zoom");
    let p = ui.painter();
    p.rect(
        field,
        CornerRadius::same(3),
        pal.raised,
        Stroke::new(
            1.0,
            if resp.hovered() {
                pal.border_strong
            } else {
                pal.border
            },
        ),
        StrokeKind::Inside,
    );
    p.text(
        pos2(field.left() + 6.0, field.center().y),
        Align2::LEFT_CENTER,
        format!("{} %", (zoom * 100.0).round()),
        ui_font(12.0),
        pal.text,
    );
    let zr = Rect::from_center_size(
        pos2(field.right() + 12.0, field.center().y),
        vec2(20.0, 20.0),
    );
    let zresp = widgets::icon_button(ui, &pal, Icon::ZoomIn, 16.0, zr, "Zoom In (Ctrl+Plus)");
    if zresp.clicked() {
        state.pending.push(Cmd::ZoomIn);
    }
    egui::Popup::menu(&resp).show(|ui| {
        for z in [25, 50, 75, 100, 150, 200, 400, 800] {
            if ui.button(format!("{z} %")).clicked() {
                let zf = z as f32 / 100.0;
                state.canvas.zoom_to(state.project.as_mut(), zf);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Zoom to Fit").clicked() {
            state.pending.push(Cmd::ZoomFit);
            ui.close();
        }
    });
    let _ = &state.canvas.zoom_menu;
    let _ = mono_font(11.0);
}

/// The "bind to…" popup after an ambiguous variable drop.
fn bind_chooser(state: &mut AppState, ctx: &egui::Context) {
    let Some(c) = state.canvas.bind_chooser.clone() else {
        return;
    };
    let pal = state.pal.clone();
    let mut pick: Option<crate::binding::BindTarget> = None;
    let mut close = false;
    let area = egui::Area::new(egui::Id::unique("bind-chooser"))
        .fixed_pos(c.at + vec2(6.0, 6.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(220.0);
                ui.label(
                    egui::RichText::new(format!("Bind {}", c.var.path))
                        .font(mono_font(12.0))
                        .color(pal.binding_text),
                );
                ui.separator();
                for t in &c.targets {
                    let b = ui.add(egui::Button::new(t.label()).frame(false));
                    widgets::label_widget(
                        &b,
                        egui::Role::Button,
                        true,
                        &format!("Bind as {}", t.label()),
                    );
                    if b.clicked() {
                        pick = Some(t.clone());
                    }
                }
                ui.separator();
                if ui.add(egui::Button::new("Cancel").frame(false)).clicked() {
                    close = true;
                }
            });
        });
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && !ctx
            .pointer_interact_pos()
            .is_some_and(|p| area.response.rect.contains(p));
    if let Some(t) = pick {
        state.canvas.bind_chooser = None;
        crate::binding::apply(state, c.page, c.element, &c.var, &t);
    } else if close || esc || outside {
        state.canvas.bind_chooser = None;
    }
}
