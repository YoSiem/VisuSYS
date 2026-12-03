//! Design tokens (`visusys-assets`) → egui style, fonts and a colour palette.
//!
//! This module is the only place that turns token colours into
//! [`Color32`]; every widget reads colours from [`Pal`] (`state.pal()`), so
//! no ad-hoc colours appear in the UI code.

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, Style,
    TextStyle, Visuals,
};
use serde::{Deserialize, Serialize};
use visusys_assets::Rgba8;
use visusys_assets::theme::{Theme, ThemeKind};

/// Theme preference (View > Theme).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePref {
    /// Light (the default, CODESYS-like).
    #[default]
    Light,
    /// Dark.
    Dark,
    /// Follow the Windows app theme.
    System,
}

/// Converts a token colour.
pub fn c32(c: Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Token colours as egui colours (flattened for convenient access).
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct Pal {
    pub dark: bool,
    pub backdrop: Color32,
    pub chrome: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub raised_hover: Color32,
    pub raised_active: Color32,
    pub overlay: Color32,
    pub scrim: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub text_disabled: Color32,
    pub text_on_accent: Color32,
    pub text_accent: Color32,
    pub border_subtle: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub border_focus: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_active: Color32,
    pub accent_subtle: Color32,
    pub accent_subtle_hover: Color32,
    pub success: Color32,
    pub success_subtle: Color32,
    pub warning: Color32,
    pub warning_subtle: Color32,
    pub error: Color32,
    pub error_subtle: Color32,
    pub info: Color32,
    pub info_subtle: Color32,
    pub binding: Color32,
    pub binding_subtle: Color32,
    pub binding_text: Color32,
    pub style_token: Color32,
    pub style_token_subtle: Color32,
    pub style_token_text: Color32,
    pub focus_ring: Color32,
    // canvas overlay
    pub sel: Color32,
    pub hover: Color32,
    pub guide: Color32,
    pub snap: Color32,
    pub snap_text: Color32,
    pub halo_light: Color32,
    pub halo_dark: Color32,
    pub handle_fill: Color32,
    pub marquee_fill: Color32,
    pub dash_a: Color32,
    pub dash_b: Color32,
    pub grid_minor: Color32,
    pub grid_major: Color32,
    pub page_shadow: Color32,
    pub ruler_bg: Color32,
    pub ruler_tick: Color32,
    pub ruler_text: Color32,
    pub ruler_marker: Color32,
    pub shadow_popover: Shadow,
    pub shadow_dialog: Shadow,
    pub shadow_toast: Shadow,
}

fn shadow(s: &visusys_assets::theme::Shadow) -> Shadow {
    Shadow {
        offset: [0, s.offset_y.round() as i8],
        blur: s.blur.round().clamp(0.0, 255.0) as u8,
        spread: s.spread.round().clamp(0.0, 255.0) as u8,
        color: c32(s.color),
    }
}

impl Pal {
    /// The palette of a theme.
    pub fn of(t: &Theme) -> Pal {
        let c = &t.color;
        Pal {
            dark: t.kind == ThemeKind::Dark,
            backdrop: c32(c.surface.backdrop),
            chrome: c32(c.surface.chrome),
            panel: c32(c.surface.panel),
            raised: c32(c.surface.raised),
            raised_hover: c32(c.surface.raised_hover),
            raised_active: c32(c.surface.raised_active),
            overlay: c32(c.surface.overlay),
            scrim: c32(c.surface.scrim),
            text: c32(c.text.primary),
            text2: c32(c.text.secondary),
            text3: c32(c.text.tertiary),
            text_disabled: c32(c.text.disabled),
            text_on_accent: c32(c.text.on_accent),
            text_accent: c32(c.text.accent),
            border_subtle: c32(c.border.subtle),
            border: c32(c.border.default),
            border_strong: c32(c.border.strong),
            border_focus: c32(c.border.focus),
            accent: c32(c.accent.base),
            accent_hover: c32(c.accent.hover),
            accent_active: c32(c.accent.active),
            accent_subtle: c32(c.accent.subtle),
            accent_subtle_hover: c32(c.accent.subtle_hover),
            success: c32(c.semantic.success),
            success_subtle: c32(c.semantic.success_subtle),
            warning: c32(c.semantic.warning),
            warning_subtle: c32(c.semantic.warning_subtle),
            error: c32(c.semantic.error),
            error_subtle: c32(c.semantic.error_subtle),
            info: c32(c.semantic.info),
            info_subtle: c32(c.semantic.info_subtle),
            binding: c32(c.binding.base),
            binding_subtle: c32(c.binding.subtle),
            binding_text: c32(c.binding.text),
            style_token: c32(c.style_token.base),
            style_token_subtle: c32(c.style_token.subtle),
            style_token_text: c32(c.style_token.text),
            focus_ring: c32(c.focus.ring),
            sel: c32(c.canvas.selection),
            hover: c32(c.canvas.hover),
            guide: c32(c.canvas.guide),
            snap: c32(c.canvas.snap),
            snap_text: c32(c.canvas.snap_text),
            halo_light: c32(c.canvas.halo_light),
            halo_dark: c32(c.canvas.halo_dark),
            handle_fill: c32(c.canvas.handle_fill),
            marquee_fill: c32(c.canvas.marquee_fill),
            dash_a: c32(c.canvas.marquee_dash_a),
            dash_b: c32(c.canvas.marquee_dash_b),
            grid_minor: c32(c.canvas.grid_minor),
            grid_major: c32(c.canvas.grid_major),
            page_shadow: c32(c.canvas.page_shadow),
            ruler_bg: c32(c.canvas.ruler_bg),
            ruler_tick: c32(c.canvas.ruler_tick),
            ruler_text: c32(c.canvas.ruler_text),
            ruler_marker: c32(c.canvas.ruler_marker),
            shadow_popover: shadow(&c.shadow.popover),
            shadow_dialog: shadow(&c.shadow.dialog),
            shadow_toast: shadow(&c.shadow.toast),
        }
    }
}

/// Names of the extra font families.
pub const SEMIBOLD: &str = "semibold";

/// Font id of the UI font at `size` px, regular.
pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Font id of the UI font at `size` px, semibold (600).
pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Monospace font (expressions, values, ids).
pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Which system fonts were found (for the log / About dialog).
#[derive(Clone, Debug, Default)]
pub struct FontReport {
    /// UI regular face file.
    pub ui: Option<String>,
    /// UI semibold face file.
    pub ui_semibold: Option<String>,
    /// Monospace face file.
    pub mono: Option<String>,
}

fn fonts_dir() -> std::path::PathBuf {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::path::Path::new(&windir).join("Fonts")
}

fn load_first(names: &[&str]) -> Option<(String, Vec<u8>)> {
    let dir = fonts_dir();
    for n in names {
        if let Ok(b) = std::fs::read(dir.join(n)) {
            return Some(((*n).to_string(), b));
        }
    }
    None
}

/// Installs Segoe UI (regular + semibold) and a monospace face (Cascadia
/// Mono → Consolas) from the Windows font directory; falls back to egui's
/// embedded fonts when a face is missing.
pub fn install_fonts(ctx: &egui::Context) -> FontReport {
    let mut defs = FontDefinitions::default();
    let mut report = FontReport::default();
    let add_front = |defs: &mut FontDefinitions, key: &str, data: Vec<u8>, fam: FontFamily| {
        defs.font_data
            .insert(key.to_string(), Arc::new(FontData::from_owned(data)));
        defs.families
            .entry(fam)
            .or_default()
            .insert(0, key.to_string());
    };
    if let Some((n, b)) = load_first(&["segoeui.ttf"]) {
        report.ui = Some(n);
        add_front(&mut defs, "segoe-ui", b, FontFamily::Proportional);
    }
    if let Some((n, b)) = load_first(&["CascadiaMono.ttf", "consola.ttf"]) {
        report.mono = Some(n);
        add_front(&mut defs, "mono", b, FontFamily::Monospace);
    }
    // semibold family: Segoe UI Semibold, then the regular faces as fallback
    let mut semi: Vec<String> = Vec::new();
    if let Some((n, b)) = load_first(&["seguisb.ttf", "segoeuib.ttf"]) {
        report.ui_semibold = Some(n);
        defs.font_data.insert(
            "segoe-ui-semibold".into(),
            Arc::new(FontData::from_owned(b)),
        );
        semi.push("segoe-ui-semibold".into());
    }
    if let Some(p) = defs.families.get(&FontFamily::Proportional) {
        semi.extend(p.iter().cloned());
    }
    defs.families
        .insert(FontFamily::Name(SEMIBOLD.into()), semi);
    ctx.set_fonts(defs);
    report
}

/// Options > UI density "Comfortable": roomier spacing in panels, menus
/// and dialogs (the canvas and the fixed 24 px chrome rows are unchanged).
pub fn apply_density(ctx: &egui::Context, comfortable: bool) {
    if !comfortable {
        return;
    }
    ctx.global_style_mut(|st| {
        let s = &mut st.spacing;
        s.item_spacing = egui::vec2(s.item_spacing.x + 2.0, s.item_spacing.y + 3.0);
        s.button_padding = egui::vec2(s.button_padding.x + 3.0, s.button_padding.y + 2.0);
        s.interact_size.y += 4.0;
        s.menu_margin = egui::Margin::same(8);
        s.window_margin = egui::Margin::same(14);
    });
}

/// Applies the theme to egui (visuals, spacing, text styles).
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    let p = Pal::of(theme);
    let mut style = Style::default();
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let r_sm = CornerRadius::same(theme.radius.sm as u8);
    let r_lg = CornerRadius::same(theme.radius.lg as u8);
    v.panel_fill = p.panel;
    v.window_fill = p.overlay;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = r_lg;
    v.window_shadow = p.shadow_dialog;
    v.popup_shadow = p.shadow_popover;
    v.menu_corner_radius = r_lg;
    v.extreme_bg_color = p.raised;
    v.text_edit_bg_color = Some(p.raised);
    v.faint_bg_color = p.chrome;
    v.code_bg_color = p.chrome;
    v.hyperlink_color = p.text_accent;
    v.error_fg_color = p.error;
    v.warn_fg_color = p.warning;
    v.override_text_color = None;
    v.selection.bg_fill = if p.dark {
        p.accent.gamma_multiply(0.45)
    } else {
        p.accent_subtle_hover
    };
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.text_cursor.stroke = Stroke::new(1.0, p.text);
    v.striped = false;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.collapsing_header_frame = false;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r_sm;
    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = r_sm;
    w.hovered.bg_fill = p.raised_hover;
    w.hovered.weak_bg_fill = p.raised_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.corner_radius = r_sm;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.raised_active;
    w.active.weak_bg_fill = p.raised_active;
    w.active.bg_stroke = Stroke::new(1.0, p.border_focus);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.active.corner_radius = r_sm;
    w.active.expansion = 0.0;
    w.open.bg_fill = p.raised_active;
    w.open.weak_bg_fill = p.raised_active;
    w.open.bg_stroke = Stroke::new(1.0, p.border_focus);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = r_sm;
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(theme.space.x1, theme.space.x1);
    s.button_padding = egui::vec2(theme.space.x2 - 2.0, 2.0);
    s.interact_size = egui::vec2(24.0, theme.size.control_compact);
    s.icon_width = 13.0;
    s.icon_width_inner = 7.0;
    s.icon_spacing = theme.space.x1 + 2.0;
    s.menu_margin = Margin::same(4);
    s.window_margin = Margin::same(theme.space.x4 as i8);
    s.indent = 14.0;
    s.combo_height = 300.0;
    s.text_edit_width = 160.0;
    s.scroll = egui::style::ScrollStyle {
        bar_width: theme.size.scrollbar,
        floating: true,
        floating_width: 4.0,
        floating_allocated_width: 0.0,
        ..egui::style::ScrollStyle::thin()
    };
    s.tooltip_width = 360.0;

    let t = &theme.text;
    style.text_styles = [
        (TextStyle::Small, ui_font(t.caption.size)),
        (TextStyle::Body, ui_font(t.body.size)),
        (TextStyle::Button, ui_font(t.body.size)),
        (TextStyle::Monospace, mono_font(t.mono.size)),
        (TextStyle::Heading, strong_font(t.subtitle.size)),
    ]
    .into();
    style.interaction.tooltip_delay = theme.motion.tooltip_delay_ms as f32 / 1000.0;
    style.interaction.show_tooltips_only_when_still = false;
    style.animation_time = theme.motion.fast_ms as f32 / 1000.0;
    style.url_in_tooltip = false;
    // the same style for both egui themes: VisuSYS decides light/dark itself
    let style = Arc::new(style);
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
}

/// Resolves a preference to a concrete theme (`System` asks Windows).
pub fn resolve(pref: ThemePref, system_dark: Option<bool>) -> Theme {
    match pref {
        ThemePref::Light => Theme::light(),
        ThemePref::Dark => Theme::dark(),
        ThemePref::System => {
            if system_dark.unwrap_or(false) {
                Theme::dark()
            } else {
                Theme::light()
            }
        }
    }
}
