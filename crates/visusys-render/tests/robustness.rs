//! Robustness: every toolbox template renders at several zooms, degenerate
//! and hostile inputs never panic, big pages work, nothing leaks.

#![cfg(windows)]

use visusys_archive::Node;
use visusys_model::TemplateStore;
use visusys_render::scene::*;
use visusys_render::service::{Viewport, render_element_thumbnail, render_page_bgra};
use visusys_render::source::ElementNode;
use visusys_render::{Affine, Argb, Point, Rect};

fn builder() -> SceneBuilder {
    let schema = visusys_schema::Schema::builtin().unwrap();
    SceneBuilder::new(StyleContext::named(&schema, "Flat style"))
}

fn templates() -> Vec<(String, Node)> {
    TemplateStore::builtin()
        .entries()
        .iter()
        .filter_map(|e| Some((e.record.key.clone(), e.element().ok()?.node().clone())))
        .collect()
}

fn scene_of(items: Vec<DrawItem>) -> Scene {
    Scene {
        size: (1024, 768),
        items,
        ..Scene::default()
    }
}

#[test]
fn every_template_renders_at_several_zooms() {
    let b = builder();
    let all = templates();
    assert!(all.len() >= 50, "only {} templates", all.len());
    for (key, node) in &all {
        let item = b
            .build_element(node, ElementKey::top(0), &Affine::IDENTITY, 0)
            .unwrap_or_else(|| panic!("{key}: no item"));
        assert!(item.bounds.is_finite(), "{key}");
        let world = item.bounds.inflate(4.0);
        let scene = scene_of(vec![item.clone()]);
        for zoom in [0.1, 0.5, 1.0, 2.5, 8.0, 32.0] {
            // at high zoom only a 512-px window of the element is rendered
            let s = zoom;
            let w = (world.w * s).min(512.0) / s;
            let h = (world.h * s).min(512.0) / s;
            let vp = Viewport {
                world: Rect::new(world.x, world.y, w.max(1.0 / s), h.max(1.0 / s)),
                zoom,
                device_scale: 1.0,
            };
            let (_, _, _, stats) = render_page_bgra(&scene, &vp, None)
                .unwrap_or_else(|e| panic!("{key} @ {zoom}: {e}"));
            assert_eq!(stats.errors, 0, "{key} @ {zoom}: {stats:?}");
        }
        let thumb = render_element_thumbnail(&item, (48, 48), 1.0, None).unwrap();
        assert_eq!(thumb.pixels.len(), 48 * 48 * 4);
        assert!(
            thumb.pixels.chunks_exact(4).any(|p| p[3] != 0) || item.ops.is_empty(),
            "{key}: empty thumbnail"
        );
    }
}

/// Sets (or adds) a member value on an XML-form element tree.
fn set_member(node: &mut Node, id: u32, value: Node) {
    let list = node
        .field_mut("VisualElemMemberList")
        .and_then(|l| l.field_mut("VisualElemMemberList"))
        .and_then(Node::children_mut)
        .unwrap();
    for m in list.iter_mut() {
        if m.field("Id").and_then(Node::as_i64) == Some(id as i64) {
            if let Node::Object(o) = m
                && let Some(v) = o.fields.iter_mut().find(|f| f.name() == Some("Value"))
            {
                let mut value = value;
                value.set_name(Some("Value"));
                *v = value;
            }
            return;
        }
    }
    let mut value = value;
    value.set_name(Some("Value"));
    list.push(Node::object(
        None,
        "{c694e3a2-5c0b-4177-ab35-cb06bd5a6a02}",
        vec![Node::long(Some("Id"), id as i64), value],
    ));
}

fn rect_template() -> Node {
    templates()
        .into_iter()
        .find(|(_, n)| ElementNode::new(n).is_some_and(|e| e.type_name() == "VisuFbElemSimple"))
        .map(|(_, n)| visusys_archive::convert::to_xml_form(&n).unwrap_or(n))
        .unwrap()
}

#[test]
fn degenerate_and_hostile_geometry() {
    let b = builder();
    let cases: Vec<(&str, Vec<(u32, Node)>)> = vec![
        (
            "zero size",
            vec![
                (ids::W, Node::scalar(None, "int", "0")),
                (ids::H, Node::scalar(None, "int", "0")),
            ],
        ),
        (
            "negative size",
            vec![
                (ids::W, Node::scalar(None, "int", "-50")),
                (ids::H, Node::scalar(None, "int", "-20")),
            ],
        ),
        (
            "huge coords",
            vec![
                (ids::X, Node::scalar(None, "int", "2000000000")),
                (ids::Y, Node::scalar(None, "int", "-2000000000")),
            ],
        ),
        (
            "huge size",
            vec![
                (ids::W, Node::scalar(None, "int", "2147483647")),
                (ids::H, Node::scalar(None, "int", "2147483647")),
            ],
        ),
        (
            "garbage numbers",
            vec![
                (ids::X, Node::scalar(None, "string", "abc")),
                (ids::ANGLE, Node::scalar(None, "string", "NaN")),
            ],
        ),
        (
            "empty text",
            vec![(ids::TEXT, Node::scalar(None, "string", ""))],
        ),
        (
            "missing font",
            vec![
                (ids::TEXT, Node::scalar(None, "string", "Hello")),
                (
                    ids::FONT_NAME,
                    Node::scalar(None, "string", "No Such Font 4711"),
                ),
            ],
        ),
        (
            "huge font",
            vec![
                (ids::TEXT, Node::scalar(None, "string", "X")),
                (ids::FONT_HEIGHT, Node::scalar(None, "int", "100000")),
            ],
        ),
        (
            "huge line width",
            vec![(ids::LINE_WIDTH, Node::scalar(None, "uint", "4000000000"))],
        ),
        (
            "rotated",
            vec![
                (ids::ANGLE, Node::scalar(None, "int", "33")),
                (ids::CENTER_X, Node::scalar(None, "int", "-99999")),
            ],
        ),
        (
            "unknown enums",
            vec![
                (
                    ids::SHAPE_TYPE,
                    Node::scalar(None, "string", "VISU_ST_BOGUS"),
                ),
                (ids::FRAME_FLAGS, Node::scalar(None, "string", "PS_?")),
            ],
        ),
        (
            "long text",
            vec![(ids::TEXT, Node::scalar(None, "string", "W".repeat(20000)))],
        ),
    ];
    for (name, members) in cases {
        let mut n = rect_template();
        for (id, v) in members {
            set_member(&mut n, id, v);
        }
        let item = b
            .build_element(&n, ElementKey::top(0), &Affine::IDENTITY, 0)
            .expect(name);
        let scene = scene_of(vec![item]);
        let vp = Viewport {
            world: Rect::new(0.0, 0.0, 300.0, 200.0),
            zoom: 1.0,
            device_scale: 1.0,
        };
        render_page_bgra(&scene, &vp, None).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn hand_made_scene_edge_cases_never_panic() {
    let nan = f64::NAN;
    let ops = vec![
        DrawOp::Shape(ShapeOp {
            geom: Geom::Polygon(vec![
                Point::new(nan, 0.0),
                Point::new(1.0, 1.0),
                Point::new(2.0, 0.0),
            ]),
            fill: Some(Fill::Solid(Argb::BLACK)),
            stroke: None,
        }),
        DrawOp::Shape(ShapeOp {
            geom: Geom::Bezier(vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)]),
            fill: None,
            stroke: Some(Stroke {
                color: Argb::BLACK,
                width: 1.0,
                dash: LineDash::DashDot,
            }),
        }),
        DrawOp::Shape(ShapeOp {
            geom: Geom::Pie {
                rect: Rect::new(0.0, 0.0, 0.0, 10.0),
                start: 0.0,
                sweep: 360.0,
            },
            fill: Some(Fill::Gradient(Gradient {
                kind: GradientKind::Radial,
                c1: Argb::WHITE,
                c2: Argb::BLACK,
                angle: 0.0,
                center: Point::new(1e9, -1e9),
            })),
            stroke: None,
        }),
        DrawOp::PopClip,
        DrawOp::PushClip(Rect::new(0.0, 0.0, -5.0, nan)),
        DrawOp::Text(TextOp {
            text: "\u{0}\u{FFFF}\r\n\t".into(),
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            font: FontSpec {
                family: String::new(),
                size_px: 0.0,
                style: 255,
            },
            color: Argb::BLACK,
            h: HAlign::Right,
            v: VAlign::Bottom,
            format: TextFormat::Ellipsis,
        }),
        DrawOp::Image(ImageOp {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            source: ImageSource::Pool("Nowhere.Nothing".into()),
            scaling: ImageScaling::Isotropic,
            h: HAlign::Center,
            v: VAlign::Center,
            transparent: Some(Argb::BLACK),
        }),
        DrawOp::Placeholder(PlaceholderOp {
            rect: Rect::new(10.0, 10.0, 200.0, 100.0),
            type_name: "X".into(),
            label: "X".into(),
            glyph: Glyph::Chart,
        }),
    ];
    let item = DrawItem {
        key: ElementKey::top(0),
        source_id: None,
        type_name: "Test".into(),
        identifier: String::new(),
        transform: Affine::IDENTITY,
        bounds: Rect::new(0.0, 0.0, 300.0, 300.0),
        frame: Rect::new(0.0, 0.0, 300.0, 300.0),
        ops,
        children: Vec::new(),
        fidelity: visusys_render::Fidelity::Placeholder,
    };
    let scene = scene_of(vec![item]);
    let vp = Viewport {
        world: Rect::new(0.0, 0.0, 300.0, 300.0),
        zoom: 1.0,
        device_scale: 1.0,
    };
    // individual GDI+ failures are counted, never fatal
    render_page_bgra(&scene, &vp, None).unwrap();
    // invalid viewports are errors, not panics
    for (z, w) in [
        (f64::NAN, 10.0),
        (1.0, 0.0),
        (1.0, 1e9),
        (f64::INFINITY, 10.0),
    ] {
        let vp = Viewport {
            world: Rect::new(0.0, 0.0, w, 10.0),
            zoom: z,
            device_scale: 1.0,
        };
        let _ = render_page_bgra(&scene, &vp, None);
    }
}

/// Deterministic pseudo-random member mutations on every template.
#[test]
fn mutated_templates_never_panic() {
    let b = builder();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let values = [
        "0",
        "-1",
        "65535",
        "-32768",
        "2147483647",
        "abc",
        "",
        "TRUE",
        "1e308",
        "VISU_ST_ROUNDRECT",
        "PS_DOT",
        "LINEBREAK",
    ];
    for (key, node) in templates() {
        let base = visusys_archive::convert::to_xml_form(&node).unwrap_or(node);
        let el_ids: Vec<u32> = ElementNode::new(&base)
            .map(|e| e.member_ids().collect())
            .unwrap_or_default();
        for _ in 0..6 {
            let mut n = base.clone();
            for _ in 0..4 {
                if el_ids.is_empty() {
                    break;
                }
                let id = el_ids[(next() % el_ids.len() as u64) as usize];
                let v = values[(next() % values.len() as u64) as usize];
                set_member(&mut n, id, Node::scalar(None, "string", v));
            }
            if let Some(item) = b.build_element(&n, ElementKey::top(0), &Affine::IDENTITY, 0) {
                let scene = scene_of(vec![item]);
                let vp = Viewport {
                    world: Rect::new(-50.0, -50.0, 400.0, 400.0),
                    zoom: 1.0,
                    device_scale: 1.0,
                };
                let _ = render_page_bgra(&scene, &vp, None).map_err(|e| eprintln!("{key}: {e}"));
            }
        }
    }
}

fn big_page(n: usize) -> Scene {
    let b = builder();
    let base = rect_template();
    let mut items = Vec::with_capacity(n);
    for i in 0..n {
        let mut e = base.clone();
        set_member(
            &mut e,
            ids::X,
            Node::scalar(None, "int", ((i % 100) * 10).to_string()),
        );
        set_member(
            &mut e,
            ids::Y,
            Node::scalar(None, "int", ((i / 100) * 7 % 760).to_string()),
        );
        set_member(&mut e, ids::W, Node::scalar(None, "int", "40"));
        set_member(&mut e, ids::H, Node::scalar(None, "int", "20"));
        if i % 3 == 0 {
            set_member(
                &mut e,
                ids::TEXT,
                Node::scalar(None, "string", format!("T{i}")),
            );
        }
        items.push(
            b.build_element(&e, ElementKey::top(i as u32), &Affine::IDENTITY, 0)
                .unwrap(),
        );
    }
    scene_of(items)
}

#[test]
fn ten_thousand_elements() {
    let scene = big_page(10_000);
    assert_eq!(scene.item_count(), 10_000);
    let t0 = std::time::Instant::now();
    let (_, _, _, stats) = render_page_bgra(&scene, &Viewport::page(&scene), None).unwrap();
    eprintln!("10 000 elements: {:?}, {stats:?}", t0.elapsed());
    assert_eq!(stats.items, 10_000);
    assert_eq!(stats.errors, 0);
}

#[test]
fn ids_used_by_builder_match_values() {
    // sanity: the text member written by set_member is read back
    let mut n = rect_template();
    set_member(&mut n, ids::TEXT, Node::scalar(None, "string", "abc"));
    let el = ElementNode::new(&n).unwrap();
    assert_eq!(el.string(ids::TEXT), Some("abc"));
}
