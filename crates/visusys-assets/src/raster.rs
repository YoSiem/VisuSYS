//! SVG rasterisation (resvg / tiny-skia) with a tiny cache.

use std::collections::HashMap;
use std::sync::Arc;

use resvg::{tiny_skia, usvg};

use crate::color::Rgba8;
use crate::icons::{Icon, element_icon};

/// A rasterised image: row-major RGBA8, **straight** (non-premultiplied) alpha,
/// ready for `egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels)`.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}x{})", self.width, self.height)
    }
}

impl RgbaImage {
    /// A fully transparent image.
    pub fn transparent(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Number of pixels with non-zero alpha.
    pub fn coverage(&self) -> usize {
        self.pixels.chunks_exact(4).filter(|p| p[3] != 0).count()
    }

    /// `[width, height]` as `usize`, the shape `egui::ColorImage` expects.
    pub fn size(&self) -> [usize; 2] {
        [self.width as usize, self.height as usize]
    }
}

/// Rasterisation failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterError {
    /// The SVG could not be parsed.
    Parse(String),
    /// Width or height was zero or the pixmap could not be allocated.
    InvalidSize,
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RasterError::Parse(e) => write!(f, "SVG parse error: {e}"),
            RasterError::InvalidSize => f.write_str("invalid raster size"),
        }
    }
}

impl std::error::Error for RasterError {}

fn options(system_fonts: bool) -> usvg::Options<'static> {
    let mut opt = usvg::Options {
        // Never load external or embedded bitmaps: icons are pure vector data.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    if system_fonts {
        opt.font_family = "Segoe UI".to_owned();
        opt.fontdb_mut().load_system_fonts();
    }
    opt
}

/// Rasterises `svg` into a `size_px` x `size_px` square (aspect-preserving, centred).
///
/// Every `currentColor` is replaced by `tint`'s RGB; `tint`'s alpha scales the
/// whole result. Explicit colours in the SVG (logo, banner) are kept.
///
/// For UI chrome, rasterise once with [`Rgba8::WHITE`] and tint on the GPU
/// (`egui::Image::tint`), so hover / disabled / accent states share one texture.
pub fn rasterize(svg: &str, size_px: u32, tint: Rgba8) -> Result<RgbaImage, RasterError> {
    rasterize_to(svg, size_px, size_px, tint)
}

/// Like [`rasterize`] but into an arbitrary `width` x `height` box.
pub fn rasterize_to(
    svg: &str,
    width: u32,
    height: u32,
    tint: Rgba8,
) -> Result<RgbaImage, RasterError> {
    render(svg, width, height, tint, false)
}

/// Like [`rasterize_to`] but with the system font database loaded, for documents
/// that contain `<text>` (the README banner). Slow (font scan); not for icons.
#[doc(hidden)]
pub fn rasterize_with_system_fonts(
    svg: &str,
    width: u32,
    height: u32,
) -> Result<RgbaImage, RasterError> {
    render(svg, width, height, Rgba8::BLACK, true)
}

fn render(
    svg: &str,
    width: u32,
    height: u32,
    tint: Rgba8,
    fonts: bool,
) -> Result<RgbaImage, RasterError> {
    if width == 0 || height == 0 {
        return Err(RasterError::InvalidSize);
    }
    let rgb = format!("#{:02X}{:02X}{:02X}", tint.r, tint.g, tint.b);
    let source = svg.replace("currentColor", &rgb);
    let tree = usvg::Tree::from_str(&source, &options(fonts))
        .map_err(|e| RasterError::Parse(e.to_string()))?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(RasterError::InvalidSize)?;
    let size = tree.size();
    let scale = (width as f32 / size.width()).min(height as f32 / size.height());
    let dx = (width as f32 - size.width() * scale) / 2.0;
    let dy = (height as f32 - size.height() * scale) / 2.0;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy),
        &mut pixmap.as_mut(),
    );

    let mut pixels = pixmap.take_demultiplied();
    if tint.a != 255 {
        let k = u16::from(tint.a);
        for px in pixels.chunks_exact_mut(4) {
            px[3] = ((u16::from(px[3]) * k + 127) / 255) as u8;
        }
    }
    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

/// Cache key: identity of a `'static` SVG string + size + tint.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    ptr: usize,
    len: usize,
    w: u32,
    h: u32,
    tint: Rgba8,
}

/// Memoises rasterised icons. Keys are the `'static` SVG strings this crate hands
/// out, so lookups are pointer-cheap; call [`IconCache::clear`] on DPI changes.
///
/// ```
/// use visusys_assets::{Icon, IconCache, Rgba8};
/// let mut cache = IconCache::new();
/// let a = cache.icon(Icon::Save, 16, Rgba8::WHITE);
/// let b = cache.icon(Icon::Save, 16, Rgba8::WHITE);
/// assert!(std::sync::Arc::ptr_eq(&a, &b));
/// ```
#[derive(Default)]
pub struct IconCache {
    map: HashMap<Key, Arc<RgbaImage>>,
}

impl IconCache {
    /// Empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Rasterised `svg` (a `'static` string from this crate) at `size_px`.
    /// A broken SVG yields a transparent image instead of an error.
    pub fn get(&mut self, svg: &'static str, size_px: u32, tint: Rgba8) -> Arc<RgbaImage> {
        let key = Key {
            ptr: svg.as_ptr() as usize,
            len: svg.len(),
            w: size_px,
            h: size_px,
            tint,
        };
        self.map
            .entry(key)
            .or_insert_with(|| {
                Arc::new(
                    rasterize(svg, size_px, tint)
                        .unwrap_or_else(|_| RgbaImage::transparent(size_px, size_px)),
                )
            })
            .clone()
    }

    /// Rasterised UI icon.
    pub fn icon(&mut self, icon: Icon, size_px: u32, tint: Rgba8) -> Arc<RgbaImage> {
        self.get(icon.svg(), size_px, tint)
    }

    /// Rasterised toolbox icon for a CODESYS element type (see [`element_icon`]).
    pub fn element(
        &mut self,
        type_name: &str,
        variant: Option<&str>,
        size_px: u32,
        tint: Rgba8,
    ) -> Arc<RgbaImage> {
        self.get(element_icon(type_name, variant).svg, size_px, tint)
    }

    /// Number of cached rasters.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// `true` when nothing is cached.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Drops everything (e.g. after a DPI change).
    pub fn clear(&mut self) {
        self.map.clear();
    }
}
