//! Scene builder tests (pure Rust, any OS).

use std::io::Read;

use visusys_render::scene::*;
use visusys_render::source::PageSource;
use visusys_render::{Argb, Fidelity, Rect};

fn page(name: &str) -> Scene {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/golden/inputs/{name}.xml.gz"));
    let mut gz = flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap());
    let mut xml = Vec::new();
    gz.read_to_end(&mut xml).unwrap();
    let schema = visusys_schema::Schema::builtin().unwrap();
    SceneBuilder::new(StyleContext::named(&schema, "Flat style"))
        .build_page(&PageSource::from_xml(&xml).unwrap(), 7)
}

fn text_of(item: &DrawItem) -> Option<&TextOp> {
    item.ops.iter().find_map(|o| match o {
        DrawOp::Text(t) => Some(t),
        _ => None,
    })
}

#[test]
fn b1_fonts_resolve_sizes_styles_and_style_fonts() {
    let s = page("B1_Fonts");
    assert_eq!(s.revision, 7);
    assert_eq!(s.items.len(), 28);
    let t = text_of(&s.items[0]).unwrap();
    assert_eq!((t.font.family.as_str(), t.font.size_px), ("Arial", 8.0));
    // style 15 = bold + italic + underline + strikeout
    assert!(
        s.items
            .iter()
            .filter_map(text_of)
            .any(|t| t.font.style == 15)
    );
    // the last element uses Font-Standard → Segoe UI 12 (style wins)
    let last = text_of(s.items.last().unwrap()).unwrap();
    assert_eq!(
        (last.font.family.as_str(), last.font.size_px),
        ("Segoe UI", 12.0)
    );
}

#[test]
fn b2_alignment_format_and_multiline() {
    let s = page("B2_TextLayout");
    let t = text_of(&s.items[0]).unwrap();
    assert_eq!(
        (t.h, t.v, t.format),
        (HAlign::Left, VAlign::Top, TextFormat::Clip)
    );
    assert_eq!(text_of(&s.items[11]).unwrap().format, TextFormat::LineBreak);
    assert_eq!(text_of(&s.items[13]).unwrap().format, TextFormat::Ellipsis);
    let ml = text_of(&s.items[15]).unwrap();
    assert_eq!(ml.text, "Line1\nLine2\nLine3");
    assert_eq!(ml.color, Argb::BLACK);
}

#[test]
fn b3_shapes_lines_pies() {
    let s = page("B3_Shapes");
    let shape = |i: usize| match &s.items[i].ops[0] {
        DrawOp::Shape(sh) => sh.clone(),
        o => panic!("{o:?}"),
    };
    assert!(matches!(shape(5).geom, Geom::RoundRect { rx, .. } if rx == 5.0));
    assert!(matches!(shape(18).geom, Geom::RoundRect { rx, .. } if rx == 30.0));
    assert!(matches!(shape(10).geom, Geom::Ellipse(_)));
    assert_eq!(shape(21).stroke.unwrap().dash, LineDash::Dash);
    assert!(shape(29).stroke.is_none(), "PS_HOLLOW");
    assert!(shape(32).fill.is_none(), "BS_HOLLOW");
    // pie (0, 90): everything except the upper-right quadrant
    match shape(50).geom {
        Geom::Pie { start, sweep, .. } => assert_eq!((start, sweep), (-0.0, 270.0)),
        g => panic!("{g:?}"),
    }
    assert!(matches!(shape(44).geom, Geom::Polygon(ref p) if p.len() == 5));
    assert!(matches!(shape(48).geom, Geom::Bezier(ref p) if p.len() == 5));
}

#[test]
fn b4_gradients_and_one_colour_mode() {
    let s = page("B4_Gradient");
    let fill = |i: usize| match &s.items[i].ops[0] {
        DrawOp::Shape(sh) => sh.fill.unwrap(),
        o => panic!("{o:?}"),
    };
    match fill(1) {
        Fill::Gradient(g) => assert_eq!((g.kind, g.angle), (GradientKind::Linear, 45.0)),
        f => panic!("{f:?}"),
    }
    assert!(matches!(fill(4), Fill::Gradient(g) if g.kind == GradientKind::Radial));
    assert!(matches!(fill(8), Fill::Gradient(g) if g.kind == GradientKind::Axial));
    assert_eq!(
        fill(16),
        Fill::Solid(Argb(0xFF20_60C0)),
        "one-colour mode is flat"
    );
}

#[test]
fn b5_rotation_transform() {
    let s = page("B5_Rotation");
    let it = &s.items[1];
    assert!(!it.transform.is_identity());
    let c = it.transform.apply(visusys_render::Point::new(360.0, 90.0));
    assert!(
        (c.x - 360.0).abs() < 1e-6 && (c.y - 90.0).abs() < 1e-6,
        "rotates about the centre"
    );
    assert!(it.bounds.h > 60.0);
}

#[test]
fn b6_tiers_and_controls() {
    let s = page("B6_Controls");
    let tiers: Vec<Fidelity> = s.items.iter().map(|i| i.fidelity).collect();
    assert_eq!(tiers.iter().filter(|t| **t == Fidelity::Exact).count(), 6);
    assert!(
        s.items
            .iter()
            .filter(|i| i.fidelity == Fidelity::Placeholder)
            .all(|i| matches!(i.ops[0], DrawOp::Placeholder(_)))
    );
    assert!(
        s.items
            .iter()
            .filter(|i| i.fidelity == Fidelity::Approximate)
            .all(|i| !i.ops.iter().any(|o| matches!(o, DrawOp::Placeholder(_))))
    );
    let frame = s
        .items
        .iter()
        .find(|i| i.type_name == "VisuFbFrame")
        .unwrap();
    assert_eq!(text_of(frame).unwrap().text, "Will be a Frame");
    assert!(s.find(&ElementKey::top(3)).is_some());
    assert!(s.items_in(&Rect::new(0.0, 0.0, 20.0, 20.0)).contains(&0));
}

#[test]
fn b7_style_colours_and_named_font_colour() {
    let s = page("B7_HMI");
    // title: explicit white is ignored while NamedColor is set
    let title = text_of(&s.items[1]).unwrap();
    assert_eq!(title.color, Argb::BLACK);
    let button = s
        .items
        .iter()
        .find(|i| i.type_name == "VisuFbElemButton")
        .unwrap();
    match &button.ops[0] {
        DrawOp::Shape(sh) => assert_eq!(sh.fill, Some(Fill::Solid(Argb(0xFF50_5050)))),
        o => panic!("{o:?}"),
    }
    assert_eq!(text_of(button).unwrap().color, Argb::WHITE);
}
