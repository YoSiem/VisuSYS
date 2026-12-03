//! Scene builder: CODESYS element knowledge → display list.
//!
//! Rules implemented here (evidence in `docs/rendering.md` and
//! `research/06-ide-experiments/findings.md`):
//!
//! * Geometry from `m_StaticPosition` (x, y, w, h); a frame of width 1 lies
//!   on the pixel columns `x` and `x + w` (the element covers `w + 1` pixels).
//! * Rotation `m_StaticPosition.m_iAngle` clockwise about `m_StaticCenter`;
//!   text rotates with the element.
//! * Group children are relative to the immediate parent group.
//! * Named style colours/fonts are resolved through the active style (the
//!   cached value is the fallback); a font's `NamedColor` wins over its
//!   `ExplicitColor`.
//! * Line elements use their own width/style/colour members
//!   (`_StaticLineWidth`, `_StaticPenStyle`, `dwNormalColor`).
//! * The editor shows the *normal* state: alarm colours, colour and
//!   visibility variables, animations are ignored; text placeholders such
//!   as `%s` / `%2.1f` are displayed literally.
//! * Texts containing a line feed are drawn dark red by the editor (B2).

use visusys_archive::Node;

use super::ids;
use super::style::StyleContext;
use super::*;
use crate::calibration as cal;
use crate::fidelity::fidelity;
use crate::source::{ColorValue, ElementNode, FontValue, PageSource, color_value, font_value};

/// Builds [`Scene`]s from archive trees.
#[derive(Clone, Debug, Default)]
pub struct SceneBuilder {
    /// Active style.
    pub style: StyleContext,
}

/// Caps for hostile input.
const MAX_COORD: f64 = 1.0e6;
const MAX_POINTS: usize = 4096;
const MAX_DEPTH: usize = 32;
const MAX_TEXT: usize = 4096;

fn clamp_coord(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(-MAX_COORD, MAX_COORD)
    } else {
        0.0
    }
}

/// Element data shared by all element kinds.
struct Common {
    rect: Rect,
    angle: f64,
    center: Point,
}

impl SceneBuilder {
    /// A builder for the given style.
    pub fn new(style: StyleContext) -> Self {
        SceneBuilder { style }
    }

    /// A builder with the CODESYS default *Flat style 4.10*.
    pub fn flat_default() -> Self {
        Self::new(StyleContext::flat_default())
    }

    /// Builds the scene of a page.
    pub fn build_page(&self, page: &PageSource, revision: u64) -> Scene {
        let items = self.build_elements(&page.elements);
        let size = page.size.unwrap_or_else(|| {
            let b = items
                .iter()
                .map(|i| i.bounds)
                .reduce(|a, b| a.union(&b))
                .unwrap_or_default();
            (
                (b.right().clamp(1.0, 8192.0)) as u32,
                (b.bottom().clamp(1.0, 8192.0)) as u32,
            )
        });
        Scene {
            size,
            background: self.page_background(page.background.as_ref()),
            items,
            revision,
        }
    }

    pub(super) fn page_background(&self, bg: Option<&Node>) -> Background {
        // `Background {1038f12c}`: BgColor (bool, use colour), BgUseColor
        // (int ARGB). In the editor an unset background is white.
        let Some(bg) = bg else {
            return Background::Solid(Argb::WHITE);
        };
        let use_color = bg.field("BgColor").and_then(Node::as_bool).unwrap_or(false);
        if use_color {
            if let Some(named) = bg.field("BgNamedColor").filter(|n| !n.is_null())
                && let Some(c) = self.resolve_color_node(named)
            {
                return Background::Solid(c.with_alpha(255));
            }
            if let Some(c) = bg.field("BgUseColor").and_then(Node::as_i64) {
                return Background::Solid(Argb(c as u32).with_alpha(255));
            }
        }
        Background::Solid(Argb::WHITE)
    }

    /// Builds top-level elements (keys `[0]`, `[1]`, …).
    pub fn build_elements(&self, nodes: &[Node]) -> Vec<DrawItem> {
        nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                self.build_element(n, ElementKey::top(i as u32), &Affine::IDENTITY, 0)
            })
            .collect()
    }

    /// Builds one element (and its children) with a parent transform.
    pub fn build_element(
        &self,
        node: &Node,
        key: ElementKey,
        parent: &Affine,
        depth: usize,
    ) -> Option<DrawItem> {
        let kids = |b: &Self, gt: &Affine, key: &ElementKey, depth: usize| -> Vec<DrawItem> {
            ElementNode::new(node)
                .map(|el| {
                    el.children()
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| b.build_element(c, key.child(i as u32), gt, depth + 1))
                        .collect()
                })
                .unwrap_or_default()
        };
        self.build_node(node, key, parent, depth, None, &kids)
    }

    /// Builds one element tree node; group children come from `kids`
    /// (archive `Elements` list or the model's slots).
    pub(super) fn build_node(
        &self,
        node: &Node,
        key: ElementKey,
        parent: &Affine,
        depth: usize,
        source_id: Option<u64>,
        kids: &dyn Fn(&Self, &Affine, &ElementKey, usize) -> Vec<DrawItem>,
    ) -> Option<DrawItem> {
        let el = ElementNode::new(node)?;
        if depth > MAX_DEPTH {
            return None;
        }
        let ty = el.type_name().to_string();
        let common = self.common(&el);
        let mut local = Affine::IDENTITY;
        if common.angle != 0.0 {
            local = Affine::rotate_about(common.angle, common.center);
        }
        let transform = parent.then_after(&local);
        let mut ops = Vec::new();
        let mut children = Vec::new();
        let lower = ty.to_ascii_lowercase();
        match lower.as_str() {
            "visufbelemsimple" => self.simple(&el, &common, &mut ops),
            "visufbelemline" => self.line(&el, &mut ops),
            "visufbelempolygon" => self.polygon(&el, &mut ops),
            "visufbelempie" => self.pie(&el, &common, &mut ops),
            "visufblabel" => self.label(&el, &common, &mut ops),
            "visufbelemtextfield" => self.textfield(&el, &common, &mut ops),
            "visufbelembutton" => self.button(&el, &common, &mut ops),
            "visufbgroupbox" => self.groupbox(&el, &common, &mut ops),
            "visufbframe" => self.frame(&el, &common, &mut ops),
            "visufbelemimage" => self.image(&el, &common, &mut ops),
            "visufbgroup" => {
                let gt = transform.then_after(&Affine::translate(common.rect.x, common.rect.y));
                children = kids(self, &gt, &key, depth);
            }
            _ => {
                if !super::build_controls::build(self, &el, &lower, &common.rect, &mut ops) {
                    self.placeholder(&ty, &common, &mut ops);
                }
            }
        }
        if common.angle != 0.0 && cal::ROTATED_RECT_INTEGER_CORNERS {
            // CODESYS rotates the corner points and rounds them to whole
            // pixels before drawing; express them in element-local space.
            let inv = local.inverse().unwrap_or(Affine::IDENTITY);
            for op in &mut ops {
                if let DrawOp::Shape(sh) = op
                    && let Geom::Rect(r) = sh.geom
                {
                    let pts = r
                        .corners()
                        .iter()
                        .map(|p| {
                            let q = local.apply(*p);
                            inv.apply(Point::new(q.x.round(), q.y.round()))
                        })
                        .collect();
                    sh.geom = Geom::Polygon(pts);
                }
            }
        }
        let local_bounds = ops_bounds(&ops).unwrap_or(common.rect);
        let mut bounds = transform.transform_rect_bounds(&local_bounds).round_out();
        for c in &children {
            bounds = bounds.union(&c.bounds);
        }
        let frame = if parent.is_identity() {
            common.rect
        } else {
            let p = parent.apply(Point::new(common.rect.x, common.rect.y));
            Rect::new(p.x, p.y, common.rect.w, common.rect.h)
        };
        Some(DrawItem {
            key,
            source_id,
            identifier: el.identifier().to_string(),
            fidelity: fidelity(&ty),
            type_name: ty,
            transform,
            bounds,
            frame,
            ops,
            children,
        })
    }

    fn common(&self, el: &ElementNode<'_>) -> Common {
        let g = |id| el.float(id).map(clamp_coord);
        let mut rect = Rect::new(
            g(ids::X).unwrap_or(0.0),
            g(ids::Y).unwrap_or(0.0),
            g(ids::W).unwrap_or(0.0),
            g(ids::H).unwrap_or(0.0),
        );
        // Polygon-like elements store their points; derive the box from them.
        let pts = points(el, "m_StaticPosition").or_else(|| points(el, "m_StaticPositionPolygon"));
        if let Some(p) = pts.as_deref()
            && !p.is_empty()
            && (rect.w <= 0.0 && rect.h <= 0.0
                || el.type_name().eq_ignore_ascii_case("VisuFbElemLine"))
            && let Some(b) = Rect::bounding(p)
        {
            rect = b;
        }
        let rect = rect.normalized();
        let angle = g(ids::ANGLE).or_else(|| g(ids::ANGLE_POLY)).unwrap_or(0.0) % 360.0;
        let center = Point::new(
            g(ids::CENTER_X).unwrap_or(0.0),
            g(ids::CENTER_Y).unwrap_or(0.0),
        );
        Common {
            rect,
            angle,
            center,
        }
    }

    // ---------------------------------------------------------------- colours

    pub(super) fn resolve_color_value(&self, v: &ColorValue) -> Argb {
        match v {
            ColorValue::Literal(c) => Argb(*c),
            ColorValue::Named { name, cached } => self.style.color(name).unwrap_or(Argb(*cached)),
        }
    }

    fn resolve_color_node(&self, n: &Node) -> Option<Argb> {
        let wrapped;
        let n = if matches!(n, Node::Object(_)) {
            wrapped = Node::list(None, "System.Collections.ArrayList", vec![n.clone()]);
            &wrapped
        } else {
            n
        };
        color_value(n).map(|v| self.resolve_color_value(&v))
    }

    /// Colour member resolved through the style.
    pub(super) fn color(&self, el: &ElementNode<'_>, id: u32) -> Option<Argb> {
        el.member(id).and_then(|n| self.resolve_color_node(n))
    }

    // ---------------------------------------------------------------- strokes / fills

    fn line_width(el: &ElementNode<'_>, id: u32) -> f64 {
        let w = el.float(id).unwrap_or(1.0);
        if w.is_finite() && w >= 1.0 {
            w.min(1000.0)
        } else {
            1.0
        }
    }

    fn dash(s: Option<&str>) -> Option<LineDash> {
        Some(match s.unwrap_or("PS_SOLID").trim() {
            "PS_DASH" => LineDash::Dash,
            "PS_DOT" => LineDash::Dot,
            "PS_DASHDOT" => LineDash::DashDot,
            "PS_DASHDOTDOT" => LineDash::DashDotDot,
            "PS_HOLLOW" | "PS_NULL" => return None,
            _ => LineDash::Solid,
        })
    }

    /// Frame of fill-and-frame elements (`dwFrameColor`, `iLineWidth`,
    /// `dwFrameFlags`).
    fn frame_stroke(&self, el: &ElementNode<'_>, color_id: u32, default: Argb) -> Option<Stroke> {
        let dash = Self::dash(el.string(ids::FRAME_FLAGS))?;
        let color = self.color(el, color_id).unwrap_or(default);
        if color.is_transparent() {
            return None;
        }
        Some(Stroke {
            color,
            width: Self::line_width(el, ids::LINE_WIDTH),
            dash,
        })
    }

    fn fill(&self, el: &ElementNode<'_>, default: Argb) -> Option<Fill> {
        if el
            .string(ids::FILL_FLAGS)
            .is_some_and(|s| s.trim() == "BS_HOLLOW")
        {
            return None;
        }
        if el.boolean(ids::USE_GRADIENT).unwrap_or(false)
            && let Some(g) = self.gradient(el)
        {
            return Some(g);
        }
        let c = self.color(el, ids::FILL_COLOR).unwrap_or(default);
        (!c.is_transparent()).then_some(Fill::Solid(c))
    }

    /// `m_GradientData`: positional list `[Color1, Color2, Angle, CenterX,
    /// CenterY, Type, OneColor, Brightness, ColorBright]`.
    fn gradient(&self, el: &ElementNode<'_>) -> Option<Fill> {
        let list = el.member(ids::GRADIENT)?;
        let items = list.items();
        if items.len() < 6 {
            return None;
        }
        let col = |n: &Node| self.resolve_color_node(n);
        let num = |i: usize| items.get(i).and_then(Node::as_f64).unwrap_or(0.0);
        let c1 = col(&items[0])?;
        let c2 = col(&items[1]).unwrap_or(c1);
        let kind = match num(5) as i64 {
            1 => GradientKind::Radial,
            2 => GradientKind::Axial,
            _ => GradientKind::Linear,
        };
        let one_color = num(6) as i64 == 1;
        if one_color {
            // VERIFIED B4 row 4: one-colour mode renders as the flat colour
            // in the editor, for every brightness.
            return Some(Fill::Solid(c1));
        }
        Some(Fill::Gradient(Gradient {
            kind,
            c1,
            c2,
            angle: num(2),
            center: Point::new(num(3), num(4)),
        }))
    }

    // ---------------------------------------------------------------- text

    /// Resolved font and colour of the standard text properties.
    pub(super) fn font(&self, el: &ElementNode<'_>, font_id: u32) -> (FontSpec, Argb) {
        let fv: Option<FontValue> = el.member(font_id).and_then(font_value);
        let mut spec = FontSpec::default();
        let mut color = Argb::BLACK;
        let flat_name = el.string(ids::FONT_NAME).filter(|s| !s.is_empty());
        let flat_size = el.float(ids::FONT_HEIGHT);
        let flat_color = el.int(ids::FONT_COLOR).map(|c| Argb(c as u32));
        match fv {
            Some(fv) => {
                let styled = fv.canonical.as_deref().and_then(|c| self.style.font(c));
                if let Some((family, size, st)) = styled {
                    spec = FontSpec {
                        family,
                        size_px: size,
                        style: st,
                    };
                } else {
                    spec.family = fv
                        .family
                        .clone()
                        .or(flat_name.map(str::to_string))
                        .unwrap_or(spec.family);
                    spec.size_px = fv.size.or(flat_size).unwrap_or(spec.size_px);
                    spec.style = fv.style.unwrap_or(0);
                }
                color = match &fv.named_color {
                    Some(nc) => self.resolve_color_value(nc),
                    None => fv
                        .explicit_color
                        .map(Argb)
                        .or(flat_color)
                        .unwrap_or(Argb::BLACK),
                };
            }
            None => {
                if let Some(n) = flat_name {
                    spec.family = n.to_string();
                }
                if let Some(s) = flat_size {
                    spec.size_px = s;
                }
                if let Some(c) = flat_color {
                    color = c;
                }
            }
        }
        if !spec.size_px.is_finite() || spec.size_px < 1.0 {
            spec.size_px = 12.0;
        }
        spec.size_px = spec.size_px.min(1000.0);
        (spec, color)
    }

    pub(super) fn h_align(s: Option<&str>, default: HAlign) -> HAlign {
        match s.map(str::trim) {
            Some("LEFT") => HAlign::Left,
            Some("RIGHT") => HAlign::Right,
            Some("HCENTER") => HAlign::Center,
            _ => default,
        }
    }

    pub(super) fn v_align(s: Option<&str>, default: VAlign) -> VAlign {
        match s.map(str::trim) {
            Some("TOP") => VAlign::Top,
            Some("BOTTOM") => VAlign::Bottom,
            Some("VCENTER") => VAlign::Center,
            _ => default,
        }
    }

    pub(super) fn text_format(s: Option<&str>) -> TextFormat {
        match s.map(str::trim) {
            Some("LINEBREAK") => TextFormat::LineBreak,
            Some("ELLIPSIS") => TextFormat::Ellipsis,
            _ => TextFormat::Clip,
        }
    }

    /// The static text of an element as the editor displays it.
    pub(super) fn display_text(el: &ElementNode<'_>) -> Option<String> {
        let t = el.string(ids::TEXT)?;
        if t.is_empty() {
            return None;
        }
        let t: String = t.chars().take(MAX_TEXT).collect();
        Some(t.replace("\r\n", "\n").replace('\r', "\n"))
    }

    /// Standard text op of an element (members `m_StaticTexts.pstText` and
    /// `m_pStaticTextProperties`).
    pub(super) fn text_op(
        &self,
        el: &ElementNode<'_>,
        rect: Rect,
        dh: HAlign,
        dv: VAlign,
    ) -> Option<DrawOp> {
        let text = Self::display_text(el)?;
        // Texts with line feeds use the normal colour: the "dark red" noted
        // in the research findings is ClearType fringing (B2 elements 16/17
        // are pixel-identical with the font colour black).
        let (font, color) = self.font(el, ids::FONT);
        Some(DrawOp::Text(TextOp {
            text,
            rect,
            font,
            color,
            h: Self::h_align(el.string(ids::H_ALIGN), dh),
            v: Self::v_align(el.string(ids::V_ALIGN), dv),
            format: Self::text_format(el.string(ids::TEXT_FLAG)),
        }))
    }

    // ---------------------------------------------------------------- element kinds

    fn simple(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        let r = c.rect;
        let geom = match el.string(ids::SHAPE_TYPE).map(str::trim) {
            Some("VISU_ST_ROUNDRECT") => {
                let radius = match el.string(ids::RADIUS_KIND).map(str::trim) {
                    Some("VISU_ST_EXPLICIT") => {
                        el.float(ids::RADIUS).unwrap_or(cal::STYLE_CORNER_RADIUS)
                    }
                    Some("VISU_ST_RELATIVE") => {
                        // percent of the shorter side
                        el.float(ids::RADIUS).unwrap_or(5.0) * r.w.min(r.h) / 100.0
                    }
                    _ => cal::STYLE_CORNER_RADIUS,
                };
                let radius = radius.max(0.0);
                Geom::RoundRect {
                    rect: r,
                    rx: radius,
                    ry: radius,
                }
            }
            Some("VISU_ST_CIRCLE") => Geom::Ellipse(r),
            _ => Geom::Rect(r),
        };
        let fill = self.fill(el, Argb::WHITE);
        let stroke = self.frame_stroke(el, ids::FRAME_COLOR, Argb::BLACK);
        ops.push(DrawOp::Shape(ShapeOp { geom, fill, stroke }));
        if let Some(t) = self.text_op(el, r, HAlign::Center, VAlign::Center) {
            ops.push(t);
        }
    }

    fn line(&self, el: &ElementNode<'_>, ops: &mut Vec<DrawOp>) {
        let pts = points(el, "m_StaticPositionPolygon").unwrap_or_default();
        let (a, b) = match pts.as_slice() {
            [a, b, ..] => (*a, *b),
            _ => {
                let x = el.float(ids::X).map(clamp_coord).unwrap_or(0.0);
                let y = el.float(ids::Y).map(clamp_coord).unwrap_or(0.0);
                (Point::new(x, y), Point::new(x, y))
            }
        };
        let Some(dash) = Self::dash(el.string(ids::LINE_ELEM_STYLE)) else {
            return;
        };
        let color = self.color(el, ids::NORMAL_COLOR).unwrap_or(Argb::BLACK);
        let stroke = Stroke {
            color,
            width: Self::line_width(el, ids::LINE_ELEM_WIDTH),
            dash,
        };
        ops.push(DrawOp::Shape(ShapeOp {
            geom: Geom::Line(a, b),
            fill: None,
            stroke: Some(stroke),
        }));
    }

    fn polygon(&self, el: &ElementNode<'_>, ops: &mut Vec<DrawOp>) {
        let pts = points(el, "m_StaticPosition").unwrap_or_default();
        if pts.is_empty() {
            return;
        }
        let kind = el
            .string(ids::SHAPE_TYPE)
            .map(str::trim)
            .unwrap_or("VISU_PT_POLYGON");
        let stroke = self.frame_stroke(el, ids::FRAME_COLOR, Argb::BLACK);
        let (geom, fill) = match kind {
            "VISU_PT_POLYLINE" => (Geom::Polyline(pts.clone()), None),
            "VISU_PT_POLYBEZIERS" => (Geom::Bezier(pts.clone()), None),
            _ => (Geom::Polygon(pts.clone()), self.fill(el, Argb::WHITE)),
        };
        ops.push(DrawOp::Shape(ShapeOp { geom, fill, stroke }));
        if let Some(b) = Rect::bounding(&pts)
            && let Some(t) = self.text_op(el, b, HAlign::Center, VAlign::Center)
        {
            ops.push(t);
        }
    }

    fn pie(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        // VERIFIED (B3): the sector runs counter-clockwise (screen) from
        // m_AngleEnd to m_AngleBegin, angles counter-clockwise from 3 o'clock;
        // (0, 90) draws everything except the upper-right quadrant.
        let begin = el.float(ids::PIE_BEGIN).unwrap_or(0.0);
        let end = el.float(ids::PIE_END).unwrap_or(90.0);
        let mut sweep = (begin - end).rem_euclid(360.0);
        if sweep == 0.0 {
            sweep = 360.0;
        }
        let start = -begin;
        let only_line = el.boolean(ids::PIE_ONLY_LINE).unwrap_or(false);
        let (gx, gy, gw) = cal::PIE_RECT_ADJUST;
        let pr = Rect::new(c.rect.x + gx, c.rect.y + gy, c.rect.w + gw, c.rect.h + gw);
        let stroke = self.frame_stroke(el, ids::FRAME_COLOR, Argb::BLACK);
        if only_line {
            ops.push(DrawOp::Shape(ShapeOp {
                geom: Geom::Arc {
                    rect: pr,
                    start,
                    sweep,
                },
                fill: None,
                stroke,
            }));
        } else {
            ops.push(DrawOp::Shape(ShapeOp {
                geom: Geom::Pie {
                    rect: pr,
                    start,
                    sweep,
                },
                fill: self.fill(el, Argb::WHITE),
                stroke,
            }));
        }
        if let Some(t) = self.text_op(el, c.rect, HAlign::Center, VAlign::Center) {
            ops.push(t);
        }
    }

    fn label(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        // A label draws only its text (B6: no fill, no frame).
        if let Some(t) = self.text_op(el, c.rect, HAlign::Left, VAlign::Center) {
            ops.push(t);
        }
    }

    fn textfield(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        let fill = self.fill(el, Argb::WHITE);
        let stroke = self.frame_stroke(el, ids::FRAME_COLOR, Argb(0xFFBEBEBE));
        ops.push(DrawOp::Shape(ShapeOp {
            geom: Geom::Rect(c.rect),
            fill,
            stroke,
        }));
        if let Some(t) = self.text_op(el, c.rect, HAlign::Center, VAlign::Center) {
            ops.push(t);
        }
    }

    fn button(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        // Flat style: a flat box in `dwNormalColor` (Element-Control-Color);
        // fill/frame members are ignored (format notes, trap 4).
        let color = self
            .color(el, ids::NORMAL_COLOR)
            .unwrap_or(Argb(0xFF505050));
        let fill = if el.boolean(ids::USE_GRADIENT).unwrap_or(false) {
            self.gradient(el).or(Some(Fill::Solid(color)))
        } else {
            Some(Fill::Solid(color))
        };
        // The flat button covers (w+1)×(h+1) whole pixels (B6/B7).
        let g = cal::BUTTON_FILL_GROW;
        ops.push(DrawOp::Shape(ShapeOp {
            geom: Geom::Rect(Rect::new(
                c.rect.x - g / 2.0,
                c.rect.y - g / 2.0,
                c.rect.w + g,
                c.rect.h + g,
            )),
            fill,
            stroke: None,
        }));
        if let Some(id) = el
            .string(ids::BUTTON_IMAGE_ID)
            .filter(|s| !s.trim().is_empty())
        {
            ops.push(DrawOp::Image(ImageOp {
                rect: c.rect,
                source: self.image_source(id),
                scaling: Self::scaling(el.string(ids::BUTTON_IMAGE_SCALING), ImageScaling::Fixed),
                h: Self::h_align(el.string(ids::BUTTON_IMAGE_H_ALIGN), HAlign::Center),
                v: Self::v_align(el.string(ids::BUTTON_IMAGE_V_ALIGN), VAlign::Top),
                transparent: None,
            }));
        }
        let bt = cal::BUTTON_TEXT_RECT_ADJUST;
        if let Some(t) = self.text_op(
            el,
            Rect::new(
                c.rect.x + bt.0,
                c.rect.y + bt.1,
                c.rect.w + bt.2,
                c.rect.h + bt.3,
            ),
            HAlign::Center,
            VAlign::Center,
        ) {
            ops.push(t);
        }
    }

    fn groupbox(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        // Flat style group box (B6): 2-px frame in a fixed grey; left edge at
        // x+1, right at x+w, bottom at y+h, top at half the caption line;
        // the caption interrupts the top edge.
        let r = c.rect;
        let (font, tcolor) = self.font(el, ids::FONT);
        let text = Self::display_text(el);
        let draw_frame = el.boolean(ids::GROUPBOX_DRAW_FRAME).unwrap_or(true);
        let line_h = font.size_px * cal::GROUPBOX_CAPTION_LINE_FACTOR;
        let top = r.y + (line_h / 2.0).round() - 1.0;
        let fr = Rect::new(
            r.x + cal::GROUPBOX_FRAME_INSET,
            top,
            r.w - cal::GROUPBOX_FRAME_INSET,
            r.bottom() - top,
        );
        let stroke = Stroke {
            color: cal::GROUPBOX_FRAME_COLOR,
            width: cal::GROUPBOX_FRAME_WIDTH,
            dash: LineDash::Solid,
        };
        let caption = text.map(|t| TextOp {
            text: t,
            rect: Rect::new(
                r.x + cal::GROUPBOX_CAPTION_X,
                r.y + cal::GROUPBOX_CAPTION_Y,
                (r.w - cal::GROUPBOX_CAPTION_X).max(0.0),
                line_h.ceil(),
            ),
            font,
            color: tcolor,
            h: HAlign::Left,
            v: VAlign::Top,
            format: TextFormat::Clip,
        });
        match (draw_frame, caption) {
            (true, Some(caption)) => ops.push(DrawOp::CaptionFrame(CaptionFrameOp {
                frame: fr,
                stroke,
                caption,
                gap: cal::GROUPBOX_CAPTION_GAP,
            })),
            (true, None) => ops.push(DrawOp::Shape(ShapeOp {
                geom: Geom::Rect(fr),
                fill: None,
                stroke: Some(stroke),
            })),
            (false, Some(caption)) => ops.push(DrawOp::Text(caption)),
            (false, None) => {}
        }
    }

    fn frame(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        // Without the referenced pages the editor shows a framed box with
        // the hint "Will be a Frame" (B6; referenced pages are not part of
        // the scene).
        let _ = el;
        ops.push(DrawOp::Shape(ShapeOp {
            geom: Geom::Rect(c.rect),
            fill: None,
            stroke: Some(Stroke {
                color: cal::FRAME_HINT_BORDER,
                width: 1.0,
                dash: LineDash::Solid,
            }),
        }));
        ops.push(DrawOp::Text(TextOp {
            text: cal::FRAME_HINT_TEXT.into(),
            rect: c.rect,
            font: Self::flat_font(el),
            color: Argb::BLACK,
            h: HAlign::Center,
            v: VAlign::Center,
            format: TextFormat::Clip,
        }));
    }

    /// The legacy flat font members (`Font.Name`, `Font.Height`), which the
    /// editor uses for its own hints (B6: "Will be a Frame" is Arial 12 –
    /// the flat members – although the element's font is `Font-Standard`;
    /// pixel-identical, Segoe UI 12 differs by 6 px in ink width).
    pub(super) fn flat_font(el: &ElementNode<'_>) -> FontSpec {
        FontSpec {
            family: el
                .string(ids::FONT_NAME)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Arial")
                .to_string(),
            size_px: el
                .float(ids::FONT_HEIGHT)
                .filter(|v| *v >= 1.0)
                .unwrap_or(12.0)
                .min(1000.0),
            style: 0,
        }
    }

    pub(super) fn standard_font(&self) -> FontSpec {
        self.style
            .font("Font-Standard")
            .map(|(family, size_px, style)| FontSpec {
                family,
                size_px,
                style,
            })
            .unwrap_or(FontSpec {
                family: "Segoe UI".into(),
                size_px: 12.0,
                style: 0,
            })
    }

    pub(super) fn scaling(s: Option<&str>, default: ImageScaling) -> ImageScaling {
        match s.map(str::trim) {
            Some("ISOTROPIC") => ImageScaling::Isotropic,
            Some("ANISOTROPIC") => ImageScaling::Anisotropic,
            Some("FIXED") => ImageScaling::Fixed,
            _ => default,
        }
    }

    pub(super) fn image_source(&self, id: &str) -> ImageSource {
        let id = id.trim().trim_matches('\'');
        if self.style.has_image(id) {
            ImageSource::Style {
                name: id.to_string(),
                path: self.style.image_path(id),
            }
        } else {
            ImageSource::Pool(id.to_string())
        }
    }

    fn image(&self, el: &ElementNode<'_>, c: &Common, ops: &mut Vec<DrawOp>) {
        let r = c.rect;
        let clip = el.boolean(ids::CLIP_FRAME).unwrap_or(false);
        if let Some(id) = el.string(ids::IMAGE_ID).filter(|s| !s.trim().is_empty()) {
            if clip {
                ops.push(DrawOp::PushClip(r));
            }
            let transparent = if el.boolean(ids::TRANSPARENT).unwrap_or(false) {
                self.color(el, ids::TRANSPARENT_COLOR)
            } else {
                None
            };
            ops.push(DrawOp::Image(ImageOp {
                rect: r,
                source: self.image_source(id),
                scaling: Self::scaling(el.string(ids::ISOTROPIC), ImageScaling::Anisotropic),
                h: Self::h_align(el.string(ids::IMAGE_H_ALIGN), HAlign::Center),
                v: Self::v_align(el.string(ids::IMAGE_V_ALIGN), VAlign::Center),
                transparent,
            }));
            if clip {
                ops.push(DrawOp::PopClip);
            }
        }
        if el.boolean(ids::SHOW_FRAME).unwrap_or(false)
            && let Some(dash) = Self::dash(el.string(ids::FRAME_FLAGS))
        {
            ops.push(DrawOp::Shape(ShapeOp {
                geom: Geom::Rect(r),
                fill: None,
                stroke: Some(Stroke {
                    color: self.color(el, ids::NORMAL_COLOR).unwrap_or(Argb::BLACK),
                    width: Self::line_width(el, ids::LINE_WIDTH),
                    dash,
                }),
            }));
        }
        if let Some(t) = self.text_op(el, r, HAlign::Center, VAlign::Center) {
            ops.push(t);
        }
    }

    fn placeholder(&self, ty: &str, c: &Common, ops: &mut Vec<DrawOp>) {
        let label = ty
            .trim_start_matches("VisuFbElem")
            .trim_start_matches("VisuFb")
            .to_string();
        let l = ty.to_ascii_lowercase();
        let glyph = if l.contains("trend")
            || l.contains("trace")
            || l.contains("chart")
            || l.contains("histogram")
        {
            Glyph::Chart
        } else if l.contains("alarmtable") || l.contains("table") {
            Glyph::Table
        } else if l.contains("banner") {
            Glyph::Banner
        } else if l.contains("date")
            || l.contains("time")
            || l.contains("clock")
            || l.contains("calendar")
        {
            Glyph::Clock
        } else if l.contains("web") || l.contains("browser") || l.contains("_") {
            Glyph::Web
        } else {
            Glyph::Unknown
        };
        ops.push(DrawOp::Placeholder(PlaceholderOp {
            rect: c.rect,
            type_name: ty.to_string(),
            label,
            glyph,
        }));
    }
}

/// Points of a dynamic point array `<base>.pPoints.[i].iX/iY`.
pub(super) fn points(el: &ElementNode<'_>, base: &str) -> Option<Vec<Point>> {
    let mut v = Vec::new();
    for i in 0..MAX_POINTS {
        let x = el.float(visusys_schema::property_id(&format!(
            "{base}.pPoints.[{i}].iX"
        )));
        let y = el.float(visusys_schema::property_id(&format!(
            "{base}.pPoints.[{i}].iY"
        )));
        match (x, y) {
            (Some(x), Some(y)) => v.push(Point::new(clamp_coord(x), clamp_coord(y))),
            _ => break,
        }
    }
    (!v.is_empty()).then_some(v)
}

fn op_bounds(op: &DrawOp) -> Option<Rect> {
    match op {
        DrawOp::Shape(s) => {
            let b = s.geom.bounds();
            let w = s.stroke.map(|s| s.width).unwrap_or(0.0);
            // half the pen plus miter overshoot plus AA
            Some(b.inflate(w * 1.5 + 2.0))
        }
        DrawOp::Text(t) => Some(t.rect.inflate(2.0)),
        DrawOp::CaptionFrame(c) => Some(
            c.frame
                .inflate(c.stroke.width + 2.0)
                .union(&c.caption.rect.inflate(2.0)),
        ),
        DrawOp::Image(i) => Some(i.rect.inflate(1.0)),
        DrawOp::Placeholder(p) => Some(p.rect.inflate(1.0)),
        DrawOp::PushClip(_) | DrawOp::PopClip => None,
    }
}

fn ops_bounds(ops: &[DrawOp]) -> Option<Rect> {
    ops.iter().filter_map(op_bounds).reduce(|a, b| a.union(&b))
}
