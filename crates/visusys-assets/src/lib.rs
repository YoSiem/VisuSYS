//! VisuSYS visual identity as a pure-Rust data crate (no GUI dependency).
//!
//! * [`Icon`] / [`icon_svg`] - the UI icon set (24 px grid, single colour
//!   `currentColor`). Generated from `assets/icons/ui.toml`; generic glyphs come
//!   from the [Lucide](https://lucide.dev) data crate `lucide-static-svg` (ISC),
//!   editor-specific glyphs are VisuSYS originals (MIT).
//! * [`element_icon_svg`] / [`element_icon`] - one toolbox icon per CODESYS
//!   visualization element type (+ variant), with `html5` / `unknown` fallbacks.
//! * [`rasterize`] / [`IconCache`] - SVG -> straight-alpha RGBA8 via resvg.
//! * [`theme::Theme`] - typed design tokens from `assets/theme/tokens.toml`
//!   (`Theme::dark()`, `Theme::light()`).
//! * [`app_icon`] - the application / command icons and logo bytes.
//!
//! ```
//! use visusys_assets::{icon_svg, rasterize, Icon, Rgba8};
//! let img = rasterize(icon_svg(Icon::CodesysCopy), 20, Rgba8::WHITE).unwrap();
//! assert_eq!((img.width, img.height), (20, 20));
//! let theme = visusys_assets::theme::Theme::dark();
//! assert_eq!(theme.color.accent.base.to_hex(), "#2766E8");
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod app_icon;
mod color;
mod icons;
mod raster;
pub mod theme;

pub use color::{Rgba8, contrast_ratio, relative_luminance};
pub use icons::{
    ElementIcon, Icon, IconSource, element_icon, element_icon_svg, element_icons,
    element_type_aliases, icon_svg,
};
#[doc(hidden)]
pub use raster::rasterize_with_system_fonts;
pub use raster::{IconCache, RasterError, RgbaImage, rasterize, rasterize_to};
