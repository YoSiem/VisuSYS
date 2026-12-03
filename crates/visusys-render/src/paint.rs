//! Draws a [`Scene`] (or the part of it inside dirty rectangles) into a
//! premultiplied BGRA buffer with GDI+.
//!
//! Device mapping: `device = (world - origin) · scale` where `scale` is
//! zoom × device scale. At scale 1 with an integer origin a world pixel is a
//! device pixel, so 1-px frames land exactly on the columns CODESYS uses.

use std::collections::HashMap;
use std::sync::Arc;

use crate::calibration as cal;
use crate::gdip::{
    self, Align, Bitmap, Brush, Cap, Combine, Dash, Font, FontFamily, Gdip, GdipError, Graphics,
    Image, Interpolation, Join, Path, Pen, PixelOffset, Smoothing, StringFormat, TextHint,
    Trimming,
};
use crate::geom::{Affine, Argb, Point, Rect};
use crate::images::{ImageProvider, NoImages, RgbaImage};
use crate::scene::*;

/// Where and how to paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintParams {
    /// World coordinate of the top-left corner of device pixel (0, 0).
    pub origin: Point,
    /// Device pixels per world pixel (zoom × device scale).
    pub scale: f64,
    /// Fill the painted region with the page background first (`false` =
    /// transparent, for overlay layers).
    pub background: bool,
}

impl Default for PaintParams {
    fn default() -> Self {
        PaintParams {
            origin: Point::new(0.0, 0.0),
            scale: 1.0,
            background: true,
        }
    }
}

/// Counters of one paint call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaintStats {
    /// Items painted (including children).
    pub items: usize,
    /// Operations executed.
    pub ops: usize,
    /// Operations that GDI+ rejected (skipped, never fatal).
    pub errors: usize,
}

/// Font fallback chain when a family is not installed.
pub const FONT_FALLBACKS: &[&str] = &["Arial", "Segoe UI", "Tahoma", "Microsoft Sans Serif"];

type FontKey = (String, u64, u32);
type ImageKey = (ImageSource, u32, u32, Option<u32>);

/// A GDI+ painter with font and image caches. Lives on one thread.
pub struct Painter<'g> {
    g: &'g Gdip,
    families: HashMap<String, Option<FontFamily<'g>>>,
    fonts: HashMap<FontKey, Option<Font<'g>>>,
    images: HashMap<ImageKey, Option<Image<'g>>>,
    provider: Arc<dyn ImageProvider>,
}

fn to_dash(d: LineDash) -> Dash {
    match d {
        LineDash::Solid => Dash::Solid,
        LineDash::Dash => Dash::Dash,
        LineDash::Dot => Dash::Dot,
        LineDash::DashDot => Dash::DashDot,
        LineDash::DashDotDot => Dash::DashDotDot,
    }
}

fn to_align_h(h: HAlign) -> Align {
    match h {
        HAlign::Left => Align::Near,
        HAlign::Center => Align::Center,
        HAlign::Right => Align::Far,
    }
}

fn to_align_v(v: VAlign) -> Align {
    match v {
        VAlign::Top => Align::Near,
        VAlign::Center => Align::Center,
        VAlign::Bottom => Align::Far,
    }
}

/// World → device transform for paint parameters.
pub fn base_transform(p: &PaintParams) -> Affine {
    Affine::scale(p.scale, p.scale).then_after(&Affine::translate(-p.origin.x, -p.origin.y))
}

impl<'g> Painter<'g> {
    /// A painter without image source.
    pub fn new(g: &'g Gdip) -> Self {
        Self::with_images(g, Arc::new(NoImages))
    }

    /// A painter with an image provider.
    pub fn with_images(g: &'g Gdip, provider: Arc<dyn ImageProvider>) -> Self {
        Painter {
            g,
            families: HashMap::new(),
            fonts: HashMap::new(),
            images: HashMap::new(),
            provider,
        }
    }

    /// Replaces the image provider (clears the image cache).
    pub fn set_image_provider(&mut self, provider: Arc<dyn ImageProvider>) {
        self.provider = provider;
        self.images.clear();
    }

    /// Drops cached fonts and images.
    pub fn clear_caches(&mut self) {
        self.fonts.clear();
        self.families.clear();
        self.images.clear();
    }

    fn setup(gr: &mut Graphics<'_>) -> gdip::Result<()> {
        gr.set_smoothing(if cal::SHAPE_ANTIALIAS {
            Smoothing::AntiAlias
        } else {
            Smoothing::None
        })?;
        gr.set_pixel_offset(if cal::PIXEL_OFFSET_HALF {
            PixelOffset::Half
        } else {
            PixelOffset::None
        })?;
        gr.set_text_hint(if cal::TEXT_CLEARTYPE {
            TextHint::ClearTypeGridFit
        } else {
            TextHint::AntiAliasGridFit
        })?;
        gr.set_text_contrast(cal::TEXT_CONTRAST)?;
        gr.set_interpolation(Interpolation::HighQualityBicubic)?;
        Ok(())
    }

    /// Paints the whole scene, or only `dirty` device rectangles, into
    /// `pixels` (`width × height` premultiplied BGRA).
    pub fn paint_scene(
        &mut self,
        scene: &Scene,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        params: &PaintParams,
        dirty: Option<&[Rect]>,
    ) -> gdip::Result<PaintStats> {
        let all: Vec<&DrawItem> = scene.items.iter().collect();
        self.paint_items(
            &all,
            Some(&scene.background),
            pixels,
            width,
            height,
            params,
            dirty,
        )
    }

    /// Paints a subset of items (e.g. the dragged selection) without
    /// background when `params.background` is false.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_items(
        &mut self,
        items: &[&DrawItem],
        background: Option<&Background>,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        params: &PaintParams,
        dirty: Option<&[Rect]>,
    ) -> gdip::Result<PaintStats> {
        if !params.scale.is_finite()
            || params.scale <= 0.0
            || !params.origin.x.is_finite()
            || !params.origin.y.is_finite()
        {
            return Err(GdipError::Invalid("paint params"));
        }
        let g = self.g;
        let mut bmp = Bitmap::from_pargb(g, pixels, width, height)?;
        let mut gr = Graphics::new(&mut bmp)?;
        Self::setup(&mut gr)?;
        let base = base_transform(params);
        let inv = base.inverse().ok_or(GdipError::Invalid("transform"))?;
        let full = [Rect::new(0.0, 0.0, width as f64, height as f64)];
        let regions = dirty.unwrap_or(&full);
        let mut stats = PaintStats::default();
        for region in regions {
            let Some(region) = region.round_out().intersect(&full[0]) else {
                continue;
            };
            gr.reset_transform()?;
            gr.set_clip_rect(&region, Combine::Replace)?;
            // clear
            gr.set_compositing_copy(true)?;
            let bg_color = match (params.background, background) {
                (true, Some(Background::Solid(c))) => *c,
                (true, Some(Background::Gradient(gr_))) => gr_.c1,
                (true, None) => Argb::WHITE,
                (false, _) => Argb::TRANSPARENT,
            };
            let b = Brush::solid(g, bg_color)?;
            gr.fill_rect(&b, &region)?;
            gr.set_compositing_copy(false)?;
            if params.background
                && let Some(Background::Gradient(grad)) = background
            {
                gr.set_transform(&base)?;
                let page = inv.transform_rect_bounds(&region);
                let _ = self.fill_gradient_rect(&mut gr, grad, &page);
            }
            let world = inv.transform_rect_bounds(&region).inflate(1.0);
            for item in items {
                if item.bounds.intersects(&world) {
                    self.paint_item(&mut gr, item, &base, &world, &mut stats);
                }
            }
        }
        gr.reset_clip()?;
        Ok(stats)
    }

    fn paint_item(
        &mut self,
        gr: &mut Graphics<'_>,
        item: &DrawItem,
        base: &Affine,
        world: &Rect,
        stats: &mut PaintStats,
    ) {
        stats.items += 1;
        let t = base.then_after(&item.transform);
        let Ok(state) = gr.save() else {
            stats.errors += 1;
            return;
        };
        if gr.set_transform(&t).is_err() {
            stats.errors += 1;
            let _ = gr.restore(state);
            return;
        }
        let device_scale = (t.m11 * t.m11 + t.m12 * t.m12).sqrt();
        let mut clips = Vec::new();
        for op in &item.ops {
            stats.ops += 1;
            let r = match op {
                DrawOp::Shape(s) => self.shape(gr, s),
                DrawOp::Text(tx) => self.text(gr, tx),
                DrawOp::CaptionFrame(cf) => self.caption_frame(gr, cf),
                DrawOp::Image(im) => self.image(gr, im, device_scale),
                DrawOp::Placeholder(p) => self.placeholder(gr, p),
                DrawOp::PushClip(r) => gr.save().and_then(|s| {
                    clips.push(s);
                    gr.set_clip_rect(r, Combine::Intersect)
                }),
                DrawOp::PopClip => match clips.pop() {
                    Some(s) => gr.restore(s),
                    None => Ok(()),
                },
            };
            if r.is_err() {
                stats.errors += 1;
            }
        }
        while let Some(s) = clips.pop() {
            let _ = gr.restore(s);
        }
        let _ = gr.restore(state);
        for c in &item.children {
            if c.bounds.intersects(world) {
                self.paint_item(gr, c, base, world, stats);
            }
        }
    }

    // ------------------------------------------------------------------ shapes

    fn path(&self, geom: &Geom) -> gdip::Result<Option<Path<'g>>> {
        let mut p = Path::new(self.g, false)?;
        match geom {
            Geom::Rect(r) => {
                let r = r.normalized();
                if r.w > 0.0 && r.h > 0.0 {
                    p.add_rect(&r)?;
                } else if r.w > 0.0 || r.h > 0.0 {
                    p.add_line(Point::new(r.x, r.y), Point::new(r.right(), r.bottom()))?;
                } else {
                    return Ok(None);
                }
            }
            Geom::RoundRect { rect, rx, ry } => {
                let r = rect.normalized();
                if r.w <= 0.0 || r.h <= 0.0 {
                    return self.path(&Geom::Rect(r));
                }
                let dx = (rx * 2.0).min(r.w).max(0.0);
                let dy = (ry * 2.0).min(r.h).max(0.0);
                if dx < 0.5 || dy < 0.5 {
                    p.add_rect(&r)?;
                } else {
                    p.add_arc(&Rect::new(r.x, r.y, dx, dy), 180.0, 90.0)?;
                    p.add_arc(&Rect::new(r.right() - dx, r.y, dx, dy), 270.0, 90.0)?;
                    p.add_arc(
                        &Rect::new(r.right() - dx, r.bottom() - dy, dx, dy),
                        0.0,
                        90.0,
                    )?;
                    p.add_arc(&Rect::new(r.x, r.bottom() - dy, dx, dy), 90.0, 90.0)?;
                    p.close_figure()?;
                }
            }
            Geom::Ellipse(r) => {
                let r = r.normalized();
                if r.w <= 0.0 || r.h <= 0.0 {
                    return self.path(&Geom::Rect(r));
                }
                p.add_ellipse(&r)?;
            }
            Geom::Pie { rect, start, sweep } => {
                let r = rect.normalized();
                if r.w <= 0.0 || r.h <= 0.0 {
                    return Ok(None);
                }
                p.add_pie(&r, *start as f32, *sweep as f32)?;
            }
            Geom::Arc { rect, start, sweep } => {
                let r = rect.normalized();
                if r.w <= 0.0 || r.h <= 0.0 {
                    return Ok(None);
                }
                p.add_arc(&r, *start as f32, *sweep as f32)?;
            }
            Geom::Polygon(pts) => {
                if pts.len() < 2 {
                    return Ok(None);
                }
                p.add_polygon(pts)?;
            }
            Geom::Polyline(pts) => {
                if pts.len() < 2 {
                    return Ok(None);
                }
                for w in pts.windows(2) {
                    p.add_line(w[0], w[1])?;
                }
            }
            Geom::Bezier(pts) => {
                if pts.len() < 4 {
                    return self.path(&Geom::Polyline(pts.clone()));
                }
                let n = (pts.len() - 1) / 3 * 3 + 1;
                p.add_beziers(&pts[..n])?;
                for w in pts[n - 1..].windows(2) {
                    p.add_line(w[0], w[1])?;
                }
            }
            Geom::Line(a, b) => {
                p.add_line(*a, *b)?;
            }
        }
        Ok(Some(p))
    }

    fn fill_brush(&self, fill: &Fill, bounds: &Rect) -> gdip::Result<Brush<'g>> {
        match fill {
            Fill::Solid(c) => Brush::solid(self.g, *c),
            Fill::Gradient(gr) => self.gradient_brush(gr, bounds),
        }
    }

    fn gradient_brush(&self, gr: &Gradient, bounds: &Rect) -> gdip::Result<Brush<'g>> {
        let b = bounds.normalized();
        if b.w < 1.0 || b.h < 1.0 {
            return Brush::solid(self.g, gr.c1);
        }
        match gr.kind {
            GradientKind::Linear => Brush::linear_rect_angle(
                self.g,
                &b,
                gr.c1,
                gr.c2,
                gr.angle as f32,
                cal::LINEAR_ANGLE_SCALABLE,
            ),
            GradientKind::Axial => {
                let mut br = Brush::linear_rect_angle(
                    self.g,
                    &b,
                    gr.c1,
                    gr.c2,
                    gr.angle as f32,
                    cal::LINEAR_ANGLE_SCALABLE,
                )?;
                let (p0, p1) = cal::AXIAL_BAND;
                br.set_linear_stops(
                    &[gr.c1, gr.c2, gr.c2, gr.c1],
                    &[0.0, p0 as f32, p1 as f32, 1.0],
                )?;
                Ok(br)
            }
            GradientKind::Radial => {
                // A circle around the centre point reaching the farthest
                // corner of the (w+1)×(h+1) box (calibration.rs).
                let bb = Rect::new(
                    b.x,
                    b.y,
                    b.w + cal::RADIAL_BOX_GROW,
                    b.h + cal::RADIAL_BOX_GROW,
                );
                let c = Point::new(
                    bb.x + bb.w * gr.center.x / 100.0,
                    bb.y + bb.h * gr.center.y / 100.0,
                );
                let radius = bb
                    .corners()
                    .iter()
                    .map(|p| ((p.x - c.x).powi(2) + (p.y - c.y).powi(2)).sqrt())
                    .fold(1.0, f64::max);
                let mut path = Path::new(self.g, false)?;
                path.add_ellipse(&Rect::new(
                    c.x - radius,
                    c.y - radius,
                    2.0 * radius,
                    2.0 * radius,
                ))?;
                Brush::path_gradient(self.g, &path, gr.c1, gr.c2, Some(c))
            }
        }
    }

    fn fill_gradient_rect(
        &self,
        gr: &mut Graphics<'_>,
        grad: &Gradient,
        r: &Rect,
    ) -> gdip::Result<()> {
        let b = self.gradient_brush(grad, r)?;
        gr.fill_rect(&b, r)
    }

    fn pen(&self, s: &Stroke) -> gdip::Result<Pen<'g>> {
        let mut pen = Pen::new(self.g, s.color, s.width.max(1.0) as f32)?;
        pen.set_dash(to_dash(s.dash))?;
        pen.set_caps(Cap::Flat, Cap::Flat, Cap::Flat)?;
        pen.set_join(Join::Miter)?;
        Ok(pen)
    }

    fn shape(&mut self, gr: &mut Graphics<'_>, s: &ShapeOp) -> gdip::Result<()> {
        let Some(path) = self.path(&s.geom)? else {
            return Ok(());
        };
        if let Some(fill) = &s.fill {
            let closed = !matches!(
                s.geom,
                Geom::Line(..) | Geom::Polyline(_) | Geom::Arc { .. } | Geom::Bezier(_)
            );
            if closed {
                let brush = self.fill_brush(fill, &s.geom.bounds())?;
                gr.fill_path(&brush, &path)?;
            }
        }
        if let Some(st) = &s.stroke {
            let mut pen = self.pen(st)?;
            if matches!(
                s.geom,
                Geom::Polygon(_) | Geom::Polyline(_) | Geom::Bezier(_)
            ) {
                pen.set_join(cal::POLY_JOIN)?;
            }
            if st.dash != LineDash::Solid && cal::DASHED_ALIASED {
                gr.set_smoothing(Smoothing::None)?;
                let r = gr.draw_path(&pen, &path);
                gr.set_smoothing(Smoothing::AntiAlias)?;
                r?;
            } else {
                gr.draw_path(&pen, &path)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ text

    fn family(&mut self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        if !self.families.contains_key(&key) {
            let f = FontFamily::from_name(self.g, name).ok();
            self.families.insert(key.clone(), f);
        }
        self.families.get(&key).is_some_and(Option::is_some)
    }

    /// Resolves a font (with the fallback chain); `None` only if no fallback
    /// font is installed.
    fn font(&mut self, spec: &FontSpec) -> Option<&Font<'g>> {
        let key: FontKey = (
            spec.family.to_ascii_lowercase(),
            spec.size_px.to_bits(),
            spec.style,
        );
        if !self.fonts.contains_key(&key) {
            let mut found = None;
            let chain = std::iter::once(spec.family.as_str()).chain(FONT_FALLBACKS.iter().copied());
            'outer: for name in chain {
                if !self.family(name) {
                    continue;
                }
                let fam = self
                    .families
                    .get(&name.to_ascii_lowercase())
                    .and_then(Option::as_ref)?;
                for style in [spec.style as i32, (spec.style & 0xC) as i32, 0] {
                    if let Ok(f) = Font::new(fam, spec.size_px as f32, style) {
                        found = Some(f);
                        break 'outer;
                    }
                }
            }
            self.fonts.insert(key.clone(), found);
        }
        self.fonts.get(&key).and_then(Option::as_ref)
    }

    fn string_format(&self, t: &TextOp) -> gdip::Result<StringFormat<'g>> {
        let mut f = if cal::TEXT_GENERIC_DEFAULT {
            StringFormat::generic_default(self.g)?
        } else {
            StringFormat::generic_typographic(self.g)?
        };
        let base = if cal::TEXT_GENERIC_DEFAULT {
            0
        } else {
            gdip::format_flags::NO_CLIP | gdip::format_flags::LINE_LIMIT
        };
        let (flags, trim) = match t.format {
            TextFormat::Clip => (base | gdip::format_flags::NO_WRAP, Trimming::None),
            TextFormat::Ellipsis => (
                base | gdip::format_flags::NO_WRAP,
                Trimming::EllipsisCharacter,
            ),
            TextFormat::LineBreak => (base, Trimming::None),
        };
        f.set_flags(flags & !gdip::format_flags::NO_CLIP)?;
        f.set_trimming(trim)?;
        f.set_align(to_align_h(t.h), to_align_v(t.v))?;
        f.set_no_hotkey_prefix()?;
        Ok(f)
    }

    /// The layout rectangle of a text op (element box minus insets).
    pub fn text_layout_rect(t: &TextOp) -> Rect {
        let (l, tp, r, b) = cal::TEXT_INSET;
        let rr = t.rect.normalized();
        Rect::new(
            rr.x + l,
            rr.y + tp,
            (rr.w - l - r).max(0.0),
            (rr.h - tp - b).max(0.0),
        )
    }

    fn text(&mut self, gr: &mut Graphics<'_>, t: &TextOp) -> gdip::Result<()> {
        if t.text.is_empty() || t.color.is_transparent() {
            return Ok(());
        }
        let fmt = self.string_format(t)?;
        let brush = Brush::solid(self.g, t.color)?;
        let rect = Self::text_layout_rect(t);
        let Some(font) = self.font(&t.font) else {
            return Err(GdipError::Invalid("no font"));
        };
        gr.draw_string(&t.text, font, &rect, &fmt, &brush)
    }

    fn caption_frame(&mut self, gr: &mut Graphics<'_>, cf: &CaptionFrameOp) -> gdip::Result<()> {
        let (b, _) = self.measure_text(&cf.caption)?;
        let x0 = cf.caption.rect.x - cf.gap.0;
        let x1 = cf.caption.rect.x + b.w + cf.gap.1;
        let f = cf.frame;
        let pts = vec![
            Point::new(x0.max(f.x), f.y),
            Point::new(f.x, f.y),
            Point::new(f.x, f.bottom()),
            Point::new(f.right(), f.bottom()),
            Point::new(f.right(), f.y),
            Point::new(x1.min(f.right()), f.y),
        ];
        self.shape(
            gr,
            &ShapeOp {
                geom: Geom::Polyline(pts),
                fill: None,
                stroke: Some(cf.stroke),
            },
        )?;
        self.text(gr, &cf.caption)
    }

    /// Measures a text op as GDI+ lays it out: `(bounding box, lines)`.
    pub fn measure_text(&mut self, t: &TextOp) -> gdip::Result<(Rect, i32)> {
        let fmt = self.string_format(t)?;
        let rect = Self::text_layout_rect(t);
        let g = self.g;
        let mut buf = vec![0u8; 4];
        let mut bmp = Bitmap::from_pargb(g, &mut buf, 1, 1)?;
        let mut gr = Graphics::new(&mut bmp)?;
        Self::setup(&mut gr)?;
        let Some(font) = self.font(&t.font) else {
            return Err(GdipError::Invalid("no font"));
        };
        let (b, _, lines) = gr.measure_string(&t.text, font, &rect, &fmt)?;
        Ok((b, lines))
    }

    /// Per-character boxes of `t` (max 32 characters per call), for advance
    /// width calibration and text-edit carets.
    pub fn measure_chars(&mut self, t: &TextOp, ranges: &[(i32, i32)]) -> gdip::Result<Vec<Rect>> {
        let mut fmt = self.string_format(t)?;
        fmt.set_measurable_ranges(ranges)?;
        let rect = Self::text_layout_rect(t);
        let g = self.g;
        let mut buf = vec![0u8; 4];
        let mut bmp = Bitmap::from_pargb(g, &mut buf, 1, 1)?;
        let mut gr = Graphics::new(&mut bmp)?;
        Self::setup(&mut gr)?;
        let Some(font) = self.font(&t.font) else {
            return Err(GdipError::Invalid("no font"));
        };
        gr.measure_character_ranges(&t.text, font, &rect, &fmt, ranges.len())
    }

    // ------------------------------------------------------------------ images

    fn image(
        &mut self,
        gr: &mut Graphics<'_>,
        im: &ImageOp,
        device_scale: f64,
    ) -> gdip::Result<()> {
        let r = im.rect.normalized();
        if r.w <= 0.0 || r.h <= 0.0 {
            return Ok(());
        }
        let hint = (
            (r.w * device_scale).round().clamp(1.0, 4096.0) as u32,
            (r.h * device_scale).round().clamp(1.0, 4096.0) as u32,
        );
        let key: ImageKey = (
            im.source.clone(),
            hint.0,
            hint.1,
            im.transparent.map(|c| c.0),
        );
        if !self.images.contains_key(&key) {
            if self.images.len() > 256 {
                self.images.clear();
            }
            let img = self.provider.image(&im.source, hint).and_then(|px| {
                let px = match im.transparent {
                    Some(c) => Arc::new(key_out(&px, c)),
                    None => px,
                };
                Image::from_rgba(self.g, &px.pixels, px.width, px.height).ok()
            });
            self.images.insert(key.clone(), img);
        }
        let Some(img) = self.images.get(&key).and_then(Option::as_ref) else {
            // Missing image: the editor draws nothing (B6 image element).
            return Ok(());
        };
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        // A rasterised vector image has device resolution; its world size is
        // the box for anisotropic scaling.
        let vector = matches!(&im.source, ImageSource::Style { path: Some(p), .. } if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")));
        let (nat_w, nat_h) = if vector {
            (iw / device_scale, ih / device_scale)
        } else {
            (iw, ih)
        };
        let dst = match im.scaling {
            ImageScaling::Anisotropic => r,
            ImageScaling::Isotropic | ImageScaling::Fixed => {
                let s = if im.scaling == ImageScaling::Fixed {
                    1.0
                } else {
                    (r.w / nat_w).min(r.h / nat_h)
                };
                let (w, h) = (nat_w * s, nat_h * s);
                let x = match im.h {
                    HAlign::Left => r.x,
                    HAlign::Center => r.x + (r.w - w) / 2.0,
                    HAlign::Right => r.right() - w,
                };
                let y = match im.v {
                    VAlign::Top => r.y,
                    VAlign::Center => r.y + (r.h - h) / 2.0,
                    VAlign::Bottom => r.bottom() - h,
                };
                Rect::new(x, y, w, h)
            }
        };
        gr.draw_image(img, &dst, &Rect::new(0.0, 0.0, iw, ih))
    }

    // ------------------------------------------------------------------ placeholders

    fn placeholder(&mut self, gr: &mut Graphics<'_>, p: &PlaceholderOp) -> gdip::Result<()> {
        let r = p.rect.normalized();
        if r.w <= 0.0 || r.h <= 0.0 {
            return Ok(());
        }
        let fill = Brush::solid(self.g, PLACEHOLDER_FILL)?;
        gr.fill_rect(&fill, &r)?;
        let mut pen = Pen::new(self.g, PLACEHOLDER_LINE, 1.0)?;
        pen.set_dash(Dash::Dash)?;
        let mut path = Path::new(self.g, false)?;
        path.add_rect(&r)?;
        gr.draw_path(&pen, &path)?;
        // glyph
        let s = (r.w.min(r.h) * 0.4).clamp(6.0, 40.0);
        let gx = r.x + (r.w - s) / 2.0;
        let gy = r.y + (r.h - s) / 2.0 - if r.h > 2.5 * s { s * 0.35 } else { 0.0 };
        let gpen = Pen::new(self.g, PLACEHOLDER_GLYPH, (s / 16.0).max(1.0) as f32)?;
        let mut gp = Path::new(self.g, false)?;
        let pt = |u: f64, v: f64| Point::new(gx + u * s, gy + v * s);
        match p.glyph {
            Glyph::Chart => {
                gp.add_line(pt(0.0, 0.0), pt(0.0, 1.0))?;
                gp.add_line(pt(0.0, 1.0), pt(1.0, 1.0))?;
                gp.start_figure()?;
                for w in [(0.1, 0.8), (0.35, 0.45), (0.6, 0.6), (0.9, 0.15)].windows(2) {
                    gp.add_line(pt(w[0].0, w[0].1), pt(w[1].0, w[1].1))?;
                }
            }
            Glyph::Table => {
                gp.add_rect(&Rect::new(gx, gy, s, s * 0.8))?;
                for i in 1..4 {
                    let v = 0.2 * i as f64;
                    gp.start_figure()?;
                    gp.add_line(pt(0.0, v), pt(1.0, v))?;
                }
                gp.start_figure()?;
                gp.add_line(pt(0.35, 0.0), pt(0.35, 0.8))?;
            }
            Glyph::Banner => {
                gp.add_rect(&Rect::new(gx, gy + s * 0.3, s, s * 0.4))?;
                gp.start_figure()?;
                gp.add_line(pt(0.1, 0.5), pt(0.7, 0.5))?;
            }
            Glyph::Clock => {
                gp.add_ellipse(&Rect::new(gx, gy, s, s))?;
                gp.start_figure()?;
                gp.add_line(pt(0.5, 0.5), pt(0.5, 0.2))?;
                gp.add_line(pt(0.5, 0.5), pt(0.72, 0.6))?;
            }
            Glyph::Web => {
                gp.add_ellipse(&Rect::new(gx, gy, s, s))?;
                gp.add_ellipse(&Rect::new(gx + s * 0.28, gy, s * 0.44, s))?;
                gp.start_figure()?;
                gp.add_line(pt(0.0, 0.5), pt(1.0, 0.5))?;
            }
            Glyph::Unknown => {
                gp.add_rect(&Rect::new(gx, gy, s, s))?;
                gp.start_figure()?;
                gp.add_line(pt(0.3, 0.3), pt(0.7, 0.7))?;
                gp.start_figure()?;
                gp.add_line(pt(0.7, 0.3), pt(0.3, 0.7))?;
            }
        }
        gr.draw_path(&gpen, &gp)?;
        if r.h > 2.5 * s && r.w > 30.0 {
            let t = TextOp {
                text: p.label.clone(),
                rect: Rect::new(r.x, gy + s + 2.0, r.w, (r.bottom() - gy - s - 2.0).max(0.0)),
                font: FontSpec {
                    family: "Segoe UI".into(),
                    size_px: 11.0,
                    style: 0,
                },
                color: PLACEHOLDER_GLYPH,
                h: HAlign::Center,
                v: VAlign::Top,
                format: TextFormat::Ellipsis,
            };
            self.text(gr, &t)?;
        }
        Ok(())
    }
}

/// Placeholder fill.
pub const PLACEHOLDER_FILL: Argb = Argb(0xFFF3F3F3);
/// Placeholder border.
pub const PLACEHOLDER_LINE: Argb = Argb(0xFF9A9A9A);
/// Placeholder glyph and label.
pub const PLACEHOLDER_GLYPH: Argb = Argb(0xFF6A6A6A);

fn key_out(img: &RgbaImage, c: Argb) -> RgbaImage {
    let mut out = img.clone();
    for p in out.pixels.chunks_exact_mut(4) {
        if p[0] == c.r() && p[1] == c.g() && p[2] == c.b() {
            p[3] = 0;
        }
    }
    out
}
