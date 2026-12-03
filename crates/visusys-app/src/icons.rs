//! Crisp SVG icons at device scale.
//!
//! Icons are rasterised white at *physical* pixel size (`pt × pixels_per_point`)
//! with `visusys-assets` (resvg), uploaded once per size and tinted when
//! painted; the destination rectangle is snapped to whole physical pixels so
//! 1 px strokes stay sharp at 100 / 125 / 150 %.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions, pos2, vec2};
use visusys_assets::{Icon, Rgba8, rasterize};

#[derive(Default)]
struct Store {
    tex: HashMap<(usize, u32), Option<TextureHandle>>,
}

type Shared = Arc<Mutex<Store>>;

fn store(ctx: &Context) -> Shared {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(Id::unique("visusys-icon-store"), Shared::default)
            .clone()
    })
}

/// Texture of an SVG at `pt` logical pixels (rasterised at device scale).
pub fn texture(ctx: &Context, svg: &'static str, pt: f32) -> Option<egui::TextureId> {
    let ppp = ctx.pixels_per_point();
    let px = (pt * ppp).round().max(1.0) as u32;
    let key = (svg.as_ptr() as usize, px);
    let st = store(ctx);
    let mut g = st.lock().ok()?;
    let entry = g.tex.entry(key).or_insert_with(|| {
        let img = rasterize(svg, px, Rgba8::WHITE).ok()?;
        let ci = egui::ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            &img.pixels,
        );
        Some(ctx.load_texture(format!("icon-{}-{px}", key.0), ci, TextureOptions::LINEAR))
    });
    entry.as_ref().map(TextureHandle::id)
}

/// Snaps a square of `pt` logical pixels centred at `c` to physical pixels.
pub fn snapped_rect(ctx: &Context, c: Pos2, pt: f32) -> Rect {
    let ppp = ctx.pixels_per_point();
    let px = (pt * ppp).round();
    let x = ((c.x * ppp) - px / 2.0).round() / ppp;
    let y = ((c.y * ppp) - px / 2.0).round() / ppp;
    Rect::from_min_size(pos2(x, y), vec2(px / ppp, px / ppp))
}

/// Paints an SVG centred at `c` with `pt` size and `tint`.
pub fn paint_svg(painter: &Painter, svg: &'static str, c: Pos2, pt: f32, tint: Color32) {
    let ctx = painter.ctx();
    if let Some(t) = texture(ctx, svg, pt) {
        let r = snapped_rect(ctx, c, pt);
        painter.image(
            t,
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            tint,
        );
    }
}

/// Paints a UI icon centred at `c`.
pub fn paint(painter: &Painter, icon: Icon, c: Pos2, pt: f32, tint: Color32) {
    paint_svg(painter, icon.svg(), c, pt, tint);
}

/// Paints a toolbox element icon centred at `c`.
pub fn paint_element(
    painter: &Painter,
    type_name: &str,
    variant: Option<&str>,
    c: Pos2,
    pt: f32,
    tint: Color32,
) {
    let svg = visusys_assets::element_icon_svg(type_name, variant);
    paint_svg(painter, svg, c, pt, tint);
}

/// Pre-rasterises every UI icon at the sizes used by the shell (called once
/// after start-up so the first interactions do not stall).
pub fn warm_up(ctx: &Context) {
    for &i in Icon::ALL {
        let _ = texture(ctx, i.svg(), 16.0);
    }
}

/// The emblem (logo) at `pt`.
pub fn paint_logo(painter: &Painter, c: Pos2, pt: f32) {
    let px = (pt * painter.ctx().pixels_per_point()).round() as u32;
    let svg = visusys_assets::app_icon::mark_svg_for(px);
    paint_svg(painter, svg, c, pt, Color32::WHITE);
}
