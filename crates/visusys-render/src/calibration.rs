//! Constants determined by comparing VisuSYS renders with screenshots of the
//! CODESYS 3.5.22.30 visualization editor (100 %, 96 DPI, Flat style 4.10).
//!
//! Every constant names its evidence: the reference page under
//! `research/06-ide-experiments/render-reference/` and the metric that
//! decided it. The calibration log with before/after numbers is in
//! `docs/rendering.md`.

use crate::geom::Argb;

/// Shapes are anti-aliased (`SmoothingModeAntiAlias`).
/// Evidence: B3b `zoom_details/B3b_Lines__line_w1_diagonal_aa` (grey ramps
/// on diagonals), B3 ellipse edges.
pub const SHAPE_ANTIALIAS: bool = true;

/// Pixel centres lie on integer coordinates (`PixelOffsetModeNone`): a
/// 1-px frame at `x` covers exactly pixel column `x`.
/// Evidence: B1/B2 frames are crisp single columns at `x` and `x + w`
/// (`zoom_details/B1_Fonts__frame_corner_*`).
pub const PIXEL_OFFSET_HALF: bool = false;

/// Text uses ClearType with grid fitting (`TextRenderingHintClearTypeGridFit`).
/// Evidence: colour fringes in `zoom_details/B2_TextLayout__text_LT_box`.
pub const TEXT_CLEARTYPE: bool = true;

/// GDI+ text contrast (gamma), `0..=12`; GDI+ default is 4.
pub const TEXT_CONTRAST: u32 = 4;

/// The text layout uses `StringFormat.GenericDefault` (1/6 em side
/// padding, as `Graphics.DrawString` with a default format).
/// Evidence: B2 LEFT ink starts at x+3 and RIGHT ink ends at x+w-4 for
/// Arial 16 px (padding 2.67 px).
pub const TEXT_GENERIC_DEFAULT: bool = true;

/// Insets of the text layout box inside the element rectangle
/// (left, top, right, bottom) in pixels.
pub const TEXT_INSET: (f64, f64, f64, f64) = (0.0, 0.0, 0.0, 0.0);

/// Corner radius of `VISU_ST_ROUNDRECT` with radius setting `VISU_ST_STYLE`.
/// Evidence: B3 row 2 (five rounded rectangles, line widths 0–5, setting
/// `VISU_ST_STYLE`) are pixel-identical (MAE 0.00) with radius 5, as are
/// the explicit radii 2/10/20/30 of row 1 (radius = `m_iRadius`).
pub const STYLE_CORNER_RADIUS: f64 = 5.0;

/// Radial gradients are **circles** around the centre point whose radius is
/// the distance to the farthest corner of the box grown by this many
/// pixels (the element covers `w + 1` × `h + 1` pixels).
/// Evidence: B4 row 2. Red-channel profiles through the 120×80 boxes give a
/// circular falloff (same radius horizontally, vertically, diagonally):
/// R ≈ 73.4 px for the centred box (half-diagonal of 121×81 = 72.8) and
/// R ≈ 145.5 px for centre (0 %, 0 %) (diagonal of 121×81 = 145.6).
pub const RADIAL_BOX_GROW: f64 = 1.0;

/// Axial gradients: colour 1 at both ends, a flat colour-2 band between
/// these positions. Evidence: B4 row 3, angle 0: ramps 246→0 over x+1…x+54
/// and 0→209 from x+66, i.e. band 0.45…0.55 of the width.
pub const AXIAL_BAND: (f64, f64) = (0.45, 0.55);

/// Hint text of a frame without a referenced visualization (B6).
pub const FRAME_HINT_TEXT: &str = "Will be a Frame";

/// Border colour of an unreferenced frame (B6, pixel sample).
pub const FRAME_HINT_BORDER: Argb = Argb(0xFFBEBEBE);

/// Group box: caption line height as a factor of the font size (Segoe UI
/// line spacing 1.33 em). The frame's top line lies at
/// `y + round(line/2) - 1` (B6: y+7 for Segoe UI 12).
pub const GROUPBOX_CAPTION_LINE_FACTOR: f64 = 1.33;
/// Group box: x offset of the caption layout box from the element.
pub const GROUPBOX_CAPTION_X: f64 = 13.0;
/// Group box: y offset of the caption layout box from the element.
pub const GROUPBOX_CAPTION_Y: f64 = -1.0;
/// Group box: gap between the frame line ends and the measured caption
/// layout box `(left, right)`.
pub const GROUPBOX_CAPTION_GAP: (f64, f64) = (4.5, -1.5);
/// Group box: the left frame line lies at `x + inset` (right at `x + w`).
/// Evidence: B6 profiles 202/150/202 centred on x=11 and x=260 for x=10,
/// w=250.
pub const GROUPBOX_FRAME_INSET: f64 = 1.0;
/// Group box frame width (B6: 2 px, half-covered side pixels).
pub const GROUPBOX_FRAME_WIDTH: f64 = 2.0;
/// Group box frame colour in the Flat style (B6: 0x96 grey in fully covered
/// pixels; the element's `dwNormalColor` is `Element-Frame-Color` 0xBEBEBE,
/// which the editor does not use for this frame).
pub const GROUPBOX_FRAME_COLOR: Argb = Argb(0xFF96_9696);

/// Flat-style buttons fill `(x - g/2, y - g/2, w + g, h + g)`: they cover
/// (w+1)×(h+1) whole pixels like framed elements. Evidence: B6/B7 button
/// edge columns are fully covered (82 vs 80) where a plain `(x, y, w, h)`
/// fill gives half coverage (167).
pub const BUTTON_FILL_GROW: f64 = 1.0;

/// `LinearGradientBrush(rect, c1, c2, angle, isAngleScalable)` flag.
/// Evidence: B4 linear 45° and axial 45° boxes (120×80).
pub const LINEAR_ANGLE_SCALABLE: bool = false;

/// Non-solid strokes are drawn without anti-aliasing (`SmoothingModeNone`).
/// Evidence: B3 row 4/5 (1-px and 3-px PS_DASH/DOT/DASHDOT/DASHDOTDOT
/// frames): crisp 0/255 pixels, dash phases on all four edges equal to an
/// aliased GDI+ dash pattern on a clockwise rectangle path from the
/// top-left corner (80/80 pixels of the probe strings; an anti-aliased
/// pattern yields half-covered dash ends).
pub const DASHED_ALIASED: bool = true;

/// Pie ellipse box adjustment `(dx, dy, dsize)`: the pie is drawn in
/// `(x + dx, y + dy, w + dsize, h + dsize)`.
/// Evidence: B3 pies: the radial edge through the centre straddles columns
/// 69/70 (127 / 58 levels) for an element at x=10, w=120, and the top of
/// the arc lies one row above ours with the plain box.
pub const PIE_RECT_ADJUST: (f64, f64, f64) = (-1.0, -1.0, 1.0);

/// Line join of polygon, polyline and Bézier strokes.
/// Evidence: B3 3-px polygon/polyline/Bézier: CODESYS cuts the tips of
/// acute vertices ((820, 450), (500, 520)). Sweep (pixels > 24 levels in
/// the three 3-px elements): GDI+ miter (limit 1.5…10) 0.06/0.05/0.05 %,
/// limit 1.2 0.05/0.03/0.03 %, bevel 0.05/0.03/0.00 %. Bevel is closest;
/// the residual (≤ 9 pixels at obtuse vertices) is a known deviation.
#[cfg(windows)]
pub const POLY_JOIN: crate::gdip::Join = crate::gdip::Join::Bevel;

/// Rotated rectangles: the four corners are rotated about the centre and
/// rounded to whole pixels, then drawn as a polygon; text is rotated with
/// the unrounded transform.
/// Evidence: B5 (angles 15/45/90, centres inside/outside): page pixels
/// over 24 levels 0.488 % → 0.181 %, MAE 0.389 → 0.173. Pivot offsets of
/// ±0.5 px were worse (0.78–0.94 %); text offsets of ±0.5/±1 px were worse.
pub const ROTATED_RECT_INTEGER_CORNERS: bool = true;

/// Button text layout box adjustment `(dx, dy, dw, dh)` relative to the
/// element rectangle.
/// Evidence: B7 buttons "Start"/"Stopp"/"Quittieren" (Font-Standard,
/// centred): with the plain box two of three strings land 1 px right
/// (3.7 % / 5.7 % pixels > 24); any box whose centre is 0.5 px further left
/// is pixel-identical for all three. Centred texts cannot tell `x - 1, w + 1`
/// from `w - 1`; the left edge is kept.
pub const BUTTON_TEXT_RECT_ADJUST: (f64, f64, f64, f64) = (0.0, 0.0, -1.0, 0.0);
