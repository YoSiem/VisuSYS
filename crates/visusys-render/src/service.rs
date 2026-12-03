//! Rendering service for the app and synchronous helpers for CLI and tests.

use std::path::Path;
use std::sync::Arc;

use crate::compare::bgra_to_rgba;
use crate::gdip::{Gdip, GdipError};
use crate::geom::{Point, Rect};
pub use crate::images::ImageProvider;
use crate::images::{NoImages, RgbaImage};
use crate::paint::{PaintParams, PaintStats, Painter};
use crate::scene::{Background, DrawItem, Scene};

mod renderer;
pub use renderer::{PageRenderer, RegionKind, RenderJob, RenderedRegion, RendererStats, Wake};

/// Errors of the rendering helpers.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// GDI+ failed.
    #[error(transparent)]
    Gdip(#[from] GdipError),
    /// The requested bitmap is too large or empty.
    #[error("invalid output size {0}x{1}")]
    Size(u32, u32),
    /// PNG encoding / file error.
    #[error("image: {0}")]
    Image(#[from] image::ImageError),
}

/// What part of the page to render and at which resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// Visible world rectangle (page pixels).
    pub world: Rect,
    /// Zoom (0.1 – 32).
    pub zoom: f64,
    /// Device pixels per logical pixel (1.0 at 96 DPI).
    pub device_scale: f64,
}

/// Zoom limits.
pub const MIN_ZOOM: f64 = 0.1;
/// Zoom limits.
pub const MAX_ZOOM: f64 = 32.0;
/// Largest bitmap side the helpers produce.
pub const MAX_SIDE: u32 = 16384;

impl Viewport {
    /// The whole page at 100 %.
    pub fn page(scene: &Scene) -> Self {
        Viewport {
            world: Rect::new(0.0, 0.0, scene.size.0 as f64, scene.size.1 as f64),
            zoom: 1.0,
            device_scale: 1.0,
        }
    }

    /// Device pixels per world pixel (zoom clamped to 0.1–32).
    pub fn scale(&self) -> f64 {
        let z = if self.zoom.is_finite() {
            self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            1.0
        };
        let d = if self.device_scale.is_finite() && self.device_scale > 0.0 {
            self.device_scale.clamp(0.25, 8.0)
        } else {
            1.0
        };
        z * d
    }

    /// Output size in device pixels.
    pub fn pixel_size(&self) -> (u32, u32) {
        let s = self.scale();
        let w = (self.world.w * s).round();
        let h = (self.world.h * s).round();
        (
            if w.is_finite() {
                w.clamp(0.0, u32::MAX as f64) as u32
            } else {
                0
            },
            if h.is_finite() {
                h.clamp(0.0, u32::MAX as f64) as u32
            } else {
                0
            },
        )
    }

    /// Paint parameters of this viewport.
    pub fn params(&self, background: bool) -> PaintParams {
        PaintParams {
            origin: Point::new(self.world.x, self.world.y),
            scale: self.scale(),
            background,
        }
    }

    /// Device rectangle of a world rectangle.
    pub fn to_device(&self, r: &Rect) -> Rect {
        let s = self.scale();
        Rect::new(
            (r.x - self.world.x) * s,
            (r.y - self.world.y) * s,
            r.w * s,
            r.h * s,
        )
    }
}

thread_local! {
    static GDIP: Result<Gdip, GdipError> = Gdip::new();
}

fn with_gdip<T>(f: impl FnOnce(&Gdip) -> Result<T, RenderError>) -> Result<T, RenderError> {
    GDIP.with(|g| match g {
        Ok(g) => f(g),
        Err(e) => Err(RenderError::Gdip(e.clone())),
    })
}

fn check_size(w: u32, h: u32) -> Result<(), RenderError> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        Err(RenderError::Size(w, h))
    } else {
        Ok(())
    }
}

/// Renders a viewport of a scene into premultiplied BGRA.
pub fn render_page_bgra(
    scene: &Scene,
    vp: &Viewport,
    images: Option<Arc<dyn ImageProvider>>,
) -> Result<(Vec<u8>, u32, u32, PaintStats), RenderError> {
    let (w, h) = vp.pixel_size();
    check_size(w, h)?;
    with_gdip(|g| {
        let mut p = Painter::with_images(g, images.unwrap_or_else(|| Arc::new(NoImages)));
        let mut buf = vec![0u8; w as usize * h as usize * 4];
        let stats = p.paint_scene(scene, &mut buf, w, h, &vp.params(true), None)?;
        Ok((buf, w, h, stats))
    })
}

/// Renders a viewport of a scene into a straight RGBA image (opaque).
pub fn render_page_to_image(
    scene: &Scene,
    vp: &Viewport,
    images: Option<Arc<dyn ImageProvider>>,
) -> Result<RgbaImage, RenderError> {
    let (buf, w, h, _) = render_page_bgra(scene, vp, images)?;
    let bg = match scene.background {
        Background::Solid(c) => [c.r(), c.g(), c.b()],
        Background::Gradient(g) => [g.c1.r(), g.c1.g(), g.c1.b()],
    };
    Ok(RgbaImage {
        width: w,
        height: h,
        pixels: bgra_to_rgba(&buf, bg),
    })
}

/// Writes an RGBA image as PNG.
pub fn save_png(img: &RgbaImage, path: &Path) -> Result<(), RenderError> {
    image::save_buffer(
        path,
        &img.pixels,
        img.width,
        img.height,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(())
}

/// Renders a viewport of a scene to a PNG file.
pub fn render_to_png(
    path: &Path,
    scene: &Scene,
    vp: &Viewport,
    images: Option<Arc<dyn ImageProvider>>,
) -> Result<(), RenderError> {
    let img = render_page_to_image(scene, vp, images)?;
    save_png(&img, path)
}

/// Renders one element (with its children) fitted into `size` on a
/// transparent background (toolbox and template previews). The element
/// keeps its aspect ratio and is centred; it is never enlarged beyond
/// `max_zoom`.
pub fn render_element_thumbnail(
    item: &DrawItem,
    size: (u32, u32),
    max_zoom: f64,
    images: Option<Arc<dyn ImageProvider>>,
) -> Result<RgbaImage, RenderError> {
    let (w, h) = size;
    check_size(w, h)?;
    let b = item.bounds;
    let bw = b.w.max(1.0);
    let bh = b.h.max(1.0);
    let s = (w as f64 / bw).min(h as f64 / bh).min(max_zoom.max(0.01));
    let s = if s.is_finite() && s > 0.0 { s } else { 1.0 };
    let origin = Point::new(
        b.x - (w as f64 / s - bw) / 2.0,
        b.y - (h as f64 / s - bh) / 2.0,
    );
    let params = PaintParams {
        origin,
        scale: s,
        background: false,
    };
    with_gdip(|g| {
        let mut p = Painter::with_images(g, images.unwrap_or_else(|| Arc::new(NoImages)));
        let mut buf = vec![0u8; w as usize * h as usize * 4];
        p.paint_items(&[item], None, &mut buf, w, h, &params, None)?;
        // premultiplied BGRA → straight RGBA
        let mut out = vec![0u8; buf.len()];
        for (s, d) in buf.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            let a = s[3] as u32;
            let un = |c: u8| {
                (c as u32 * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8)
            };
            d[0] = un(s[2]);
            d[1] = un(s[1]);
            d[2] = un(s[0]);
            d[3] = s[3];
        }
        Ok(RgbaImage {
            width: w,
            height: h,
            pixels: out,
        })
    })
}
