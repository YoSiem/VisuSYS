//! Renders token-accurate wireframes of the main window (see docs/design/app-shell.md).
//!
//! ```text
//! cargo run -p visusys-assets --example app_mock
//! ```
//!
//! Writes `docs/design/wireframe-{1280x800,1920x1080}-{dark,light}.svg` and PNG
//! previews under `docs/design/preview/`. Geometry comes from the `[size]`
//! tokens, colours from the theme, icons from the real icon set, so the mock is
//! the reference the egui implementation is compared against.

// Review tooling: drawing helpers take many coordinates by design.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use std::fmt::Write as _;
use std::path::Path;

use visusys_assets::theme::{Theme, ThemeKind};
use visusys_assets::{Icon, Rgba8, element_icon_svg, rasterize_with_system_fonts};

struct Svg {
    out: String,
}

fn hex(c: Rgba8) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn op(c: Rgba8) -> f32 {
    f32::from(c.a) / 255.0
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const UI_FONT: &str = "Segoe UI Variable Text, Segoe UI, sans-serif";
const MONO_FONT: &str = "Cascadia Mono, Consolas, monospace";

impl Svg {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rx: f32, fill: Rgba8) {
        let _ = write!(
            self.out,
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="{}" fill-opacity="{:.3}"/>"#,
            hex(fill),
            op(fill)
        );
    }
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, rx: f32, fill: Rgba8, stroke: Rgba8) {
        let _ = write!(
            self.out,
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{rx}" fill="{}" fill-opacity="{:.3}" stroke="{}" stroke-opacity="{:.3}"/>"#,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            hex(fill),
            op(fill),
            hex(stroke),
            op(stroke)
        );
    }
    fn hline(&mut self, x: f32, y: f32, w: f32, c: Rgba8) {
        self.rect(x, y, w, 1.0, 0.0, c);
    }
    fn vline(&mut self, x: f32, y: f32, h: f32, c: Rgba8) {
        self.rect(x, y, 1.0, h, 0.0, c);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, weight: u16, c: Rgba8, s: &str) {
        let _ = write!(
            self.out,
            r#"<text x="{x}" y="{y}" font-family="{UI_FONT}" font-size="{size}" font-weight="{weight}" fill="{}" fill-opacity="{:.3}">{}</text>"#,
            hex(c),
            op(c),
            esc(s)
        );
    }
    fn text_end(&mut self, x: f32, y: f32, size: f32, c: Rgba8, s: &str) {
        let _ = write!(
            self.out,
            r#"<text x="{x}" y="{y}" text-anchor="end" font-family="{UI_FONT}" font-size="{size}" fill="{}">{}</text>"#,
            hex(c),
            esc(s)
        );
    }
    fn mono(&mut self, x: f32, y: f32, size: f32, c: Rgba8, s: &str) {
        let _ = write!(
            self.out,
            r#"<text x="{x}" y="{y}" font-family="{MONO_FONT}" font-size="{size}" fill="{}">{}</text>"#,
            hex(c),
            esc(s)
        );
    }
    /// Embeds a 24-grid icon as a nested `<svg>` at `size` px.
    fn icon(&mut self, svg: &str, x: f32, y: f32, size: f32, c: Rgba8) {
        let s = svg
            .replacen("width=\"24\"", &format!("width=\"{size}\""), 1)
            .replacen("height=\"24\"", &format!("height=\"{size}\""), 1)
            .replacen(
                "<svg",
                &format!("<svg x=\"{x}\" y=\"{y}\" opacity=\"{:.3}\"", op(c)),
                1,
            )
            .replace("currentColor", &hex(c));
        self.out.push_str(&s);
    }
}

/// Approximate Segoe UI advance widths (em) - good enough to lay out a mock.
fn tw(s: &str, size: f32) -> f32 {
    s.chars()
        .map(|ch| match ch {
            'i' | 'l' | 'j' | '.' | ',' | ':' | '|' | '!' => 0.24,
            'f' | 't' | 'r' | 'I' | ' ' | '(' | ')' | '/' | '-' => 0.33,
            'm' | 'w' => 0.82,
            'M' | 'W' => 0.88,
            'A'..='Z' => 0.62,
            '0'..='9' => 0.53,
            _ => 0.52,
        })
        .sum::<f32>()
        * size
}

/// Geometry of one mock size.
struct Layout {
    left_w: f32,
    right_w: f32,
    bottom_h: f32,
    toolbox_h: f32,
    zoom: f32,
}

impl Svg {
    fn dock_title(&mut self, t: &Theme, x: f32, y: f32, w: f32, title: &str) {
        let c = &t.color;
        self.rect(x, y, w, t.size.panel_header, 0.0, c.surface.chrome);
        self.hline(x, y + t.size.panel_header - 1.0, w, c.border.subtle);
        self.text(x + 8.0, y + 16.0, 12.0, 400, c.text.primary, title);
        for (i, icon) in [Icon::Close, Icon::Pin, Icon::ChevronDown]
            .iter()
            .enumerate()
        {
            self.icon(
                icon.svg(),
                x + w - 20.0 - i as f32 * 18.0,
                y + 5.0,
                14.0,
                c.text.secondary,
            );
        }
    }

    fn bottom_tabs(&mut self, t: &Theme, x: f32, y: f32, w: f32, tabs: &[(&str, Icon)]) {
        let c = &t.color;
        self.rect(x, y, w, 24.0, 0.0, c.surface.chrome);
        self.hline(x, y, w, c.border.subtle);
        let mut tx = x + 2.0;
        for (i, (name, icon)) in tabs.iter().enumerate() {
            let tw0 = tw(name, 12.0) + 34.0;
            if i == 0 {
                self.rect(tx, y, tw0, 23.0, 0.0, c.surface.panel);
                self.rect(tx, y + 21.0, tw0, 2.0, 0.0, c.accent.base);
            }
            self.icon(
                icon.svg(),
                tx + 7.0,
                y + 4.0,
                16.0,
                if i == 0 {
                    c.text.primary
                } else {
                    c.text.secondary
                },
            );
            self.text(
                tx + 27.0,
                y + 16.0,
                12.0,
                400,
                if i == 0 {
                    c.text.primary
                } else {
                    c.text.secondary
                },
                name,
            );
            tx += tw0;
        }
    }

    fn tool(&mut self, t: &Theme, x: &mut f32, y: f32, icon: Icon, on: bool) {
        let c = &t.color;
        let b = t.size.tool_button;
        if on {
            self.frame(
                *x,
                y,
                b,
                b,
                t.radius.sm,
                c.accent.subtle,
                c.accent.base.with_alpha(110),
            );
        }
        self.icon(
            icon.svg(),
            *x + 4.0,
            y + 4.0,
            t.icon.sm,
            if on { c.accent.text } else { c.text.secondary },
        );
        *x += b + 1.0;
    }

    fn sep(&mut self, t: &Theme, x: &mut f32, y: f32) {
        *x += 4.0;
        self.vline(*x, y + 3.0, 18.0, t.color.border.default);
        *x += 5.0;
    }

    fn field(
        &mut self,
        t: &Theme,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        icon: Option<Icon>,
        text: &str,
        muted: bool,
    ) {
        let c = &t.color;
        self.frame(x, y, w, h, t.radius.sm, c.surface.raised, c.border.default);
        let mut tx = x + 6.0;
        if let Some(i) = icon {
            self.icon(
                i.svg(),
                x + 5.0,
                y + (h - 14.0) / 2.0,
                14.0,
                c.text.tertiary,
            );
            tx += 18.0;
        }
        self.text(
            tx,
            y + h / 2.0 + 4.0,
            12.0,
            400,
            if muted {
                c.text.tertiary
            } else {
                c.text.primary
            },
            text,
        );
    }
}

#[allow(clippy::too_many_lines)]
fn mock(t: &Theme, w: f32, h: f32) -> String {
    let c = &t.color;
    let z = &t.size;
    let mut s = Svg { out: String::new() };
    let l = if w >= 1600.0 {
        Layout {
            left_w: 300.0,
            right_w: 340.0,
            bottom_h: 210.0,
            toolbox_h: 506.0,
            zoom: 1.0,
        }
    } else {
        Layout {
            left_w: 220.0,
            right_w: 290.0,
            bottom_h: 150.0,
            toolbox_h: 352.0,
            zoom: 0.75,
        }
    };
    s.rect(0.0, 0.0, w, h, 0.0, c.surface.chrome);

    // ------------------------------------------------------------ menu bar (CODESYS names)
    s.out
        .push_str(&visusys_assets::app_icon::MARK_16_SVG.replacen(
            "<svg",
            "<svg x=\"6\" y=\"4\"",
            1,
        ));
    let mut x = 30.0;
    for m in [
        "File",
        "Edit",
        "View",
        "Visualization",
        "Tools",
        "Window",
        "Help",
    ] {
        s.text(x, 16.5, 12.0, 400, c.text.primary, m);
        x += tw(m, 12.0) + 16.0;
    }
    // ------------------------------------------------------------ toolbar row 1: standard
    let r1 = z.menubar;
    let by = r1 + (z.toolbar - z.tool_button) / 2.0;
    let mut bx = 6.0;
    for i in [Icon::FileNew, Icon::FileOpen, Icon::Save] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [Icon::Undo, Icon::Redo] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [Icon::Cut, Icon::Copy, Icon::Paste, Icon::Delete] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [Icon::Search, Icon::Replace] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    // hero actions: labelled, restrained (primary = accent fill)
    let label = "Copy for CODESYS";
    let hw = 26.0 + tw(label, 12.0) + 10.0;
    s.rect(bx, by, hw, z.tool_button, t.radius.sm, c.accent.base);
    s.icon(
        Icon::CodesysCopy.svg(),
        bx + 5.0,
        by + 4.0,
        16.0,
        c.text.on_accent,
    );
    s.text(bx + 26.0, by + 16.5, 12.0, 600, c.text.on_accent, label);
    bx += hw + 4.0;
    let label = "Paste from CODESYS";
    let hw = 26.0 + tw(label, 12.0) + 10.0;
    s.frame(
        bx,
        by,
        hw,
        z.tool_button,
        t.radius.sm,
        c.surface.raised,
        c.border.default,
    );
    s.icon(
        Icon::CodesysPaste.svg(),
        bx + 5.0,
        by + 4.0,
        16.0,
        c.text.primary,
    );
    s.text(bx + 26.0, by + 16.5, 12.0, 400, c.text.primary, label);
    bx += hw;
    s.sep(t, &mut bx, by);
    for i in [Icon::Lint, Icon::Preview] {
        s.tool(t, &mut bx, by, i, false);
    }
    // ------------------------------------------------------------ toolbar row 2: visualization
    let r2 = r1 + z.toolbar;
    let by = r2 + (z.toolbar - z.tool_button) / 2.0;
    let mut bx = 6.0;
    for (i, on) in [
        (Icon::ToolSelect, true),
        (Icon::ToolPan, false),
        (Icon::ToolText, false),
        (Icon::ToolPen, false),
    ] {
        s.tool(t, &mut bx, by, i, on);
    }
    s.sep(t, &mut bx, by);
    for i in [
        Icon::AlignLeft,
        Icon::AlignCenterH,
        Icon::AlignRight,
        Icon::AlignTop,
        Icon::AlignMiddleV,
        Icon::AlignBottom,
    ] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [
        Icon::SameWidth,
        Icon::SameHeight,
        Icon::SameSize,
        Icon::SpaceH,
        Icon::SpaceV,
    ] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [
        Icon::BringToFront,
        Icon::BringForward,
        Icon::SendBackward,
        Icon::SendToBack,
    ] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for i in [Icon::Group, Icon::Ungroup] {
        s.tool(t, &mut bx, by, i, false);
    }
    s.sep(t, &mut bx, by);
    for (i, on) in [
        (Icon::Grid, true),
        (Icon::Snap, true),
        (Icon::Rulers, false),
    ] {
        s.tool(t, &mut bx, by, i, on);
    }
    if w >= 1600.0 {
        s.sep(t, &mut bx, by);
        for i in [Icon::ZoomIn, Icon::ZoomOut, Icon::ZoomFit, Icon::Zoom100] {
            s.tool(t, &mut bx, by, i, false);
        }
    }
    let top = r2 + z.toolbar;
    s.hline(0.0, top - 1.0, w, c.border.subtle);
    let bottom = h - z.statusbar;

    // ------------------------------------------------------------ left dock: project tree
    let lw = l.left_w;
    s.rect(0.0, top, lw, bottom - top, 0.0, c.surface.panel);
    s.dock_title(t, 0.0, top, lw, "Project");
    let tree_top = top + z.panel_header;
    let tabs_y = bottom - 24.0;
    let rows: Vec<(u8, Icon, &str, bool)> = vec![
        (0, Icon::Folder, "AHU_Plant.visusys", false),
        (1, Icon::Folder, "Visualizations", false),
        (2, Icon::Pages, "Overview", false),
        (2, Icon::Pages, "AHU1_Supply", true),
        (2, Icon::Pages, "AHU1_Exhaust", false),
        (2, Icon::Pages, "Alarms", false),
        (2, Icon::Pages, "Trend", false),
        (2, Icon::Pages, "Settings", false),
        (2, Icon::Folder, "Dialogs", false),
        (3, Icon::Pages, "dlgNumpad", false),
        (3, Icon::Pages, "dlgLogin", false),
        (1, Icon::Folder, "Image pool", false),
        (1, Icon::Folder, "Text lists", false),
        (1, Icon::StyleToken, "Style: Flat Light", false),
        (
            1,
            Icon::Variables,
            "Symbols: PLC_PRG, GVL_Hvac (2 481)",
            false,
        ),
    ];
    let mut ty = tree_top + 4.0;
    let levels: Vec<u8> = rows.iter().map(|r| r.0).collect();
    for (ri, (lvl, icon, name, sel)) in rows.into_iter().enumerate() {
        if ty + z.tree_row > tabs_y {
            break;
        }
        if sel {
            s.rect(0.0, ty, lw, z.tree_row, 0.0, c.accent.subtle);
        }
        let ix = 6.0 + f32::from(lvl) * 16.0;
        if matches!(icon, Icon::Folder) {
            let open = levels.get(ri + 1).is_some_and(|n| *n > lvl);
            let chev = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            s.icon(chev.svg(), ix, ty + 4.0, 12.0, c.text.secondary);
        }
        let col = match icon {
            Icon::Variables => c.binding.base,
            Icon::StyleToken => c.style_token.base,
            Icon::Pages => c.accent.base,
            _ => c.text.secondary,
        };
        s.icon(icon.svg(), ix + 14.0, ty + 2.0, 16.0, col);
        s.text(
            ix + 35.0,
            ty + 14.5,
            12.0,
            if sel { 600 } else { 400 },
            c.text.primary,
            name,
        );
        ty += z.tree_row;
    }
    s.bottom_tabs(
        t,
        0.0,
        tabs_y,
        lw,
        &[("Project", Icon::Pages), ("Variables", Icon::Variables)],
    );
    s.vline(lw, top, bottom - top, c.border.default);

    // ------------------------------------------------------------ right dock: toolbox over properties
    let rw = l.right_w;
    let rx0 = w - rw;
    s.rect(rx0, top, rw, bottom - top, 0.0, c.surface.panel);
    s.vline(rx0, top, bottom - top, c.border.default);
    s.dock_title(t, rx0 + 1.0, top, rw - 1.0, "Visualization Toolbox");
    // category buttons (CODESYS order), flat wrap
    let cats = [
        "Basic",
        "Common Controls",
        "Alarm Manager",
        "Measurement Controls",
        "Lamps/Switches/Bitmaps",
        "Special Controls",
        "Date/Time Controls",
        "HTML5 Controls",
        "Image Pool Dialogs",
        "Current Project",
        "Visu Dialogs",
        "Favorites",
    ];
    // greedy rows, then stretch every row to the full width (CODESYS button grid)
    let avail = rw - 12.0;
    let mut rows_c: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut used = 0.0;
    for (i, cat) in cats.iter().enumerate() {
        let cw = tw(cat, 11.0) + 14.0;
        if used + cw > avail && !rows_c.last().expect("row").is_empty() {
            rows_c.push(Vec::new());
            used = 0.0;
        }
        rows_c.last_mut().expect("row").push((i, cw));
        used += cw + 3.0;
    }
    let mut cy = top + z.panel_header + 6.0;
    for row in &rows_c {
        let natural: f32 =
            row.iter().map(|(_, w0)| w0).sum::<f32>() + 3.0 * (row.len() as f32 - 1.0);
        let extra = (avail - natural) / row.len() as f32;
        let mut cx = rx0 + 6.0;
        for (i, w0) in row {
            let cw = w0 + extra;
            let cat = cats[*i];
            let lw0 = tw(cat, 11.0);
            if *i == 0 {
                s.frame(
                    cx,
                    cy,
                    cw,
                    20.0,
                    t.radius.sm,
                    c.accent.subtle,
                    c.accent.base,
                );
                s.text(
                    cx + (cw - lw0) / 2.0,
                    cy + 14.0,
                    11.0,
                    600,
                    c.accent.text,
                    cat,
                );
            } else {
                s.frame(
                    cx,
                    cy,
                    cw,
                    20.0,
                    t.radius.sm,
                    c.surface.chrome,
                    c.border.subtle,
                );
                s.text(
                    cx + (cw - lw0) / 2.0,
                    cy + 14.0,
                    11.0,
                    400,
                    c.text.primary,
                    cat,
                );
            }
            cx += cw + 3.0;
        }
        cy += 23.0;
    }
    let cy = cy - 23.0;
    let grid_top = cy + 28.0;
    s.hline(rx0 + 1.0, grid_top - 4.0, rw - 1.0, c.border.subtle);
    let tb_bottom = top + l.toolbox_h;
    let footer_y = tb_bottom - 28.0;
    let tile_w = ((rw - 16.0 - 4.0) / 2.0).floor();
    let tile_h = if w >= 1600.0 { z.toolbox_tile_h } else { 50.0 };
    let icon_px = if w >= 1600.0 { t.icon.xl } else { t.icon.lg };
    let basics: [(&str, Option<&str>, &str); 10] = [
        ("VisuFbElemSimple", Some("rectangle"), "Rectangle"),
        ("VisuFbElemSimple", Some("roundrect"), "Rounded Rectangle"),
        ("VisuFbElemSimple", Some("ellipse"), "Ellipse"),
        ("VisuFbElemLine", None, "Line"),
        ("VisuFbElemPolygon", Some("polygon"), "Polygon"),
        ("VisuFbElemPolygon", Some("polyline"), "Polyline"),
        ("VisuFbElemPolygon", Some("bezier"), "Bézier Curve"),
        ("VisuFbElemPie", None, "Pie"),
        ("VisuFbElemImage", None, "Image"),
        ("VisuFbFrame", None, "Frame"),
    ];
    for (i, (tn, v, lbl)) in basics.iter().enumerate() {
        let (col, row) = (i % 2, i / 2);
        let tx = rx0 + 8.0 + col as f32 * (tile_w + 4.0);
        let tyy = grid_top + row as f32 * (tile_h + 2.0);
        if tyy + tile_h > footer_y {
            break;
        }
        if i == 3 {
            s.frame(
                tx,
                tyy,
                tile_w,
                tile_h,
                t.radius.md,
                c.surface.raised_hover,
                c.accent.base.with_alpha(90),
            );
        }
        s.icon(
            element_icon_svg(tn, *v),
            tx + (tile_w - icon_px) / 2.0,
            tyy + 4.0,
            icon_px,
            c.text.secondary,
        );
        let lw0 = tw(lbl, 11.0);
        s.text(
            tx + (tile_w - lw0) / 2.0,
            tyy + tile_h - 7.0,
            11.0,
            400,
            c.text.primary,
            lbl,
        );
    }
    // footer: search + size slider + count (as in CODESYS)
    s.hline(rx0 + 1.0, footer_y, rw - 1.0, c.border.subtle);
    s.field(
        t,
        rx0 + 6.0,
        footer_y + 4.0,
        rw - 150.0,
        20.0,
        Some(Icon::Search),
        "Search toolbox",
        true,
    );
    let sx = w - 136.0;
    s.rect(sx, footer_y + 13.0, 60.0, 2.0, 1.0, c.border.default);
    s.rect(sx, footer_y + 13.0, 22.0, 2.0, 1.0, c.accent.base);
    let _ = write!(
        s.out,
        r#"<circle cx="{}" cy="{}" r="5" fill="{}" stroke="{}"/>"#,
        sx + 22.0,
        footer_y + 14.0,
        hex(c.surface.raised),
        hex(c.accent.base)
    );
    s.text_end(w - 8.0, footer_y + 18.0, 11.0, c.text.tertiary, "10 items");

    // properties
    let py0 = tb_bottom;
    s.hline(rx0, py0, rw, c.border.default);
    s.dock_title(t, rx0 + 1.0, py0 + 1.0, rw - 1.0, "Properties");
    let mut y = py0 + 1.0 + z.panel_header;
    // CODESYS toolbar: Filter / Sort by / Sort order / Advanced
    let mut fx = rx0 + 6.0;
    for (lbl, icon) in [
        ("Filter", Icon::Filter),
        ("Sort by", Icon::Expand),
        ("Sort order", Icon::Collapse),
    ] {
        s.icon(icon.svg(), fx, y + 5.0, 14.0, c.text.secondary);
        s.text(fx + 17.0, y + 16.0, 12.0, 400, c.text.primary, lbl);
        fx += tw(lbl, 12.0) + 22.0;
        s.icon(
            Icon::ChevronDown.svg(),
            fx - 6.0,
            y + 7.0,
            10.0,
            c.text.secondary,
        );
        fx += 10.0;
    }
    s.frame(fx, y + 6.0, 13.0, 13.0, 2.0, c.accent.base, c.accent.base);
    s.icon(Icon::Check.svg(), fx + 1.5, y + 7.5, 10.0, c.text.on_accent);
    s.text(fx + 18.0, y + 16.0, 12.0, 400, c.text.primary, "Advanced");
    y += 24.0;
    s.field(
        t,
        rx0 + 6.0,
        y + 2.0,
        rw - 12.0,
        20.0,
        Some(Icon::Search),
        "Search properties",
        true,
    );
    y += 26.0;
    // column header
    let label_w = z.property_label_default.min(rw * 0.46);
    let vx = rx0 + label_w;
    s.rect(
        rx0 + 1.0,
        y,
        rw - 1.0,
        z.property_row,
        0.0,
        c.surface.chrome,
    );
    s.hline(
        rx0 + 1.0,
        y + z.property_row - 1.0,
        rw - 1.0,
        c.border.subtle,
    );
    s.text(rx0 + 8.0, y + 15.0, 12.0, 600, c.text.secondary, "Property");
    s.text(vx + 6.0, y + 15.0, 12.0, 600, c.text.secondary, "Value");
    s.vline(vx, y, z.property_row, c.border.subtle);
    y += z.property_row;
    enum V<'a> {
        Plain(&'a str),
        Mono(&'a str),
        Mixed,
        Style(Rgba8, &'a str),
        Color(Rgba8, &'a str),
        Bound(&'a str),
        Enum(&'a str),
        Error(&'a str),
        Check(bool),
    }
    // (level, label, modified, value) ; level 0 + V::Plain("") with group=true -> group row
    enum Row<'a> {
        Group(u8, &'a str, bool),
        Prop(u8, &'a str, bool, V<'a>),
    }
    let rows = vec![
        Row::Prop(0, "Element name", true, V::Mono("btnStartPump")),
        Row::Prop(0, "Type of element", false, V::Plain("Button")),
        Row::Group(0, "Position", true),
        Row::Prop(1, "X", true, V::Plain("20")),
        Row::Prop(1, "Y", false, V::Mixed),
        Row::Prop(1, "Width", true, V::Plain("160")),
        Row::Prop(1, "Height", false, V::Plain("48")),
        Row::Prop(1, "Angle", false, V::Plain("0")),
        Row::Group(0, "Center", false),
        Row::Group(0, "Colors", true),
        Row::Group(1, "Normal state", true),
        Row::Prop(
            2,
            "Frame color",
            true,
            V::Color(Rgba8::rgb(0x1E, 0x3A, 0x5F), "#1E3A5F"),
        ),
        Row::Prop(
            2,
            "Fill color",
            true,
            V::Style(Rgba8::rgb(0x2E, 0x7D, 0x32), "Element-Fill-Color"),
        ),
        Row::Group(1, "Alarm state", false),
        Row::Prop(1, "Use gradient color", false, V::Check(false)),
        Row::Group(0, "Appearance", false),
        Row::Group(0, "Texts", true),
        Row::Prop(1, "Text", true, V::Plain("Start pump")),
        Row::Prop(1, "Tooltip", false, V::Plain("")),
        Row::Group(0, "Text properties", false),
        Row::Group(0, "Absolute movement", false),
        Row::Group(0, "Text variables", true),
        Row::Prop(1, "Text variable", true, V::Bound("PLC_PRG.fbPump.rSpeed")),
        Row::Group(0, "Input configuration", true),
        Row::Prop(1, "OnMouseClick", true, V::Enum("Toggle variable")),
        Row::Prop(1, "Toggle", true, V::Error("PLC_PRG.xStrat")),
        Row::Group(0, "State variables", false),
        Row::Group(0, "Access rights", false),
    ];
    let desc_h = 44.0;
    let desc_y = bottom - desc_h;
    for (ri, row) in rows.iter().enumerate() {
        if y + z.property_row > desc_y {
            break;
        }
        let rh = z.property_row;
        match row {
            Row::Group(lvl, name, open) => {
                s.rect(rx0 + 1.0, y, rw - 1.0, rh, 0.0, c.surface.chrome);
                let ix = rx0 + 6.0 + f32::from(*lvl) * 14.0;
                s.icon(
                    if *open {
                        Icon::ChevronDown.svg()
                    } else {
                        Icon::ChevronRight.svg()
                    },
                    ix,
                    y + 5.0,
                    12.0,
                    c.text.secondary,
                );
                s.text(ix + 16.0, y + 15.0, 12.0, 600, c.text.primary, name);
            }
            Row::Prop(lvl, label, modified, v) => {
                let hovered = ri == 12;
                if hovered {
                    s.rect(rx0 + 1.0, y, rw - 1.0, rh, 0.0, c.surface.raised_hover);
                }
                let lx = rx0 + 22.0 + f32::from(*lvl) * 14.0;
                s.text(
                    lx,
                    y + 15.0,
                    12.0,
                    if *modified { 600 } else { 400 },
                    if *modified {
                        c.text.primary
                    } else {
                        c.text.secondary
                    },
                    label,
                );
                s.vline(vx, y, rh, c.border.subtle);
                let ex = vx + 4.0;
                let ew = w - ex - 26.0;
                let ey = y + (rh - z.control_compact) / 2.0;
                match v {
                    V::Plain(txt) => s.text(ex + 2.0, y + 15.0, 12.0, 400, c.text.primary, txt),
                    V::Mono(txt) => s.mono(ex + 2.0, y + 15.0, 12.0, c.text.primary, txt),
                    V::Mixed => s.text(ex + 2.0, y + 15.0, 12.0, 400, c.text.tertiary, "(mixed)"),
                    V::Check(on) => {
                        s.frame(
                            ex + 2.0,
                            y + 4.5,
                            13.0,
                            13.0,
                            2.0,
                            c.surface.raised,
                            c.border.strong,
                        );
                        if *on {
                            s.icon(Icon::Check.svg(), ex + 3.5, y + 6.0, 10.0, c.accent.base);
                        }
                    }
                    V::Color(col, name) => {
                        s.frame(ex + 2.0, y + 4.0, 14.0, 14.0, 1.0, *col, c.border.strong);
                        s.mono(ex + 22.0, y + 15.0, 11.0, c.text.primary, name);
                    }
                    V::Style(col, name) => {
                        s.rect(
                            ex,
                            ey,
                            ew,
                            z.control_compact,
                            t.radius.xs,
                            c.style_token.subtle,
                        );
                        s.frame(ex + 2.0, y + 4.0, 14.0, 14.0, 1.0, *col, c.border.strong);
                        s.icon(
                            Icon::StyleToken.svg(),
                            ex + 20.0,
                            y + 4.0,
                            14.0,
                            c.style_token.text,
                        );
                        s.text(ex + 38.0, y + 15.0, 11.0, 600, c.style_token.text, name);
                    }
                    V::Bound(var) => {
                        s.rect(ex, ey, ew, z.control_compact, t.radius.xs, c.binding.subtle);
                        s.icon(Icon::Link.svg(), ex + 3.0, y + 4.0, 14.0, c.binding.text);
                        s.mono(ex + 21.0, y + 15.0, 11.0, c.binding.text, var);
                    }
                    V::Enum(txt) => {
                        s.text(ex + 2.0, y + 15.0, 12.0, 400, c.text.primary, txt);
                        s.icon(
                            Icon::ChevronDown.svg(),
                            ex + ew - 14.0,
                            y + 5.0,
                            12.0,
                            c.text.secondary,
                        );
                    }
                    V::Error(var) => {
                        s.frame(
                            ex,
                            ey,
                            ew,
                            z.control_compact,
                            t.radius.xs,
                            c.surface.raised,
                            c.semantic.error,
                        );
                        s.mono(ex + 4.0, y + 15.0, 11.0, c.text.primary, var);
                        s.icon(
                            Icon::Warning.svg(),
                            ex + ew - 16.0,
                            y + 4.0,
                            13.0,
                            c.semantic.error,
                        );
                    }
                }
                if hovered || matches!(v, V::Bound(_)) {
                    let icon = if matches!(v, V::Bound(_)) {
                        Icon::Unlink
                    } else {
                        Icon::Reset
                    };
                    s.icon(icon.svg(), w - 20.0, y + 5.0, 12.0, c.text.secondary);
                } else if *modified && !matches!(v, V::Error(_)) {
                    s.icon(Icon::Reset.svg(), w - 20.0, y + 5.0, 12.0, c.text.tertiary);
                }
            }
        }
        s.hline(rx0 + 1.0, y + rh - 1.0, rw - 1.0, c.border.subtle);
        y += rh;
    }
    // description area (CODESYS shows the help of the focused property here)
    s.rect(rx0 + 1.0, desc_y, rw - 1.0, desc_h, 0.0, c.surface.chrome);
    s.hline(rx0 + 1.0, desc_y, rw - 1.0, c.border.default);
    s.text(
        rx0 + 8.0,
        desc_y + 17.0,
        12.0,
        600,
        c.text.primary,
        "Fill color",
    );
    s.text(
        rx0 + 8.0,
        desc_y + 34.0,
        11.0,
        400,
        c.text.secondary,
        "Fill colour in normal state. From style: Element-Fill-Color.",
    );

    // ------------------------------------------------------------ centre: documents
    let cx0 = lw + 1.0;
    let cx1 = rx0;
    let cwid = cx1 - cx0;
    let msg_top = bottom - l.bottom_h;
    s.rect(cx0, top, cwid, z.tab_strip, 0.0, c.surface.chrome);
    s.hline(cx0, top + z.tab_strip - 1.0, cwid, c.border.default);
    let mut dx = cx0 + 2.0;
    for (i, name) in ["Overview", "AHU1_Supply*", "Alarms"].iter().enumerate() {
        let active = i == 1;
        let tw0 = tw(name, 12.0) + 52.0;
        if active {
            s.rect(dx, top + 2.0, tw0, z.tab_strip - 2.0, 0.0, c.surface.panel);
            s.rect(dx, top + 2.0, tw0, 2.0, 0.0, c.accent.base);
            s.vline(dx, top + 2.0, z.tab_strip - 3.0, c.border.default);
            s.vline(dx + tw0, top + 2.0, z.tab_strip - 3.0, c.border.default);
        }
        s.icon(
            Icon::Pages.svg(),
            dx + 8.0,
            top + 6.0,
            16.0,
            if active {
                c.accent.base
            } else {
                c.text.secondary
            },
        );
        s.text(
            dx + 28.0,
            top + 18.0,
            12.0,
            if active { 600 } else { 400 },
            c.text.primary,
            name,
        );
        s.icon(
            Icon::Close.svg(),
            dx + tw0 - 18.0,
            top + 8.0,
            12.0,
            if active {
                c.text.secondary
            } else {
                c.text.tertiary
            },
        );
        dx += tw0 + 1.0;
    }
    s.icon(
        Icon::ChevronDown.svg(),
        cx1 - 20.0,
        top + 8.0,
        12.0,
        c.text.secondary,
    );
    // editor upper area (collapsed): Interface Editor / Hotkeys Configuration / Element List
    let ed_top = top + z.tab_strip;
    s.rect(cx0, ed_top, cwid, 22.0, 0.0, c.surface.panel);
    s.hline(cx0, ed_top + 21.0, cwid, c.border.subtle);
    let mut ux = cx0 + 8.0;
    for (i, lbl) in ["Interface Editor", "Hotkeys Configuration", "Element List"]
        .iter()
        .enumerate()
    {
        s.icon(
            Icon::ChevronRight.svg(),
            ux,
            ed_top + 5.0,
            12.0,
            c.text.secondary,
        );
        s.text(ux + 14.0, ed_top + 15.0, 11.0, 400, c.text.secondary, lbl);
        ux += tw(lbl, 11.0) + 30.0;
        if i < 2 {
            s.vline(ux - 9.0, ed_top + 5.0, 12.0, c.border.default);
        }
    }
    // canvas
    let cv_top = ed_top + 22.0;
    s.rect(cx0, cv_top, cwid, msg_top - cv_top, 0.0, c.surface.backdrop);
    let zoom = l.zoom;
    let (px, py) = (cx0 + 8.0, cv_top + 8.0);
    let (page_w, page_h) = (800.0 * zoom, 480.0 * zoom);
    let _ = write!(
        s.out,
        r#"<rect x="{}" y="{}" width="{page_w}" height="{page_h}" fill="{}" fill-opacity="{:.3}"/>"#,
        px + 1.0,
        py + 2.0,
        hex(c.canvas.page_shadow),
        op(c.canvas.page_shadow)
    );
    s.rect(px, py, page_w, page_h, 0.0, Rgba8::rgb(0xF0, 0xF0, 0xF0));
    // grid dots (CODESYS shows a dot grid when the grid is on)
    let step = 20.0 * zoom;
    let mut gy = py + step;
    let mut dots = String::new();
    while gy < py + page_h {
        let mut gx = px + step;
        while gx < px + page_w {
            let _ = write!(dots, "M{gx} {gy}h1v1h-1Z");
            gx += step;
        }
        gy += step;
    }
    let _ = write!(
        s.out,
        r#"<path d="{dots}" fill="{}" fill-opacity="{:.3}"/>"#,
        hex(c.canvas.grid_major),
        op(c.canvas.grid_major)
    );
    let pr = |s: &mut Svg, x: f32, y: f32, w0: f32, h0: f32, rx: f32, col: &str| {
        s.rect(
            px + x * zoom,
            py + y * zoom,
            w0 * zoom,
            h0 * zoom,
            rx * zoom,
            Rgba8::from_hex(col).expect("hex"),
        );
    };
    pr(&mut s, 0.0, 0.0, 800.0, 56.0, 0.0, "#1E3A5F");
    s.text(
        px + 20.0 * zoom,
        py + 36.0 * zoom,
        22.0 * zoom,
        600,
        Rgba8::WHITE,
        "AHU 1 - Supply air",
    );
    pr(&mut s, 20.0, 80.0, 360.0, 200.0, 4.0, "#FFFFFF");
    pr(&mut s, 420.0, 80.0, 360.0, 200.0, 4.0, "#FFFFFF");
    let ink = Rgba8::rgb(0x33, 0x33, 0x33);
    s.text(
        px + 36.0 * zoom,
        py + 112.0 * zoom,
        15.0 * zoom,
        600,
        ink,
        "Supply temperature",
    );
    s.text(
        px + 36.0 * zoom,
        py + 170.0 * zoom,
        40.0 * zoom,
        600,
        Rgba8::rgb(0x1E, 0x3A, 0x5F),
        "21.4 °C",
    );
    s.text(
        px + 436.0 * zoom,
        py + 112.0 * zoom,
        15.0 * zoom,
        600,
        ink,
        "Fan speed",
    );
    let _ = write!(
        s.out,
        r##"<path d="M{} {} a{r} {r} 0 0 1 {} 0" fill="none" stroke="#2E7D32" stroke-width="{}"/>"##,
        px + 520.0 * zoom,
        py + 250.0 * zoom,
        160.0 * zoom,
        14.0 * zoom,
        r = 80.0 * zoom
    );
    pr(&mut s, 20.0, 300.0, 160.0, 48.0, 2.0, "#2E7D32");
    pr(&mut s, 200.0, 300.0, 160.0, 48.0, 2.0, "#B71C1C");
    pr(&mut s, 380.0, 300.0, 160.0, 48.0, 2.0, "#607D8B");
    s.text(
        px + 60.0 * zoom,
        py + 330.0 * zoom,
        15.0 * zoom,
        600,
        Rgba8::WHITE,
        "Start pump",
    );
    s.text(
        px + 244.0 * zoom,
        py + 330.0 * zoom,
        15.0 * zoom,
        600,
        Rgba8::WHITE,
        "Stop pump",
    );
    s.text(
        px + 432.0 * zoom,
        py + 330.0 * zoom,
        15.0 * zoom,
        600,
        Rgba8::WHITE,
        "Reset",
    );
    pr(&mut s, 0.0, 440.0, 800.0, 40.0, 0.0, "#D5DADF");
    s.text(
        px + 12.0 * zoom,
        py + 466.0 * zoom,
        14.0 * zoom,
        400,
        ink,
        "Ready",
    );
    // CODESYS-like selection: dotted two-tone outline per element, 8 handles,
    // primary (first) element blue handles, others dark; centre marker on primary.
    let cv = &c.canvas;
    for (i, ex) in [20.0f32, 200.0, 380.0].iter().enumerate() {
        let (x0, y0) = (
            (px + ex * zoom).floor() + 0.5,
            (py + 300.0 * zoom).floor() + 0.5,
        );
        let (ww, hh) = ((160.0 * zoom).round(), (48.0 * zoom).round());
        let _ = write!(
            s.out,
            r#"<rect x="{x0}" y="{y0}" width="{ww}" height="{hh}" fill="none" stroke="{}" stroke-opacity="{:.3}"/><rect x="{x0}" y="{y0}" width="{ww}" height="{hh}" fill="none" stroke="{}" stroke-opacity="{:.3}" stroke-dasharray="2 2"/>"#,
            hex(cv.marquee_dash_a),
            op(cv.marquee_dash_a),
            hex(cv.marquee_dash_b),
            op(cv.marquee_dash_b)
        );
        let fill = if i == 0 { cv.selection } else { cv.handle_fill };
        for (hx, hy) in [
            (0.0, 0.0),
            (0.5, 0.0),
            (1.0, 0.0),
            (0.0, 0.5),
            (1.0, 0.5),
            (0.0, 1.0),
            (0.5, 1.0),
            (1.0, 1.0),
        ] {
            let hs = z.handle;
            let _ = write!(
                s.out,
                r#"<rect x="{}" y="{}" width="{hs}" height="{hs}" fill="{}" stroke="{}"/>"#,
                (x0 + hx * ww - hs / 2.0).floor() + 0.5,
                (y0 + hy * hh - hs / 2.0).floor() + 0.5,
                hex(fill),
                hex(Rgba8::WHITE)
            );
        }
        if i == 0 {
            let (mx, my) = (x0 + ww / 2.0, y0 + hh / 2.0);
            let _ = write!(
                s.out,
                r#"<circle cx="{mx}" cy="{my}" r="4.5" fill="none" stroke="{}" stroke-width="3" stroke-opacity=".8"/><circle cx="{mx}" cy="{my}" r="4.5" fill="none" stroke="{}"/><path d="M{} {my}h12M{mx} {}v12" stroke="{}"/>"#,
                hex(cv.halo_light),
                hex(cv.selection),
                mx - 6.0,
                my - 6.0,
                hex(cv.selection)
            );
        }
    }
    // zoom box bottom-right of the editor (CODESYS place)
    let zx = cx1 - 82.0;
    let zy = msg_top - 28.0;
    s.field(
        t,
        zx,
        zy,
        52.0,
        20.0,
        None,
        if zoom >= 1.0 { "100 %" } else { "75 %" },
        false,
    );
    s.icon(
        Icon::ZoomIn.svg(),
        zx + 56.0,
        zy + 2.0,
        16.0,
        c.text.secondary,
    );
    // toast (restrained): above the zoom box
    let tw_ = 360.0;
    let tx0 = cx1 - tw_ - 12.0;
    let ty0 = zy - 60.0;
    let shd = c.shadow.toast;
    let _ = write!(
        s.out,
        r#"<rect x="{tx0}" y="{}" width="{tw_}" height="48" rx="{}" fill="{}" fill-opacity="{:.3}"/>"#,
        ty0 + 3.0,
        t.radius.lg,
        hex(shd.color),
        op(shd.color)
    );
    s.frame(
        tx0,
        ty0,
        tw_,
        48.0,
        t.radius.lg,
        c.surface.overlay,
        c.border.default,
    );
    s.rect(tx0 + 1.0, ty0 + 1.0, 3.0, 46.0, 0.0, c.semantic.success);
    s.icon(
        Icon::Success.svg(),
        tx0 + 12.0,
        ty0 + 8.0,
        16.0,
        c.semantic.success,
    );
    s.text(
        tx0 + 36.0,
        ty0 + 20.0,
        12.0,
        600,
        c.text.primary,
        "Copied 12 elements for CODESYS",
    );
    s.text(
        tx0 + 36.0,
        ty0 + 37.0,
        12.0,
        400,
        c.text.secondary,
        "Press Ctrl+V in the CODESYS visualization editor.",
    );
    s.icon(
        Icon::Close.svg(),
        tx0 + tw_ - 20.0,
        ty0 + 8.0,
        12.0,
        c.text.tertiary,
    );

    // ------------------------------------------------------------ messages (bottom, centre only)
    s.hline(cx0, msg_top, cwid, c.border.default);
    s.dock_title(
        t,
        cx0,
        msg_top + 1.0,
        cwid,
        "Messages - Total 1 error(s), 2 warning(s), 1 message(s)",
    );
    let my = msg_top + 1.0 + z.panel_header;
    s.rect(cx0, my, cwid, 28.0, 0.0, c.surface.panel);
    s.field(
        t,
        cx0 + 6.0,
        my + 4.0,
        220.0,
        20.0,
        None,
        "VisuSYS checks",
        false,
    );
    s.icon(
        Icon::ChevronDown.svg(),
        cx0 + 208.0,
        my + 8.0,
        12.0,
        c.text.secondary,
    );
    let mut fx = cx0 + 234.0;
    for (icon, col, lbl) in [
        (Icon::Error, c.semantic.error, "1 error(s)"),
        (Icon::Warning, c.semantic.warning, "2 warning(s)"),
        (Icon::Info, c.semantic.info, "1 message(s)"),
    ] {
        let bw = tw(lbl, 12.0) + 28.0;
        s.frame(
            fx,
            my + 4.0,
            bw,
            20.0,
            t.radius.sm,
            c.accent.subtle,
            c.border.default,
        );
        s.icon(icon.svg(), fx + 4.0, my + 7.0, 14.0, col);
        s.text(fx + 22.0, my + 18.0, 12.0, 400, c.text.primary, lbl);
        fx += bw + 3.0;
    }
    s.icon(
        Icon::Close.svg(),
        fx + 6.0,
        my + 7.0,
        14.0,
        c.text.secondary,
    );
    let hy = my + 28.0;
    s.rect(cx0, hy, cwid, z.tree_row, 0.0, c.surface.chrome);
    let cols = [0.0, cwid * 0.55, cwid * 0.70, cwid * 0.86];
    for (i, hd) in ["Description", "Page", "Element", "Position"]
        .iter()
        .enumerate()
    {
        s.text(
            cx0 + 8.0 + cols[i],
            hy + 14.5,
            12.0,
            400,
            c.text.secondary,
            hd,
        );
        if i > 0 {
            s.vline(cx0 + cols[i], hy, z.tree_row, c.border.subtle);
        }
    }
    let msgs = [
        (
            Icon::Error,
            c.semantic.error,
            "Unknown variable 'PLC_PRG.xStrat' in Input configuration > Toggle",
            "AHU1_Supply",
            "btnReset",
            "380, 300",
        ),
        (
            Icon::Warning,
            c.semantic.warning,
            "Text overflows the element at font size 15",
            "AHU1_Supply",
            "lblSupplyTemp",
            "36, 92",
        ),
        (
            Icon::Warning,
            c.semantic.warning,
            "Invisible input overlaps another input element",
            "Overview",
            "invPump2",
            "512, 220",
        ),
        (
            Icon::Info,
            c.semantic.info,
            "12 elements copied for CODESYS (format VisuElems 4.10)",
            "AHU1_Supply",
            "-",
            "-",
        ),
    ];
    let mut ry = hy + z.tree_row;
    let msg_tabs = bottom - 24.0;
    for (i, (icon, col, d, pg, el, pos)) in msgs.iter().enumerate() {
        if ry + z.tree_row > msg_tabs {
            break;
        }
        if i == 0 {
            s.rect(cx0, ry, cwid, z.tree_row, 0.0, c.accent.subtle);
        }
        s.icon(icon.svg(), cx0 + 8.0, ry + 3.0, 14.0, *col);
        s.text(cx0 + 28.0, ry + 14.5, 12.0, 400, c.text.primary, d);
        s.text(
            cx0 + 8.0 + cols[1],
            ry + 14.5,
            12.0,
            400,
            c.text.primary,
            pg,
        );
        s.mono(cx0 + 8.0 + cols[2], ry + 14.5, 11.0, c.text.primary, el);
        s.text(
            cx0 + 8.0 + cols[3],
            ry + 14.5,
            12.0,
            400,
            c.text.primary,
            pos,
        );
        s.hline(cx0, ry + z.tree_row - 1.0, cwid, c.border.subtle);
        ry += z.tree_row;
    }
    s.bottom_tabs(
        t,
        cx0,
        msg_tabs,
        cwid,
        &[("Messages", Icon::Problems), ("Find Results", Icon::Search)],
    );

    // ------------------------------------------------------------ status bar
    s.hline(0.0, bottom, w, c.border.default);
    let sy0 = bottom + 16.0;
    s.text(8.0, sy0, 11.0, 400, c.text.secondary, "Ready");
    s.text(
        80.0,
        sy0,
        11.0,
        400,
        c.text.secondary,
        "3 elements selected · W 520  H 48",
    );
    let mut srx = w - 10.0;
    let xy = "X: 846, Y: 577";
    s.text_end(srx, sy0, 11.0, c.text.secondary, xy);
    srx -= tw(xy, 11.0) + 18.0;
    s.vline(srx, bottom + 5.0, 14.0, c.border.default);
    srx -= 10.0;
    let link = "CODESYS V3.5 SP22 · connected";
    s.text_end(srx, sy0, 11.0, c.text.secondary, link);
    srx -= tw(link, 11.0) + 6.0;
    let _ = write!(
        s.out,
        r#"<circle cx="{}" cy="{}" r="4" fill="{}"/>"#,
        srx - 4.0,
        bottom + 12.0,
        hex(c.semantic.success)
    );
    srx -= 18.0;
    s.vline(srx, bottom + 5.0, 14.0, c.border.default);
    srx -= 10.0;
    s.text_end(srx, sy0, 11.0, c.text.secondary, "2");
    s.icon(
        Icon::Warning.svg(),
        srx - 22.0,
        bottom + 5.0,
        13.0,
        c.semantic.warning,
    );
    s.text_end(srx - 28.0, sy0, 11.0, c.text.secondary, "1");
    s.icon(
        Icon::Error.svg(),
        srx - 50.0,
        bottom + 5.0,
        13.0,
        c.semantic.error,
    );
    s.text_end(srx - 56.0, sy0, 11.0, c.text.secondary, "Last check");

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{}</svg>"#,
        s.out
    ) + "\n"
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design");
    std::fs::create_dir_all(root.join("preview")).expect("dirs");
    for (w, h) in [(1920u32, 1080u32), (1280, 800)] {
        for t in [Theme::light(), Theme::dark()] {
            let name = match t.kind {
                ThemeKind::Dark => "dark",
                ThemeKind::Light => "light",
            };
            let svg = mock(&t, w as f32, h as f32);
            let svg_path = root.join(format!("wireframe-{w}x{h}-{name}.svg"));
            std::fs::write(&svg_path, &svg).expect("write svg");
            let img = rasterize_with_system_fonts(&svg, w, h).expect("mock renders");
            let png = image::RgbaImage::from_raw(w, h, img.pixels).expect("size");
            let png_path = root.join("preview").join(format!("app-{w}x{h}-{name}.png"));
            png.save(&png_path).expect("write png");
            println!("wrote {} and {}", svg_path.display(), png_path.display());
        }
    }
}
