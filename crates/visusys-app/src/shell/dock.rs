//! Docking with `egui_dock`: the default CODESYS-like layout, panel
//! show/hide, document tabs, layout persistence and the [`TabViewer`].
//!
//! Tool panels hide egui_dock's own tab bar and draw a CODESYS title bar
//! (title + chevron / pin / close) and, when a dock holds several panels,
//! a bottom tab strip. The hidden tab bar's drag area (the title bar) still
//! lets the user drag a panel into another dock.

use std::collections::HashMap;

use egui::{
    Color32, CornerRadius, Id, Margin, Pos2, Rect, Stroke, Ui, Vec2, WidgetText, pos2, vec2,
};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use serde::{Deserialize, Serialize};
use visusys_assets::Icon;
use visusys_model::PageId;

use crate::app::AppState;
use crate::settings::AppPaths;
use crate::shell::widgets::{self, TitleAction};
use crate::theme::Pal;

/// A dock tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    /// Project navigator.
    Project,
    /// Variables (symbol browser, stage 2).
    Variables,
    /// Visualization Toolbox.
    Toolbox,
    /// Properties.
    Properties,
    /// Messages.
    Messages,
    /// Find Results.
    FindResults,
    /// A visualization editor.
    Page(u64),
    /// The document area placeholder (no editor open).
    Start,
}

impl Tab {
    /// Title / tab name.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Project => "Project",
            Tab::Variables => "Variables",
            Tab::Toolbox => "Visualization Toolbox",
            Tab::Properties => "Properties",
            Tab::Messages => "Messages",
            Tab::FindResults => "Find Results",
            Tab::Page(_) => "Visualization",
            Tab::Start => "Start",
        }
    }
    /// Icon for bottom tabs and the auto-hide strip.
    pub fn icon(self) -> Icon {
        match self {
            Tab::Project => Icon::Pages,
            Tab::Variables => Icon::Variables,
            Tab::Toolbox => Icon::Toolbox,
            Tab::Properties => Icon::Properties,
            Tab::Messages => Icon::Problems,
            Tab::FindResults => Icon::Search,
            Tab::Page(_) | Tab::Start => Icon::Pages,
        }
    }
    fn is_document(self) -> bool {
        matches!(self, Tab::Page(_) | Tab::Start)
    }
    /// The side of the window a panel belongs to.
    pub fn side(self) -> Side {
        match self {
            Tab::Project | Tab::Variables => Side::Left,
            Tab::Toolbox | Tab::Properties => Side::Right,
            _ => Side::Bottom,
        }
    }
}

/// Edge of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Bottom.
    Bottom,
}

/// Panel sizes of the default layout for a window size (app-shell.md §1).
pub fn default_sizes(size: Vec2) -> (f32, f32, f32, f32) {
    if size.x >= 1600.0 {
        (300.0, 340.0, 210.0, 506.0)
    } else {
        (220.0, 290.0, 150.0, 352.0)
    }
}

/// The default layout for a window of `size` (logical px).
pub fn default_layout(size: Vec2) -> DockState<Tab> {
    let (left, right, bottom, toolbox) = default_sizes(size);
    let w = size.x.max(800.0);
    // menu 24 + toolbars 60 + status 24
    let h = (size.y - 108.0).max(400.0);
    let mut ds = DockState::new(vec![Tab::Start]);
    let s = ds.main_surface_mut();
    let [docs, right_n] = s.split_right(NodeIndex::root(), 1.0 - right / w, vec![Tab::Toolbox]);
    let _ = s.split_below(
        right_n,
        (toolbox / h).clamp(0.2, 0.8),
        vec![Tab::Properties],
    );
    // split_left: the fraction is the share of the new (left) node
    let [docs, _left] = s.split_left(docs, left / (w - right), vec![Tab::Project, Tab::Variables]);
    let _ = s.split_below(
        docs,
        1.0 - bottom / h,
        vec![Tab::Messages, Tab::FindResults],
    );
    ds
}

fn doc_leaf(ds: &DockState<Tab>) -> Option<egui_dock::NodePath> {
    ds.iter_leaves()
        .find(|(_, l)| l.tabs.iter().any(|t| t.is_document()))
        .map(|(p, _)| p)
}

/// Opens (or focuses) a document tab.
pub fn open_document(ds: &mut DockState<Tab>, tab: Tab) {
    if let Some(path) = ds.find_tab(&tab) {
        let _ = ds.set_active_tab(path);
        ds.set_focused_node_and_surface(egui_dock::NodePath {
            surface: path.surface,
            node: path.node,
        });
        return;
    }
    match doc_leaf(ds) {
        Some(np) => {
            if let Ok(leaf) = ds.leaf_mut(np) {
                leaf.tabs.retain(|t| *t != Tab::Start);
                leaf.tabs.push(tab);
                let n = leaf.tabs.len() - 1;
                let _ = leaf.set_active_tab(n);
            }
            ds.set_focused_node_and_surface(np);
        }
        None => {
            // no document area left: put it next to the messages or anywhere
            let target = ds
                .find_tab(&Tab::Messages)
                .map(|p| p.node)
                .unwrap_or_else(NodeIndex::root);
            let s = ds.main_surface_mut();
            if s.is_empty() {
                *ds = DockState::new(vec![tab]);
            } else {
                let _ = s.split_above(target, 0.3, vec![tab]);
            }
        }
    }
}

/// Closes a document tab (keeps the document area with the start tab).
pub fn close_document(ds: &mut DockState<Tab>, tab: Tab) {
    if let Some(path) = ds.find_tab(&tab) {
        let np = egui_dock::NodePath {
            surface: path.surface,
            node: path.node,
        };
        if let Ok(leaf) = ds.leaf_mut(np) {
            leaf.tabs.retain(|t| *t != tab);
            if leaf.tabs.is_empty() {
                leaf.tabs.push(Tab::Start);
            }
            let n = leaf.tabs.len().saturating_sub(1);
            let _ = leaf.set_active_tab(n);
        }
    }
}

/// Closes all document tabs.
pub fn close_documents(ds: &mut DockState<Tab>) {
    let pages: Vec<Tab> = ds
        .iter_all_tabs()
        .map(|(_, t)| *t)
        .filter(|t| matches!(t, Tab::Page(_)))
        .collect();
    for t in pages {
        close_document(ds, t);
    }
}

/// Page ids of the open document tabs (tab order).
pub fn open_pages(ds: &DockState<Tab>) -> Vec<u64> {
    ds.iter_all_tabs()
        .filter_map(|(_, t)| match t {
            Tab::Page(id) => Some(*id),
            _ => None,
        })
        .collect()
}

/// The active document tab of the document area.
pub fn focused_page(ds: &mut DockState<Tab>) -> Option<u64> {
    let np = doc_leaf(ds)?;
    let leaf = ds.leaf(np).ok()?;
    match leaf.tabs.get(leaf.active.0)? {
        Tab::Page(id) => Some(*id),
        _ => None,
    }
}

/// Makes `tab` the active tab of its leaf.
pub fn focus_tab(ds: &mut DockState<Tab>, tab: Tab) {
    if let Some(path) = ds.find_tab(&tab) {
        let _ = ds.set_active_tab(path);
    }
}

/// Shows a panel at its default place.
pub fn show_panel(ds: &mut DockState<Tab>, tab: Tab) {
    if ds.find_tab(&tab).is_some() {
        return;
    }
    let partner = match tab {
        Tab::Project => Tab::Variables,
        Tab::Variables => Tab::Project,
        Tab::Toolbox => Tab::Properties,
        Tab::Properties => Tab::Toolbox,
        Tab::Messages => Tab::FindResults,
        Tab::FindResults => Tab::Messages,
        _ => tab,
    };
    if let Some(p) = ds.find_tab(&partner) {
        let np = egui_dock::NodePath {
            surface: p.surface,
            node: p.node,
        };
        // toolbox/properties are stacked, the others are tabs
        if matches!(tab, Tab::Toolbox | Tab::Properties) {
            let s = ds.main_surface_mut();
            if tab == Tab::Toolbox {
                let _ = s.split_above(np.node, 0.48, vec![tab]);
            } else {
                let _ = s.split_below(np.node, 0.52, vec![tab]);
            }
        } else if let Ok(leaf) = ds.leaf_mut(np) {
            leaf.tabs.push(tab);
            let n = leaf.tabs.len() - 1;
            let _ = leaf.set_active_tab(n);
        }
        return;
    }
    let s = ds.main_surface_mut();
    if s.is_empty() {
        *ds = DockState::new(vec![tab]);
        return;
    }
    let docs = doc_leaf(ds).map(|p| p.node).unwrap_or_else(NodeIndex::root);
    let s = ds.main_surface_mut();
    let _ = match tab.side() {
        Side::Left => s.split_left(NodeIndex::root(), 0.16, vec![tab]),
        Side::Right => s.split_right(NodeIndex::root(), 0.82, vec![tab]),
        Side::Bottom => s.split_below(docs, 0.75, vec![tab]),
    };
}

/// Removes a panel from the dock.
pub fn hide_panel(ds: &mut DockState<Tab>, tab: Tab) {
    if let Some(p) = ds.find_tab(&tab) {
        let _ = ds.remove_tab(p);
    }
}

#[derive(Serialize, Deserialize)]
struct Persisted {
    dock: DockState<Tab>,
    auto_hidden: Vec<Tab>,
}

/// Saves the layout (`layout.ron`) without the document tabs.
pub fn save_layout(paths: &AppPaths, ds: &DockState<Tab>, auto_hidden: &[Tab]) {
    if !paths.persist {
        return;
    }
    let mut copy = ds.clone();
    close_documents(&mut copy);
    let p = Persisted {
        dock: copy,
        auto_hidden: auto_hidden.to_vec(),
    };
    let r = std::fs::create_dir_all(&paths.config).and_then(|()| {
        let text = ron::ser::to_string(&p).map_err(std::io::Error::other)?;
        crate::settings::write_atomic(&paths.layout_file(), text.as_bytes())
    });
    if let Err(e) = r {
        tracing::warn!("saving the layout failed: {e}");
    }
}

/// Loads the saved layout.
pub fn load_layout(paths: &AppPaths) -> Option<(DockState<Tab>, Vec<Tab>)> {
    if !paths.persist {
        return None;
    }
    let text = std::fs::read_to_string(paths.layout_file()).ok()?;
    let mut p: Persisted = ron::from_str(&text).ok()?;
    close_documents(&mut p.dock);
    doc_leaf(&p.dock)?;
    Some((p.dock, p.auto_hidden))
}

/// The dock style derived from the egui style and the palette.
pub fn style(ui: &Ui, pal: &Pal) -> Style {
    let mut s = Style::from_egui(ui.style());
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.main_surface_border_rounding = CornerRadius::ZERO;
    s.separator.width = 1.0;
    s.separator.extra_interact_width = 3.0;
    s.separator.extra = 80.0;
    s.separator.color_idle = pal.border;
    s.separator.color_hovered = pal.accent;
    s.separator.color_dragged = pal.accent;
    s.tab_bar.bg_fill = pal.chrome;
    s.tab_bar.height = 26.0;
    s.tab_bar.inner_margin = Margin {
        left: 2,
        right: 28,
        top: 0,
        bottom: 0,
    };
    s.tab_bar.corner_radius = CornerRadius::ZERO;
    s.tab_bar.hline_color = pal.border;
    s.tab_bar.fill_tab_bar = false;
    s.tab_bar.show_scroll_bar_on_overflow = false;
    let tab = |bg: Color32, text: Color32, outline: Color32| egui_dock::TabInteractionStyle {
        outline_color: outline,
        corner_radius: CornerRadius::ZERO,
        bg_fill: bg,
        text_color: text,
    };
    s.tab.active = tab(pal.panel, pal.text, pal.border);
    s.tab.focused = tab(pal.panel, pal.text, pal.border);
    s.tab.active_with_kb_focus = tab(pal.panel, pal.text, pal.border);
    s.tab.focused_with_kb_focus = tab(pal.panel, pal.text, pal.border);
    s.tab.inactive = tab(pal.chrome, pal.text, Color32::TRANSPARENT);
    s.tab.inactive_with_kb_focus = tab(pal.chrome, pal.text, Color32::TRANSPARENT);
    s.tab.hovered = tab(pal.raised_hover, pal.text, Color32::TRANSPARENT);
    s.tab.hline_below_active_tab_name = false;
    s.tab.spacing = 1.0;
    s.tab.minimum_width = Some(60.0);
    s.tab.tab_body.inner_margin = Margin::ZERO;
    s.tab.tab_body.stroke = Stroke::NONE;
    s.tab.tab_body.corner_radius = CornerRadius::ZERO;
    s.tab.tab_body.bg_fill = pal.panel;
    s.tab.tab_body.hidden_tab_bar_drag_height = Some(24.0);
    s.buttons.close_tab_color = pal.text3;
    s.buttons.close_tab_active_color = pal.text2;
    s.buttons.close_tab_bg_fill = pal.raised_hover;
    s.buttons.show_tab_bar_size = 0.0;
    s.buttons.show_tab_bar_hover_expand = 0.0;
    s.buttons.show_tab_bar_color = Color32::TRANSPARENT;
    s.buttons.show_tab_bar_active_color = Color32::TRANSPARENT;
    s.overlay.selection_color = pal.accent.gamma_multiply(0.35);
    s.overlay.button_color = pal.accent;
    s.overlay.button_border_stroke = Stroke::new(1.0, pal.border);
    s
}

/// Deferred dock actions (applied after the dock area was shown).
#[derive(Clone, Debug)]
enum DockAction {
    Activate(Tab),
    Close(Tab),
    Unpin(Tab),
    Menu(Tab, Pos2),
}

struct Viewer<'a> {
    state: &'a mut AppState,
    siblings: HashMap<Tab, (Vec<Tab>, usize)>,
    actions: Vec<DockAction>,
    tab_rects: Vec<(Tab, Rect, bool)>,
}

impl TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> Id {
        Id::unique(("visusys-tab", *tab))
    }

    fn title(&mut self, tab: &mut Tab) -> WidgetText {
        match tab {
            Tab::Page(id) => {
                let (name, dirty) = self
                    .state
                    .project
                    .as_ref()
                    .and_then(|p| {
                        p.doc
                            .page(PageId(*id))
                            .map(|pg| (pg.name().to_string(), p.is_dirty()))
                    })
                    .unwrap_or_else(|| ("(closed)".into(), false));
                let active = self.state.active_page() == Some(PageId(*id));
                // leading room for the page icon, trailing room for the close button
                let t = format!(
                    "      {name}{}      ",
                    if dirty && active { "*" } else { "" }
                );
                let rt = egui::RichText::new(t).size(12.0).color(self.state.pal.text);
                if active {
                    rt.family(egui::FontFamily::Name(crate::theme::SEMIBOLD.into()))
                        .into()
                } else {
                    rt.into()
                }
            }
            Tab::Start => egui::RichText::new("      Start").size(12.0).into(),
            other => other.name().into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        match *tab {
            Tab::Page(id) => crate::canvas::editor_ui(self.state, ui, PageId(id)),
            Tab::Start => crate::panels::start::ui(self.state, ui),
            panel => {
                let (sibs, active) = self
                    .siblings
                    .get(&panel)
                    .cloned()
                    .unwrap_or_else(|| (vec![panel], 0));
                if let Some(a) = panel_frame(self.state, ui, panel, &sibs, active, true) {
                    self.actions.push(a);
                }
            }
        }
    }

    fn is_closeable(&self, tab: &Tab) -> bool {
        matches!(tab, Tab::Page(_))
    }

    fn on_close(&mut self, tab: &mut Tab) -> OnCloseResponse {
        self.actions.push(DockAction::Close(*tab));
        OnCloseResponse::Ignore
    }

    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        if tab.is_document() {
            let active = match tab {
                Tab::Page(id) => self.state.active_page() == Some(PageId(*id)),
                _ => true,
            };
            self.tab_rects.push((*tab, response.rect, active));
            if response.clicked() || response.drag_started() {
                self.actions.push(DockAction::Activate(*tab));
            }
            if let Tab::Page(id) = tab {
                let pid = PageId(*id);
                let label = self
                    .state
                    .project
                    .as_ref()
                    .and_then(|p| p.doc.page(pid))
                    .map(|p| p.name().to_string())
                    .unwrap_or_default();
                widgets::label_widget(response, egui::Role::Button, true, &format!("Tab {label}"));
            }
        }
    }

    fn allowed_in_windows(&self, _tab: &mut Tab) -> bool {
        false
    }

    fn scroll_bars(&self, _tab: &Tab) -> [bool; 2] {
        [false, false]
    }
}

/// A tool panel with its title bar and optional bottom tabs. `docked`
/// selects the pin icon (pinned) and the drag behaviour.
fn panel_frame(
    state: &mut AppState,
    ui: &mut Ui,
    panel: Tab,
    sibs: &[Tab],
    active: usize,
    docked: bool,
) -> Option<DockAction> {
    let rect = ui.max_rect();
    let pal = state.pal.clone();
    ui.painter().rect_filled(rect, 0.0, pal.panel);
    let title_rect = Rect::from_min_size(rect.min, vec2(rect.width(), 24.0));
    let title = match panel {
        Tab::Messages => state.messages.title(),
        other => other.name().to_string(),
    };
    let mut action = None;
    match widgets::title_bar(ui, &pal, &title, title_rect, docked) {
        Some(TitleAction::Close) => action = Some(DockAction::Close(panel)),
        Some(TitleAction::Pin) => action = Some(DockAction::Unpin(panel)),
        Some(TitleAction::Menu) => {
            action = Some(DockAction::Menu(panel, title_rect.right_bottom()))
        }
        None => {}
    }
    let tabs_h = if sibs.len() > 1 { 24.0 } else { 0.0 };
    let body = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 24.0),
        pos2(rect.right(), rect.bottom() - tabs_h),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .id_salt(("panel", panel)),
    );
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    match panel {
        Tab::Project => crate::panels::project_tree::ui(state, &mut child),
        Tab::Variables => crate::panels::variables::ui(state, &mut child),
        Tab::Toolbox => crate::panels::toolbox::ui(state, &mut child),
        Tab::Properties => crate::panels::properties::ui(state, &mut child),
        Tab::Messages => crate::panels::messages::ui(state, &mut child),
        Tab::FindResults => crate::panels::messages::find_results_ui(state, &mut child),
        Tab::Page(_) | Tab::Start => {}
    }
    if sibs.len() > 1 {
        let tr = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 24.0), rect.max);
        let tabs: Vec<(&str, Icon)> = sibs
            .iter()
            .map(|t| match t {
                Tab::Messages => ("Messages", t.icon()),
                other => (other.name(), other.icon()),
            })
            .collect();
        if let Some(i) = widgets::bottom_tabs(ui, &pal, tr, &tabs, active)
            && i != active
        {
            action = Some(DockAction::Activate(sibs[i]));
        }
    }
    action
}

/// Shows the dock area (and the auto-hide strips) in `ui`.
pub fn show(state: &mut AppState, ui: &mut Ui) {
    // hide egui_dock's tab bars of tool panels; collect leaf siblings
    let mut siblings = HashMap::new();
    for (_, leaf) in state.dock.iter_leaves_mut() {
        let tool = !leaf.tabs.iter().any(|t| t.is_document());
        leaf.tab_bar_hidden = tool;
        if tool {
            for t in &leaf.tabs {
                siblings.insert(*t, (leaf.tabs.clone(), leaf.active.0));
            }
        }
    }
    let mut dock = std::mem::replace(&mut state.dock, DockState::new(vec![Tab::Start]));
    let style = style(ui, &state.pal);
    let mut viewer = Viewer {
        state,
        siblings,
        actions: Vec::new(),
        tab_rects: Vec::new(),
    };
    DockArea::new(&mut dock)
        .id(Id::unique("visusys-dock"))
        .style(style)
        .show_add_buttons(false)
        .show_add_popup(false)
        .show_close_buttons(false)
        .tab_context_menus(false)
        .hidable_tab_bars(true)
        .draggable_tabs(true)
        .show_leaf_collapse_buttons(false)
        .show_leaf_close_all_buttons(false)
        .show_inside(ui, &mut viewer);
    let Viewer {
        state,
        actions,
        tab_rects,
        ..
    } = viewer;
    // document tabs: 2 px accent top line on the active tab, page icon
    let pal = state.pal.clone();
    let mut close_tabs: Vec<Tab> = Vec::new();
    let mut actions_extra: Vec<DockAction> = Vec::new();
    let p = ui.painter();
    for (tab, r, active) in &tab_rects {
        if *active {
            p.rect_filled(
                Rect::from_min_size(r.min, vec2(r.width(), 2.0)),
                0.0,
                pal.accent,
            );
        }
        let col = if *active { pal.accent } else { pal.text2 };
        let icon = if *tab == Tab::Start {
            Icon::Info
        } else {
            Icon::Pages
        };
        crate::icons::paint(p, icon, pos2(r.left() + 16.0, r.center().y), 16.0, col);
        if let Tab::Page(_) = tab {
            // close button (12 px, CODESYS-like), clicks read from the raw pointer
            let cr = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(16.0, 16.0));
            let (hover, clicked, middle) = ui.input(|i| {
                (
                    i.pointer.hover_pos(),
                    i.pointer.primary_clicked(),
                    i.pointer.button_clicked(egui::PointerButton::Middle),
                )
            });
            let hot = hover.is_some_and(|h| cr.contains(h));
            if hot {
                p.rect_filled(cr, 2.0, pal.raised_hover);
            }
            crate::icons::paint(
                p,
                Icon::Close,
                cr.center(),
                12.0,
                if hot {
                    pal.text
                } else if *active {
                    pal.text2
                } else {
                    pal.text3
                },
            );
            let on_tab = hover.is_some_and(|h| r.contains(h));
            if (hot && clicked) || (on_tab && middle) {
                close_tabs.push(*tab);
            }
        }
    }
    for t in close_tabs {
        actions_extra.push(DockAction::Close(t));
    }
    // overflow drop-down at the right end of the document tab strip
    if let Some(np) = doc_leaf(&dock)
        && let Ok(leaf) = dock.leaf(np)
    {
        let lr = leaf.rect;
        let br = Rect::from_center_size(pos2(lr.right() - 14.0, lr.top() + 13.0), vec2(18.0, 18.0));
        let resp = widgets::icon_button(ui, &pal, Icon::ChevronDown, 12.0, br, "Open editors");
        egui::Popup::menu(&resp).show(|ui| {
            let pages: Vec<(u64, String)> = leaf
                .tabs
                .iter()
                .filter_map(|t| match t {
                    Tab::Page(id) => state
                        .project
                        .as_ref()
                        .and_then(|p| p.doc.page(PageId(*id)))
                        .map(|pg| (*id, pg.name().to_string())),
                    _ => None,
                })
                .collect();
            if pages.is_empty() {
                ui.label("No open editors");
            }
            for (id, name) in pages {
                if ui.button(name).clicked() {
                    state.open_page(PageId(id));
                    ui.close();
                }
            }
        });
    }
    state.dock = dock;
    let before = state.active_page();
    for a in actions.into_iter().chain(actions_extra) {
        match a {
            DockAction::Activate(t) => match t {
                Tab::Page(id) => state.open_page(PageId(id)),
                other => {
                    if let Some(path) = state.dock.find_tab(&other) {
                        let _ = state.dock.set_active_tab(path);
                    }
                }
            },
            DockAction::Close(t) => match t {
                Tab::Page(_) => {
                    close_document(&mut state.dock, t);
                    state.sync_active_from_dock();
                }
                other => {
                    hide_panel(&mut state.dock, other);
                    save_layout(&state.paths, &state.dock, &state.auto_hidden);
                }
            },
            DockAction::Unpin(t) => {
                hide_panel(&mut state.dock, t);
                if !state.auto_hidden.contains(&t) {
                    state.auto_hidden.push(t);
                }
                state.auto_shown = None;
                save_layout(&state.paths, &state.dock, &state.auto_hidden);
            }
            DockAction::Menu(t, pos) => {
                state.canvas.panel_menu = Some((t, pos));
            }
        }
    }
    // the dock's active document defines the active page
    if let Some(f) = focused_page(&mut state.dock)
        && state.active_page() != Some(PageId(f))
        && before == state.active_page()
    {
        state.sync_active_from_dock();
    }
}

/// The auto-hide overlay of an unpinned panel (slides over the editor).
pub fn auto_hide_overlay(state: &mut AppState, ctx: &egui::Context, area: Rect) {
    let Some(tab) = state.auto_shown else { return };
    let (lw, rw, bh, _) = default_sizes(state.screen.size());
    let rect = match tab.side() {
        Side::Left => Rect::from_min_size(area.min, vec2(lw, area.height())),
        Side::Right => Rect::from_min_max(pos2(area.right() - rw, area.top()), area.max),
        Side::Bottom => Rect::from_min_max(pos2(area.left(), area.bottom() - bh - 100.0), area.max),
    };
    let pal = state.pal.clone();
    let mut action = None;
    let resp = egui::Area::new(Id::unique(("auto-hide", tab)))
        .fixed_pos(rect.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            let r = Rect::from_min_size(ui.max_rect().min, rect.size());
            ui.painter().rect(
                r,
                0.0,
                pal.panel,
                Stroke::new(1.0, pal.border),
                egui::StrokeKind::Inside,
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            action = panel_frame(state, &mut child, tab, &[tab], 0, false);
        });
    match action {
        Some(DockAction::Unpin(t)) => {
            state.auto_hidden.retain(|x| *x != t);
            state.auto_shown = None;
            show_panel(&mut state.dock, t);
            save_layout(&state.paths, &state.dock, &state.auto_hidden);
        }
        Some(DockAction::Close(t)) => {
            state.auto_hidden.retain(|x| *x != t);
            state.auto_shown = None;
            save_layout(&state.paths, &state.dock, &state.auto_hidden);
        }
        _ => {}
    }
    // click outside closes the overlay
    let clicked_outside = ctx.input(|i| i.pointer.primary_clicked())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
            !resp.response.rect.contains(p)
                && !state.canvas.strip_rects.iter().any(|r| r.contains(p))
        });
    if clicked_outside {
        state.auto_shown = None;
    }
}
