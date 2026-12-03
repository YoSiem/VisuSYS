//! Image sources for [`ImageOp`](crate::scene::ImageOp)s.
//!
//! The renderer asks an [`ImageProvider`] for the pixels of an image; the
//! app supplies image-pool contents, the default [`StyleImageProvider`]
//! decodes style image files (PNG/BMP/JPEG/ICO with `image`, SVG with
//! `resvg`). When no pixels are available the image is not drawn, which is
//! what the CODESYS editor shows for an image element whose image is
//! missing (B6: the default image element without an id draws nothing).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::scene::ImageSource;

/// Straight (non-premultiplied) RGBA8 pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// `width * height * 4` bytes, rows top-down.
    pub pixels: Vec<u8>,
}

/// Supplies image pixels.
pub trait ImageProvider: Send + Sync {
    /// Pixels for `source`. `size_hint` is the device-pixel size the image
    /// will be drawn at (vector images should be rasterised at that size).
    fn image(&self, source: &ImageSource, size_hint: (u32, u32)) -> Option<Arc<RgbaImage>>;
}

/// No images at all.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoImages;

impl ImageProvider for NoImages {
    fn image(&self, _: &ImageSource, _: (u32, u32)) -> Option<Arc<RgbaImage>> {
        None
    }
}

type CacheKey = (std::path::PathBuf, u32, u32);

/// Decodes style image files (and image-pool entries registered with
/// [`StyleImageProvider::insert_pool`]); caches decoded results.
#[derive(Default)]
pub struct StyleImageProvider {
    pool: Mutex<HashMap<String, Arc<RgbaImage>>>,
    cache: Mutex<HashMap<CacheKey, Option<Arc<RgbaImage>>>>,
}

impl std::fmt::Debug for StyleImageProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StyleImageProvider").finish_non_exhaustive()
    }
}

/// Largest raster size produced for an SVG (per side).
const MAX_SVG_SIDE: u32 = 4096;

impl StyleImageProvider {
    /// Empty provider.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers decoded pixels for an image-pool id (`Pool.Id`).
    pub fn insert_pool(&self, id: &str, img: RgbaImage) {
        if let Ok(mut p) = self.pool.lock() {
            p.insert(id.to_ascii_lowercase(), Arc::new(img));
        }
    }

    /// Decodes an image file; SVGs are rasterised at `size` (or their own
    /// size when `size` is zero).
    pub fn decode_file(path: &Path, size: (u32, u32)) -> Option<RgbaImage> {
        let bytes = std::fs::read(path).ok()?;
        let is_svg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        if is_svg {
            rasterize_svg(&bytes, size)
        } else {
            decode_raster(&bytes)
        }
    }
}

/// Decodes PNG/BMP/JPEG/ICO bytes.
pub fn decode_raster(bytes: &[u8]) -> Option<RgbaImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(RgbaImage {
        width,
        height,
        pixels: img.into_raw(),
    })
}

/// Rasterises SVG bytes to fit into `size` keeping the aspect ratio;
/// `(0, 0)` = intrinsic size.
pub fn rasterize_svg(bytes: &[u8], size: (u32, u32)) -> Option<RgbaImage> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let ts = tree.size();
    let (w, h) = if size.0 == 0 || size.1 == 0 {
        (ts.width().ceil() as u32, ts.height().ceil() as u32)
    } else {
        // fit into the requested box keeping the SVG's aspect ratio
        let s = (size.0 as f32 / ts.width()).min(size.1 as f32 / ts.height());
        (
            (ts.width() * s).round().max(1.0) as u32,
            (ts.height() * s).round().max(1.0) as u32,
        )
    };
    let (w, h) = (w.clamp(1, MAX_SVG_SIDE), h.clamp(1, MAX_SVG_SIDE));
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    let t = tiny_skia::Transform::from_scale(w as f32 / ts.width(), h as f32 / ts.height());
    resvg::render(&tree, t, &mut pm.as_mut());
    // tiny-skia stores premultiplied RGBA; convert to straight alpha.
    let mut px = pm.take();
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some(RgbaImage {
        width: w,
        height: h,
        pixels: px,
    })
}

impl ImageProvider for StyleImageProvider {
    fn image(&self, source: &ImageSource, size_hint: (u32, u32)) -> Option<Arc<RgbaImage>> {
        match source {
            ImageSource::Pool(id) => {
                let p = self.pool.lock().ok()?;
                let key = id.to_ascii_lowercase();
                p.get(&key)
                    .or_else(|| {
                        p.iter()
                            .find(|(k, _)| k.rsplit('.').next() == key.rsplit('.').next())
                            .map(|(_, v)| v)
                    })
                    .cloned()
            }
            ImageSource::Style { path, .. } => {
                let path = path.as_ref()?;
                let is_svg = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
                let size = if is_svg { size_hint } else { (0, 0) };
                let key = (path.clone(), size.0, size.1);
                if let Some(c) = self.cache.lock().ok()?.get(&key) {
                    return c.clone();
                }
                let img = Self::decode_file(path, size).map(Arc::new);
                if let Ok(mut c) = self.cache.lock() {
                    if c.len() > 512 {
                        c.clear();
                    }
                    c.insert(key, img.clone());
                }
                img
            }
        }
    }
}
