//! Canvas overlay in the CODESYS look (design-system §3): dotted two-tone
//! outlines, 7 px handles (primary blue, others dark, white rim), centre
//! marker, marquee, haloed smart guides, dot grid, rulers.

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use visusys_model::geometry::{self, PointF};
use visusys_model::{ElemId, Page};

use super::ViewXf;
use crate::theme::{Pal, ui_font};

/// Handle positions as fractions of the frame (TL, T, TR, L, R, BL, B, BR).
pub const HANDLES: [(f64, f64); 8] = [
    (0.0, 0.0),
    (0.5, 0.0),
    (1.0, 0.0),
    (0.0, 0.5),
    (1.0, 0.5),
    (0.0, 1.0),
    (0.5, 1.0),
    (1.0, 1.0),
];

/// The rotated frame corners of an element in page coordinates
/// (TL, TR, BR, BL) and its pivot.
pub fn frame_corners(page: &Page, id: ElemId) -> Option<([PointF; 4], PointF, f64)> {
    let e = page.element(id)?;
    let f = page.absolute_frame(id)?;
    let off = page.offset_of(id);
    let piv = geometry::pivot(e);
    let c = PointF::new(f64::from(piv.x) + off.x, f64::from(piv.y) + off.y);
    let a = geometry::angle(e) as f64;
    let (x0, y0, x1, y1) = (
        f64::from(f.x),
        f64::from(f.y),
        f64::from(f.x + f.w),
        f64::from(f.y + f.h),
    );
    let pts = [
        PointF::new(x0, y0),
        PointF::new(x1, y0),
        PointF::new(x1, y1),
        PointF::new(x0, y1),
    ];
    let r = |p: PointF| {
        if a == 0.0 {
            p
        } else {
            geometry::rotate(p, c, a)
        }
    };
    Some((pts.map(r), c, a))
}

/// Handle centre `k` of an element (page coordinates).
pub fn handle_pos(corners: &[PointF; 4], k: usize) -> PointF {
    let (fx, fy) = HANDLES[k];
    // bilinear over the (possibly rotated) quad
    let top = lerp(corners[0], corners[1], fx);
    let bottom = lerp(corners[3], corners[2], fx);
    lerp(top, bottom, fy)
}

fn lerp(a: PointF, b: PointF, t: f64) -> PointF {
    PointF::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn crisp(p: Pos2, ppp: f32) -> Pos2 {
    // centre of the physical pixel → 1 px lines stay sharp
    pos2(
        ((p.x * ppp).floor() + 0.5) / ppp,
        ((p.y * ppp).floor() + 0.5) / ppp,
    )
}

/// Dotted two-tone outline along a closed polygon.
pub fn dotted_outline(painter: &Painter, pts: &[Pos2], pal: &Pal) {
    let ppp = painter.pixels_per_point();
    let mut v: Vec<Pos2> = pts.iter().map(|p| crisp(*p, ppp)).collect();
    if let Some(f) = v.first().copied() {
        v.push(f);
    }
    let w = 1.0 / ppp;
    painter.add(Shape::line(v.clone(), Stroke::new(w, pal.dash_a)));
    painter.extend(Shape::dashed_line(&v, Stroke::new(w, pal.dash_b), 2.0, 2.0));
}

/// A 7 px handle with white rim.
pub fn handle(painter: &Painter, c: Pos2, fill: Color32) {
    let ppp = painter.pixels_per_point();
    let s = 7.0;
    let c = pos2((c.x * ppp).round() / ppp, (c.y * ppp).round() / ppp);
    let r = Rect::from_center_size(c, vec2(s, s));
    painter.rect_filled(r.expand(1.0), 0.0, Color32::WHITE);
    painter.rect_filled(r, 0.0, fill);
}

/// The rotation-centre marker (circle + cross) of the primary element.
pub fn centre_marker(painter: &Painter, c: Pos2, pal: &Pal) {
    painter.circle_stroke(c, 4.5, Stroke::new(3.0, pal.halo_light.gamma_multiply(0.8)));
    painter.circle_stroke(c, 4.5, Stroke::new(1.0, pal.sel));
    painter.line_segment(
        [c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)],
        Stroke::new(1.0, pal.sel),
    );
    painter.line_segment(
        [c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)],
        Stroke::new(1.0, pal.sel),
    );
}

/// A meaningful line (hover, guides): 1 px core over a 3 px light halo over
/// a 5 px dark halo.
pub fn haloed_line(painter: &Painter, pts: Vec<Pos2>, core: Color32, pal: &Pal) {
    painter.add(Shape::line(pts.clone(), Stroke::new(5.0, pal.halo_dark)));
    painter.add(Shape::line(pts.clone(), Stroke::new(3.0, pal.halo_light)));
    painter.add(Shape::line(pts, Stroke::new(1.0, core)));
}

/// Draws the selection of a page.
pub fn selection(
    painter: &Painter,
    page: &Page,
    sel: &[ElemId],
    xf: &ViewXf,
    pal: &Pal,
    show_handles: bool,
) {
    for (i, &id) in sel.iter().enumerate() {
        let Some((corners, pivot, _)) = frame_corners(page, id) else {
            continue;
        };
        let sp: Vec<Pos2> = corners.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
        dotted_outline(painter, &sp, pal);
        if show_handles {
            let fill = if i == 0 { pal.sel } else { pal.handle_fill };
            for k in 0..8 {
                let h = handle_pos(&corners, k);
                handle(painter, xf.to_screen(h.x, h.y), fill);
            }
        }
        if i == 0 {
            centre_marker(painter, xf.to_screen(pivot.x, pivot.y), pal);
        }
    }
}

/// Hover outline of an element.
pub fn hover(painter: &Painter, page: &Page, id: ElemId, xf: &ViewXf, pal: &Pal) {
    if let Some((corners, _, _)) = frame_corners(page, id) {
        let mut sp: Vec<Pos2> = corners.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
        sp.push(sp[0]);
        haloed_line(painter, sp, pal.hover, pal);
    }
}

/// The marquee rectangle.
pub fn marquee(painter: &Painter, r: Rect, pal: &Pal) {
    painter.rect_filled(r, 0.0, pal.marquee_fill);
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    dotted_outline(painter, &pts, pal);
}

/// Smart guides, distance labels and same-size hints of a snap result.
pub fn snap_result(
    painter: &Painter,
    page: &Page,
    r: Option<&visusys_edit::snap::SnapResult>,
    xf: &ViewXf,
    pal: &Pal,
) {
    let Some(r) = r else { return };
    for g in &r.guides {
        let (pos, from, to) = (f64::from(g.pos), f64::from(g.from), f64::from(g.to));
        let (a, b) = if g.vertical {
            (xf.to_screen(pos, from - 8.0), xf.to_screen(pos, to + 8.0))
        } else {
            (xf.to_screen(from - 8.0, pos), xf.to_screen(to + 8.0, pos))
        };
        haloed_line(painter, vec![a, b], pal.snap, pal);
    }
    for l in &r.labels {
        let (from, to, at) = (f64::from(l.from), f64::from(l.to), f64::from(l.at));
        let (a, b) = if l.horizontal {
            (xf.to_screen(from, at), xf.to_screen(to, at))
        } else {
            (xf.to_screen(at, from), xf.to_screen(at, to))
        };
        haloed_line(painter, vec![a, b], pal.snap, pal);
        let mid = a + (b - a) / 2.0;
        let g = painter.layout_no_wrap(l.value.to_string(), ui_font(11.0), pal.snap_text);
        let rect = Rect::from_center_size(mid, g.size() + vec2(8.0, 2.0));
        painter.rect_filled(rect, 2.0, pal.snap);
        painter.galley(rect.min + vec2(4.0, 1.0), g, pal.snap_text);
    }
    for id in &r.same_size_as {
        if let Some((c, _, _)) = frame_corners(page, *id) {
            let mut pts: Vec<Pos2> = c.iter().map(|p| xf.to_screen(p.x, p.y)).collect();
            pts.push(pts[0]);
            haloed_line(painter, pts, pal.snap, pal);
        }
    }
}

/// A small value pill near the pointer (live size / position).
pub fn pill(painter: &Painter, at: Pos2, text: &str, pal: &Pal) {
    let g = painter.layout_no_wrap(text.to_string(), ui_font(11.0), pal.snap_text);
    let r = Rect::from_min_size(at + vec2(14.0, 16.0), g.size() + vec2(10.0, 4.0));
    painter.rect_filled(r, 2.0, pal.snap);
    painter.galley(r.min + vec2(5.0, 2.0), g, pal.snap_text);
}

/// Dot grid over the visible page area.
pub fn grid(painter: &Painter, page_rect: Rect, clip: Rect, xf: &ViewXf, step: f64, pal: &Pal) {
    let mut step = step.max(1.0);
    while step * f64::from(xf.zoom) < 8.0 {
        step *= 2.0;
    }
    let vis = page_rect.intersect(clip);
    if vis.width() <= 0.0 || vis.height() <= 0.0 {
        return;
    }
    let (px0, py0) = xf.to_page(vis.min);
    let (px1, py1) = xf.to_page(vis.max);
    let ppp = painter.pixels_per_point();
    let d = 1.0 / ppp;
    let mut mesh = egui::Mesh::default();
    let mut y = (py0 / step).ceil().max(1.0) * step;
    let mut n = 0;
    while y < py1 && n < 60_000 {
        let mut x = (px0 / step).ceil().max(1.0) * step;
        while x < px1 && n < 60_000 {
            let p = xf.to_screen(x, y);
            let p = pos2((p.x * ppp).floor() / ppp, (p.y * ppp).floor() / ppp);
            mesh.add_colored_rect(
                Rect::from_min_size(p, vec2(d.max(1.0), d.max(1.0))),
                pal.grid_major,
            );
            x += step;
            n += 1;
        }
        y += step;
    }
    painter.add(Shape::mesh(mesh));
}

/// Rulers along the top and left edges of `area`.
pub fn rulers(painter: &Painter, area: Rect, xf: &ViewXf, cursor: Option<(f64, f64)>, pal: &Pal) {
    let t = 18.0;
    let top = Rect::from_min_size(area.min, vec2(area.width(), t));
    let left = Rect::from_min_size(area.min, vec2(t, area.height()));
    painter.rect_filled(top, 0.0, pal.ruler_bg);
    painter.rect_filled(left, 0.0, pal.ruler_bg);
    let z = f64::from(xf.zoom);
    let mut step = 10.0;
    while step * z < 6.0 {
        step *= 2.0;
    }
    let label_every = {
        let mut l = step * 10.0;
        while l * z < 60.0 {
            l *= 2.0;
        }
        l
    };
    let (x0, _) = xf.to_page(pos2(area.left() + t, 0.0));
    let (x1, _) = xf.to_page(pos2(area.right(), 0.0));
    let mut x = (x0 / step).floor() * step;
    while x <= x1 {
        let sx = xf.to_screen(x, 0.0).x;
        if sx >= area.left() + t {
            let major = (x / label_every).round() * label_every == x;
            let len = if major { 8.0 } else { 4.0 };
            painter.vline(
                sx,
                (top.bottom() - len)..=top.bottom(),
                Stroke::new(1.0, pal.ruler_tick),
            );
            if major {
                painter.text(
                    pos2(sx + 2.0, top.top() + 1.0),
                    Align2::LEFT_TOP,
                    format!("{x:.0}"),
                    ui_font(10.0),
                    pal.ruler_text,
                );
            }
        }
        x += step;
    }
    let (_, y0) = xf.to_page(pos2(0.0, area.top() + t));
    let (_, y1) = xf.to_page(pos2(0.0, area.bottom()));
    let mut y = (y0 / step).floor() * step;
    while y <= y1 {
        let sy = xf.to_screen(0.0, y).y;
        if sy >= area.top() + t {
            let major = (y / label_every).round() * label_every == y;
            let len = if major { 8.0 } else { 4.0 };
            painter.hline(
                (left.right() - len)..=left.right(),
                sy,
                Stroke::new(1.0, pal.ruler_tick),
            );
            if major {
                painter.text(
                    pos2(left.left() + 1.0, sy + 2.0),
                    Align2::LEFT_TOP,
                    format!("{y:.0}"),
                    ui_font(10.0),
                    pal.ruler_text,
                );
            }
        }
        y += step;
    }
    if let Some((cx, cy)) = cursor {
        let p = xf.to_screen(cx, cy);
        painter.vline(p.x, top.y_range(), Stroke::new(1.0, pal.ruler_marker));
        painter.hline(left.x_range(), p.y, Stroke::new(1.0, pal.ruler_marker));
    }
    painter.rect_filled(Rect::from_min_size(area.min, vec2(t, t)), 0.0, pal.ruler_bg);
    painter.hline(area.x_range(), top.bottom(), Stroke::new(1.0, pal.border));
    painter.vline(left.right(), area.y_range(), Stroke::new(1.0, pal.border));
}

/// Screen-space hit test of a polygon (convex quad).
pub fn quad_contains(q: &[Pos2; 4], p: Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let c = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if c != 0.0 {
            if sign == 0.0 {
                sign = c.signum();
            } else if c.signum() != sign {
                return false;
            }
        }
    }
    true
}
