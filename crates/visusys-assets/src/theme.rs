//! Typed design tokens deserialised from `assets/theme/tokens.toml`.
//!
//! ```
//! use visusys_assets::theme::{Theme, ThemeKind};
//! let theme = Theme::default(); // the light, CODESYS-like theme
//! assert_eq!(theme.kind, ThemeKind::Light);
//! let dark = Theme::dark();
//! assert_eq!(dark.size.property_row, 22.0);
//! assert_ne!(dark.color.surface.panel, theme.color.surface.panel);
//! ```

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::color::{Rgba8, contrast_ratio};

/// The embedded token file (`assets/theme/tokens.toml`).
pub const TOKENS_TOML: &str = include_str!("../../../assets/theme/tokens.toml");

/// Which palette a [`Theme`] uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ThemeKind {
    /// Dark (option).
    Dark,
    /// Light (default, CODESYS-like).
    #[default]
    Light,
}

/// A resolved theme: one palette plus the shared scales.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Dark or light.
    pub kind: ThemeKind,
    /// Colours of this theme.
    pub color: Palette,
    /// Spacing scale (4 px base).
    pub space: Space,
    /// Corner radii.
    pub radius: Radius,
    /// Chrome, control and canvas-overlay sizes.
    pub size: Sizes,
    /// Icon sizes.
    pub icon: IconSizes,
    /// Font families (fallback chains).
    pub font: Fonts,
    /// Text styles.
    pub text: TextStyles,
    /// Animation timings.
    pub motion: Motion,
}

impl Default for Theme {
    /// The default theme named by `meta.default_theme` (light).
    fn default() -> Theme {
        let tokens = Tokens::embedded();
        let kind = if tokens.meta.default_theme == "dark" {
            ThemeKind::Dark
        } else {
            ThemeKind::Light
        };
        tokens.theme(kind)
    }
}

impl Theme {
    /// The dark theme (option).
    pub fn dark() -> Theme {
        Tokens::embedded().theme(ThemeKind::Dark)
    }

    /// The light theme (default).
    pub fn light() -> Theme {
        Tokens::embedded().theme(ThemeKind::Light)
    }
}

/// The whole token file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tokens {
    /// File metadata.
    pub meta: Meta,
    /// Spacing scale.
    pub space: Space,
    /// Radii.
    pub radius: Radius,
    /// Sizes.
    pub size: Sizes,
    /// Icon sizes.
    pub icon: IconSizes,
    /// Font families.
    pub font: Fonts,
    /// Text styles.
    pub text: TextStyles,
    /// Motion.
    pub motion: Motion,
    /// Palettes.
    pub themes: Themes,
    /// The contrast contract checked by the tests.
    pub contrast: Vec<ContrastRule>,
    /// Page colours the canvas overlay must remain visible on.
    pub canvas_check: CanvasCheck,
}

/// `[meta]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    /// Product name.
    pub name: String,
    /// Token schema version.
    pub schema: u32,
    /// `"dark"` or `"light"`.
    pub default_theme: String,
}

/// `[space]`: 4 px base scale.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Space {
    pub x0_5: f32,
    pub x1: f32,
    pub x2: f32,
    pub x3: f32,
    pub x4: f32,
    pub x5: f32,
    pub x6: f32,
    pub x8: f32,
    pub x10: f32,
}

/// `[radius]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Radius {
    pub none: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub pill: f32,
}

/// `[size]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Sizes {
    pub menubar: f32,
    pub toolbar: f32,
    pub tool_button: f32,
    pub statusbar: f32,
    pub tab_strip: f32,
    pub panel_header: f32,
    pub splitter: f32,
    pub ruler: f32,
    pub control_compact: f32,
    pub control: f32,
    pub control_large: f32,
    pub property_row: f32,
    pub property_label_min: f32,
    pub property_label_default: f32,
    pub tree_row: f32,
    pub toolbox_tile_w: f32,
    pub toolbox_tile_h: f32,
    pub toolbox_row: f32,
    pub button_min_w: f32,
    pub scrollbar: f32,
    pub handle: f32,
    pub handle_hit: f32,
    pub rotate_zone: f32,
    pub snap_threshold: f32,
    pub selection_stroke: f32,
    pub key_object_stroke: f32,
    pub focus_ring: f32,
}

/// `[icon]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct IconSizes {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
    /// Stroke width on the 24 px design grid.
    pub stroke_px: f32,
}

/// `[font]`: fallback chains, first installed family wins.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fonts {
    /// UI text.
    pub ui: Vec<String>,
    /// Titles / display.
    pub display: Vec<String>,
    /// Variable expressions, values, paths.
    pub mono: Vec<String>,
}

/// One text style.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextStyle {
    /// `"ui"`, `"display"` or `"mono"` (key into [`Fonts`]).
    pub family: String,
    /// Font size in px.
    pub size: f32,
    /// Line height in px.
    pub line_height: f32,
    /// CSS weight (400 regular, 600 semibold).
    pub weight: u16,
}

/// `[text.*]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct TextStyles {
    pub caption: TextStyle,
    pub body: TextStyle,
    pub body_strong: TextStyle,
    pub ui: TextStyle,
    pub subtitle: TextStyle,
    pub title: TextStyle,
    pub display: TextStyle,
    pub mono: TextStyle,
    pub mono_small: TextStyle,
}

/// `[motion]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Motion {
    pub instant_ms: u32,
    pub fast_ms: u32,
    pub normal_ms: u32,
    pub slow_ms: u32,
    pub toast_ms: u32,
    pub toast_action_ms: u32,
    pub tooltip_delay_ms: u32,
    /// CSS-style easing description (ease-out).
    pub easing: String,
}

/// `[themes]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Themes {
    /// Dark palette.
    pub dark: Palette,
    /// Light palette.
    pub light: Palette,
}

/// All colours of one theme.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Palette {
    pub surface: Surfaces,
    pub text: TextColors,
    pub border: Borders,
    pub accent: Accent,
    pub semantic: Semantic,
    /// Property bound to a PLC variable.
    pub binding: Tint,
    /// Property taken from a named CODESYS style entry.
    pub style_token: Tint,
    pub focus: Focus,
    pub canvas: CanvasColors,
    pub shadow: Shadows,
}

/// Neutral surface scale.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Surfaces {
    pub backdrop: Rgba8,
    pub chrome: Rgba8,
    pub panel: Rgba8,
    pub raised: Rgba8,
    pub raised_hover: Rgba8,
    pub raised_active: Rgba8,
    pub overlay: Rgba8,
    pub scrim: Rgba8,
}

/// Text levels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct TextColors {
    pub primary: Rgba8,
    pub secondary: Rgba8,
    pub tertiary: Rgba8,
    pub disabled: Rgba8,
    pub on_accent: Rgba8,
    pub accent: Rgba8,
}

/// Borders and dividers.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Borders {
    pub subtle: Rgba8,
    pub default: Rgba8,
    pub strong: Rgba8,
    pub focus: Rgba8,
}

/// The single accent colour and its variants.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Accent {
    pub base: Rgba8,
    pub hover: Rgba8,
    pub active: Rgba8,
    pub subtle: Rgba8,
    pub subtle_hover: Rgba8,
    pub text: Rgba8,
}

/// Semantic colours.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Semantic {
    pub success: Rgba8,
    pub success_subtle: Rgba8,
    pub warning: Rgba8,
    pub warning_subtle: Rgba8,
    pub error: Rgba8,
    pub error_subtle: Rgba8,
    pub info: Rgba8,
    pub info_subtle: Rgba8,
}

/// A secondary hue used for chips (binding, style token).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Tint {
    pub base: Rgba8,
    pub subtle: Rgba8,
    pub text: Rgba8,
}

/// Focus indicator.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Focus {
    /// Translucent outer glow drawn around `border.focus`.
    pub ring: Rgba8,
}

/// Canvas overlay colours (drawn on top of arbitrary CODESYS page colours).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct CanvasColors {
    pub selection: Rgba8,
    pub hover: Rgba8,
    pub guide: Rgba8,
    pub snap: Rgba8,
    pub snap_text: Rgba8,
    pub halo_light: Rgba8,
    pub halo_dark: Rgba8,
    pub handle_fill: Rgba8,
    pub marquee_fill: Rgba8,
    pub marquee_dash_a: Rgba8,
    pub marquee_dash_b: Rgba8,
    pub grid_minor: Rgba8,
    pub grid_major: Rgba8,
    pub page_shadow: Rgba8,
    pub ruler_bg: Rgba8,
    pub ruler_tick: Rgba8,
    pub ruler_text: Rgba8,
    pub ruler_marker: Rgba8,
}

/// A drop shadow (maps 1:1 to `egui::epaint::Shadow`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Shadow {
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba8,
}

/// Elevation levels.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Shadows {
    pub popover: Shadow,
    pub dialog: Shadow,
    pub toast: Shadow,
}

/// Kind of a contrast rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContrastKind {
    /// Body text: WCAG 1.4.3 AA, >= 4.5:1.
    Text,
    /// Icons, focus indicators, large text: WCAG 1.4.11, >= 3:1.
    Ui,
}

impl ContrastKind {
    /// Minimum ratio.
    pub fn min_ratio(self) -> f64 {
        match self {
            ContrastKind::Text => 4.5,
            ContrastKind::Ui => 3.0,
        }
    }
}

/// One `[[contrast]]` entry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContrastRule {
    /// Foreground token path, e.g. `text.primary`.
    pub fg: String,
    /// Background token path, e.g. `surface.panel`.
    pub bg: String,
    /// What is drawn.
    pub kind: ContrastKind,
    /// Surface a translucent `bg` sits on (default `surface.panel`).
    #[serde(default)]
    pub over: Option<String>,
}

/// `[canvas_check]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasCheck {
    /// Page colours the overlay must stay visible on.
    pub pages: Vec<Rgba8>,
}

/// One evaluated contrast rule.
#[derive(Clone, Debug, PartialEq)]
pub struct ContrastResult {
    /// Theme the rule was evaluated in.
    pub theme: ThemeKind,
    /// The rule.
    pub rule: ContrastRule,
    /// Effective (composited, opaque) foreground.
    pub fg: Rgba8,
    /// Effective (composited, opaque) background.
    pub bg: Rgba8,
    /// WCAG ratio.
    pub ratio: f64,
}

impl ContrastResult {
    /// `ratio >= kind.min_ratio()`.
    pub fn passes(&self) -> bool {
        self.ratio + 1e-9 >= self.rule.kind.min_ratio()
    }
}

static EMBEDDED: OnceLock<Tokens> = OnceLock::new();
static RAW: OnceLock<toml::Table> = OnceLock::new();

impl Tokens {
    /// Parses a token file.
    pub fn from_toml(src: &str) -> Result<Tokens, toml::de::Error> {
        toml::from_str(src)
    }

    /// The embedded token file, parsed once.
    ///
    /// # Panics
    /// Never in a released build: the embedded file is validated by the tests.
    pub fn embedded() -> &'static Tokens {
        EMBEDDED
            .get_or_init(|| Tokens::from_toml(TOKENS_TOML).expect("embedded tokens.toml is valid"))
    }

    /// Palette of a theme.
    pub fn palette(&self, kind: ThemeKind) -> &Palette {
        match kind {
            ThemeKind::Dark => &self.themes.dark,
            ThemeKind::Light => &self.themes.light,
        }
    }

    /// Builds a [`Theme`].
    pub fn theme(&self, kind: ThemeKind) -> Theme {
        Theme {
            kind,
            color: self.palette(kind).clone(),
            space: self.space,
            radius: self.radius,
            size: self.size,
            icon: self.icon,
            font: self.font.clone(),
            text: self.text.clone(),
            motion: self.motion.clone(),
        }
    }

    /// Evaluates the `[[contrast]]` contract of the **embedded** token file for one theme.
    pub fn contrast_report(kind: ThemeKind) -> Vec<ContrastResult> {
        let raw =
            RAW.get_or_init(|| toml::from_str(TOKENS_TOML).expect("embedded tokens.toml is valid"));
        let flat = flatten_palette(raw, kind);
        let get = |path: &str| -> Rgba8 {
            *flat
                .get(path)
                .unwrap_or_else(|| panic!("contrast rule references unknown token {path:?}"))
        };
        Tokens::embedded()
            .contrast
            .iter()
            .map(|rule| {
                let base = get(rule.over.as_deref().unwrap_or("surface.panel"));
                let bg = get(&rule.bg).over(base);
                let fg = get(&rule.fg).over(bg);
                ContrastResult {
                    theme: kind,
                    rule: rule.clone(),
                    fg,
                    bg,
                    ratio: contrast_ratio(fg, bg),
                }
            })
            .collect()
    }
}

/// `"group.key" -> colour` for every colour token of one theme.
fn flatten_palette(raw: &toml::Table, kind: ThemeKind) -> BTreeMap<String, Rgba8> {
    let name = match kind {
        ThemeKind::Dark => "dark",
        ThemeKind::Light => "light",
    };
    let mut out = BTreeMap::new();
    let Some(theme) = raw
        .get("themes")
        .and_then(|t| t.get(name))
        .and_then(|t| t.as_table())
    else {
        return out;
    };
    for (group, table) in theme {
        let Some(table) = table.as_table() else {
            continue;
        };
        for (key, value) in table {
            if let Some(c) = value.as_str().and_then(Rgba8::from_hex) {
                out.insert(format!("{group}.{key}"), c);
            }
        }
    }
    out
}
