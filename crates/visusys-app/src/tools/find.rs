//! Find and Replace on `visusys_edit::find`: symbol-aware instance paths,
//! plain text or regular expressions in bindings, texts, names, image ids
//! and style names; the hit list (before → after, per-hit checkboxes) lives
//! in the Find Results tab; replacing is one undo step.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};
use visusys_assets::Icon;
use visusys_edit::Scope;
use visusys_edit::find::{self, Hit, MatchMode, Query, Targets};

use crate::app::AppState;
use crate::shell::dock::{self, Tab};
use crate::shell::widgets::{self, label_widget};
use crate::theme::{mono_font, strong_font, ui_font};

/// How the search text is matched (UI choice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Instance path (symbol-aware, expressions only).
    #[default]
    Path,
    /// Literal text.
    Plain,
    /// Regular expression.
    Regex,
}

/// Where to search (UI choice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Where {
    /// Selected elements.
    Selection,
    /// Active page.
    Page,
    /// All pages.
    #[default]
    Document,
}

/// Find state.
pub struct FindState {
    /// Window open.
    pub open: bool,
    /// Replace row shown.
    pub replace_mode: bool,
    /// Search text.
    pub find: String,
    /// Replacement.
    pub replace: String,
    /// Mode.
    pub mode: Mode,
    /// Match case (plain/regex).
    pub case: bool,
    /// Whole words (plain).
    pub whole: bool,
    /// What to search.
    pub targets: Targets,
    /// Where.
    pub scope: Where,
    /// Hits of the last search.
    pub hits: Vec<Hit>,
    /// Per-hit checkboxes (replace selected).
    pub checked: Vec<bool>,
    /// Query error (invalid regex …).
    pub error: Option<String>,
    /// Current hit (Find Next / Previous).
    pub current: Option<usize>,
    last: Option<(Query, u64)>,
    focus: bool,
}

impl Default for FindState {
    fn default() -> Self {
        FindState {
            open: false,
            replace_mode: false,
            find: String::new(),
            replace: String::new(),
            mode: Mode::Path,
            case: false,
            whole: false,
            targets: Targets::default(),
            scope: Where::Document,
            hits: Vec::new(),
            checked: Vec::new(),
            error: None,
            current: None,
            last: None,
            focus: false,
        }
    }
}

impl FindState {
    /// `true` when the last search has hits.
    pub fn has_hits(&self) -> bool {
        !self.hits.is_empty()
    }
}

fn query(state: &AppState) -> Option<Query> {
    let f = &state.tools.find;
    let p = state.project.as_ref()?;
    let scope = match f.scope {
        Where::Document => Scope::Document,
        Where::Page => Scope::Page(p.active?),
        Where::Selection => {
            let (page, ids) = p.active_selection()?;
            Scope::Selection { page, ids }
        }
    };
    let mode = match f.mode {
        Mode::Path => MatchMode::InstancePath,
        Mode::Plain => MatchMode::Plain {
            case_sensitive: f.case,
            whole_word: f.whole,
        },
        Mode::Regex => MatchMode::Regex {
            case_sensitive: f.case,
        },
    };
    let mut targets = f.targets;
    if f.mode == Mode::Path {
        targets = Targets {
            expressions: true,
            ..Targets::default()
        };
    }
    Some(Query {
        find: f.find.clone(),
        replace: f.replace.clone(),
        mode,
        targets,
        scope,
    })
}

/// Re-runs the search when the query or the document changed.
pub fn refresh(state: &mut AppState) {
    let Some(q) = query(state) else {
        state.tools.find.hits.clear();
        state.tools.find.checked.clear();
        return;
    };
    let rev = state.project.as_ref().map_or(0, |p| p.doc.revision());
    if state.tools.find.last.as_ref() == Some(&(q.clone(), rev)) {
        return;
    }
    state.tools.find.last = Some((q.clone(), rev));
    if q.find.trim().is_empty() {
        state.tools.find.hits.clear();
        state.tools.find.checked.clear();
        state.tools.find.error = None;
        state.tools.find.current = None;
        return;
    }
    let Some(p) = state.project.as_ref() else {
        return;
    };
    match find::find(&p.doc, &q) {
        Ok(h) => {
            let f = &mut state.tools.find;
            f.checked = h.iter().map(|x| x.problem.is_none()).collect();
            f.hits = h;
            f.error = None;
            f.current = f.current.filter(|&c| c < f.hits.len());
        }
        Err(e) => {
            let f = &mut state.tools.find;
            f.hits.clear();
            f.checked.clear();
            f.error = Some(crate::exec::edit_reason(&e));
        }
    }
}

/// Opens the dialog (Ctrl+F / Ctrl+H), pre-filled with the focused binding.
pub fn open(state: &mut AppState, replace: bool) {
    let f = &mut state.tools.find;
    f.open = true;
    f.replace_mode = replace;
    f.focus = true;
    if f.find.is_empty()
        && let Some((_, _, text)) = state.focused_expression()
    {
        let t = text.trim().to_string();
        if !t.is_empty() && !visusys_model::props::expression_is_empty(&t) {
            state.tools.find.find = t;
            state.tools.find.mode = Mode::Path;
        }
    }
}

/// Variables panel › Find Usages: every binding that uses `path`.
pub fn find_usages(state: &mut AppState, path: &str) {
    let f = &mut state.tools.find;
    f.open = true;
    f.replace_mode = false;
    f.find = path.to_string();
    f.mode = Mode::Path;
    f.scope = Where::Document;
    f.last = None;
    refresh(state);
    show_results(state);
    let n = state.tools.find.hits.len();
    state.status = format!("{n} usage(s) of {path}");
}

fn show_results(state: &mut AppState) {
    if !state.panel_visible(Tab::FindResults) {
        state.toggle_panel(Tab::FindResults);
    }
    dock::focus_tab(&mut state.dock, Tab::FindResults);
}

/// Next / previous hit: opens its page and selects its element.
pub fn step(state: &mut AppState, forward: bool) {
    refresh(state);
    let n = state.tools.find.hits.len();
    if n == 0 {
        return;
    }
    let i = match state.tools.find.current {
        None => {
            if forward {
                0
            } else {
                n - 1
            }
        }
        Some(c) if forward => (c + 1) % n,
        Some(c) => (c + n - 1) % n,
    };
    goto(state, i);
}

fn goto(state: &mut AppState, i: usize) {
    state.tools.find.current = Some(i);
    let Some(h) = state.tools.find.hits.get(i).cloned() else {
        return;
    };
    state.open_page(h.page);
    state.set_selection(vec![h.element]);
    state.status = format!(
        "Hit {} of {}: {} › {}",
        i + 1,
        state.tools.find.hits.len(),
        h.element_name,
        h.label
    );
}

/// Replaces the checked hits (`all` = every hit) as one undo step.
pub fn replace(state: &mut AppState, all: bool) {
    refresh(state);
    let Some(q) = query(state) else {
        return;
    };
    let sel: Vec<usize> = if all {
        state.tools.find.hits.iter().map(|h| h.index).collect()
    } else {
        state
            .tools
            .find
            .hits
            .iter()
            .zip(&state.tools.find.checked)
            .filter(|(_, c)| **c)
            .map(|(h, _)| h.index)
            .collect()
    };
    if sel.is_empty() {
        state.status = "No hit is selected for replacing".into();
        return;
    }
    let plan = {
        let Some(p) = state.project.as_ref() else {
            return;
        };
        find::replace(&p.doc, &q, Some(&sel))
    };
    if state.apply_plan(plan, false).is_some() {
        state.tools.find.last = None;
        refresh(state);
    }
}

/// Shows the window.
pub fn show(state: &mut AppState, ctx: &egui::Context) {
    if !state.tools.find.open {
        return;
    }
    if state.project.is_none() {
        state.tools.find.open = false;
        return;
    }
    refresh(state);
    let pal = state.pal.clone();
    let mut open = true;
    let title = if state.tools.find.replace_mode {
        "Find and Replace"
    } else {
        "Find"
    };
    egui::Window::new(title)
        .id(egui::Id::unique("find-window"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_pos(pos2(ctx.content_rect().right() - 520.0, 120.0))
        .fixed_size(vec2(460.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let f = &mut state.tools.find;
            egui::Grid::new("find-grid")
                .num_columns(2)
                .spacing(vec2(8.0, 6.0))
                .show(ui, |ui| {
                    ui.label("Find what:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut f.find)
                            .font(mono_font(12.0))
                            .desired_width(340.0)
                            .hint_text(match f.mode {
                                Mode::Path => "Instance path, e.g. PLC_PRG.fbPump1",
                                Mode::Plain => "Text",
                                Mode::Regex => "Regular expression",
                            }),
                    );
                    label_widget(&r, egui::Role::TextInput, true, "Find what");
                    if f.focus {
                        r.request_focus();
                        f.focus = false;
                    }
                    ui.end_row();
                    if f.replace_mode {
                        ui.label("Replace with:");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut f.replace)
                                .font(mono_font(12.0))
                                .desired_width(340.0),
                        );
                        label_widget(&r, egui::Role::TextInput, true, "Replace with");
                        ui.end_row();
                    }
                    ui.label("Match:");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut f.mode, Mode::Path, "Instance path")
                            .on_hover_text("Symbol-aware: replaces whole path segments in bindings (fbPump1 never matches fbPump10).");
                        ui.radio_value(&mut f.mode, Mode::Plain, "Text");
                        ui.radio_value(&mut f.mode, Mode::Regex, "Regex")
                            .on_hover_text("Regular expression; $1 in the replacement inserts a group.");
                    });
                    ui.end_row();
                    if f.mode != Mode::Path {
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut f.case, "Match case");
                            ui.add_enabled(
                                f.mode == Mode::Plain,
                                egui::Checkbox::new(&mut f.whole, "Whole words"),
                            )
                            .on_disabled_hover_text("Use \\b in the pattern for regular expressions.");
                        });
                        ui.end_row();
                        ui.label("Look in:");
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut f.targets.expressions, "Variables");
                            ui.checkbox(&mut f.targets.texts, "Texts");
                            ui.checkbox(&mut f.targets.names, "Names");
                            ui.checkbox(&mut f.targets.image_ids, "Images");
                            ui.checkbox(&mut f.targets.style_names, "Styles");
                        });
                        ui.end_row();
                    }
                    ui.label("Scope:");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut f.scope, Where::Selection, "Selection");
                        ui.radio_value(&mut f.scope, Where::Page, "Page");
                        ui.radio_value(&mut f.scope, Where::Document, "All pages");
                    });
                    ui.end_row();
                });
            ui.add_space(2.0);
            let f = &state.tools.find;
            let n = f.hits.len();
            let pages: std::collections::BTreeSet<_> = f.hits.iter().map(|h| h.page).collect();
            let checked = f.checked.iter().filter(|c| **c).count();
            let (summary, col) = if let Some(e) = &f.error {
                (e.clone(), pal.error)
            } else if f.find.trim().is_empty() {
                ("Type what to find.".to_string(), pal.text3)
            } else if n == 0 {
                ("No hits.".to_string(), pal.text2)
            } else {
                (
                    format!(
                        "{n} hit(s) on {} page(s){}",
                        pages.len(),
                        if f.replace_mode {
                            format!(" · {checked} selected for replacing")
                        } else {
                            String::new()
                        }
                    ),
                    pal.text,
                )
            };
            ui.label(egui::RichText::new(summary).color(col).size(12.0));
            ui.separator();
            let mut act = None;
            ui.horizontal(|ui| {
                let has = n > 0;
                if ui
                    .add_enabled(has, egui::Button::new("Find Next"))
                    .on_disabled_hover_text("No hits.")
                    .clicked()
                {
                    act = Some(0);
                }
                if ui
                    .add_enabled(has, egui::Button::new("Show Results"))
                    .on_disabled_hover_text("No hits.")
                    .clicked()
                {
                    act = Some(1);
                }
                if state.tools.find.replace_mode {
                    if ui
                        .add_enabled(checked > 0, egui::Button::new("Replace Selected"))
                        .on_disabled_hover_text("Tick hits in Find Results first.")
                        .clicked()
                    {
                        act = Some(2);
                    }
                    if ui
                        .add_enabled(has, egui::Button::new("Replace All"))
                        .on_disabled_hover_text("No hits.")
                        .clicked()
                    {
                        act = Some(3);
                    }
                } else if ui.button("Replace…").clicked() {
                    act = Some(4);
                }
            });
            match act {
                Some(0) => step(state, true),
                Some(1) => show_results(state),
                Some(2) => replace(state, false),
                Some(3) => replace(state, true),
                Some(4) => state.tools.find.replace_mode = true,
                _ => {}
            }
        });
    if !open {
        state.tools.find.open = false;
    }
}

/// The Find Results tab: hits with before → after and checkboxes.
pub fn results_ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    refresh(state);
    if state.tools.find.hits.is_empty() {
        let text = if state.tools.find.find.trim().is_empty() {
            "Find (Ctrl+F) searches bindings, texts, names, images and style names; the hits are listed here."
        } else {
            "No hits for the last search."
        };
        if widgets::empty_state(ui, &pal, rect, Icon::Search, text, Some("Find…")) {
            open(state, false);
        }
        return;
    }
    let p = ui.painter().clone();
    let replace_mode = state.tools.find.replace_mode;
    // header
    let hr = Rect::from_min_size(rect.min, vec2(rect.width(), 22.0));
    p.rect_filled(hr, 0.0, pal.chrome);
    let w = rect.width();
    let cols = [28.0, w * 0.16, w * 0.32, w * 0.52, w * 0.76];
    for (k, h) in ["Page", "Element", "Where", "Before", "After"]
        .iter()
        .enumerate()
    {
        if k == 4 && !replace_mode {
            continue;
        }
        p.text(
            pos2(rect.left() + cols[k] + 6.0, hr.center().y),
            Align2::LEFT_CENTER,
            *h,
            strong_font(11.0),
            pal.text2,
        );
    }
    // select all
    let all = state.tools.find.checked.iter().all(|c| *c);
    let ar = Rect::from_center_size(pos2(rect.left() + 14.0, hr.center().y), vec2(16.0, 16.0));
    if replace_mode {
        let r = ui.interact(ar, ui.scope_id().with("find-all"), Sense::click());
        label_widget(&r, egui::Role::CheckBox, true, "Select all hits");
        crate::panels::editors::paint_check(&p, &pal, ar, all);
        if r.clicked() {
            let v = !all;
            state.tools.find.checked.iter_mut().for_each(|c| *c = v);
        }
    }
    let list = Rect::from_min_max(pos2(rect.left(), hr.bottom()), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt("find-list"));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let n = state.tools.find.hits.len();
    let mut goto_hit = None;
    egui::ScrollArea::vertical()
        .id_salt("find-scroll")
        .auto_shrink([false, false])
        .show_rows(&mut child, 20.0, n, |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for i in range {
                let h = state.tools.find.hits[i].clone();
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                let pp = ui.painter();
                if state.tools.find.current == Some(i) {
                    pp.rect_filled(r, 0.0, pal.accent_subtle);
                } else if resp.hovered() {
                    pp.rect_filled(r, 0.0, pal.raised_hover);
                }
                if replace_mode {
                    let cr = Rect::from_center_size(
                        pos2(r.left() + 14.0, r.center().y),
                        vec2(16.0, 16.0),
                    );
                    let c = ui.interact(cr, ui.scope_id().with(("hit-check", i)), Sense::click());
                    label_widget(
                        &c,
                        egui::Role::CheckBox,
                        true,
                        &format!("Replace hit {}", i + 1),
                    );
                    let on = state.tools.find.checked.get(i).copied().unwrap_or(false);
                    crate::panels::editors::paint_check(ui.painter(), &pal, cr, on);
                    if c.clicked()
                        && let Some(x) = state.tools.find.checked.get_mut(i)
                    {
                        *x = !on;
                    }
                }
                let pp = ui.painter();
                let cell = |k: usize| {
                    let right = cols.get(k + 1).map_or(r.right(), |c| r.left() + c);
                    Rect::from_min_max(
                        pos2(r.left() + cols[k] + 6.0, r.top()),
                        pos2(right - 4.0, r.bottom()),
                    )
                };
                for (k, text, mono, col) in [
                    (0, h.page_name.clone(), false, pal.text),
                    (1, h.element_name.clone(), true, pal.text),
                    (2, h.label.clone(), false, pal.text2),
                    (3, h.before.clone(), true, pal.binding_text),
                ] {
                    let c = cell(k);
                    pp.with_clip_rect(c).text(
                        pos2(c.left(), r.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        if mono { mono_font(11.0) } else { ui_font(12.0) },
                        col,
                    );
                }
                if replace_mode {
                    let c = cell(4);
                    let (t, col) = match &h.problem {
                        Some(pr) => (pr.clone(), pal.error),
                        None => (h.after.clone(), pal.success),
                    };
                    pp.with_clip_rect(c).text(
                        pos2(c.left(), r.center().y),
                        Align2::LEFT_CENTER,
                        t,
                        mono_font(11.0),
                        col,
                    );
                }
                pp.hline(
                    r.x_range(),
                    r.bottom() - 0.5,
                    Stroke::new(1.0, pal.border_subtle),
                );
                label_widget(
                    &resp,
                    egui::Role::ListItem,
                    true,
                    &format!(
                        "Hit {}: {} {} {}",
                        i + 1,
                        h.page_name,
                        h.element_name,
                        h.before
                    ),
                );
                if resp.clicked() {
                    goto_hit = Some(i);
                }
            }
        });
    if let Some(i) = goto_hit {
        goto(state, i);
    }
}
