//! Approximate-tier controls (check box, radio buttons, combo boxes, spin
//! box, slider, scroll bar, progress bar, tabs, table, lamps, switches,
//! meters, potentiometer, bar display, invisible input), drawn from the
//! active style's colours, fonts and images.
//!
//! Geometry was read off the B6 reference (toolbox defaults, Flat style
//! 4.10); it is recognisable, not pixel-exact. Values shown are the editor's
//! idle state (needles at mid-scale, bars half full, switches off).

use visusys_schema::property_id;

use super::SceneBuilder;
use super::*;
use crate::source::ElementNode;

const STYLE_IMAGE_ID: u32 = 4_062_784_938; // m_Background.m_stBitmapID
const ARROW_ANGLE_RANGE: u32 = 3_357_809_399; // m_Arrow.AngleRange

fn shape(geom: Geom, fill: Option<Argb>, stroke: Option<(Argb, f64)>) -> DrawOp {
    DrawOp::Shape(ShapeOp {
        geom,
        fill: fill.map(Fill::Solid),
        stroke: stroke.map(|(color, width)| Stroke {
            color,
            width,
            dash: LineDash::Solid,
        }),
    })
}

fn grow(r: &Rect) -> Rect {
    Rect::new(r.x - 0.5, r.y - 0.5, r.w + 1.0, r.h + 1.0)
}

struct Palette {
    control: Argb,
    bright: Argb,
    background: Argb,
    highlight: Argb,
    arrow: Argb,
    frame: Argb,
    font: Argb,
}

fn palette(b: &SceneBuilder) -> Palette {
    let c = |n: &str, d: u32| b.style.color(n).unwrap_or(Argb(d));
    Palette {
        control: c("Element-Control-Color", 0xFF50_5050),
        bright: c("Element-Control-BrightColor", 0xFFBE_BEBE),
        background: c("Element-Background-Color", 0xFFE6_E6E6),
        highlight: c("Element-Control-HighlightColor", 0xFF00_F3FF),
        arrow: c("Element-Control-ArrowColor", 0xFFE6_E6E6),
        frame: c("Element-Frame-Color", 0xFFBE_BEBE),
        font: c("Font-Default-Color", 0xFF00_0000),
    }
}

/// First style image `base + suffix` that the style declares.
fn style_image(b: &SceneBuilder, base: &str, suffixes: &[&str]) -> Option<ImageSource> {
    suffixes.iter().find_map(|s| {
        let name = format!("{base}{s}");
        b.style.has_image(&name).then(|| ImageSource::Style {
            path: b.style.image_path(&name),
            name,
        })
    })
}

fn image_op(rect: Rect, source: ImageSource) -> DrawOp {
    // Style images keep their aspect ratio, centred horizontally and
    // aligned to the top (B6: dip/rocker switch and the 180° meter sit at
    // the top of their 70×70 / 250×250 boxes).
    DrawOp::Image(ImageOp {
        rect,
        source,
        scaling: ImageScaling::Isotropic,
        h: HAlign::Center,
        v: VAlign::Top,
        transparent: None,
    })
}

fn text(t: &str, rect: Rect, font: FontSpec, color: Argb, h: HAlign, v: VAlign) -> DrawOp {
    DrawOp::Text(TextOp {
        text: t.to_string(),
        rect,
        font,
        color,
        h,
        v,
        format: TextFormat::Clip,
    })
}

fn camel(s: &str) -> String {
    // TOPRIGHT → TopRight, BOTTOMLEFT → BottomLeft, TOP → Top
    let l = s.to_ascii_lowercase();
    let mut out = String::new();
    for part in ["top", "bottom", "left", "right"] {
        if let Some(i) = l.find(part)
            && i == out.len()
        {
            let mut p = part.to_string();
            p[..1].make_ascii_uppercase();
            out.push_str(&p);
        }
    }
    if out.is_empty() { "Top".into() } else { out }
}

/// Appends the ops of an approximate-tier control; `false` if the type is
/// not handled here (the caller then draws a placeholder).
pub(super) fn build(
    b: &SceneBuilder,
    el: &ElementNode<'_>,
    lower_type: &str,
    r: &Rect,
    ops: &mut Vec<DrawOp>,
) -> bool {
    let p = palette(b);
    let std_font = b.standard_font();
    match lower_type {
        "visufbcheckbox" => {
            let bx = Rect::new(r.x + 2.0, r.y + ((r.h - 25.0) / 2.0).floor(), 25.0, 25.0);
            match style_image(b, "Checkbox", &["Unchecked"]) {
                Some(src) => ops.push(image_op(bx, src)),
                None => ops.push(shape(Geom::Rect(bx), Some(p.bright), Some((p.frame, 1.0)))),
            }
            if let Some(t) = SceneBuilder::display_text(el) {
                let rect = Rect::new(r.x + 31.0, r.y, (r.w - 31.0).max(0.0), r.h);
                ops.push(text(
                    &t,
                    rect,
                    std_font,
                    p.font,
                    HAlign::Left,
                    VAlign::Center,
                ));
            }
        }
        "visufbradiobutton" => {
            let mut i = 0;
            loop {
                let id = property_id(&format!(
                    "m_Elements.RadioButtonArea.Areas.[{i}].Texts.pstText"
                ));
                let Some(t) = el.string(id) else { break };
                let row = Rect::new(r.x, r.y + 30.0 * i as f64, r.w, 30.0);
                if row.y >= r.bottom() || i > 64 {
                    break;
                }
                let bx = Rect::new(row.x + 2.0, row.y + 2.0, 25.0, 25.0);
                match style_image(b, "RadioButton", &["Unchecked"]) {
                    Some(src) => ops.push(image_op(bx, src)),
                    None => ops.push(shape(
                        Geom::Ellipse(bx),
                        Some(p.bright),
                        Some((p.frame, 1.0)),
                    )),
                }
                ops.push(text(
                    t,
                    Rect::new(row.x + 35.0, row.y, (row.w - 35.0).max(0.0), row.h),
                    std_font.clone(),
                    p.font,
                    HAlign::Left,
                    VAlign::Center,
                ));
                i += 1;
            }
        }
        "visufbcomboboxinteger" | "visufbcomboboxarray" => {
            ops.push(shape(Geom::Rect(grow(r)), Some(p.control), None));
            let cx = r.right() - 15.0;
            let cy = r.y + r.h / 2.0;
            ops.push(shape(
                Geom::Polyline(vec![
                    Point::new(cx - 5.0, cy - 2.5),
                    Point::new(cx, cy + 2.5),
                    Point::new(cx + 5.0, cy - 2.5),
                ]),
                None,
                Some((p.arrow, 2.0)),
            ));
        }
        "visufbelemspincontrol" => {
            ops.push(shape(Geom::Rect(grow(r)), Some(p.control), None));
            let col = Rect::new(r.right() - 15.0, r.y, 15.0, r.h);
            ops.push(shape(Geom::Rect(grow(&col)), Some(p.bright), None));
            let cx = col.x + col.w / 2.0;
            let h2 = r.h / 2.0;
            let tri = |y0: f64, up: bool| {
                let (a, b2) = if up {
                    (y0 + h2 - 3.0, y0 + 3.0)
                } else {
                    (y0 + 3.0, y0 + h2 - 3.0)
                };
                Geom::Polygon(vec![
                    Point::new(cx - 5.5, a),
                    Point::new(cx + 5.5, a),
                    Point::new(cx, b2),
                ])
            };
            ops.push(shape(tri(r.y, true), Some(p.control), None));
            ops.push(shape(tri(r.y + h2, false), Some(p.control), None));
            ops.push(shape(
                Geom::Line(
                    Point::new(col.x, r.y + h2),
                    Point::new(col.right(), r.y + h2),
                ),
                None,
                Some((p.background, 1.0)),
            ));
        }
        "visufbelemslider" => {
            let track = Rect::new(
                r.x + 15.0,
                r.y + r.h / 2.0 - 7.0,
                (r.w - 30.0).max(0.0),
                14.0,
            );
            ops.push(shape(
                Geom::RoundRect {
                    rect: track,
                    rx: 2.0,
                    ry: 2.0,
                },
                Some(p.control),
                None,
            ));
            let kx = r.x + r.w / 2.0;
            ops.push(shape(
                Geom::Rect(Rect::new(
                    track.x + 2.0,
                    track.y + 3.0,
                    (kx - track.x - 2.0).max(0.0),
                    8.0,
                )),
                Some(p.highlight),
                None,
            ));
            let kr = (r.h / 2.0 + 0.5).min(r.w / 2.0);
            let cy = r.y + r.h / 2.0;
            ops.push(shape(
                Geom::Ellipse(Rect::new(kx - kr, cy - kr, 2.0 * kr, 2.0 * kr)),
                Some(p.bright),
                None,
            ));
            let ki = kr * 0.58;
            ops.push(shape(
                Geom::Ellipse(Rect::new(kx - ki, cy - ki, 2.0 * ki, 2.0 * ki)),
                Some(p.control),
                None,
            ));
        }
        "visufbelemscrollbar" => {
            ops.push(shape(Geom::Rect(grow(r)), Some(p.bright), None));
            let s = r.h.min(r.w / 3.0);
            let cy = r.y + r.h / 2.0;
            let thumb = Rect::new(r.x + s, r.y, 16.0_f64.min(r.w - 2.0 * s).max(0.0), r.h);
            ops.push(shape(
                Geom::Rect(Rect::new(
                    thumb.right(),
                    r.y,
                    (r.right() - s - thumb.right()).max(0.0),
                    r.h,
                )),
                Some(p.control),
                None,
            ));
            ops.push(shape(Geom::Rect(thumb), Some(Argb(0xFF96_9696)), None));
            ops.push(shape(
                Geom::Rect(Rect::new(
                    thumb.x + 6.0,
                    r.y + 5.0,
                    4.0,
                    (r.h - 10.0).max(0.0),
                )),
                Some(p.background),
                None,
            ));
            let a = s * 0.3;
            ops.push(shape(
                Geom::Polygon(vec![
                    Point::new(r.x + a, cy),
                    Point::new(r.x + s - a, cy - s * 0.4),
                    Point::new(r.x + s - a, cy + s * 0.4),
                ]),
                Some(p.control),
                None,
            ));
            let rx = r.right() - s;
            ops.push(shape(
                Geom::Polygon(vec![
                    Point::new(rx + s - a, cy),
                    Point::new(rx + a, cy - s * 0.4),
                    Point::new(rx + a, cy + s * 0.4),
                ]),
                Some(p.highlight),
                None,
            ));
        }
        "visufbprogressbar" => {
            ops.push(shape(
                Geom::RoundRect {
                    rect: *r,
                    rx: 3.0,
                    ry: 3.0,
                },
                Some(p.control),
                Some((p.control, 2.0)),
            ));
            let inner = Rect::new(
                r.x + 3.0,
                r.y + 3.0,
                (r.w - 6.0).max(0.0),
                (r.h - 6.0).max(0.0),
            );
            let mut x = inner.x;
            while x + 10.0 <= inner.x + inner.w / 2.0 + 1.0 {
                ops.push(shape(
                    Geom::Rect(Rect::new(x, inner.y, 10.0, inner.h)),
                    Some(p.highlight),
                    None,
                ));
                x += 14.0;
            }
        }
        "visufbtabcontrol" => {
            let fr = Rect::new(
                r.x + 2.0,
                r.y + 24.0,
                (r.w - 4.0).max(0.0),
                (r.h - 26.0).max(0.0),
            );
            ops.push(shape(Geom::Rect(fr), None, Some((Argb(0xFFD4_D0C8), 1.0))));
            ops.push(text(
                crate::calibration::FRAME_HINT_TEXT,
                fr,
                SceneBuilder::flat_font(el),
                Argb::BLACK,
                HAlign::Center,
                VAlign::Center,
            ));
        }
        "visufbelemtable" => {
            ops.push(shape(
                Geom::Rect(Rect::new(
                    r.x + 1.0,
                    r.y + 1.0,
                    (r.w - 1.0).max(0.0),
                    (r.h - 1.0).max(0.0),
                )),
                Some(p.background),
                None,
            ));
        }
        "visufbeleminvisibleinput" => {
            ops.push(DrawOp::Shape(ShapeOp {
                geom: Geom::Rect(*r),
                fill: None,
                stroke: Some(Stroke {
                    color: Argb(0xFF80_8080),
                    width: 1.0,
                    dash: LineDash::Dot,
                }),
            }));
        }
        "visufbimageswitcher" => {
            // B6: the default image switcher (no images) draws nothing.
        }
        "visufbelemlamp" => {
            let base = el
                .string(STYLE_IMAGE_ID)
                .unwrap_or("Element-Lamp-Lamp1-Yellow");
            match style_image(b, base, &["-Off", "", "-On"]) {
                Some(src) => ops.push(image_op(*r, src)),
                None => fallback_round(ops, r, &p),
            }
        }
        "visufbelemdipswitch"
        | "visufbelempowerswitch"
        | "visufbelempushswitch"
        | "visufbelempushswitchled"
        | "visufbelemrockerswitch"
        | "visufbelemrotaryswitch" => {
            let default = match lower_type {
                "visufbelemdipswitch" => "Element-Switch-DipSwitch-Gray",
                "visufbelempowerswitch" => "Element-Switch-PowerSwitch-Gray",
                "visufbelempushswitch" => "Element-Switch-PushSwitch-Gray",
                "visufbelempushswitchled" => "Element-Switch-PushSwitchLed-Gray",
                "visufbelemrockerswitch" => "Element-Switch-RockerSwitch-Gray",
                _ => "Element-Switch-RotarySwitch-Gray",
            };
            let base = el.string(STYLE_IMAGE_ID).unwrap_or(default);
            match style_image(b, base, &["-Off", "-RightUp", "-Left", "", "-On"]) {
                Some(src) => ops.push(image_op(*r, src)),
                None => fallback_round(ops, r, &p),
            }
        }
        "visufbelemmeter"
        | "visufbelemmeter90"
        | "visufbelemmeter180"
        | "visufbelemmeter360"
        | "visufbelempotentiometer"
        | "visufbelempotentiometer360" => {
            meter(b, el, lower_type, r, &p, ops);
        }
        "visufbelembardisplay" | "visufbelembardisplayimage" => {
            let bar = Rect::new(
                r.x + 15.0,
                r.y + 2.0,
                (r.w - 30.0).max(0.0),
                (r.h * 0.46).round(),
            );
            ops.push(shape(Geom::Rect(grow(&bar)), Some(p.background), None));
            let bar_color = b.color(el, 4_034_249_374).unwrap_or(p.highlight);
            ops.push(shape(
                Geom::Rect(grow(&Rect::new(bar.x, bar.y, bar.w / 2.0, bar.h))),
                Some(bar_color),
                None,
            ));
            let sy = bar.bottom() + 4.0;
            ops.push(shape(
                Geom::Line(Point::new(bar.x, sy), Point::new(bar.right(), sy)),
                None,
                Some((p.control, 1.0)),
            ));
            let font = FontSpec {
                size_px: 11.0,
                ..std_font
            };
            for i in 0..=20 {
                let x = bar.x + bar.w * i as f64 / 20.0;
                let len = if i % 4 == 0 { 5.0 } else { 3.0 };
                ops.push(shape(
                    Geom::Line(Point::new(x, sy), Point::new(x, sy + len)),
                    None,
                    Some((p.control, 1.0)),
                ));
                if i % 4 == 0 {
                    let label = format!("{:.1}", i as f64 * 5.0);
                    ops.push(text(
                        &label,
                        Rect::new(x - 25.0, sy + 5.0, 50.0, 16.0),
                        font.clone(),
                        p.font,
                        HAlign::Center,
                        VAlign::Top,
                    ));
                }
            }
        }
        _ => return false,
    }
    true
}

fn fallback_round(ops: &mut Vec<DrawOp>, r: &Rect, p: &Palette) {
    ops.push(shape(
        Geom::Ellipse(*r),
        Some(p.bright),
        Some((p.control, 3.0)),
    ));
}

/// Meters and potentiometers: style background image, scale ticks and
/// labels on an arc, needle at mid-scale (editor idle state).
fn meter(
    b: &SceneBuilder,
    el: &ElementNode<'_>,
    ty: &str,
    r: &Rect,
    p: &Palette,
    ops: &mut Vec<DrawOp>,
) {
    let pot = ty.contains("potentiometer");
    let range = el.string(ARROW_ANGLE_RANGE).unwrap_or("TOP");
    // (pivot x, pivot y) relative to the box, label radius and needle
    // length relative to the width, start/end angle (degrees, math
    // orientation: counter-clockwise from 3 o'clock).
    let (base_default, suffixes, pivot, label_r, needle, a0, a1): (
        &str,
        Vec<String>,
        (f64, f64),
        f64,
        f64,
        f64,
        f64,
    ) = match ty {
        "visufbelemmeter90" => {
            let c = camel(range);
            let (pv, s0, s1) = match c.as_str() {
                "TopLeft" => ((0.8, 0.8), 180.0, 90.0),
                "BottomLeft" => ((0.8, 0.2), 270.0, 180.0),
                "BottomRight" => ((0.2, 0.2), 0.0, -90.0),
                _ => ((0.2, 0.8), 90.0, 0.0),
            };
            (
                "Element-Meter-Meter90-Gray",
                vec![format!("-{c}")],
                pv,
                0.51,
                0.43,
                s0,
                s1,
            )
        }
        "visufbelemmeter180" => {
            let c = camel(range);
            let (pv, s0, s1) = match c.as_str() {
                "Bottom" => ((0.5, 0.6), 360.0, 180.0),
                "Left" => ((0.6, 0.5), 270.0, 90.0),
                "Right" => ((0.4, 0.5), 90.0, -90.0),
                _ => ((0.5, 0.4), 180.0, 0.0),
            };
            (
                "Element-Meter-Meter180-Gray",
                vec![format!("-{c}")],
                pv,
                0.24,
                0.26,
                s0,
                s1,
            )
        }
        _ if pot => (
            "Element-Potentiometer-Potentiometer360-Gray",
            vec![String::new()],
            (0.5, 0.5),
            0.42,
            0.0,
            225.0,
            -45.0,
        ),
        _ => (
            "Element-Meter-Meter360-Gray",
            vec![String::new()],
            (0.5, 0.5),
            0.296,
            0.34,
            225.0,
            -45.0,
        ),
    };
    let base = el.string(STYLE_IMAGE_ID).unwrap_or(base_default);
    let sfx: Vec<&str> = suffixes
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(""))
        .collect();
    if let Some(src) = style_image(b, base, &sfx) {
        // The 180° meter image is stretched into the half box of its
        // direction (B6/B7: 250×125 band at the top of a 250×250 element).
        let half = if ty == "visufbelemmeter180" {
            match camel(range).as_str() {
                "Bottom" => Rect::new(r.x, r.y + r.h / 2.0, r.w, r.h / 2.0),
                "Left" => Rect::new(r.x, r.y, r.w / 2.0, r.h),
                "Right" => Rect::new(r.x + r.w / 2.0, r.y, r.w / 2.0, r.h),
                _ => Rect::new(r.x, r.y, r.w, r.h / 2.0),
            }
        } else {
            *r
        };
        let mut op = image_op(half, src);
        if let DrawOp::Image(i) = &mut op {
            i.scaling = ImageScaling::Anisotropic;
        }
        ops.push(op);
    } else {
        ops.push(shape(Geom::Ellipse(*r), Some(p.bright), None));
    }
    let c = Point::new(r.x + r.w * pivot.0, r.y + r.h * pivot.1);
    let lr = r.w * label_r;
    let at = |deg: f64, rad: f64| {
        Point::new(
            c.x + rad * deg.to_radians().cos(),
            c.y - rad * deg.to_radians().sin(),
        )
    };
    let label_color = if pot {
        b.style
            .color("Element-Potentiometer-LabelFontColor")
            .unwrap_or(p.control)
    } else {
        b.style
            .color("Element-Meter-LabelFontColor")
            .unwrap_or(Argb(0xFF96_9696))
    };
    let font = b.standard_font();
    for i in 0..=5 {
        let a = a0 + (a1 - a0) * i as f64 / 5.0;
        let q = at(a, lr);
        ops.push(text(
            &format!("{:.1}", i as f64 * 20.0),
            Rect::new(q.x - 25.0, q.y - 9.0, 50.0, 18.0),
            font.clone(),
            label_color,
            HAlign::Center,
            VAlign::Center,
        ));
    }
    // ticks between labels and the rim
    let (t_in, t_out) = if pot {
        (lr - r.w * 0.1, lr - r.w * 0.05)
    } else {
        (lr + r.w * 0.06, lr + r.w * 0.11)
    };
    for i in 0..=20 {
        let a = a0 + (a1 - a0) * i as f64 / 20.0;
        let len = if i % 4 == 0 { 1.0 } else { 0.5 };
        ops.push(shape(
            Geom::Line(at(a, t_in), at(a, t_in + (t_out - t_in) * len)),
            None,
            Some((label_color, 1.0)),
        ));
    }
    if needle > 0.0 {
        let tip = at((a0 + a1) / 2.0, r.w * needle);
        ops.push(shape(Geom::Line(c, tip), None, Some((Argb::WHITE, 3.0))));
        let d = r.w * 0.025;
        ops.push(shape(
            Geom::Ellipse(Rect::new(c.x - d, c.y - d, 2.0 * d, 2.0 * d)),
            Some(Argb::WHITE),
            None,
        ));
    }
}
