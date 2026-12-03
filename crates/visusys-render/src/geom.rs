//! Small geometry and colour types shared by the scene and the painter.
//!
//! World coordinates are CODESYS page pixels (`f64`, y down). Angles are in
//! degrees, positive = clockwise on screen (CODESYS and GDI+ convention).

/// A point in world space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// X (right).
    pub x: f64,
    /// Y (down).
    pub y: f64,
}

impl Point {
    /// Creates a point.
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

/// An axis-aligned rectangle (`x`, `y` = top-left; `w`, `h` may be zero).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    /// Creates a rectangle.
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect { x, y, w, h }
    }

    /// Rectangle from two corners in any order.
    pub fn from_points(a: Point, b: Point) -> Self {
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        Rect::new(x0, y0, (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    /// Bounding box of points (`None` for an empty slice or non-finite input).
    pub fn bounding(points: &[Point]) -> Option<Self> {
        let mut it = points.iter().filter(|p| p.x.is_finite() && p.y.is_finite());
        let f = it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (f.x, f.y, f.x, f.y);
        for p in it {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    /// Right edge.
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    /// Centre.
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Same rectangle with non-negative width and height.
    pub fn normalized(&self) -> Rect {
        let (x, w) = if self.w < 0.0 {
            (self.x + self.w, -self.w)
        } else {
            (self.x, self.w)
        };
        let (y, h) = if self.h < 0.0 {
            (self.y + self.h, -self.h)
        } else {
            (self.y, self.h)
        };
        Rect::new(x, y, w, h)
    }

    /// Grows the rectangle by `d` on every side.
    pub fn inflate(&self, d: f64) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    /// Smallest rectangle containing both.
    pub fn union(&self, o: &Rect) -> Rect {
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = self.right().max(o.right());
        let y1 = self.bottom().max(o.bottom());
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Intersection (`None` if disjoint or touching only).
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    /// `true` if the rectangles overlap (with positive area).
    pub fn intersects(&self, o: &Rect) -> bool {
        self.intersect(o).is_some()
    }

    /// `true` if all four values are finite.
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    /// The four corners (TL, TR, BR, BL).
    pub fn corners(&self) -> [Point; 4] {
        [
            Point::new(self.x, self.y),
            Point::new(self.right(), self.y),
            Point::new(self.right(), self.bottom()),
            Point::new(self.x, self.bottom()),
        ]
    }

    /// Rounds outwards to whole pixels.
    pub fn round_out(&self) -> Rect {
        let x0 = self.x.floor();
        let y0 = self.y.floor();
        Rect::new(x0, y0, self.right().ceil() - x0, self.bottom().ceil() - y0)
    }
}

/// A 2D affine transform in GDI+ matrix order:
/// `x' = m11·x + m21·y + dx`, `y' = m12·x + m22·y + dy`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    /// m11.
    pub m11: f64,
    /// m12.
    pub m12: f64,
    /// m21.
    pub m21: f64,
    /// m22.
    pub m22: f64,
    /// Translation x.
    pub dx: f64,
    /// Translation y.
    pub dy: f64,
}

impl Default for Affine {
    fn default() -> Self {
        Affine::IDENTITY
    }
}

impl Affine {
    /// Identity.
    pub const IDENTITY: Affine = Affine {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    /// Translation.
    pub fn translate(dx: f64, dy: f64) -> Affine {
        Affine {
            dx,
            dy,
            ..Affine::IDENTITY
        }
    }

    /// Uniform/non-uniform scale about the origin.
    pub fn scale(sx: f64, sy: f64) -> Affine {
        Affine {
            m11: sx,
            m22: sy,
            ..Affine::IDENTITY
        }
    }

    /// Rotation by `deg` degrees clockwise on screen (y down) about `pivot`.
    pub fn rotate_about(deg: f64, pivot: Point) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        // rotate about origin: x' = c x - s y, y' = s x + c y
        let r = Affine {
            m11: c,
            m12: s,
            m21: -s,
            m22: c,
            dx: 0.0,
            dy: 0.0,
        };
        Affine::translate(pivot.x, pivot.y)
            .then_after(&r)
            .then_after(&Affine::translate(-pivot.x, -pivot.y))
    }

    /// `self ∘ inner`: applies `inner` first, then `self`.
    pub fn then_after(&self, inner: &Affine) -> Affine {
        let a = self;
        let b = inner;
        Affine {
            m11: a.m11 * b.m11 + a.m21 * b.m12,
            m12: a.m12 * b.m11 + a.m22 * b.m12,
            m21: a.m11 * b.m21 + a.m21 * b.m22,
            m22: a.m12 * b.m21 + a.m22 * b.m22,
            dx: a.m11 * b.dx + a.m21 * b.dy + a.dx,
            dy: a.m12 * b.dx + a.m22 * b.dy + a.dy,
        }
    }

    /// Transforms a point.
    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.m11 * p.x + self.m21 * p.y + self.dx,
            self.m12 * p.x + self.m22 * p.y + self.dy,
        )
    }

    /// `true` if this is (numerically) the identity.
    pub fn is_identity(&self) -> bool {
        *self == Affine::IDENTITY
    }

    /// `true` if the transform only translates and scales positively.
    pub fn is_axis_aligned(&self) -> bool {
        self.m12 == 0.0 && self.m21 == 0.0 && self.m11 > 0.0 && self.m22 > 0.0
    }

    /// Bounding box of a transformed rectangle.
    pub fn transform_rect_bounds(&self, r: &Rect) -> Rect {
        let pts = r.corners().map(|p| self.apply(p));
        Rect::bounding(&pts).unwrap_or_default()
    }

    /// Inverse (`None` if singular).
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.m11 * self.m22 - self.m12 * self.m21;
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let i11 = self.m22 / det;
        let i12 = -self.m12 / det;
        let i21 = -self.m21 / det;
        let i22 = self.m11 / det;
        Some(Affine {
            m11: i11,
            m12: i12,
            m21: i21,
            m22: i22,
            dx: -(i11 * self.dx + i21 * self.dy),
            dy: -(i12 * self.dx + i22 * self.dy),
        })
    }
}

/// A colour as `0xAARRGGBB` (CODESYS and GDI+ order, not premultiplied).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Argb(pub u32);

impl Argb {
    /// Opaque black.
    pub const BLACK: Argb = Argb(0xFF00_0000);
    /// Opaque white.
    pub const WHITE: Argb = Argb(0xFFFF_FFFF);
    /// Fully transparent.
    pub const TRANSPARENT: Argb = Argb(0);

    /// Alpha.
    pub fn a(self) -> u8 {
        (self.0 >> 24) as u8
    }
    /// Red.
    pub fn r(self) -> u8 {
        (self.0 >> 16) as u8
    }
    /// Green.
    pub fn g(self) -> u8 {
        (self.0 >> 8) as u8
    }
    /// Blue.
    pub fn b(self) -> u8 {
        self.0 as u8
    }
    /// From components.
    pub fn from_argb(a: u8, r: u8, g: u8, b: u8) -> Argb {
        Argb(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
    }
    /// `true` if fully transparent.
    pub fn is_transparent(self) -> bool {
        self.a() == 0
    }
    /// Same colour with another alpha.
    pub fn with_alpha(self, a: u8) -> Argb {
        Argb((self.0 & 0x00FF_FFFF) | ((a as u32) << 24))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_clockwise_about_pivot() {
        let t = Affine::rotate_about(90.0, Point::new(10.0, 10.0));
        let p = t.apply(Point::new(20.0, 10.0));
        assert!(
            (p.x - 10.0).abs() < 1e-9 && (p.y - 20.0).abs() < 1e-9,
            "{p:?}"
        );
        let inv = t.inverse().unwrap();
        let q = inv.apply(p);
        assert!((q.x - 20.0).abs() < 1e-9 && (q.y - 10.0).abs() < 1e-9);
    }

    #[test]
    fn rect_ops() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 10.0, 10.0);
        assert_eq!(a.intersect(&b), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
        assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 15.0, 15.0));
        assert_eq!(
            Rect::new(5.0, 5.0, -5.0, -5.0).normalized(),
            Rect::new(0.0, 0.0, 5.0, 5.0)
        );
    }
}
