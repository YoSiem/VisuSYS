//! Application icon, command icon and logo bytes.
//!
//! The `.ico` / `.png` files are produced by
//! `cargo run -p visusys-assets --example make_icons` from the SVG masters in
//! `assets/logo/` and are committed, so consumers (eframe `IconData`, `winresource`,
//! the installer) never need to rasterise at build time.

/// `assets/visusys.ico`: 16/20/24/32/40/48/64/256 px application icon.
pub const APP_ICO: &[u8] = include_bytes!("../../../assets/visusys.ico");

/// `assets/visusys-command.ico`: 16/32 px icon for the CODESYS toolbar command.
pub const COMMAND_ICO: &[u8] = include_bytes!("../../../assets/visusys-command.ico");

/// `assets/logo/visusys-256.png`: 256 px app icon (e.g. eframe window icon).
pub const APP_PNG_256: &[u8] = include_bytes!("../../../assets/logo/visusys-256.png");

/// Master mark (256 px grid, full colour).
pub const MARK_SVG: &str = include_str!("../../../assets/logo/visusys-mark.svg");

/// Pixel-hinted mark for 29-40 px.
pub const MARK_32_SVG: &str = include_str!("../../../assets/logo/visusys-mark-32.svg");

/// Pixel-hinted mark for 21-28 px.
pub const MARK_24_SVG: &str = include_str!("../../../assets/logo/visusys-mark-24.svg");

/// Pixel-hinted mark for 17-20 px.
pub const MARK_20_SVG: &str = include_str!("../../../assets/logo/visusys-mark-20.svg");

/// Pixel-hinted mark for 16 px and below.
pub const MARK_16_SVG: &str = include_str!("../../../assets/logo/visusys-mark-16.svg");

/// Toolbar variant at 16 px (inset tile with a dark rim for light toolbars).
pub const COMMAND_16_SVG: &str = include_str!("../../../assets/logo/visusys-command-16.svg");

/// Single-colour mark (24 px grid, `currentColor`), also [`crate::Icon::About`].
pub const MARK_MONO_SVG: &str = include_str!("../../../assets/logo/visusys-mark-mono.svg");

/// Wordmark for light backgrounds.
pub const WORDMARK_SVG: &str = include_str!("../../../assets/logo/visusys-wordmark.svg");

/// Wordmark for dark backgrounds.
pub const WORDMARK_DARK_SVG: &str = include_str!("../../../assets/logo/visusys-wordmark-dark.svg");

/// The best mark master for a target pixel size (hinted masters below 48 px).
pub fn mark_svg_for(size_px: u32) -> &'static str {
    match size_px {
        0..=16 => MARK_16_SVG,
        17..=20 => MARK_20_SVG,
        21..=28 => MARK_24_SVG,
        29..=40 => MARK_32_SVG,
        _ => MARK_SVG,
    }
}

/// Every logo SVG with its file name (for tests and contact sheets).
pub const LOGO_SVGS: &[(&str, &str)] = &[
    ("visusys-mark.svg", MARK_SVG),
    ("visusys-mark-32.svg", MARK_32_SVG),
    ("visusys-mark-24.svg", MARK_24_SVG),
    ("visusys-mark-20.svg", MARK_20_SVG),
    ("visusys-mark-16.svg", MARK_16_SVG),
    ("visusys-command-16.svg", COMMAND_16_SVG),
    ("visusys-mark-mono.svg", MARK_MONO_SVG),
    ("visusys-wordmark.svg", WORDMARK_SVG),
    ("visusys-wordmark-dark.svg", WORDMARK_DARK_SVG),
];
