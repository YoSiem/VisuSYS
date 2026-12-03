//! Renders review sheets of the whole visual identity to `docs/design/preview/`.
//!
//! ```text
//! cargo run -p visusys-assets --example contact_sheet
//! ```
//!
//! Every icon is rasterised through the production path ([`visusys_assets::rasterize`])
//! at its real pixel size (16/20/24) and additionally shown as a 3x nearest-neighbour
//! zoom of the 16 px raster, so hinting problems are visible. Labels are rendered
//! from an SVG text layer with the system fonts (Segoe UI on Windows).

// Review tooling: drawing helpers take many coordinates by design.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use visusys_assets::app_icon::{self, COMMAND_16_SVG, mark_svg_for};
use visusys_assets::theme::{Theme, ThemeKind, Tokens};
use visusys_assets::{
    Icon, IconSource, Rgba8, RgbaImage, contrast_ratio, element_icons, rasterize, rasterize_to,
    rasterize_with_system_fonts,
};

// ------------------------------------------------------------------ canvas

struct Sheet {
    w: u32,
    h: u32,
    bg: Rgba8,
    /// SVG layer (shapes + text) rendered first.
    svg: String,
    /// Rasters composited on top: (x, y, zoom, image).
    blits: Vec<(i64, i64, u32, RgbaImage)>,
}

impl Sheet {
    fn new(w: u32, h: u32, bg: Rgba8) -> Self {
        Self {
            w,
            h,
            bg,
            svg: String::new(),
            blits: Vec::new(),
        }
    }

    fn text(&mut self, x: f32, y: f32, size: f32, weight: u16, color: Rgba8, s: &str) {
        let _ = write!(
            self.svg,
            r#"<text x="{x}" y="{y}" font-family="Segoe UI, Arial, sans-serif" font-size="{size}" font-weight="{weight}" fill="{}" fill-opacity="{:.3}">{}</text>"#,
            hex(color),
            f32::from(color.a) / 255.0,
            esc(s)
        );
    }

    fn mono(&mut self, x: f32, y: f32, size: f32, color: Rgba8, s: &str) {
        let _ = write!(
            self.svg,
            r#"<text x="{x}" y="{y}" font-family="Cascadia Mono, Consolas, monospace" font-size="{size}" fill="{}">{}</text>"#,
            hex(color),
            esc(s)
        );
    }

    fn rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        fill: Rgba8,
        stroke: Option<Rgba8>,
    ) {
        let _ = write!(
            self.svg,
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="{}" fill-opacity="{:.3}""#,
            hex(fill),
            f32::from(fill.a) / 255.0
        );
        if let Some(s) = stroke {
            let _ = write!(
                self.svg,
                r#" stroke="{}" stroke-opacity="{:.3}" stroke-width="1""#,
                hex(s),
                f32::from(s.a) / 255.0
            );
        }
        self.svg.push_str("/>");
    }

    fn raw(&mut self, s: &str) {
        self.svg.push_str(s);
    }

    fn blit(&mut self, x: i64, y: i64, img: RgbaImage) {
        self.blits.push((x, y, 1, img));
    }

    fn blit_zoom(&mut self, x: i64, y: i64, k: u32, img: RgbaImage) {
        self.blits.push((x, y, k, img));
    }

    fn save(self, path: &Path) {
        let doc = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" fill="{bg}"/>{body}</svg>"#,
            w = self.w,
            h = self.h,
            bg = hex(self.bg),
            body = self.svg
        );
        let base = rasterize_with_system_fonts(&doc, self.w, self.h).expect("sheet svg renders");
        let mut out = image::RgbaImage::from_raw(self.w, self.h, base.pixels).expect("size");
        for (x, y, k, img) in self.blits {
            for sy in 0..img.height * k {
                for sx in 0..img.width * k {
                    let (dx, dy) = (x + i64::from(sx), y + i64::from(sy));
                    if dx < 0 || dy < 0 || dx >= i64::from(self.w) || dy >= i64::from(self.h) {
                        continue;
                    }
                    let i = (((sy / k) * img.width + sx / k) * 4) as usize;
                    let src = Rgba8::rgba(
                        img.pixels[i],
                        img.pixels[i + 1],
                        img.pixels[i + 2],
                        img.pixels[i + 3],
                    );
                    let p = out.get_pixel_mut(dx as u32, dy as u32);
                    let c = src.over(Rgba8::rgba(p[0], p[1], p[2], p[3]));
                    *p = image::Rgba(c.to_array());
                }
            }
        }
        out.save(path).expect("write png");
        println!("wrote {}", path.display());
    }
}

fn hex(c: Rgba8) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn ink_for(bg: Rgba8) -> Rgba8 {
    if contrast_ratio(bg, Rgba8::WHITE) >= contrast_ratio(bg, Rgba8::BLACK) {
        Rgba8::WHITE
    } else {
        Rgba8::BLACK
    }
}

fn out_dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/preview");
    std::fs::create_dir_all(&d).expect("create preview dir");
    d
}

fn theme_name(t: &Theme) -> &'static str {
    match t.kind {
        ThemeKind::Dark => "dark",
        ThemeKind::Light => "light",
    }
}

// ------------------------------------------------------------------ icon grids

struct Item {
    label: String,
    sub: String,
    group: String,
    svg: &'static str,
}

const COLS: u32 = 7;
const CELL_W: u32 = 184;
const CELL_H: u32 = 86;

fn icon_grid(title: &str, subtitle: &str, items: &[Item], t: &Theme, file: &str) {
    let c = &t.color;
    // layout pass (same walk as drawing): cell origins and group headers
    let mut cells = Vec::new();
    let mut heads = Vec::new();
    let (mut x, mut y) = (16u32, 80u32);
    let mut last_group = "";
    let mut col = 0;
    for it in items {
        if it.group != last_group {
            if col != 0 {
                y += CELL_H;
            }
            col = 0;
            x = 16;
            heads.push((y, it.group.to_uppercase()));
            y += 30;
            last_group = &it.group;
        }
        cells.push((x, y));
        col += 1;
        x += CELL_W;
        if col == COLS {
            col = 0;
            x = 16;
            y += CELL_H;
        }
    }
    let w = 32 + COLS * CELL_W;
    let h = y + if col != 0 { CELL_H } else { 0 } + 16;
    let mut s = Sheet::new(w, h, c.surface.backdrop);
    s.text(24.0, 38.0, 20.0, 600, c.text.primary, title);
    s.text(24.0, 64.0, 13.0, 400, c.text.secondary, subtitle);
    for (hy, g) in &heads {
        s.text(24.0, (hy + 20) as f32, 12.0, 600, c.text.accent, g);
    }
    for (it, &(x, y)) in items.iter().zip(&cells) {
        s.rect(
            x as f32 + 4.0,
            y as f32 + 4.0,
            (CELL_W - 8) as f32,
            (CELL_H - 8) as f32,
            6.0,
            c.surface.panel,
            Some(c.border.subtle),
        );
        // zoom well
        s.rect(
            x as f32 + 118.0,
            y as f32 + 10.0,
            54.0,
            54.0,
            4.0,
            c.surface.raised,
            None,
        );
        let ink = c.text.primary;
        for (i, size) in [16u32, 20, 24].into_iter().enumerate() {
            let img = rasterize(it.svg, size, ink).expect("icon renders");
            let ox = [14, 42, 74][i];
            s.blit(i64::from(x + ox), i64::from(y + 22 + (24 - size) / 2), img);
        }
        let img16 = rasterize(it.svg, 16, ink).expect("icon renders");
        s.blit_zoom(i64::from(x + 121), i64::from(y + 13), 3, img16);
        s.text(
            x as f32 + 14.0,
            y as f32 + 64.0,
            11.0,
            600,
            c.text.primary,
            &it.label,
        );
        s.text(
            x as f32 + 14.0,
            y as f32 + 77.0,
            10.0,
            400,
            c.text.tertiary,
            &it.sub,
        );
    }
    s.save(&out_dir().join(format!("{file}-{}.png", theme_name(t))));
}

fn ui_items() -> Vec<Item> {
    Icon::ALL
        .iter()
        .map(|i| Item {
            label: i.label().to_string(),
            sub: match i.source() {
                IconSource::VisuSys => format!("{}  - VisuSYS", i.name()),
                IconSource::Lucide(n) => format!("{}  - lucide:{n}", i.name()),
            },
            group: i.group().to_string(),
            svg: i.svg(),
        })
        .collect()
}

fn element_items() -> Vec<Item> {
    element_icons()
        .iter()
        .map(|e| Item {
            label: e.label.to_string(),
            sub: e.file.to_string(),
            group: e.category.to_string(),
            svg: e.svg,
        })
        .collect()
}

// ------------------------------------------------------------------ confusable pairs

fn confusables(t: &Theme) {
    let ui = |n: &str| {
        Icon::from_name(n)
            .unwrap_or_else(|| panic!("icon {n}"))
            .svg()
    };
    let el = |f: &str| {
        element_icons()
            .iter()
            .find(|e| e.file == f)
            .unwrap_or_else(|| panic!("element {f}"))
            .svg
    };
    let sets: Vec<(&str, Vec<(&str, &'static str)>)> = vec![
        (
            "Align vs distribute vs spacing",
            vec![
                ("align-left", ui("align-left")),
                ("align-center-h", ui("align-center-h")),
                ("distribute-h", ui("distribute-h")),
                ("space-h", ui("space-h")),
                ("align-top", ui("align-top")),
                ("distribute-v", ui("distribute-v")),
                ("space-v", ui("space-v")),
            ],
        ),
        (
            "Z-order family",
            vec![
                ("bring-to-front", ui("bring-to-front")),
                ("bring-forward", ui("bring-forward")),
                ("send-backward", ui("send-backward")),
                ("send-to-back", ui("send-to-back")),
                ("layers", ui("layers")),
            ],
        ),
        (
            "Match size",
            vec![
                ("same-width", ui("same-width")),
                ("same-height", ui("same-height")),
                ("same-size", ui("same-size")),
                ("flip-h", ui("flip-h")),
                ("flip-v", ui("flip-v")),
            ],
        ),
        (
            "Clipboard: plain vs CODESYS hero actions",
            vec![
                ("copy", ui("copy")),
                ("codesys-copy", ui("codesys-copy")),
                ("paste", ui("paste")),
                ("codesys-paste", ui("codesys-paste")),
                ("duplicate", ui("duplicate")),
                ("codesys", ui("codesys")),
            ],
        ),
        (
            "View",
            vec![
                ("zoom-fit", ui("zoom-fit")),
                ("zoom-selection", ui("zoom-selection")),
                ("zoom-100", ui("zoom-100")),
                ("tool-zoom", ui("tool-zoom")),
                ("search", ui("search")),
                ("rulers", ui("rulers")),
                ("guides", ui("guides")),
            ],
        ),
        (
            "Vector shapes",
            vec![
                ("polygon", el("VisuFbElemPolygon-polygon")),
                ("polyline", el("VisuFbElemPolygon-polyline")),
                ("bezier", el("VisuFbElemPolygon-bezier")),
                ("line", el("VisuFbElemLine")),
                ("pie", el("VisuFbElemPie")),
            ],
        ),
        (
            "Dials",
            vec![
                ("meter 90", el("VisuFbElemMeter90")),
                ("meter 180", el("VisuFbElemMeter180")),
                ("meter", el("VisuFbElemMeter360")),
                ("potentiometer", el("VisuFbElemPotentiometer360")),
                ("round slider", el("VisuFbRoundSlider")),
                ("rotary switch", el("VisuFbElemRotarySwitch")),
                ("analog clock", el("VisuFbAnalogClockElement")),
                ("time range", el("VisuFbElemTimeSelector")),
            ],
        ),
        (
            "Switches and lamps",
            vec![
                ("dip", el("VisuFbElemDipSwitch")),
                ("power", el("VisuFbElemPowerSwitch")),
                ("push", el("VisuFbElemPushSwitch")),
                ("push LED", el("VisuFbElemPushSwitchLed")),
                ("rocker", el("VisuFbElemRockerSwitch")),
                ("lamp", el("VisuFbElemLamp")),
            ],
        ),
        (
            "Input fields",
            vec![
                ("text field", el("VisuFbElemTextfield")),
                ("combo int", el("VisuFbComboBoxInteger")),
                ("combo array", el("VisuFbComboBoxArray")),
                ("spin box", el("VisuFbElemSpinControl")),
                ("button", el("VisuFbElemButton")),
                ("scroll bar", el("VisuFbElemScrollbar")),
                ("progress", el("VisuFbProgressBar")),
                ("slider", el("VisuFbElemSlider")),
            ],
        ),
        (
            "Charts",
            vec![
                ("trace", el("VisuFbElemRuntimeTrace")),
                ("trend", el("VisuFbElemTrend")),
                ("xy chart", el("VisuFbElemXYChart")),
                ("histogram", el("VisuFbHistogram")),
                ("bar display", el("VisuFbElemBarDisplayImage")),
                ("donut", el("VisuFbDonutChart")),
            ],
        ),
        (
            "Containers",
            vec![
                ("frame", el("VisuFbFrame")),
                ("group box", el("VisuFbGroupBox")),
                ("tabs", el("VisuFbTabControl")),
                ("table", el("VisuFbElemTable")),
                ("alarm table", el("VisuFbElemAlarmTable")),
                ("image", el("VisuFbElemImage")),
                ("web browser", el("VisuFbWebBrowser")),
                ("group", el("VisuFbGroup")),
            ],
        ),
    ];
    let c = &t.color;
    let row_h = 104u32;
    let w = 1400u32;
    let h = 70 + sets.len() as u32 * row_h;
    let mut s = Sheet::new(w, h, c.surface.backdrop);
    s.text(
        24.0,
        40.0,
        20.0,
        600,
        c.text.primary,
        "Confusable sets - 16 px / 24 px / 16 px zoomed 3x",
    );
    let mut y = 64u32;
    for (title, icons) in &sets {
        s.text(
            24.0,
            (y + 18) as f32,
            12.0,
            600,
            c.text.accent,
            &title.to_uppercase(),
        );
        let mut x = 24u32;
        for (name, svg) in icons {
            s.rect(
                x as f32,
                (y + 26) as f32,
                150.0,
                72.0,
                6.0,
                c.surface.panel,
                Some(c.border.subtle),
            );
            s.blit(
                i64::from(x + 10),
                i64::from(y + 40),
                rasterize(svg, 16, c.text.primary).expect("render"),
            );
            s.blit(
                i64::from(x + 34),
                i64::from(y + 36),
                rasterize(svg, 24, c.text.primary).expect("render"),
            );
            s.blit_zoom(
                i64::from(x + 92),
                i64::from(y + 30),
                3,
                rasterize(svg, 16, c.text.primary).expect("render"),
            );
            s.text(
                x as f32 + 10.0,
                (y + 90) as f32,
                11.0,
                400,
                c.text.secondary,
                name,
            );
            x += 162;
        }
        y += row_h;
    }
    s.save(&out_dir().join(format!("confusables-{}.png", theme_name(t))));
}

// ------------------------------------------------------------------ logo sheet

fn logo_sheet() {
    // Fixed grid: every sample owns its own box, nothing overlaps.
    let w = 1400u32;
    let half = 600u32;
    let mut s = Sheet::new(w, half * 2, Rgba8::from_hex("#7A808A").expect("hex"));
    let hexc = |h: &str| Rgba8::from_hex(h).expect("hex");
    let wordmark_mono = include_str!("../../../assets/logo/visusys-wordmark-mono.svg");
    let halves = [
        ("on dark", hexc("#16181D"), hexc("#E6E9EF"), 0u32),
        ("on light", hexc("#F7F8FA"), hexc("#171B22"), half),
    ];
    for (name, bg, ink, y0) in halves {
        let y = |dy: u32| i64::from(y0 + dy);
        s.rect(0.0, y0 as f32, w as f32, half as f32, 0.0, bg, None);
        // row 1: real sizes (left) + 256 (right)
        s.text(
            24.0,
            (y0 + 30) as f32,
            14.0,
            600,
            ink,
            &format!("Emblem {name}: 16 20 24 32 40 48 64 128 px"),
        );
        let mut x = 24i64;
        for size in [16u32, 20, 24, 32, 40, 48, 64, 128] {
            s.blit(
                x,
                y(44) + i64::from(128 - size),
                rasterize(mark_svg_for(size), size, Rgba8::WHITE).expect("logo"),
            );
            x += i64::from(size) + 16;
        }
        s.text(1112.0, (y0 + 30) as f32, 14.0, 600, ink, "256 px");
        s.blit(
            1112,
            y(44),
            rasterize(mark_svg_for(256), 256, Rgba8::WHITE).expect("logo"),
        );
        // row 2: hinted masters zoomed 4x | command icon on toolbars
        s.text(
            24.0,
            (y0 + 200) as f32,
            12.0,
            600,
            ink,
            "16 / 20 / 24 / 32 px masters, zoomed 4x",
        );
        let mut zx = 24i64;
        for size in [16u32, 20, 24, 32] {
            s.blit_zoom(
                zx,
                y(212),
                4,
                rasterize(mark_svg_for(size), size, Rgba8::WHITE).expect("logo"),
            );
            zx += i64::from(size * 4) + 16;
        }
        s.text(
            520.0,
            (y0 + 200) as f32,
            12.0,
            600,
            ink,
            "Command icon 16 / 32 on a dark and a light toolbar (+ 16 px zoomed 4x)",
        );
        for (i, tb) in ["#2B2D31", "#F0F0F0"].iter().enumerate() {
            let ty = y(212) + i as i64 * 72;
            s.rect(520.0, ty as f32, 260.0, 64.0, 0.0, hexc(tb), None);
            s.blit(
                532,
                ty + 24,
                rasterize(COMMAND_16_SVG, 16, Rgba8::WHITE).expect("cmd"),
            );
            s.blit(
                560,
                ty + 16,
                rasterize(mark_svg_for(32), 32, Rgba8::WHITE).expect("cmd"),
            );
            s.blit_zoom(
                704,
                ty,
                4,
                rasterize(COMMAND_16_SVG, 16, Rgba8::WHITE).expect("cmd"),
            );
        }
        // row 3: wordmarks at banner-ish and UI sizes + mono
        s.text(
            24.0,
            (y0 + 376) as f32,
            12.0,
            600,
            ink,
            "Wordmark 96 / 48 / 24 px high, mono wordmark, mono mark 16 / 24 / 48",
        );
        let wm = if y0 == 0 {
            app_icon::WORDMARK_DARK_SVG
        } else {
            app_icon::WORDMARK_SVG
        };
        s.blit(
            24,
            y(392),
            rasterize_to(wm, 350, 96, Rgba8::WHITE).expect("wordmark"),
        );
        s.blit(
            400,
            y(392),
            rasterize_to(wm, 175, 48, Rgba8::WHITE).expect("wordmark"),
        );
        s.blit(
            400,
            y(456),
            rasterize_to(wm, 88, 24, Rgba8::WHITE).expect("wordmark"),
        );
        s.blit(
            600,
            y(392),
            rasterize_to(wordmark_mono, 175, 48, ink).expect("mono wordmark"),
        );
        let mut mx = 820i64;
        for size in [16u32, 24, 48] {
            s.blit(
                mx,
                y(392),
                rasterize(app_icon::MARK_MONO_SVG, size, ink).expect("mono"),
            );
            mx += i64::from(size) + 16;
        }
    }
    s.save(&out_dir().join("logo.png"));
}

// ------------------------------------------------------------------ theme sheet

fn theme_sheet(t: &Theme) {
    let c = &t.color;
    let groups: Vec<(&str, Vec<(&str, Rgba8)>)> = vec![
        (
            "surface",
            vec![
                ("backdrop", c.surface.backdrop),
                ("chrome", c.surface.chrome),
                ("panel", c.surface.panel),
                ("raised", c.surface.raised),
                ("raised_hover", c.surface.raised_hover),
                ("raised_active", c.surface.raised_active),
                ("overlay", c.surface.overlay),
                ("scrim", c.surface.scrim),
            ],
        ),
        (
            "text",
            vec![
                ("primary", c.text.primary),
                ("secondary", c.text.secondary),
                ("tertiary", c.text.tertiary),
                ("disabled", c.text.disabled),
                ("on_accent", c.text.on_accent),
                ("accent", c.text.accent),
            ],
        ),
        (
            "border",
            vec![
                ("subtle", c.border.subtle),
                ("default", c.border.default),
                ("strong", c.border.strong),
                ("focus", c.border.focus),
                ("focus.ring", c.focus.ring),
            ],
        ),
        (
            "accent",
            vec![
                ("base", c.accent.base),
                ("hover", c.accent.hover),
                ("active", c.accent.active),
                ("subtle", c.accent.subtle),
                ("subtle_hover", c.accent.subtle_hover),
                ("text", c.accent.text),
            ],
        ),
        (
            "semantic",
            vec![
                ("success", c.semantic.success),
                ("warning", c.semantic.warning),
                ("error", c.semantic.error),
                ("info", c.semantic.info),
                ("success_subtle", c.semantic.success_subtle),
                ("warning_subtle", c.semantic.warning_subtle),
                ("error_subtle", c.semantic.error_subtle),
                ("info_subtle", c.semantic.info_subtle),
            ],
        ),
        (
            "binding / style token",
            vec![
                ("binding.base", c.binding.base),
                ("binding.subtle", c.binding.subtle),
                ("binding.text", c.binding.text),
                ("style.base", c.style_token.base),
                ("style.subtle", c.style_token.subtle),
                ("style.text", c.style_token.text),
            ],
        ),
        (
            "canvas",
            vec![
                ("selection", c.canvas.selection),
                ("hover", c.canvas.hover),
                ("guide", c.canvas.guide),
                ("snap", c.canvas.snap),
                ("marquee_fill", c.canvas.marquee_fill),
                ("grid_minor", c.canvas.grid_minor),
                ("grid_major", c.canvas.grid_major),
                ("ruler_bg", c.canvas.ruler_bg),
            ],
        ),
    ];
    let w = 1400u32;
    let report = Tokens::contrast_report(t.kind);
    let h = 120
        + groups.len() as u32 * 86
        + 40
        + report.len().div_ceil(3) as u32 * 30
        + 60
        + 9 * 30
        + 60
        + 190;
    let mut s = Sheet::new(w, h, c.surface.panel);
    s.text(
        24.0,
        40.0,
        20.0,
        600,
        c.text.primary,
        &format!("VisuSYS tokens - {} theme", theme_name(t)),
    );
    s.text(24.0, 64.0, 13.0, 400, c.text.secondary, "Translucent swatches are composited over surface.panel. Numbers are WCAG ratios against surface.panel.");
    let mut y = 88.0;
    for (g, sw) in &groups {
        s.text(24.0, y + 12.0, 12.0, 600, c.text.accent, &g.to_uppercase());
        let mut x = 24.0;
        for (name, col) in sw {
            let eff = col.over(c.surface.panel);
            s.rect(x, y + 20.0, 160.0, 56.0, 6.0, eff, Some(c.border.default));
            let ink = ink_for(eff);
            s.text(x + 8.0, y + 40.0, 12.0, 600, ink, name);
            s.mono(x + 8.0, y + 58.0, 11.0, ink, &col.to_hex());
            s.mono(
                x + 8.0,
                y + 71.0,
                10.0,
                ink,
                &format!("{:.2}:1", contrast_ratio(eff, c.surface.panel)),
            );
            x += 168.0;
        }
        y += 86.0;
    }
    // contrast contract
    y += 20.0;
    s.text(
        24.0,
        y,
        14.0,
        600,
        c.text.primary,
        "Contrast contract (fg on bg, ratio, minimum)",
    );
    y += 12.0;
    for (i, r) in report.iter().enumerate() {
        let (col, row) = (i % 3, i / 3);
        let x = 24.0 + col as f32 * 456.0;
        let yy = y + row as f32 * 30.0;
        s.rect(x, yy, 448.0, 26.0, 4.0, r.bg, None);
        s.text(
            x + 8.0,
            yy + 17.0,
            12.0,
            400,
            r.fg,
            &format!("{} on {}", r.rule.fg, r.rule.bg),
        );
        s.mono(
            x + 330.0,
            yy + 17.0,
            11.0,
            r.fg,
            &format!("{:5.2} {}", r.ratio, if r.passes() { "ok" } else { "FAIL" }),
        );
    }
    y += report.len().div_ceil(3) as f32 * 30.0 + 40.0;
    // type scale
    s.text(24.0, y, 14.0, 600, c.text.primary, "Type scale");
    y += 14.0;
    let ts = &t.text;
    for (name, st) in [
        ("display", &ts.display),
        ("title", &ts.title),
        ("subtitle", &ts.subtitle),
        ("ui", &ts.ui),
        ("body", &ts.body),
        ("body_strong", &ts.body_strong),
        ("caption", &ts.caption),
        ("mono", &ts.mono),
        ("mono_small", &ts.mono_small),
    ] {
        let fam = if st.family == "mono" {
            "Cascadia Mono, Consolas, monospace"
        } else {
            "Segoe UI Variable Text, Segoe UI, sans-serif"
        };
        let label = format!("{name} {}/{} {}", st.size, st.line_height, st.weight);
        s.mono(24.0, y + st.size, 11.0, c.text.tertiary, &label);
        let sample = if st.family == "mono" {
            "PLC_PRG.fbPump.xRunning AND NOT GVL.xAlarm"
        } else {
            "Fill colour - Bound to GVL.rSetpoint - 12 elements"
        };
        let _ = write!(
            s.svg,
            r#"<text x="260" y="{}" font-family="{fam}" font-size="{}" font-weight="{}" fill="{}">{}</text>"#,
            y + st.size,
            st.size,
            st.weight,
            hex(c.text.primary),
            esc(sample)
        );
        y += st.line_height.max(24.0) + 6.0;
    }
    // canvas overlay on test pages
    y += 20.0;
    s.text(24.0, y, 14.0, 600, c.text.primary, "Canvas overlay two-tone technique on arbitrary page colours (selection + handles, smart guide, marquee, user guide)");
    y += 12.0;
    let pages = &Tokens::embedded().canvas_check.pages;
    let mut x = 24.0f32;
    let cv = &c.canvas;
    for p in pages {
        let (px, py) = (x, y);
        s.rect(px, py, 70.0, 150.0, 0.0, *p, None);
        // selection rect: dark halo 5, light halo 3, core 1
        let sel = format!(
            r#"<rect x="{}" y="{}" width="46" height="34" fill="none""#,
            px + 12.0,
            py + 14.0
        );
        s.raw(&format!(
            r#"{sel} stroke="{}" stroke-opacity="{:.3}" stroke-width="5"/>"#,
            hex(cv.halo_dark),
            f32::from(cv.halo_dark.a) / 255.0
        ));
        s.raw(&format!(
            r#"{sel} stroke="{}" stroke-opacity="{:.3}" stroke-width="3"/>"#,
            hex(cv.halo_light),
            f32::from(cv.halo_light.a) / 255.0
        ));
        s.raw(&format!(
            r#"{sel} stroke="{}" stroke-width="1"/>"#,
            hex(cv.selection)
        ));
        for (hx, hy) in [
            (12.0, 14.0),
            (58.0, 14.0),
            (12.0, 48.0),
            (58.0, 48.0),
            (35.0, 14.0),
            (35.0, 48.0),
        ] {
            s.raw(&format!(r#"<rect x="{}" y="{}" width="7" height="7" fill="{}" stroke="{}" stroke-width="1"/>"#, px + hx - 3.5, py + hy - 3.5, hex(cv.handle_fill), hex(cv.selection)));
        }
        // smart guide
        let line = format!(r#"<path d="M{} {}h62" fill="none""#, px + 4.0, py + 70.0);
        s.raw(&format!(
            r#"{line} stroke="{}" stroke-opacity="{:.3}" stroke-width="5"/>"#,
            hex(cv.halo_dark),
            f32::from(cv.halo_dark.a) / 255.0
        ));
        s.raw(&format!(
            r#"{line} stroke="{}" stroke-opacity="{:.3}" stroke-width="3"/>"#,
            hex(cv.halo_light),
            f32::from(cv.halo_light.a) / 255.0
        ));
        s.raw(&format!(
            r#"{line} stroke="{}" stroke-width="1"/>"#,
            hex(cv.snap)
        ));
        // marquee (marching ants)
        let mq = format!(
            r#"<rect x="{}" y="{}" width="50" height="26""#,
            px + 10.0,
            py + 84.0
        );
        s.raw(&format!(
            r#"{mq} fill="{}" fill-opacity="{:.3}" stroke="{}" stroke-width="1"/>"#,
            hex(cv.marquee_fill),
            f32::from(cv.marquee_fill.a) / 255.0,
            hex(cv.marquee_dash_a)
        ));
        s.raw(&format!(r#"{mq} fill="none" stroke="{}" stroke-opacity="{:.3}" stroke-width="1" stroke-dasharray="4 4"/>"#, hex(cv.marquee_dash_b), f32::from(cv.marquee_dash_b.a) / 255.0));
        // user guide
        let g = format!(r#"<path d="M{} {}h62" fill="none""#, px + 4.0, py + 126.0);
        s.raw(&format!(
            r#"{g} stroke="{}" stroke-opacity="{:.3}" stroke-width="5"/>"#,
            hex(cv.halo_dark),
            f32::from(cv.halo_dark.a) / 255.0
        ));
        s.raw(&format!(
            r#"{g} stroke="{}" stroke-opacity="{:.3}" stroke-width="3"/>"#,
            hex(cv.halo_light),
            f32::from(cv.halo_light.a) / 255.0
        ));
        s.raw(&format!(
            r#"{g} stroke="{}" stroke-width="1"/>"#,
            hex(cv.guide)
        ));
        s.mono(px + 2.0, py + 146.0, 9.0, ink_for(*p), &p.to_hex());
        x += 74.0;
    }
    s.save(&out_dir().join(format!("theme-{}.png", theme_name(t))));
}

fn main() {
    let ui = ui_items();
    let el = element_items();
    let custom = Icon::ALL
        .iter()
        .filter(|i| i.source() == IconSource::VisuSys)
        .count();
    for t in [Theme::dark(), Theme::light()] {
        icon_grid(
            "VisuSYS UI icons",
            &format!(
                "{} icons ({} VisuSYS originals, {} from Lucide via lucide-static-svg). Each cell: 16 / 20 / 24 px, 16 px zoomed 3x.",
                ui.len(),
                custom,
                ui.len() - custom
            ),
            &ui,
            &t,
            "ui-icons",
        );
        icon_grid(
            "VisuSYS toolbox element icons",
            &format!(
                "{} icons in CODESYS toolbox order. Each cell: 16 / 20 / 24 px, 16 px zoomed 3x. Second line: file / CODESYS type name.",
                el.len()
            ),
            &el,
            &t,
            "element-icons",
        );
        confusables(&t);
        theme_sheet(&t);
    }
    logo_sheet();
}
