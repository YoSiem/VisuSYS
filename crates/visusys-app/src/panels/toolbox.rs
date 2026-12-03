//! Visualization Toolbox: CODESYS categories (button grid), two-column
//! element tiles, search, size slider and item count. Elements come from
//! `TemplateStore` (CODESYS 3.5.22.30 defaults).

use egui::{Align2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use visusys_assets::Icon;
use visusys_model::{TemplateEntry, TemplateStore};

use crate::app::AppState;
use crate::canvas::backend::Fidelity;
use crate::canvas::{TemplateDrag, Tool};
use crate::icons;
use crate::shell::widgets::{self, label_widget, text_width};
use crate::theme::{strong_font, ui_font};

/// Toolbox UI state.
#[derive(Clone, Debug, Default)]
pub struct ToolboxState {
    /// Selected category (index into [`CATEGORIES`]).
    pub category: usize,
    /// Search text.
    pub search: String,
}

/// CODESYS category names and order, with the template category they map to.
pub const CATEGORIES: [(&str, Option<&str>); 12] = [
    ("Basic", Some("Basic")),
    ("Common Controls", Some("Common controls")),
    ("Alarm Manager", Some("Alarm manager")),
    ("Measurement Controls", Some("Measurement controls")),
    ("Lamps/Switches/Bitmaps", Some("Lamps/Switches/Images")),
    ("Special Controls", Some("Special controls")),
    ("Date/Time Controls", Some("Date/Time controls")),
    ("HTML5 Controls", None),
    ("Image Pool Dialogs", None),
    ("Current Project", None),
    ("Visu Dialogs", None),
    ("Favorites", None),
];

/// CODESYS order of the Basic category.
const BASIC_ORDER: [&str; 10] = [
    "Basis/Rechteck",
    "Basis/Abgerundetes_Rechteck",
    "Basis/Ellipse",
    "Basis/Linie",
    "Basis/Polygon",
    "Basis/Linienzug",
    "Basis/Bezierkurve",
    "Basis/Kreissektor",
    "Basis/Bild",
    "Basis/Frame",
];

/// English toolbox label (CODESYS title case).
pub fn label_of(e: &TemplateEntry) -> String {
    match e.record.variant.as_deref() {
        Some("VISU_ST_RECTANGLE") => "Rectangle".into(),
        Some("VISU_ST_ROUNDRECT") => "Rounded Rectangle".into(),
        Some("VISU_ST_CIRCLE") => "Ellipse".into(),
        Some("VISU_PT_POLYGON") => "Polygon".into(),
        Some("VISU_PT_POLYLINE") => "Polyline".into(),
        Some("VISU_PT_POLYBEZIERS") => "Bézier Curve".into(),
        _ => e.record.entry_en.clone(),
    }
}

fn variant_of(e: &TemplateEntry) -> Option<&str> {
    if e.record.key.ends_with("ControlPanel") {
        return Some("VisuElem3DPath.ControlPanel");
    }
    e.record.variant.as_deref()
}

/// Entries of a category (`None` = search over all).
pub fn entries(state: &AppState) -> Vec<&'static TemplateEntry> {
    let store = TemplateStore::builtin();
    let all: Vec<&'static TemplateEntry> = store
        .entries()
        .iter()
        .filter(|e| e.record.toolbox)
        .collect();
    let q = state.toolbox.search.trim().to_lowercase();
    if !q.is_empty() {
        return all
            .into_iter()
            .filter(|e| {
                label_of(e).to_lowercase().contains(&q)
                    || e.record.entry_de.to_lowercase().contains(&q)
                    || e.record.type_name.to_lowercase().contains(&q)
            })
            .collect();
    }
    let (name, cat) = CATEGORIES[state.toolbox.category.min(CATEGORIES.len() - 1)];
    if name == "Favorites" {
        return state
            .settings
            .favorites
            .iter()
            .filter_map(|k| store.get(k))
            .collect();
    }
    let Some(cat) = cat else {
        return Vec::new();
    };
    let mut v: Vec<&'static TemplateEntry> = all
        .into_iter()
        .filter(|e| e.record.category_en == cat)
        .collect();
    if cat == "Basic" {
        v.sort_by_key(|e| {
            BASIC_ORDER
                .iter()
                .position(|k| *k == e.record.key)
                .unwrap_or(99)
        });
    }
    v
}

fn empty_text(name: &str) -> &'static str {
    match name {
        "HTML5 Controls" => {
            "No HTML5 element library is installed in the CODESYS profile VisuSYS uses."
        }
        "Image Pool Dialogs" | "Visu Dialogs" => {
            "Dialog frames from the visualization libraries arrive with the next VisuSYS stage."
        }
        "Current Project" => {
            "Frames that reference the project's visualizations arrive with the next VisuSYS stage."
        }
        "Favorites" => "Right-click an element and choose Add to Favorites.",
        _ => "No elements in this category.",
    }
}

/// The toolbox panel body.
#[allow(clippy::too_many_lines)]
pub fn ui(state: &mut AppState, ui: &mut Ui) {
    let pal = state.pal.clone();
    let rect = ui.max_rect();
    let w = rect.width();
    // ---- category grid (greedy rows stretched to the full width)
    let avail = w - 12.0;
    let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut used = 0.0;
    for (i, (name, _)) in CATEGORIES.iter().enumerate() {
        let cw = text_width(ui, name, 11.0, false) + 14.0;
        if used + cw > avail && !rows.last().is_none_or(Vec::is_empty) {
            rows.push(Vec::new());
            used = 0.0;
        }
        if let Some(r) = rows.last_mut() {
            r.push((i, cw));
        }
        used += cw + 3.0;
    }
    let mut y = rect.top() + 6.0;
    let searching = !state.toolbox.search.trim().is_empty();
    for row in &rows {
        let natural: f32 = row.iter().map(|x| x.1).sum::<f32>() + 3.0 * (row.len() as f32 - 1.0);
        let extra = (avail - natural) / row.len() as f32;
        let mut x = rect.left() + 6.0;
        for &(i, cw) in row {
            let cw = cw + extra;
            let r = Rect::from_min_size(pos2(x, y), vec2(cw, 20.0));
            let name = CATEGORIES[i].0;
            let resp = ui.interact(r, ui.scope_id().with(("cat", i)), Sense::click());
            label_widget(&resp, egui::Role::Button, true, name);
            let on = i == state.toolbox.category && !searching;
            let p = ui.painter();
            if on {
                p.rect(
                    r,
                    CornerRadius::same(3),
                    pal.accent_subtle,
                    Stroke::new(1.0, pal.accent),
                    StrokeKind::Inside,
                );
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name,
                    strong_font(11.0),
                    pal.text_accent,
                );
            } else {
                let fill = if resp.hovered() {
                    pal.raised_hover
                } else {
                    pal.chrome
                };
                p.rect(
                    r,
                    CornerRadius::same(3),
                    fill,
                    Stroke::new(1.0, pal.border_subtle),
                    StrokeKind::Inside,
                );
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name,
                    ui_font(11.0),
                    pal.text,
                );
            }
            if resp.clicked() {
                state.toolbox.category = i;
                state.toolbox.search.clear();
            }
            x += cw + 3.0;
        }
        y += 23.0;
    }
    let grid_top = y + 2.0;
    ui.painter().hline(
        rect.x_range(),
        grid_top - 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    let footer_y = rect.bottom() - 28.0;
    // ---- tiles
    let list = entries(state);
    let tiles_rect = Rect::from_min_max(
        pos2(rect.left(), grid_top + 3.0),
        pos2(rect.right(), footer_y - 1.0),
    );
    let size = state.settings.toolbox_size;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tiles_rect)
            .id_salt("toolbox-tiles"),
    );
    child.set_clip_rect(tiles_rect.intersect(ui.clip_rect()));
    if list.is_empty() {
        let name = if searching {
            ""
        } else {
            CATEGORIES[state.toolbox.category].0
        };
        if searching {
            let msg = format!("No element matches \"{}\".", state.toolbox.search.trim());
            if widgets::empty_state(
                &mut child,
                &pal,
                tiles_rect,
                Icon::Search,
                &msg,
                Some("Clear search"),
            ) {
                state.toolbox.search.clear();
            }
        } else {
            widgets::empty_state(
                &mut child,
                &pal,
                tiles_rect,
                Icon::Toolbox,
                empty_text(name),
                None,
            );
        }
    } else {
        egui::ScrollArea::vertical()
            .id_salt("toolbox-scroll")
            .auto_shrink([false, false])
            .show(&mut child, |ui| tiles(state, ui, &list, size));
    }
    // ---- footer: search, size slider, count
    let p = ui.painter();
    p.hline(
        rect.x_range(),
        footer_y + 0.5,
        Stroke::new(1.0, pal.border_subtle),
    );
    let sf = Rect::from_min_size(
        pos2(rect.left() + 6.0, footer_y + 4.0),
        vec2((w - 150.0).max(80.0), 20.0),
    );
    let mut q = state.toolbox.search.clone();
    widgets::search_field(ui, &pal, sf, &mut q, "Search toolbox", "toolbox-search");
    if q != state.toolbox.search {
        state.toolbox.search = q;
    }
    // slider: 3 positions
    let sx = rect.right() - 136.0;
    let track = Rect::from_min_size(pos2(sx, footer_y + 13.0), vec2(60.0, 2.0));
    let sresp = ui.interact(
        track.expand2(vec2(6.0, 8.0)),
        ui.scope_id().with("tb-size"),
        Sense::click_and_drag(),
    );
    label_widget(&sresp, egui::Role::Slider, true, "Toolbox tile size");
    if (sresp.dragged() || sresp.clicked())
        && let Some(pp) = sresp.interact_pointer_pos()
    {
        let t = ((pp.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let v = (t * 2.0).round() as u8;
        if v != state.settings.toolbox_size {
            state.settings.toolbox_size = v;
            state.paths.save_settings(&state.settings);
        }
    }
    let kx = track.left() + track.width() * f32::from(state.settings.toolbox_size) / 2.0;
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(1), pal.border);
    p.rect_filled(
        Rect::from_min_max(track.min, pos2(kx, track.bottom())),
        CornerRadius::same(1),
        pal.accent,
    );
    p.circle(
        pos2(kx, track.center().y),
        5.0,
        pal.raised,
        Stroke::new(1.0, pal.accent),
    );
    let n = list.len();
    p.text(
        pos2(rect.right() - 8.0, footer_y + 14.0),
        Align2::RIGHT_CENTER,
        format!("{n} item{}", if n == 1 { "" } else { "s" }),
        ui_font(11.0),
        pal.text3,
    );
}

fn tiles(state: &mut AppState, ui: &mut Ui, list: &[&'static TemplateEntry], size: u8) {
    let pal = state.pal.clone();
    let w = ui.available_width();
    let armed = match &state.canvas.tool.0 {
        Tool::Create(k) => Some(k.clone()),
        _ => None,
    };
    let (cols, tile_h, icon_px) = match size {
        0 => (1usize, 24.0, 16.0),
        1 => (2, 44.0, 24.0),
        _ => (2, 56.0, 32.0),
    };
    let tile_w = if cols == 1 {
        w - 16.0
    } else {
        ((w - 16.0 - 4.0) / 2.0).floor()
    };
    let top = ui.cursor().top();
    let rows = list.len().div_ceil(cols);
    let total_h = rows as f32 * (tile_h + 2.0) + 4.0;
    let (area, _) = ui.allocate_exact_size(vec2(w, total_h), Sense::hover());
    let page = state.active_page();
    for (i, e) in list.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let tr = Rect::from_min_size(
            pos2(
                area.left() + 8.0 + c as f32 * (tile_w + 4.0),
                top + r as f32 * (tile_h + 2.0),
            ),
            vec2(tile_w, tile_h),
        );
        let label = label_of(e);
        let resp = ui.interact(
            tr,
            ui.scope_id().with(("tile", &e.record.key)),
            Sense::click_and_drag(),
        );
        label_widget(&resp, egui::Role::Button, true, &format!("Toolbox {label}"));
        let is_armed = armed.as_deref() == Some(e.record.key.as_str());
        let p = ui.painter();
        if is_armed {
            p.rect(
                tr,
                CornerRadius::same(4),
                pal.accent_subtle,
                Stroke::new(1.0, pal.accent),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect(
                tr,
                CornerRadius::same(4),
                pal.raised_hover,
                Stroke::new(1.0, pal.accent.gamma_multiply(0.35)),
                StrokeKind::Inside,
            );
        }
        let variant = variant_of(e);
        if size == 0 {
            icons::paint_element(
                p,
                &e.record.type_name,
                variant,
                pos2(tr.left() + 14.0, tr.center().y),
                icon_px,
                pal.text2,
            );
            p.text(
                pos2(tr.left() + 28.0, tr.center().y),
                Align2::LEFT_CENTER,
                &label,
                ui_font(12.0),
                pal.text,
            );
        } else {
            icons::paint_element(
                p,
                &e.record.type_name,
                variant,
                pos2(tr.center().x, tr.top() + 4.0 + icon_px / 2.0),
                icon_px,
                pal.text2,
            );
            let clip = tr.shrink2(vec2(4.0, 0.0));
            p.with_clip_rect(clip).text(
                pos2(tr.center().x, tr.bottom() - 9.0),
                Align2::CENTER_CENTER,
                &label,
                ui_font(11.0),
                pal.text,
            );
        }
        // fidelity badge
        let fid = state
            .backend
            .as_ref()
            .map_or(Fidelity::Exact, |b| b.fidelity(&e.record.type_name));
        if fid != Fidelity::Exact {
            let col = if fid == Fidelity::Approximate {
                pal.warning
            } else {
                pal.text3
            };
            let c = pos2(tr.right() - 7.0, tr.top() + 7.0);
            p.circle_filled(c, 2.5, col.gamma_multiply(0.8));
            // described for screen readers (and tests)
            let br = ui.interact(
                Rect::from_center_size(c, vec2(7.0, 7.0)),
                ui.scope_id().with(("fidelity", &e.record.key)),
                Sense::hover(),
            );
            let what = if fid == Fidelity::Approximate {
                "drawn approximately"
            } else {
                "placeholder in VisuSYS"
            };
            label_widget(&br, egui::Role::Image, true, &format!("{label}: {what}"));
        }
        let mut tip = format!(
            "{label} ({}) — {} × {} px\nClick to place it on the page, or drag it onto the page.",
            e.record.type_name, e.record.width, e.record.height
        );
        if let Some(n) = fid.note() {
            tip.push('\n');
            tip.push_str(n);
        }
        let resp = resp.on_hover_text(tip);
        if resp.drag_started() {
            resp.dnd_set_drag_payload(TemplateDrag(e.record.key.clone()));
        }
        if resp.double_clicked() {
            if let Some(pid) = page {
                let at = state.canvas.visible_top_left(pid).unwrap_or((20, 20));
                crate::canvas::insert_template(state, pid, &e.record.key, at, None);
            }
            state.canvas.set_tool(Tool::Select);
        } else if resp.clicked() && page.is_some() {
            if is_armed {
                state.canvas.set_tool(Tool::Select);
            } else {
                state.canvas.set_tool(Tool::Create(e.record.key.clone()));
                state.status =
                    format!("Click or drag on the page to place a {label} (Esc cancels)");
            }
        }
        let key = e.record.key.clone();
        resp.context_menu(|ui| {
            let fav = state.settings.favorites.contains(&key);
            if ui
                .button(if fav {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                })
                .clicked()
            {
                if fav {
                    state.settings.favorites.retain(|k| *k != key);
                } else {
                    state.settings.favorites.push(key.clone());
                }
                state.paths.save_settings(&state.settings);
                ui.close();
            }
        });
    }
}
