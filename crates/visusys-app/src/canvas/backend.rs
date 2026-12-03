//! The canvas backend seam: who draws the page content.
//!
//! * `GdiBackend` (feature `gdi-render`, default) — the CODESYS-faithful
//!   GDI+ renderer of `visusys-render`: scene built from the model page,
//!   rendered on a worker thread into a BGRA bitmap that becomes an egui
//!   texture (dirty rectangles → `set_partial`); while the selection is
//!   dragged the page is rendered without it and the dragged items come from
//!   the renderer's drag layer, translated on the GPU.
//! * [`SimpleBackend`] — a schematic preview drawn with egui shapes (frames,
//!   fills, texts, element icons). Used when the GDI+ renderer is not
//!   compiled in or fails to start.
//!
//! The overlay (selection, handles, guides, grid) is drawn by the canvas on
//! top of either backend.

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use visusys_model::geometry::{self, RectF};
use visusys_model::{ElemId, Page, PageId, access};

use super::ViewXf;
use crate::theme::Pal;

/// How faithfully the active backend draws an element type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fidelity {
    /// Like the CODESYS editor.
    Exact,
    /// Recognisable, details differ.
    Approximate,
    /// A schematic placeholder box.
    Placeholder,
}

impl Fidelity {
    /// Tooltip text for the toolbox badge.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Fidelity::Exact => None,
            Fidelity::Approximate => {
                Some("Drawn approximately in VisuSYS; CODESYS shows the exact look after pasting.")
            }
            Fidelity::Placeholder => Some(
                "Shown as a placeholder box in VisuSYS; CODESYS draws the real control after pasting.",
            ),
        }
    }
}

/// Everything a backend needs to paint one frame.
pub struct PaintRequest<'a> {
    /// The page.
    pub page: &'a Page,
    /// Its id.
    pub page_id: PageId,
    /// Document revision (changes whenever anything changed).
    pub revision: u64,
    /// Page rectangles changed since the last paint (`None` = unknown → full).
    pub dirty: Option<Vec<RectF>>,
    /// View transform.
    pub xf: ViewXf,
    /// Visible canvas rectangle (screen).
    pub clip: Rect,
    /// Pixels per point.
    pub ppp: f32,
    /// Selection being moved (top-level ids) and its page offset.
    pub drag: Option<(&'a [ElemId], Vec2)>,
    /// Name of the active visualization style.
    pub style: &'a str,
    /// The schema (styles).
    pub schema: &'a visusys_schema::Schema,
}

/// A page painter.
pub trait CanvasBackend {
    /// Short name for the status bar / log.
    fn name(&self) -> &'static str;
    /// Paints page background and elements (clipped to the page).
    fn paint(&mut self, painter: &Painter, req: &PaintRequest<'_>, pal: &Pal);
    /// Fidelity of an element type.
    fn fidelity(&self, type_name: &str) -> Fidelity;
    /// `true` while rendering work is outstanding (tests wait for it).
    fn busy(&self) -> bool {
        false
    }
    /// Forgets cached pixels (theme change, page switch).
    fn invalidate(&mut self) {}
    /// Image-pool pixels for the preview (`id, width, height, RGBA`).
    fn set_pool_images(&mut self, _images: Vec<(String, u32, u32, Vec<u8>)>) {}
}

/// Creates the best available backend (`sync` renders on the calling thread,
/// for tests and screenshots).
pub fn create(ctx: &egui::Context, sync: bool) -> Box<dyn CanvasBackend> {
    #[cfg(all(windows, feature = "gdi-render"))]
    {
        return Box::new(gdi::GdiBackend::new(ctx, sync));
    }
    #[allow(unreachable_code)]
    {
        let _ = (ctx, sync);
        Box::new(SimpleBackend)
    }
}

// ------------------------------------------------------------------ simple

/// Schematic preview with egui shapes.
#[derive(Debug, Default)]
pub struct SimpleBackend;

fn argb(c: u32) -> Color32 {
    Color32::from_rgba_unmultiplied((c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8)
}

impl CanvasBackend for SimpleBackend {
    fn name(&self) -> &'static str {
        "preview"
    }

    fn fidelity(&self, type_name: &str) -> Fidelity {
        match type_name {
            "VisuFbElemSimple" | "VisuFbElemLine" | "VisuFbElemButton" | "VisuFbLabel" => {
                Fidelity::Approximate
            }
            _ => Fidelity::Placeholder,
        }
    }

    fn paint(&mut self, painter: &Painter, req: &PaintRequest<'_>, pal: &Pal) {
        let (w, h) = req.page.size().unwrap_or((800, 480));
        let page_rect = req
            .xf
            .rect_to_screen(RectF::new(0.0, 0.0, f64::from(w), f64::from(h)));
        let bg = req
            .page
            .background()
            .filter(|b| b.use_color)
            .map(|b| argb(b.color.argb() | 0xFF00_0000))
            .unwrap_or(Color32::WHITE);
        let painter = painter.with_clip_rect(page_rect.intersect(req.clip));
        painter.rect_filled(page_rect, 0.0, bg);
        let style = req.schema.style(req.style);
        let lookup = |n: &str| style.as_ref().and_then(|s| s.color(n));
        let repo = &req.schema.repository;
        let dragged: Vec<ElemId> = req.drag.map(|d| d.0.to_vec()).unwrap_or_default();
        for id in req.page.all_ids() {
            let Some(e) = req.page.element(id) else {
                continue;
            };
            if e.editor.hidden || e.is_group() {
                continue;
            }
            let mut b = req.page.absolute_bounds(id).unwrap_or_default();
            let moving = req
                .page
                .ancestors(id)
                .iter()
                .chain([&id])
                .any(|a| dragged.contains(a));
            if moving && let Some((_, off)) = req.drag {
                b = RectF::new(
                    b.x0 + f64::from(off.x),
                    b.y0 + f64::from(off.y),
                    b.x1 + f64::from(off.x),
                    b.y1 + f64::from(off.y),
                );
            }
            let r = req.xf.rect_to_screen(b);
            let colors = access::colors(repo, e);
            let fill = colors.fill.as_ref().map(|c| argb(c.resolve(&lookup)));
            let frame = colors
                .frame
                .as_ref()
                .or(colors.line.as_ref())
                .map(|c| argb(c.resolve(&lookup)));
            match geometry::shape_kind(e) {
                geometry::ShapeKind::Ellipse => {
                    let c = r.center();
                    let rad = r.size() / 2.0;
                    painter.add(egui::epaint::EllipseShape {
                        center: c,
                        radius: rad,
                        fill: fill.unwrap_or(Color32::TRANSPARENT),
                        stroke: Stroke::new(1.0, frame.unwrap_or(Color32::BLACK)),
                        angle: 0.0,
                    });
                }
                geometry::ShapeKind::Line { .. }
                | geometry::ShapeKind::Polyline(_)
                | geometry::ShapeKind::Polygon(_)
                | geometry::ShapeKind::Bezier(_) => {
                    let off = req.page.offset_of(id);
                    let pts: Vec<Pos2> = access::points(e)
                        .iter()
                        .map(|p| {
                            req.xf
                                .to_screen(f64::from(p.x) + off.x, f64::from(p.y) + off.y)
                        })
                        .collect();
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(1.0, frame.unwrap_or(Color32::BLACK)),
                    ));
                }
                _ => {
                    if let Some(f) = fill {
                        painter.rect_filled(r, 0.0, f);
                    }
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0, frame.unwrap_or(pal.border_strong)),
                        egui::StrokeKind::Inside,
                    );
                    if !matches!(
                        e.type_name(),
                        "VisuFbElemSimple"
                            | "VisuFbElemButton"
                            | "VisuFbLabel"
                            | "VisuFbElemTextfield"
                    ) && r.width() > 20.0
                        && r.height() > 20.0
                    {
                        crate::icons::paint_element(
                            &painter,
                            e.type_name(),
                            visusys_model::props::variant_of(e).as_deref(),
                            r.center(),
                            (r.height().min(r.width()) * 0.5).clamp(12.0, 32.0),
                            pal.text3,
                        );
                    }
                }
            }
            if let Some(t) = access::text(e).filter(|t| !t.is_empty()) {
                let tp = access::text_properties(repo, e);
                let size =
                    (tp.font.as_ref().map_or(12, |f| f.size.max(6)) as f32 * req.xf.zoom).max(4.0);
                let col = tp
                    .font
                    .as_ref()
                    .map(|f| argb(f.color.resolve(&lookup) | 0xFF00_0000))
                    .unwrap_or(Color32::BLACK);
                painter.with_clip_rect(r.intersect(req.clip)).text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    t,
                    egui::FontId::proportional(size),
                    col,
                );
            }
        }
    }
}

// ------------------------------------------------------------------ gdi+

#[cfg(all(windows, feature = "gdi-render"))]
mod gdi {
    use std::sync::Arc;

    use egui::{Color32, ColorImage, Painter, Rect, TextureHandle, TextureOptions, pos2};
    use visusys_model::geometry::RectF;
    use visusys_model::{ElemId, PageId};
    use visusys_render::scene::{DrawItem, Scene, SceneBuilder, StyleContext};
    use visusys_render::service::{
        PageRenderer, RegionKind, RenderJob, RenderedRegion, Viewport, render_page_bgra,
    };
    use visusys_render::{ElementKey, Rect as WRect};

    use super::{CanvasBackend, Fidelity, PaintRequest};
    use crate::theme::Pal;

    struct Layer {
        tex: TextureHandle,
        /// World rectangle the texture covers.
        world: WRect,
    }

    /// GDI+ rendering through `visusys-render`.
    pub struct GdiBackend {
        ctx: egui::Context,
        images: Arc<visusys_render::images::StyleImageProvider>,
        renderer: Option<PageRenderer>,
        builder: Option<(String, SceneBuilder)>,
        scene: Option<(PageId, u64, Arc<Scene>)>,
        page_layer: Option<Layer>,
        page_vp: Option<Viewport>,
        drag_layer: Option<Layer>,
        /// What was last submitted: (page, revision, viewport, exclude).
        submitted: Option<(PageId, u64, Viewport, Vec<ElementKey>)>,
        drag_submitted: Option<(u64, Vec<ElementKey>, Viewport)>,
        pending_dirty: Vec<WRect>,
        outstanding: u32,
    }

    impl GdiBackend {
        pub fn new(ctx: &egui::Context, sync: bool) -> Self {
            let images = Arc::new(visusys_render::images::StyleImageProvider::new());
            let renderer = (!sync).then(|| {
                let c = ctx.clone();
                PageRenderer::new(images.clone(), Some(Box::new(move || c.request_repaint())))
            });
            GdiBackend {
                ctx: ctx.clone(),
                images,
                renderer,
                builder: None,
                scene: None,
                page_layer: None,
                page_vp: None,
                drag_layer: None,
                submitted: None,
                drag_submitted: None,
                pending_dirty: Vec::new(),
                outstanding: 0,
            }
        }

        fn builder(&mut self, schema: &visusys_schema::Schema, style: &str) -> &SceneBuilder {
            if self.builder.as_ref().is_none_or(|(n, _)| n != style) {
                let b = SceneBuilder::new(StyleContext::named(schema, style));
                self.builder = Some((style.to_string(), b));
                self.scene = None;
            }
            &self.builder.as_ref().expect("set above").1
        }

        fn upload(&mut self, r: RenderedRegion) {
            self.outstanding = self.outstanding.saturating_sub(1);
            let (w, h) = (r.rect.2 as usize, r.rect.3 as usize);
            if w == 0 || h == 0 {
                return;
            }
            let img = bgra_image(w, h, &r.bgra);
            let s = r.viewport.scale();
            match r.kind {
                RegionKind::Page => {
                    let world = r.viewport.world;
                    let opts = TextureOptions::LINEAR;
                    match (&mut self.page_layer, r.full) {
                        (Some(l), false) if self.page_vp.is_some_and(|v| v == r.viewport) => {
                            l.tex
                                .set_partial([r.rect.0 as usize, r.rect.1 as usize], img, opts);
                        }
                        (_, false) => { /* partial for an outdated surface: ignore */ }
                        (Some(l), true) => {
                            l.tex.set(img, opts);
                            l.world = world;
                            self.page_vp = Some(r.viewport);
                        }
                        (None, true) => {
                            let tex = self.ctx.load_texture("visusys-page", img, opts);
                            self.page_layer = Some(Layer { tex, world });
                            self.page_vp = Some(r.viewport);
                        }
                    }
                }
                RegionKind::DragLayer => {
                    let vp = r.viewport;
                    let world = WRect::new(
                        vp.world.x + f64::from(r.rect.0) / s,
                        vp.world.y + f64::from(r.rect.1) / s,
                        w as f64 / s,
                        h as f64 / s,
                    );
                    match &mut self.drag_layer {
                        Some(l) => {
                            l.tex.set(img, TextureOptions::LINEAR);
                            l.world = world;
                        }
                        None => {
                            let tex =
                                self.ctx
                                    .load_texture("visusys-drag", img, TextureOptions::LINEAR);
                            self.drag_layer = Some(Layer { tex, world });
                        }
                    }
                }
            }
        }
    }

    fn bgra_image(w: usize, h: usize, bgra: &[u8]) -> ColorImage {
        let px: Vec<Color32> = bgra
            .chunks_exact(4)
            .map(|p| Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3]))
            .collect();
        ColorImage::new([w, h], px)
    }

    fn filter_hidden(items: &mut Vec<DrawItem>, hidden: &[u64]) {
        items.retain(|i| !i.source_id.is_some_and(|s| hidden.contains(&s)));
        for i in items {
            filter_hidden(&mut i.children, hidden);
        }
    }

    fn key_of(scene: &Scene, id: ElemId) -> Option<ElementKey> {
        scene
            .items
            .iter()
            .find(|i| i.source_id == Some(id.0))
            .map(|i| i.key.clone())
    }

    impl CanvasBackend for GdiBackend {
        fn name(&self) -> &'static str {
            "GDI+"
        }

        fn fidelity(&self, type_name: &str) -> Fidelity {
            match visusys_render::fidelity(type_name) {
                visusys_render::Fidelity::Exact => Fidelity::Exact,
                visusys_render::Fidelity::Approximate => Fidelity::Approximate,
                visusys_render::Fidelity::Placeholder => Fidelity::Placeholder,
            }
        }

        fn busy(&self) -> bool {
            self.outstanding > 0
        }

        fn invalidate(&mut self) {
            self.submitted = None;
            self.scene = None;
            self.drag_submitted = None;
        }

        fn set_pool_images(&mut self, images: Vec<(String, u32, u32, Vec<u8>)>) {
            for (id, w, h, px) in images {
                self.images.insert_pool(
                    &id,
                    visusys_render::images::RgbaImage {
                        width: w,
                        height: h,
                        pixels: px,
                    },
                );
            }
            self.invalidate();
        }

        #[allow(clippy::too_many_lines)]
        fn paint(&mut self, painter: &Painter, req: &PaintRequest<'_>, _pal: &Pal) {
            // 1. collect finished work
            if let Some(r) = &self.renderer {
                let mut got = Vec::new();
                while let Some(reg) = r.try_recv() {
                    got.push(reg);
                }
                for reg in got {
                    self.upload(reg);
                }
            }
            // 2. scene for this page / revision
            let need_scene = self
                .scene
                .as_ref()
                .is_none_or(|(p, rev, _)| *p != req.page_id || *rev != req.revision);
            if need_scene {
                let page_changed = self
                    .scene
                    .as_ref()
                    .is_none_or(|(p, _, _)| *p != req.page_id);
                let hidden: Vec<u64> = req
                    .page
                    .all_ids()
                    .into_iter()
                    .filter(|&i| req.page.element(i).is_some_and(|e| e.editor.hidden))
                    .map(|i| i.0)
                    .collect();
                let b = self.builder(req.schema, req.style).clone();
                let mut scene = b.build_model_page(req.page, req.revision);
                if !hidden.is_empty() {
                    filter_hidden(&mut scene.items, &hidden);
                }
                match (&req.dirty, page_changed) {
                    (Some(d), false) if self.submitted.is_some() => {
                        self.pending_dirty.extend(
                            d.iter()
                                .map(|r| WRect::new(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0)),
                        );
                    }
                    _ => {
                        self.pending_dirty.clear();
                        self.submitted = None;
                    }
                }
                if page_changed {
                    self.page_layer = None;
                    self.page_vp = None;
                }
                self.scene = Some((req.page_id, req.revision, Arc::new(scene)));
            }
            let Some((_, _, scene)) = self.scene.clone() else {
                return;
            };
            // 3. viewport: visible part of the page, aligned to device pixels
            let s = f64::from(req.xf.zoom) * f64::from(req.ppp);
            let (pw, ph) = scene.size;
            let tl = req.xf.to_page(req.clip.min);
            let br = req.xf.to_page(req.clip.max);
            let vx0 = tl.0.max(0.0);
            let vy0 = tl.1.max(0.0);
            let vx1 = br.0.min(f64::from(pw));
            let vy1 = br.1.min(f64::from(ph));
            if vx1 <= vx0 || vy1 <= vy0 {
                return;
            }
            let dx0 = (vx0 * s).floor();
            let dy0 = (vy0 * s).floor();
            let dx1 = (vx1 * s).ceil();
            let dy1 = (vy1 * s).ceil();
            let vp = Viewport {
                world: WRect::new(dx0 / s, dy0 / s, (dx1 - dx0) / s, (dy1 - dy0) / s),
                zoom: f64::from(req.xf.zoom),
                device_scale: f64::from(req.ppp),
            };
            let exclude: Vec<ElementKey> = req
                .drag
                .map(|(ids, _)| ids.iter().filter_map(|&i| key_of(&scene, i)).collect())
                .unwrap_or_default();
            // 4. submit when anything changed
            let state = (req.page_id, req.revision, vp, exclude.clone());
            if self.submitted.as_ref() != Some(&state) {
                let same_view = self
                    .submitted
                    .as_ref()
                    .is_some_and(|(p, _, v, x)| *p == req.page_id && *v == vp && *x == exclude);
                let dirty = (same_view && !self.pending_dirty.is_empty())
                    .then(|| std::mem::take(&mut self.pending_dirty));
                self.pending_dirty.clear();
                match &self.renderer {
                    Some(r) => {
                        r.submit(RenderJob {
                            scene: scene.clone(),
                            viewport: vp,
                            dirty,
                            exclude: exclude.clone(),
                        });
                        self.outstanding += 1;
                    }
                    None => {
                        let provider: Arc<dyn visusys_render::ImageProvider> = self.images.clone();
                        if let Ok((bgra, w, h, _)) = render_page_bgra(&scene, &vp, Some(provider)) {
                            self.outstanding += 1;
                            self.upload(RenderedRegion {
                                job: 0,
                                revision: scene.revision,
                                kind: RegionKind::Page,
                                viewport: vp,
                                viewport_size: (w, h),
                                rect: (0, 0, w, h),
                                full: true,
                                bgra,
                                paint_time: std::time::Duration::ZERO,
                            });
                        }
                    }
                }
                self.submitted = Some(state);
            }
            // drag layer: rendered once per gesture at offset 0, moved on the GPU
            match req.drag {
                Some(_) if !exclude.is_empty() => {
                    let st = (req.revision, exclude.clone(), vp);
                    if self.drag_submitted.as_ref() != Some(&st)
                        && let Some(r) = &self.renderer
                    {
                        r.submit_drag_layer(scene.clone(), exclude.clone(), (0.0, 0.0), vp);
                        self.outstanding += 1;
                        self.drag_submitted = Some(st);
                    }
                }
                _ => {
                    self.drag_submitted = None;
                    self.drag_layer = None;
                }
            }
            // 5. paint
            let page_screen =
                req.xf
                    .rect_to_screen(RectF::new(0.0, 0.0, f64::from(pw), f64::from(ph)));
            let p = painter.with_clip_rect(page_screen.intersect(req.clip));
            let to_screen = |w: &WRect| {
                Rect::from_min_max(
                    req.xf.to_screen(w.x, w.y),
                    req.xf.to_screen(w.x + w.w, w.y + w.h),
                )
            };
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            match &self.page_layer {
                Some(l) => {
                    // background behind not-yet-rendered strips
                    p.rect_filled(page_screen, 0.0, Color32::WHITE);
                    p.image(l.tex.id(), to_screen(&l.world), uv, Color32::WHITE);
                }
                None => {
                    p.rect_filled(page_screen, 0.0, Color32::WHITE);
                }
            }
            if let (Some((_, off)), Some(l)) = (req.drag, &self.drag_layer) {
                let r = to_screen(&l.world).translate(off * req.xf.zoom);
                painter
                    .with_clip_rect(req.clip)
                    .image(l.tex.id(), r, uv, Color32::WHITE);
            }
        }
    }
}

/// Unused-import guard for non-Windows builds.
#[allow(dead_code)]
fn _unused(_: Pos2, _: Vec2) -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 0.0))
}
