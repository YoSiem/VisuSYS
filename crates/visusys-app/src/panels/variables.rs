//! Variables panel: the imported PLC symbols as a virtualised tree (or a
//! flat fuzzy result list while searching), type filter, kind badges, type
//! and comment columns. Double-click / Enter inserts into the last focused
//! expression field, dragging binds onto canvas elements or property rows,
//! the context menu copies paths, generates faceplates and finds usages.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, Id, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use visusys_assets::Icon;
use visusys_symbols::{
    CompletionContext, Purpose, SymbolEntry, SymbolIndex, SymbolKind, TypeClass, TypeFilter,
};

use crate::app::AppState;
use crate::binding::VarDrag;
use crate::commands::Cmd;
use crate::icons;
use crate::shell::widgets::{self, label_widget};
use crate::theme::{Pal, mono_font, strong_font, ui_font};

/// Type filter of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VarFilter {
    /// Everything.
    #[default]
    All,
    /// BOOL.
    Bool,
    /// Integers and reals.
    Numeric,
    /// STRING / WSTRING.
    String,
}

impl VarFilter {
    fn label(self) -> &'static str {
        match self {
            VarFilter::All => "All types",
            VarFilter::Bool => "BOOL",
            VarFilter::Numeric => "Numeric",
            VarFilter::String => "String",
        }
    }

    fn type_filter(self) -> TypeFilter {
        match self {
            VarFilter::All => TypeFilter::Any,
            VarFilter::Bool => TypeFilter::Bool,
            VarFilter::Numeric => TypeFilter::Numeric,
            VarFilter::String => TypeFilter::String,
        }
    }

    fn accepts(self, e: &SymbolEntry) -> bool {
        match self {
            VarFilter::All => true,
            VarFilter::Bool => e.class == TypeClass::Bool,
            VarFilter::Numeric => matches!(
                e.class,
                TypeClass::Integer | TypeClass::Real | TypeClass::BitString | TypeClass::Enum
            ),
            VarFilter::String => e.class == TypeClass::String,
        }
    }
}

/// Panel state.
#[derive(Default)]
pub struct VarsState {
    /// Search text.
    pub query: String,
    /// Type filter.
    pub filter: VarFilter,
    /// Expanded entries.
    pub expanded: HashSet<usize>,
    /// Selected entry.
    pub selected: Option<usize>,
    /// Move keyboard focus into the search field next frame.
    pub focus_search: bool,
    /// Scroll the selected entry into view next frame.
    pub scroll_to_selected: bool,
    index_ptr: usize,
    search_cache: Option<(String, VarFilter, Vec<usize>)>,
}

const ROW: f32 = 20.0;

/// The panel body.
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let Some(index) = state.symbols.index() else {
        empty(state, ui, &pal, rect);
        return;
    };
    let ptr = Arc::as_ptr(&index) as usize;
    if state.vars.index_ptr != ptr {
        state.vars.index_ptr = ptr;
        state.vars.expanded.clear();
        state.vars.search_cache = None;
        state.vars.selected = state.vars.selected.filter(|&s| s < index.len());
    }
    // toolbar
    let bar = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(rect.width() - 12.0, 24.0));
    let fw = 96.0;
    let sr = Rect::from_min_max(bar.min, pos2(bar.right() - fw - 60.0, bar.bottom()));
    let mut q = state.vars.query.clone();
    let sresp = widgets::search_field(ui, &pal, sr, &mut q, "Search variables", "vars-search");
    if state.vars.focus_search {
        sresp.request_focus();
        state.vars.focus_search = false;
    }
    if q != state.vars.query {
        state.vars.query = q;
        state.vars.selected = None;
    }
    // type filter
    let fr = Rect::from_min_max(
        pos2(sr.right() + 4.0, bar.top()),
        pos2(sr.right() + 4.0 + fw, bar.bottom()),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(fr));
    let cb = egui::ComboBox::from_id_salt("vars-filter")
        .selected_text(egui::RichText::new(state.vars.filter.label()).size(12.0))
        .width(fw - 6.0)
        .show_ui(&mut child, |ui| {
            for f in [
                VarFilter::All,
                VarFilter::Bool,
                VarFilter::Numeric,
                VarFilter::String,
            ] {
                ui.selectable_value(&mut state.vars.filter, f, f.label());
            }
        });
    label_widget(
        &cb.response,
        egui::Role::ComboBox,
        true,
        "Variable type filter",
    );
    // import / reload
    let ir = Rect::from_min_size(pos2(fr.right() + 4.0, bar.top()), vec2(24.0, 24.0));
    if icon_btn(ui, &pal, ir, Icon::ImportVariables, "Import variables…") {
        state.pending.push(Cmd::ImportVariables);
    }
    let rr = Rect::from_min_size(pos2(ir.right() + 2.0, bar.top()), vec2(24.0, 24.0));
    if icon_btn(ui, &pal, rr, Icon::Refresh, "Reload variables") {
        state.pending.push(Cmd::RefreshVariables);
    }
    // header
    let head = Rect::from_min_size(
        pos2(rect.left(), bar.bottom() + 6.0),
        vec2(rect.width(), 20.0),
    );
    let cols = columns(head);
    let p = ui.painter();
    p.rect_filled(head, 0.0, pal.chrome);
    for (x, t) in [(cols.0, "Name"), (cols.1, "Type"), (cols.2, "Comment")] {
        p.text(
            pos2(x + 6.0, head.center().y),
            Align2::LEFT_CENTER,
            t,
            strong_font(11.0),
            pal.text2,
        );
    }
    p.hline(
        head.x_range(),
        head.bottom(),
        Stroke::new(1.0, pal.border_subtle),
    );
    // footer
    let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 22.0), rect.max);
    footer(state, ui, &pal, foot);
    // rows
    let body = Rect::from_min_max(
        pos2(rect.left(), head.bottom() + 1.0),
        pos2(rect.right(), foot.top()),
    );
    let rows = if state.vars.query.trim().is_empty() {
        tree_rows(&index, &state.vars)
    } else {
        search_rows(&index, &mut state.vars)
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    if rows.is_empty() {
        child.painter().text(
            pos2(body.center().x, body.top() + 30.0),
            Align2::CENTER_CENTER,
            if state.vars.query.trim().is_empty() {
                "No variables of this type."
            } else {
                "No variable matches the search."
            },
            ui_font(12.0),
            pal.text3,
        );
        return;
    }
    let mut sa = egui::ScrollArea::vertical()
        .id_salt("vars-rows")
        .auto_shrink([false, false]);
    if state.vars.scroll_to_selected
        && let Some(sel) = state.vars.selected
        && let Some(i) = rows.iter().position(|(id, _)| *id == sel)
    {
        sa = sa.vertical_scroll_offset((i as f32 * ROW - body.height() / 2.0).max(0.0));
        state.vars.scroll_to_selected = false;
    }
    let mut action: Option<RowAction> = None;
    sa.show_rows(&mut child, ROW, rows.len(), |ui, range| {
        for (id, depth) in &rows[range] {
            if let Some(a) = row(state, ui, &pal, &index, *id, *depth) {
                action = Some(a);
            }
        }
    });
    // keyboard: ↑ ↓ ← → Enter while the panel is hovered and no field has focus
    if ui.rect_contains_pointer(rect) && !crate::app::text_input_focused(ui.ctx()) {
        let (up, down, left, right) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
            )
        });
        // consumed: the field that receives the insertion must not see it
        let enter = state.vars.selected.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let cur = state
            .vars
            .selected
            .and_then(|s| rows.iter().position(|(id, _)| *id == s));
        if down || up {
            let n = rows.len();
            let i = match cur {
                Some(i) if down => (i + 1).min(n - 1),
                Some(i) => i.saturating_sub(1),
                None => 0,
            };
            state.vars.selected = Some(rows[i].0);
            state.vars.scroll_to_selected = true;
        }
        if let Some(s) = state.vars.selected {
            if right {
                state.vars.expanded.insert(s);
            }
            if left {
                state.vars.expanded.remove(&s);
            }
            if enter {
                action = Some(RowAction::Insert(s));
            }
        }
    }
    match action {
        Some(RowAction::Insert(id)) => {
            let e = index.entry(id);
            if e.insertable {
                let path = e.path.clone();
                insert_path(state, ui.ctx(), &path);
            }
        }
        Some(RowAction::Menu(m)) => menu_action(state, &index, m),
        None => {}
    }
}

enum RowAction {
    Insert(usize),
    Menu(MenuAction),
}

enum MenuAction {
    Insert(usize),
    Copy(usize),
    Faceplate(usize),
    ArrayGrid(usize),
    Usages(usize),
}

fn columns(r: Rect) -> (f32, f32, f32) {
    let w = r.width();
    (r.left(), r.left() + w * 0.5, r.left() + w * 0.72)
}

fn icon_btn(ui: &mut Ui, pal: &Pal, r: Rect, icon: Icon, label: &str) -> bool {
    let resp = ui.interact(r, Id::unique(("vars-btn", label)), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, CornerRadius::same(3), pal.raised_hover);
    }
    icons::paint(ui.painter(), icon, r.center(), 16.0, pal.text2);
    label_widget(&resp, egui::Role::Button, true, label);
    resp.on_hover_text(label).clicked()
}

fn empty(state: &mut AppState, ui: &mut Ui, pal: &Pal, rect: Rect) {
    if let Some(p) = state.symbols.progress() {
        widgets::empty_state(ui, pal, rect, Icon::Busy, &p, None);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
        return;
    }
    let text = match &state.symbols.error {
        Some(e) => format!("The variables could not be imported: {e}"),
        None => "Import the variables of your CODESYS project to bind elements with autocomplete: the symbols.json the VisuSYS button writes, or a cds-text-sync folder.".into(),
    };
    if widgets::empty_state(
        ui,
        pal,
        rect,
        Icon::Variables,
        &text,
        Some("Import Variables…"),
    ) {
        state.pending.push(Cmd::ImportVariables);
    }
    let fr = Rect::from_center_size(
        pos2(rect.center().x, rect.center().y + 92.0),
        vec2(200.0, 22.0),
    );
    let r = ui.interact(fr, Id::unique("vars-import-folder"), Sense::click());
    ui.painter().text(
        fr.center(),
        Align2::CENTER_CENTER,
        "or import a cds-text-sync folder…",
        ui_font(12.0),
        if r.hovered() {
            pal.accent_hover
        } else {
            pal.accent
        },
    );
    label_widget(&r, egui::Role::Link, true, "Import cds-text-sync folder");
    if r.clicked() {
        state.pending.push(Cmd::ImportVariablesFolder);
    }
}

fn footer(state: &AppState, ui: &Ui, pal: &Pal, r: Rect) {
    let p = ui.painter();
    p.hline(r.x_range(), r.top(), Stroke::new(1.0, pal.border_subtle));
    let (text, col) = if let Some(pg) = state.symbols.progress() {
        (pg, pal.text2)
    } else if state.symbols.stale {
        (
            "The symbols file changed — reload to update".to_string(),
            pal.warning,
        )
    } else {
        (state.symbols.summary().unwrap_or_default(), pal.text3)
    };
    p.with_clip_rect(r).text(
        pos2(r.left() + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        ui_font(11.0),
        col,
    );
}

/// Visible rows of the tree (id, depth).
fn tree_rows(index: &SymbolIndex, vs: &VarsState) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    fn walk(
        index: &SymbolIndex,
        vs: &VarsState,
        ids: &[usize],
        depth: usize,
        out: &mut Vec<(usize, usize)>,
    ) {
        for &id in ids {
            let e = index.entry(id);
            if e.hidden {
                continue;
            }
            let kids = index.children(id);
            if kids.is_empty() && !vs.filter.accepts(e) {
                continue;
            }
            if !kids.is_empty()
                && vs.filter != VarFilter::All
                && !subtree_has(index, vs.filter, id, 4)
            {
                continue;
            }
            out.push((id, depth));
            if vs.expanded.contains(&id) {
                walk(index, vs, kids, depth + 1, out);
            }
        }
    }
    walk(index, vs, index.roots(), 0, &mut out);
    out
}

/// `true` if a leaf below `id` (up to `depth` levels) passes the filter.
fn subtree_has(index: &SymbolIndex, f: VarFilter, id: usize, depth: usize) -> bool {
    index.children(id).iter().any(|&c| {
        let kids = index.children(c);
        if kids.is_empty() {
            f.accepts(index.entry(c))
        } else {
            depth > 0 && subtree_has(index, f, c, depth - 1)
        }
    })
}

fn search_rows(index: &SymbolIndex, vs: &mut VarsState) -> Vec<(usize, usize)> {
    let q = vs.query.trim().to_string();
    if let Some((cq, cf, rows)) = &vs.search_cache
        && *cq == q
        && *cf == vs.filter
    {
        return rows.iter().map(|&i| (i, 0)).collect();
    }
    let cctx = CompletionContext {
        visu: None,
        expected: vs.filter.type_filter(),
        purpose: Purpose::Read,
        include_hidden: false,
    };
    let mut seen = HashSet::new();
    let rows: Vec<usize> = index
        .complete(&cctx, &q, 400)
        .iter()
        .filter_map(|c| {
            let t = c.insert_text.trim_end_matches(['.', '[']);
            index.find(t).or_else(|| index.find(&c.label))
        })
        .filter(|&i| seen.insert(i))
        .filter(|&i| {
            let e = index.entry(i);
            !index.children(i).is_empty() || vs.filter.accepts(e)
        })
        .collect();
    vs.search_cache = Some((q, vs.filter, rows.clone()));
    rows.into_iter().map(|i| (i, 0)).collect()
}

fn kind_badge(e: &SymbolEntry, has_kids: bool) -> (&'static str, fn(&Pal) -> Color32) {
    match e.kind {
        SymbolKind::Program => ("P", |p| p.accent),
        SymbolKind::Gvl => ("G", |p| p.success),
        SymbolKind::Visu => ("V", |p| p.binding_text),
        SymbolKind::VisuVariable => ("io", |p| p.binding_text),
        SymbolKind::Io => ("%", |p| p.warning),
        _ => match e.class {
            TypeClass::FunctionBlock => ("FB", |p| p.accent),
            TypeClass::Struct => ("S", |p| p.text2),
            TypeClass::Array => ("[]", |p| p.text2),
            TypeClass::Enum => ("E", |p| p.text2),
            _ if has_kids => ("·", |p| p.text2),
            _ => ("", |p| p.text3),
        },
    }
}

fn row(
    state: &mut AppState,
    ui: &mut Ui,
    pal: &Pal,
    index: &SymbolIndex,
    id: usize,
    depth: usize,
) -> Option<RowAction> {
    let e = index.entry(id);
    let kids = !index.children(id).is_empty();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click_and_drag());
    let searching = !state.vars.query.trim().is_empty();
    label_widget(&resp, egui::Role::TreeItem, true, &e.path);
    let selected = state.vars.selected == Some(id);
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 0.0, pal.accent_subtle);
    } else if resp.hovered() {
        p.rect_filled(rect, 0.0, pal.raised_hover);
    }
    let cols = columns(rect);
    let x0 = rect.left() + 4.0 + depth as f32 * 14.0;
    let mut act = None;
    if kids && !searching {
        let open = state.vars.expanded.contains(&id);
        let cr = Rect::from_center_size(pos2(x0 + 7.0, rect.center().y), vec2(14.0, 14.0));
        icons::paint(
            p,
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            cr.center(),
            12.0,
            pal.text2,
        );
        let c = ui.interact(cr, Id::unique(("vars-chev", id)), Sense::click());
        label_widget(
            &c,
            egui::Role::DisclosureTriangle,
            true,
            &format!("Expand {}", e.path),
        );
        if c.clicked() {
            toggle(&mut state.vars.expanded, id);
        }
    }
    let p = ui.painter();
    let (badge, col) = kind_badge(e, kids);
    let bx = x0 + 18.0;
    if !badge.is_empty() {
        let br = Rect::from_center_size(pos2(bx + 7.0, rect.center().y), vec2(16.0, 13.0));
        let c = col(pal);
        p.rect_filled(br, CornerRadius::same(2), c.gamma_multiply(0.16));
        p.text(
            br.center(),
            Align2::CENTER_CENTER,
            badge,
            strong_font(9.0),
            c,
        );
    } else {
        p.circle_filled(pos2(bx + 7.0, rect.center().y), 2.5, pal.text3);
    }
    let name = if searching { e.path.as_str() } else { e.name() };
    let nr = Rect::from_min_max(
        pos2(bx + 18.0, rect.top()),
        pos2(cols.1 - 4.0, rect.bottom()),
    );
    p.with_clip_rect(nr).text(
        pos2(nr.left(), rect.center().y),
        Align2::LEFT_CENTER,
        name,
        mono_font(12.0),
        if e.insertable { pal.text } else { pal.text2 },
    );
    let tr = Rect::from_min_max(
        pos2(cols.1 + 6.0, rect.top()),
        pos2(cols.2 - 4.0, rect.bottom()),
    );
    p.with_clip_rect(tr).text(
        pos2(tr.left(), rect.center().y),
        Align2::LEFT_CENTER,
        &e.type_name,
        mono_font(11.0),
        pal.binding_text,
    );
    if let Some(d) = &e.doc {
        let dr = Rect::from_min_max(
            pos2(cols.2 + 6.0, rect.top()),
            pos2(rect.right() - 4.0, rect.bottom()),
        );
        p.with_clip_rect(dr).text(
            pos2(dr.left(), rect.center().y),
            Align2::LEFT_CENTER,
            d.lines().next().unwrap_or(""),
            ui_font(11.0),
            pal.text3,
        );
    }
    if resp.clicked() {
        state.vars.selected = Some(id);
    }
    if resp.double_clicked() {
        if kids && !e.class.is_scalar() && !searching {
            toggle(&mut state.vars.expanded, id);
        } else if e.insertable {
            act = Some(RowAction::Insert(id));
        }
    }
    if e.insertable && resp.drag_started() {
        resp.dnd_set_drag_payload(VarDrag::of(e));
    }
    if e.insertable && resp.dragged() {
        // drag label under the cursor
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            egui::Area::new(Id::unique("vars-drag-label"))
                .fixed_pos(pos + vec2(12.0, 8.0))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(&e.path)
                                .font(mono_font(12.0))
                                .color(pal.binding_text),
                        );
                    });
                });
        }
    }
    let tip = format!(
        "{}\n{}{}{}",
        e.path,
        e.type_name,
        match e.access {
            visusys_symbols::Access::ReadWrite => "",
            visusys_symbols::Access::ReadOnly(_) => " (read-only)",
        },
        e.doc
            .as_deref()
            .map(|d| format!("\n{d}"))
            .unwrap_or_default()
    );
    let resp = resp.on_hover_text(tip);
    resp.context_menu(|ui| {
        state.vars.selected = Some(id);
        let mut pick = |ui: &mut Ui, label: &str, enabled: bool, why: &str, m: MenuAction| {
            let b = ui.add_enabled(enabled, egui::Button::new(label));
            let b = if enabled {
                b
            } else {
                b.on_disabled_hover_text(why)
            };
            if b.clicked() {
                act = Some(RowAction::Menu(m));
                ui.close();
            }
        };
        pick(
            ui,
            "Insert into Focused Field",
            e.insertable,
            "This entry is a container, not a value.",
            MenuAction::Insert(id),
        );
        pick(ui, "Copy Path", true, "", MenuAction::Copy(id));
        ui.separator();
        let fb = matches!(
            e.class,
            TypeClass::FunctionBlock | TypeClass::Struct | TypeClass::Program
        );
        pick(
            ui,
            "Generate Faceplate…",
            fb,
            "Faceplates are generated from function block or structure instances.",
            MenuAction::Faceplate(id),
        );
        pick(
            ui,
            "Generate Array Grid…",
            e.class == TypeClass::Array,
            "Only arrays can be shown as a grid.",
            MenuAction::ArrayGrid(id),
        );
        ui.separator();
        pick(
            ui,
            "Find Usages",
            state.project.is_some(),
            "Open a project first.",
            MenuAction::Usages(id),
        );
    });
    act
}

fn toggle(set: &mut HashSet<usize>, id: usize) {
    if !set.remove(&id) {
        set.insert(id);
    }
}

fn menu_action(state: &mut AppState, index: &SymbolIndex, m: MenuAction) {
    match m {
        MenuAction::Insert(id) => {
            let path = index.entry(id).path.clone();
            if let Some(ctx) = state.ctx.clone() {
                insert_path(state, &ctx, &path);
            }
        }
        MenuAction::Copy(id) => {
            let path = index.entry(id).path.clone();
            if let Some(ctx) = &state.ctx {
                ctx.copy_text(path.clone());
            }
            state.status = format!("Copied {path}");
        }
        MenuAction::Faceplate(id) => {
            let path = index.entry(id).path.clone();
            crate::tools::generators::open(
                state,
                crate::tools::generators::GenKind::Faceplate(Some(path)),
            );
        }
        MenuAction::ArrayGrid(id) => {
            let path = index.entry(id).path.clone();
            crate::tools::generators::open(
                state,
                crate::tools::generators::GenKind::ArrayGrid(Some(path)),
            );
        }
        MenuAction::Usages(id) => {
            let path = index.entry(id).path.clone();
            crate::tools::find::find_usages(state, &path);
        }
    }
}

/// Inserts `path` into the last focused expression field, or binds the
/// focused property row directly.
pub fn insert_path(state: &mut AppState, ctx: &egui::Context, path: &str) {
    if let Some(fid) = crate::expr_edit::last_field(ctx) {
        crate::expr_edit::request_insert(ctx, fid, path);
        ctx.memory_mut(|m| m.request_focus(fid));
        state.status = format!("Inserted {path}");
        return;
    }
    if let Some((page, ids, _)) = state.focused_expression()
        && let Some((crate::panels::properties::RowKey::Prop(pid), label)) =
            state.props.focused.clone()
    {
        crate::panels::properties::commit_expression(state, page, &ids, pid, &label, path);
        return;
    }
    state.status = "Click an expression field first, then insert the variable.".into();
}

/// Tools > Input Assistant (F2 on a binding): show the panel, focus search.
pub fn open_picker(state: &mut AppState) {
    if !state.panel_visible(crate::shell::dock::Tab::Variables) {
        state.toggle_panel(crate::shell::dock::Tab::Variables);
    }
    crate::shell::dock::focus_tab(&mut state.dock, crate::shell::dock::Tab::Variables);
    state.vars.focus_search = true;
}

/// Go to Definition: reveals the focused binding's variable in the panel.
pub fn reveal_focused(state: &mut AppState) {
    let Some((_, _, text)) = state.focused_expression() else {
        return;
    };
    let Some(index) = state.symbols.index() else {
        return;
    };
    // longest resolvable prefix of the expression's first path
    let path: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
        .collect();
    let mut cand = path.as_str();
    let found = loop {
        if let Some(i) = index.find(cand) {
            break Some(i);
        }
        match cand.rfind(['.', '[']) {
            Some(p) => cand = &cand[..p],
            None => break None,
        }
    };
    let Some(id) = found else {
        state.status = format!("{path} is not a known variable");
        return;
    };
    let mut up = index.entry(id).parent;
    while let Some(p) = up {
        state.vars.expanded.insert(p);
        up = index.entry(p).parent;
    }
    state.vars.query.clear();
    state.vars.selected = Some(id);
    state.vars.scroll_to_selected = true;
    open_picker(state);
    state.vars.focus_search = false;
    state.status = format!("{} : {}", index.entry(id).path, index.entry(id).type_name);
}
