//! Geometry: frame rectangles, points, rotation, the element-level geometry
//! transforms (translate, set frame, set points) and pure hit-testing.
//!
//! Coordinates are CODESYS pixels, y pointing down. An element's stored
//! coordinates are relative to its parent group (page-absolute for top-level
//! elements); [`crate::Page`] adds the group offsets.
//!
//! Rotation: member `m_StaticPosition.m_iAngle` (degrees) rotates the
//! element **clockwise on screen** around the stored centre
//! `m_StaticCenter` (verified in the IDE).

use serde::{Deserialize, Serialize};
use visusys_archive::Node;

use crate::element::Element;
use crate::ids;
use crate::tree;
pub use crate::value::Point;

/// An integer rectangle (x, y, width, height).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// Creates a rectangle.
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }

    /// Centre as CODESYS computes it (`x + w/2`, integer division).
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2, self.y + self.h / 2)
    }

    /// Translated copy.
    pub fn translated(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// As float bounds.
    pub fn to_f(&self) -> RectF {
        RectF::new(
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.x) + f64::from(self.w),
            f64::from(self.y) + f64::from(self.h),
        )
    }

    /// Bounding box of points (`None` for no points).
    pub fn bounding(points: &[Point]) -> Option<Rect> {
        let x0 = points.iter().map(|p| p.x).min()?;
        let y0 = points.iter().map(|p| p.y).min()?;
        let x1 = points.iter().map(|p| p.x).max()?;
        let y1 = points.iter().map(|p| p.y).max()?;
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

/// A floating point point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PointF {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
}

impl PointF {
    /// Creates a point.
    pub fn new(x: f64, y: f64) -> Self {
        PointF { x, y }
    }
}

impl From<Point> for PointF {
    fn from(p: Point) -> Self {
        PointF::new(f64::from(p.x), f64::from(p.y))
    }
}

/// Floating point bounds `[x0, x1] × [y0, y1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RectF {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

impl RectF {
    /// Creates bounds (normalised so that `x0 <= x1`, `y0 <= y1`).
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        RectF {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }

    /// Bounds of points.
    pub fn of_points(pts: &[PointF]) -> Option<RectF> {
        let mut it = pts.iter();
        let f = it.next()?;
        let mut r = RectF::new(f.x, f.y, f.x, f.y);
        for p in it {
            r.x0 = r.x0.min(p.x);
            r.y0 = r.y0.min(p.y);
            r.x1 = r.x1.max(p.x);
            r.y1 = r.y1.max(p.y);
        }
        Some(r)
    }

    /// Union.
    pub fn union(&self, o: &RectF) -> RectF {
        RectF::new(
            self.x0.min(o.x0),
            self.y0.min(o.y0),
            self.x1.max(o.x1),
            self.y1.max(o.y1),
        )
    }

    /// `true` if the rectangles overlap (touching counts).
    pub fn intersects(&self, o: &RectF) -> bool {
        self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1
    }

    /// `true` if `o` lies completely inside.
    pub fn contains_rect(&self, o: &RectF) -> bool {
        o.x0 >= self.x0 && o.x1 <= self.x1 && o.y0 >= self.y0 && o.y1 <= self.y1
    }

    /// `true` if the point lies inside (borders included).
    pub fn contains(&self, p: PointF) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }

    /// Expanded by `d` on every side.
    pub fn inflate(&self, d: f64) -> RectF {
        RectF::new(self.x0 - d, self.y0 - d, self.x1 + d, self.y1 + d)
    }

    /// Integer rectangle enclosing the bounds.
    pub fn to_rect(&self) -> Rect {
        let x0 = self.x0.floor() as i32;
        let y0 = self.y0.floor() as i32;
        let x1 = self.x1.ceil() as i32;
        let y1 = self.y1.ceil() as i32;
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

/// Bounds of a set of optional rectangles.
pub fn union_all(rects: impl IntoIterator<Item = RectF>) -> Option<RectF> {
    rects.into_iter().reduce(|a, b| a.union(&b))
}

/// Rotates `p` clockwise (screen, y down) by `deg` around `c`.
pub fn rotate(p: PointF, c: PointF, deg: f64) -> PointF {
    if deg == 0.0 {
        return p;
    }
    let (s, co) = deg.to_radians().sin_cos();
    let dx = p.x - c.x;
    let dy = p.y - c.y;
    PointF::new(c.x + dx * co - dy * s, c.y + dx * s + dy * co)
}

// ------------------------------------------------------------------ element

/// The base path of the point array of an element (`m_StaticPosition` for
/// polygons, `m_StaticPositionPolygon` for lines), if it has point members.
pub fn points_base(e: &Element) -> Option<&'static str> {
    ["m_StaticPosition", "m_StaticPositionPolygon"]
        .into_iter()
        .find(|b| e.has_member(Element::point_id(b, 0, false)))
}

/// The points of a points-based element (empty for others).
pub fn points(e: &Element) -> Vec<Point> {
    let Some(base) = points_base(e) else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for k in 0..4096 {
        let (Some(x), Some(y)) = (
            e.member_i64(Element::point_id(base, k, false)),
            e.member_i64(Element::point_id(base, k, true)),
        ) else {
            break;
        };
        v.push(Point::new(x as i32, y as i32));
    }
    v
}

fn member_i32(e: &Element, id: u32) -> Option<i32> {
    e.member_i64(id).map(|v| v as i32)
}

/// The stored `X/Y/Width/Height` members (missing ones as 0).
pub fn stored_rect(e: &Element) -> Rect {
    Rect::new(
        member_i32(e, ids::X).unwrap_or(0),
        member_i32(e, ids::Y).unwrap_or(0),
        member_i32(e, ids::WIDTH).unwrap_or(0),
        member_i32(e, ids::HEIGHT).unwrap_or(0),
    )
}

/// The frame rectangle (parent-relative): the bounding box of the points
/// for points-based elements, else the position members.
pub fn frame(e: &Element) -> Rect {
    let pts = points(e);
    Rect::bounding(&pts).unwrap_or_else(|| stored_rect(e))
}

/// Static rotation in degrees (clockwise).
pub fn angle(e: &Element) -> i64 {
    e.member_i64(ids::ANGLE).unwrap_or(0)
}

/// The rotation pivot (stored centre; the frame centre if no centre is
/// stored — note that CODESYS itself would use (0,0) for a missing centre,
/// which is why the model always writes one).
pub fn pivot(e: &Element) -> Point {
    match (e.member_i64(ids::CENTER_X), e.member_i64(ids::CENTER_Y)) {
        (Some(x), Some(y)) => Point::new(x as i32, y as i32),
        _ => frame(e).center(),
    }
}

/// The corner points / outline points of the element in parent coordinates
/// before rotation.
fn outline(e: &Element) -> Vec<PointF> {
    let pts = points(e);
    if !pts.is_empty() {
        return pts.into_iter().map(PointF::from).collect();
    }
    let r = frame(e).to_f();
    vec![
        PointF::new(r.x0, r.y0),
        PointF::new(r.x1, r.y0),
        PointF::new(r.x1, r.y1),
        PointF::new(r.x0, r.y1),
    ]
}

/// Rotation-aware axis-aligned bounds of the element in parent coordinates
/// translated by `offset` (the accumulated group offset).
pub fn bounds(e: &Element, offset: PointF) -> RectF {
    let deg = angle(e) as f64;
    let c = PointF::from(pivot(e));
    let pts: Vec<PointF> = outline(e)
        .into_iter()
        .map(|p| {
            let q = rotate(p, c, deg);
            PointF::new(q.x + offset.x, q.y + offset.y)
        })
        .collect();
    RectF::of_points(&pts).unwrap_or_default()
}

/// The basic shape of an element for hit-testing and rendering decisions.
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeKind {
    /// Rectangle.
    Rectangle,
    /// Rounded rectangle with corner radius.
    RoundedRectangle {
        /// Radius in pixels.
        radius: i32,
    },
    /// Ellipse inscribed in the frame.
    Ellipse,
    /// A straight line between two points.
    Line {
        /// Start.
        a: Point,
        /// End.
        b: Point,
    },
    /// Closed polygon.
    Polygon(Vec<Point>),
    /// Open polyline.
    Polyline(Vec<Point>),
    /// Bézier curve through control points (hit-tested as polyline).
    Bezier(Vec<Point>),
    /// Pie (hit-tested by its frame).
    Pie,
    /// A group (hit-tested through its children).
    Group,
    /// Any complex control (hit-tested by its frame).
    Control,
}

/// Classifies an element.
pub fn shape_kind(e: &Element) -> ShapeKind {
    let ty = e.type_name().to_ascii_lowercase();
    let shape = e.member_str(ids::SHAPE).unwrap_or("");
    match ty.as_str() {
        "visufbelemsimple" => match shape {
            "VISU_ST_ROUNDRECT" => ShapeKind::RoundedRectangle {
                radius: member_i32(e, ids::RADIUS).unwrap_or(5),
            },
            "VISU_ST_CIRCLE" => ShapeKind::Ellipse,
            _ => ShapeKind::Rectangle,
        },
        "visufbelemline" => {
            let p = points(e);
            match (p.first(), p.get(1)) {
                (Some(a), Some(b)) => ShapeKind::Line { a: *a, b: *b },
                _ => ShapeKind::Rectangle,
            }
        }
        "visufbelempolygon" => {
            let p = points(e);
            match shape {
                "VISU_PT_POLYLINE" => ShapeKind::Polyline(p),
                "VISU_PT_POLYBEZIERS" => ShapeKind::Bezier(p),
                _ => ShapeKind::Polygon(p),
            }
        }
        "visufbelempie" => ShapeKind::Pie,
        "visufbgroup" => ShapeKind::Group,
        _ => ShapeKind::Control,
    }
}

fn dist_to_segment(p: PointF, a: PointF, b: PointF) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

fn near_polyline(p: PointF, pts: &[PointF], tol: f64, closed: bool) -> bool {
    let n = pts.len();
    if n == 1 {
        return dist_to_segment(p, pts[0], pts[0]) <= tol;
    }
    let segs = if closed { n } else { n.saturating_sub(1) };
    (0..segs).any(|i| dist_to_segment(p, pts[i], pts[(i + 1) % n]) <= tol)
}

fn inside_polygon(p: PointF, pts: &[PointF]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Hit-tests a page point against an element whose parent coordinates are
/// offset by `offset`. `tol` is the pick tolerance in pixels (used for lines
/// and outlines). Groups are not resolved here (see [`crate::Page::pick`]).
pub fn hit_test(e: &Element, offset: PointF, p: PointF, tol: f64) -> bool {
    // into the element's unrotated parent-relative frame
    let local = PointF::new(p.x - offset.x, p.y - offset.y);
    let local = rotate(local, PointF::from(pivot(e)), -(angle(e) as f64));
    let r = frame(e).to_f();
    match shape_kind(e) {
        ShapeKind::Rectangle | ShapeKind::Pie | ShapeKind::Control | ShapeKind::Group => {
            r.inflate(tol).contains(local)
        }
        ShapeKind::RoundedRectangle { radius } => {
            if !r.inflate(tol).contains(local) {
                return false;
            }
            let rad = f64::from(radius)
                .min((r.x1 - r.x0) / 2.0)
                .min((r.y1 - r.y0) / 2.0)
                .max(0.0);
            let cx = local.x.clamp(r.x0 + rad, r.x1 - rad);
            let cy = local.y.clamp(r.y0 + rad, r.y1 - rad);
            ((local.x - cx).powi(2) + (local.y - cy).powi(2)).sqrt() <= rad + tol
        }
        ShapeKind::Ellipse => {
            let rx = (r.x1 - r.x0) / 2.0 + tol;
            let ry = (r.y1 - r.y0) / 2.0 + tol;
            if rx <= 0.0 || ry <= 0.0 {
                return false;
            }
            let cx = (r.x0 + r.x1) / 2.0;
            let cy = (r.y0 + r.y1) / 2.0;
            ((local.x - cx) / rx).powi(2) + ((local.y - cy) / ry).powi(2) <= 1.0
        }
        ShapeKind::Line { a, b } => {
            let w = e.member_i64(ids::LINE_ELEMENT_WIDTH).unwrap_or(1).max(1) as f64;
            dist_to_segment(local, a.into(), b.into()) <= tol.max(w / 2.0)
        }
        ShapeKind::Polygon(pts) => {
            let pf: Vec<PointF> = pts.into_iter().map(PointF::from).collect();
            !pf.is_empty() && (inside_polygon(local, &pf) || near_polyline(local, &pf, tol, true))
        }
        ShapeKind::Polyline(pts) | ShapeKind::Bezier(pts) => {
            let pf: Vec<PointF> = pts.into_iter().map(PointF::from).collect();
            !pf.is_empty() && near_polyline(local, &pf, tol, false)
        }
    }
}

// ------------------------------------------------------------------ transforms

/// Maps a coordinate from an old span to a new span (rounding half away
/// from zero). A zero-sized old span keeps the offset.
pub fn map_coord(v: i32, old_origin: i32, old_size: i32, new_origin: i32, new_size: i32) -> i32 {
    if old_size == 0 {
        return new_origin + (v - old_origin);
    }
    let rel = f64::from(v - old_origin) * f64::from(new_size) / f64::from(old_size);
    new_origin + rel.round() as i32
}

fn point_type(e: &Element) -> String {
    points_base(e)
        .and_then(|b| e.member(Element::point_id(b, 0, false)))
        .and_then(Node::type_name)
        .unwrap_or("int")
        .to_string()
}

/// Writes the points of a points-based element (`base` from
/// [`points_base`]); a changed count also updates the point-array type node
/// (counter and instantiated `[k]` nodes) and removes surplus members.
/// The position members are kept equal to the bounding box if they were
/// before. Returns `true` if anything changed.
pub fn set_points(e: &mut Element, pts: &[Point]) -> bool {
    let Some(base) = points_base(e) else {
        return false;
    };
    let old = points(e);
    let old_bbox = Rect::bounding(&old);
    let xywh_consistent = old_bbox.is_some_and(|b| b == stored_rect(e));
    let ty = point_type(e);
    let mut changed = false;
    for (k, p) in pts.iter().enumerate() {
        changed |= e.set_member_i64(Element::point_id(base, k, false), i64::from(p.x), &ty);
        changed |= e.set_member_i64(Element::point_id(base, k, true), i64::from(p.y), &ty);
    }
    for k in pts.len()..old.len() {
        changed |= e.remove_member(Element::point_id(base, k, false)).is_some();
        changed |= e.remove_member(Element::point_id(base, k, true)).is_some();
    }
    if pts.len() != old.len() {
        let struct_id = visusys_schema::property_id(base);
        if let Some(n) = e.member_mut(struct_id) {
            changed |= set_point_count_in_type_node(n, base, pts.len());
        }
    }
    if xywh_consistent && let Some(b) = Rect::bounding(pts) {
        changed |= set_stored_rect(e, b);
    }
    changed
}

/// Updates the `iPointCount` counters and the instantiated `[k]` children
/// of a point-array type node (`StructuredTypeNode` → `DynamicArrayNode`).
fn set_point_count_in_type_node(n: &mut Node, base: &str, count: usize) -> bool {
    let mut changed = false;
    let Some(children) = n.field_mut("TypeNodeChildren").and_then(Node::children_mut) else {
        return false;
    };
    for c in children.iter_mut() {
        let name = tree::field_str(c, "TypeNodeName").unwrap_or("").to_string();
        if name == "iPointCount" {
            if let Some(v) = c.field_mut("BasicTypeNodeValue")
                && v.as_i64() != Some(count as i64)
            {
                changed |= v.set_i64(count as i64).is_ok();
            }
            continue;
        }
        if c.type_name() != Some(crate::ids::class::DYNAMIC_ARRAY_NODE) {
            continue;
        }
        if let Some(v) = c.at_mut("DynamicArrayNodeCounterNode/BasicTypeNodeValue")
            && v.as_i64() != Some(count as i64)
        {
            changed |= v.set_i64(count as i64).is_ok();
        }
        let template = c.field("ChildTemplate").cloned();
        let array_path = format!("{base}.{name}");
        let Some(items) = c.field_mut("TypeNodeChildren").and_then(Node::children_mut) else {
            continue;
        };
        if items.len() > count {
            items.truncate(count);
            changed = true;
        }
        while items.len() < count {
            let Some(mut t) = template.clone() else { break };
            let k = items.len();
            t.set_name(None);
            let elem_path = format!("{array_path}.[{k}]");
            if let Some(f) = t.field_mut("TypeNodeName") {
                let _ = f.set_str(format!("[{k}]"));
            }
            if let Some(f) = t.field_mut("TypeNodeIdLong") {
                let _ = f.set_i64(i64::from(visusys_schema::property_id(&elem_path)));
            }
            if let Some(grand) = t.field_mut("TypeNodeChildren").and_then(Node::children_mut) {
                for g in grand {
                    let gname = tree::field_str(g, "TypeNodeName").unwrap_or("").to_string();
                    if let Some(f) = g.field_mut("TypeNodeIdLong") {
                        let _ = f.set_i64(i64::from(visusys_schema::property_id(&format!(
                            "{elem_path}.{gname}"
                        ))));
                    }
                }
            }
            items.push(t);
            changed = true;
        }
    }
    changed
}

/// Writes `X/Y/Width/Height` (creating missing ones as `int`).
pub fn set_stored_rect(e: &mut Element, r: Rect) -> bool {
    let mut c = false;
    c |= e.set_member_i64(ids::X, i64::from(r.x), "int");
    c |= e.set_member_i64(ids::Y, i64::from(r.y), "int");
    c |= e.set_member_i64(ids::WIDTH, i64::from(r.w), "int");
    c |= e.set_member_i64(ids::HEIGHT, i64::from(r.h), "int");
    c
}

/// Writes the rotation centre (always both members, `int`).
pub fn set_pivot(e: &mut Element, p: Point) -> bool {
    let mut c = e.set_member_i64(ids::CENTER_X, i64::from(p.x), "int");
    c |= e.set_member_i64(ids::CENTER_Y, i64::from(p.y), "int");
    c
}

/// Moves the element by `(dx, dy)` in its parent's coordinates: position,
/// points and centre move together (the centre is written if it was
/// missing, because CODESYS treats a missing centre as (0,0)).
pub fn translate(e: &mut Element, dx: i32, dy: i32) -> bool {
    if dx == 0 && dy == 0 {
        return false;
    }
    let mut changed = false;
    let pts = points(e);
    let pivot_before = pivot(e);
    if pts.is_empty() {
        let r = stored_rect(e);
        changed |= e.set_member_i64(ids::X, i64::from(r.x + dx), "int");
        changed |= e.set_member_i64(ids::Y, i64::from(r.y + dy), "int");
    } else {
        let moved: Vec<Point> = pts.iter().map(|p| Point::new(p.x + dx, p.y + dy)).collect();
        changed |= set_points(e, &moved);
    }
    changed |= set_pivot(e, Point::new(pivot_before.x + dx, pivot_before.y + dy));
    changed
}

/// Sets the frame rectangle (parent coordinates): rectangle elements get
/// new position members, points are mapped proportionally from the old
/// bounding box. The centre follows: if it was the geometric centre (±1 px)
/// it becomes the new geometric centre, otherwise it is mapped like a point.
pub fn set_frame(e: &mut Element, new: Rect) -> bool {
    let old = frame(e);
    if old == new {
        return false;
    }
    let old_pivot = pivot(e);
    let gc = old.center();
    let was_centred = (old_pivot.x - gc.x).abs() <= 1 && (old_pivot.y - gc.y).abs() <= 1;
    let mut changed = false;
    let pts = points(e);
    if pts.is_empty() {
        changed |= set_stored_rect(e, new);
    } else {
        let mapped: Vec<Point> = pts
            .iter()
            .map(|p| {
                Point::new(
                    map_coord(p.x, old.x, old.w, new.x, new.w),
                    map_coord(p.y, old.y, old.h, new.y, new.h),
                )
            })
            .collect();
        changed |= set_points(e, &mapped);
    }
    let np = if was_centred {
        new.center()
    } else {
        Point::new(
            map_coord(old_pivot.x, old.x, old.w, new.x, new.w),
            map_coord(old_pivot.y, old.y, old.h, new.y, new.h),
        )
    };
    changed |= set_pivot(e, np);
    changed
}

/// Sets the static rotation angle (degrees, clockwise).
pub fn set_angle(e: &mut Element, deg: i64) -> bool {
    e.set_member_i64(ids::ANGLE, deg, "int")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_is_clockwise_on_screen() {
        let p = rotate(PointF::new(10.0, 0.0), PointF::new(0.0, 0.0), 90.0);
        assert!((p.x - 0.0).abs() < 1e-9 && (p.y - 10.0).abs() < 1e-9);
    }

    #[test]
    fn map_coord_inverse() {
        for v in -50..200 {
            let up = map_coord(v, 10, 100, 10, 150);
            assert_eq!(map_coord(up, 10, 150, 10, 100), v);
        }
    }

    #[test]
    fn polygon_inside() {
        let sq = [
            PointF::new(0.0, 0.0),
            PointF::new(10.0, 0.0),
            PointF::new(10.0, 10.0),
            PointF::new(0.0, 10.0),
        ];
        assert!(inside_polygon(PointF::new(5.0, 5.0), &sq));
        assert!(!inside_polygon(PointF::new(15.0, 5.0), &sq));
        assert!(near_polyline(PointF::new(5.0, 0.5), &sq, 1.0, false));
    }
}
