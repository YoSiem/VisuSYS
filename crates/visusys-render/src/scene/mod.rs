//! Renderer-independent display list.
//!
//! A [`Scene`] is an ordered list of [`DrawItem`]s (z-order, bottom first),
//! one per visual element, each with resolved drawing operations
//! ([`DrawOp`]) in element-local coordinates, a local→world transform and a
//! world-space bounding box. Styles, defaults and CODESYS editor display
//! rules are already applied by the [`SceneBuilder`]; the painter only
//! draws. This module is pure Rust (no GDI+ types) and works on any OS.

mod build;
mod build_controls;
mod from_model;
pub mod ids;
mod style;

pub use build::SceneBuilder;
pub use style::StyleContext;

use crate::fidelity::Fidelity;
use crate::geom::{Affine, Argb, Point, Rect};

/// Identifies an element in a page: the index path through groups
/// (`[3]` = 4th top-level element, `[3, 0]` = its first child).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ElementKey(pub Vec<u32>);

impl ElementKey {
    /// Key of a top-level element.
    pub fn top(i: u32) -> Self {
        ElementKey(vec![i])
    }
    /// Key of child `i` of `self`.
    pub fn child(&self, i: u32) -> Self {
        let mut v = self.0.clone();
        v.push(i);
        ElementKey(v)
    }
}

/// Dash style of a stroke (CODESYS `PS_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineDash {
    /// `PS_SOLID`.
    Solid,
    /// `PS_DASH`.
    Dash,
    /// `PS_DOT`.
    Dot,
    /// `PS_DASHDOT`.
    DashDot,
    /// `PS_DASHDOTDOT`.
    DashDotDot,
}

/// A stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    /// Colour.
    pub color: Argb,
    /// Width in world pixels (CODESYS width 0 is stored as 1).
    pub width: f64,
    /// Dash style.
    pub dash: LineDash,
}

/// Gradient kind (`m_GradientData` type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientKind {
    /// 0: linear, colour 1 → colour 2 along `angle`.
    Linear,
    /// 1: radial, colour 1 at the centre, colour 2 at the border.
    Radial,
    /// 2: axial, colour 1 at both ends, colour 2 in the middle.
    Axial,
}

/// A gradient fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    /// Kind.
    pub kind: GradientKind,
    /// First colour.
    pub c1: Argb,
    /// Second colour.
    pub c2: Argb,
    /// Angle in degrees (0 = left→right, 90 = top→bottom).
    pub angle: f64,
    /// Centre for radial gradients in percent of the box (50/50 = middle).
    pub center: Point,
}

/// A fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    /// Solid colour.
    Solid(Argb),
    /// Gradient over the shape's bounding box.
    Gradient(Gradient),
}

/// Geometry of a shape (element-local coordinates).
#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    /// Rectangle; frame on the edges `x`, `x+w`.
    Rect(Rect),
    /// Rounded rectangle with corner radii.
    RoundRect {
        /// Box.
        rect: Rect,
        /// Horizontal radius.
        rx: f64,
        /// Vertical radius.
        ry: f64,
    },
    /// Ellipse inscribed in the rectangle.
    Ellipse(Rect),
    /// Pie (GDI+ angles: degrees clockwise from 3 o'clock).
    Pie {
        /// Ellipse box.
        rect: Rect,
        /// Start angle.
        start: f64,
        /// Sweep (clockwise).
        sweep: f64,
    },
    /// Elliptic arc (open), GDI+ angles.
    Arc {
        /// Ellipse box.
        rect: Rect,
        /// Start angle.
        start: f64,
        /// Sweep.
        sweep: f64,
    },
    /// Closed polygon.
    Polygon(Vec<Point>),
    /// Open polyline.
    Polyline(Vec<Point>),
    /// Cubic Bézier chain (`1 + 3n` points; remaining points are joined with
    /// straight lines, as CODESYS does).
    Bezier(Vec<Point>),
    /// A single line segment.
    Line(Point, Point),
}

impl Geom {
    /// Local bounding box of the geometry (without stroke).
    pub fn bounds(&self) -> Rect {
        match self {
            Geom::Rect(r) | Geom::Ellipse(r) => r.normalized(),
            Geom::RoundRect { rect, .. } | Geom::Pie { rect, .. } | Geom::Arc { rect, .. } => {
                rect.normalized()
            }
            Geom::Polygon(p) | Geom::Polyline(p) | Geom::Bezier(p) => {
                Rect::bounding(p).unwrap_or_default()
            }
            Geom::Line(a, b) => Rect::from_points(*a, *b),
        }
    }
}

/// A filled and/or stroked shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeOp {
    /// Geometry.
    pub geom: Geom,
    /// Fill (`None` = hollow).
    pub fill: Option<Fill>,
    /// Stroke (`None` = no frame).
    pub stroke: Option<Stroke>,
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    /// `LEFT`.
    Left,
    /// `HCENTER`.
    Center,
    /// `RIGHT`.
    Right,
}

/// Vertical text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    /// `TOP`.
    Top,
    /// `VCENTER`.
    Center,
    /// `BOTTOM`.
    Bottom,
}

/// Text format (`VisuEnumTextFlag`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFormat {
    /// `NONE`: single line per paragraph, clipped at the element.
    Clip,
    /// `LINEBREAK`: word wrap.
    LineBreak,
    /// `ELLIPSIS`: single line, ending with `…` when too long.
    Ellipsis,
}

/// A resolved font.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSpec {
    /// Family name.
    pub family: String,
    /// Em size in pixels.
    pub size_px: f64,
    /// `System.Drawing.FontStyle` bits (1 bold, 2 italic, 4 underline, 8 strikeout).
    pub style: u32,
}

impl Default for FontSpec {
    fn default() -> Self {
        FontSpec {
            family: "Arial".into(),
            size_px: 12.0,
            style: 0,
        }
    }
}

/// A text run laid out inside a rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct TextOp {
    /// The text (as displayed; `\n` separates lines).
    pub text: String,
    /// Layout box (element-local), before CODESYS's text insets.
    pub rect: Rect,
    /// Font.
    pub font: FontSpec,
    /// Colour.
    pub color: Argb,
    /// Horizontal alignment.
    pub h: HAlign,
    /// Vertical alignment.
    pub v: VAlign,
    /// Format.
    pub format: TextFormat,
}

/// Image scaling (`m_nIsotropicType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScaling {
    /// Keep aspect ratio, fit into the box.
    Isotropic,
    /// Stretch to the box.
    Anisotropic,
    /// Original size.
    Fixed,
}

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// An image pool entry (`Pool.Id`, `DesignImages.logo`).
    Pool(String),
    /// A style image by name (`Element-Lamp-Lamp1-Yellow-Off`) with its file.
    Style {
        /// Style image name.
        name: String,
        /// Resolved file, if the style is installed.
        path: Option<std::path::PathBuf>,
    },
}

/// An image drawn into a box.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageOp {
    /// Box (element-local).
    pub rect: Rect,
    /// Source.
    pub source: ImageSource,
    /// Scaling.
    pub scaling: ImageScaling,
    /// Horizontal alignment inside the box (isotropic/fixed).
    pub h: HAlign,
    /// Vertical alignment inside the box.
    pub v: VAlign,
    /// Colour made transparent, if any.
    pub transparent: Option<Argb>,
}

/// A schematic stand-in for an element that is not rendered faithfully.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceholderOp {
    /// Box (element-local).
    pub rect: Rect,
    /// Element type (`VisuFbElemTrend`).
    pub type_name: String,
    /// Short human label (`Trend`).
    pub label: String,
    /// Glyph to draw.
    pub glyph: Glyph,
}

/// Icon-like glyph of a placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// A line chart (trend, trace, XY chart).
    Chart,
    /// A table (alarm table).
    Table,
    /// A banner (alarm banner).
    Banner,
    /// A clock / calendar.
    Clock,
    /// A globe (web browser, HTML5).
    Web,
    /// A puzzle piece (ActiveX / unknown).
    Unknown,
}

/// A rectangular frame whose top edge is interrupted by a caption (group
/// box). The painter measures the caption to place the gap.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionFrameOp {
    /// Frame rectangle (line centres).
    pub frame: Rect,
    /// Stroke of the frame.
    pub stroke: Stroke,
    /// The caption (its `rect.x` is the layout start).
    pub caption: TextOp,
    /// Gap around the measured caption layout box `(left, right)`.
    pub gap: (f64, f64),
}

/// One drawing operation.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawOp {
    /// A frame with a caption in its top edge.
    CaptionFrame(CaptionFrameOp),
    /// A shape.
    Shape(ShapeOp),
    /// A text.
    Text(TextOp),
    /// An image.
    Image(ImageOp),
    /// A placeholder.
    Placeholder(PlaceholderOp),
    /// Intersects the clip with a rectangle (element-local) until the
    /// matching [`DrawOp::PopClip`].
    PushClip(Rect),
    /// Ends the innermost [`DrawOp::PushClip`].
    PopClip,
}

/// One element of the display list.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawItem {
    /// Position in the page tree.
    pub key: ElementKey,
    /// Id of the element in the source document (`visusys_model::ElemId`
    /// for scenes built from a model page), if any.
    pub source_id: Option<u64>,
    /// Element type name (`VisuFbElemSimple`).
    pub type_name: String,
    /// `VisualElementIdentifier`, if known.
    pub identifier: String,
    /// Element-local → world transform (group offsets and rotation).
    pub transform: Affine,
    /// World-space bounding box including strokes and anti-aliasing.
    pub bounds: Rect,
    /// Element frame in world space before rotation (x, y, w, h).
    pub frame: Rect,
    /// Drawing operations (element-local).
    pub ops: Vec<DrawOp>,
    /// Child elements (groups); drawn after `ops`.
    pub children: Vec<DrawItem>,
    /// How faithful the drawing is.
    pub fidelity: Fidelity,
}

impl DrawItem {
    /// Calls `f` for this item and all descendants (pre-order).
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a DrawItem)) {
        f(self);
        for c in &self.children {
            c.walk(f);
        }
    }

    /// Total number of drawing operations including children.
    pub fn op_count(&self) -> usize {
        self.ops.len() + self.children.iter().map(DrawItem::op_count).sum::<usize>()
    }
}

/// Page background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Background {
    /// A solid colour.
    Solid(Argb),
    /// A gradient over the page.
    Gradient(Gradient),
}

/// A renderable page.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Page size in world pixels (for "render whole page").
    pub size: (u32, u32),
    /// Background.
    pub background: Background,
    /// Items in z-order (bottom first).
    pub items: Vec<DrawItem>,
    /// Document revision this scene was built from.
    pub revision: u64,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            size: (1024, 768),
            background: Background::Solid(Argb::WHITE),
            items: Vec::new(),
            revision: 0,
        }
    }
}

impl Scene {
    /// Union of all item bounds (`None` for an empty scene).
    pub fn content_bounds(&self) -> Option<Rect> {
        self.items
            .iter()
            .map(|i| i.bounds)
            .filter(Rect::is_finite)
            .reduce(|a, b| a.union(&b))
    }

    /// Indexes of top-level items whose bounds intersect `r`.
    pub fn items_in(&self, r: &Rect) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.bounds.intersects(r))
            .map(|(n, _)| n)
            .collect()
    }

    /// Finds an item (at any depth) by key.
    pub fn find(&self, key: &ElementKey) -> Option<&DrawItem> {
        let mut list = &self.items;
        let mut found = None;
        for &i in &key.0 {
            let it = list.get(i as usize)?;
            found = Some(it);
            list = &it.children;
        }
        found
    }

    /// Finds an item (at any depth) by its source id.
    pub fn find_source(&self, id: u64) -> Option<&DrawItem> {
        let mut found = None;
        for i in &self.items {
            i.walk(&mut |it| {
                if found.is_none() && it.source_id == Some(id) {
                    found = Some(it);
                }
            });
        }
        found
    }

    /// Total number of items including children.
    pub fn item_count(&self) -> usize {
        let mut n = 0;
        for i in &self.items {
            i.walk(&mut |_| n += 1);
        }
        n
    }
}
