//! Page reorder / duplicate; typed gradients against the IDE reference
//! page B4_Gradient (27 gradient rectangles generated and pasted into
//! CODESYS 3.5.22.30, see research 06 §B).

mod common;

use common::*;
use visusys_model::clipboard::payload_to_elements;
use visusys_model::frames::{FrameReference, parse_interface};
use visusys_model::ids;
use visusys_model::{ColorValue, Gradient, Point, PropValue, geometry, props};

#[test]
fn move_and_duplicate_pages() {
    let (mut doc, a) = doc_with_page();
    let (b, _) = doc.add_page("Second", (640, 480)).unwrap();
    let (c, _) = doc.add_page("Third", (640, 480)).unwrap();
    doc.clear_history();
    let before = doc.clone();
    doc.move_page(c, 0).unwrap();
    let order: Vec<_> = doc.pages().iter().map(|p| p.id()).collect();
    assert_eq!(order, [c, a, b]);
    doc.undo().unwrap();
    assert!(doc == before);

    // a page with a frame, a group and texts
    let (r, _) = doc
        .create_element(a, "Basis/Rechteck", Point::new(10, 10), None)
        .unwrap();
    let (r2, _) = doc
        .create_element(a, "Basis/Ellipse", Point::new(10, 60), None)
        .unwrap();
    doc.set_property(a, &[r], ids::TEXT, PropValue::Text("Hi".into()))
        .unwrap();
    doc.group(a, &[r, r2]).unwrap();
    let (f, _) = doc
        .create_element(a, "Basis/Frame", Point::new(200, 10), None)
        .unwrap();
    doc.set_page_interface(b, "VAR_INPUT\n\tx : BOOL;\nEND_VAR")
        .unwrap();
    let mut params = parse_interface("VAR_INPUT\n\tx : BOOL;\nEND_VAR");
    params[0].value_expression = Some("TRUE".into());
    doc.set_frame_references(
        a,
        f,
        &[FrameReference {
            visu_name: "Second".into(),
            parameters: params,
        }],
    )
    .unwrap();
    doc.clear_history();
    let before = doc.clone();
    let (d, rep) = doc.duplicate_page(a).unwrap();
    assert!(rep.pages_changed);
    let src = doc.page(a).unwrap();
    let dup = doc.page(d).unwrap();
    assert_eq!(dup.name(), "Test_1");
    assert_eq!(doc.pages()[1].id(), d);
    assert_ne!(dup.guid(), src.guid());
    assert_eq!(dup.len(), src.len());
    for (x, y) in src.all_ids().into_iter().zip(dup.all_ids()) {
        let (ex, ey) = (src.element(x).unwrap(), dup.element(y).unwrap());
        assert_ne!(ex.guid(), ey.guid());
        assert_eq!(ey.owner_guid(), Some(dup.guid()));
        assert_eq!(ex.identifier(), ey.identifier());
        assert_eq!(geometry::frame(ex), geometry::frame(ey));
    }
    // frame references untouched
    let fd = dup
        .all_ids()
        .into_iter()
        .find(|&i| dup.element(i).unwrap().type_name() == "VisuFbFrame")
        .unwrap();
    assert_eq!(
        visusys_model::frames::frame_references(dup.element(fd).unwrap()),
        visusys_model::frames::frame_references(src.element(f).unwrap())
    );
    // second duplicate gets the next free name; one undo step each
    let (d2, _) = doc.duplicate_page(a).unwrap();
    assert_eq!(doc.page(d2).unwrap().name(), "Test_2");
    let (d3, _) = doc.duplicate_page(d).unwrap();
    assert_eq!(doc.page(d3).unwrap().name(), "Test_3");
    doc.undo().unwrap();
    doc.undo().unwrap();
    doc.undo().unwrap();
    assert!(doc == before);
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap()
}

#[test]
fn gradients_of_the_b4_reference_page_decode_and_round_trip() {
    let blob = std::fs::read(own_fixtures().join("B4_Gradient.payload.bin")).unwrap();
    let spec: Vec<serde_json::Value> = serde_json::from_slice(
        &std::fs::read(own_fixtures().join("B4_Gradient.spec.json")).unwrap(),
    )
    .unwrap();
    let elems = payload_to_elements(&blob).unwrap();
    assert_eq!(elems.len(), spec.len());
    let repo = &schema().repository;
    let mut checked = 0;
    for s in &spec {
        let (x, y) = (
            s["x"].as_i64().unwrap() as i32,
            s["y"].as_i64().unwrap() as i32,
        );
        let e = elems
            .iter()
            .find(|e| {
                let f = geometry::frame(e);
                (f.x, f.y) == (x, y)
            })
            .unwrap_or_else(|| panic!("no element at {x},{y}"));
        assert_eq!(
            props::get(repo, e, ids::USE_GRADIENT),
            PropValue::Bool(true)
        );
        let PropValue::Gradient(g) = props::get(repo, e, ids::GRADIENT) else {
            panic!("gradient expected at {x},{y}");
        };
        assert_eq!(i64::from(g.kind), s["type"].as_i64().unwrap(), "{s}");
        if let Some(a) = s["angle"].as_i64() {
            assert_eq!(i64::from(g.angle), a, "{s}");
        }
        if let Some(c) = s["cx"].as_i64() {
            assert_eq!(i64::from(g.center_x), c, "{s}");
            assert_eq!(i64::from(g.center_y), s["cy"].as_i64().unwrap(), "{s}");
        }
        if let Some(o) = s["one_color"].as_bool() {
            assert_eq!(g.one_color, o, "{s}");
            assert_eq!(
                i64::from(g.brightness),
                s["brightness"].as_i64().unwrap(),
                "{s}"
            );
        }
        if let Some(c) = s["c1"].as_str() {
            assert_eq!(g.color1.argb(), hex(c), "{s}");
        }
        if let Some(c) = s["c2"].as_str() {
            assert_eq!(g.color2.argb(), hex(c), "{s}");
        }
        if let Some(k) = s["kind"].as_str() {
            assert_eq!(e.member_str(ids::SHAPE), Some(k));
        }
        checked += 1;
    }
    assert_eq!(checked, 27);

    // set / get round trip on the pasted page, and setting the original
    // value back restores the stored node exactly
    let (mut doc, page) = doc_with_page();
    let (ids_, _) = doc.paste(page, elems, None, None).unwrap();
    for &id in &ids_ {
        let orig_node = doc
            .page(page)
            .unwrap()
            .element(id)
            .unwrap()
            .member(ids::GRADIENT)
            .unwrap()
            .clone();
        let PropValue::Gradient(g) = doc.property(page, id, ids::GRADIENT).unwrap() else {
            panic!()
        };
        let edited = Gradient {
            kind: (g.kind + 1) % 3,
            angle: g.angle + 15,
            center_x: 25,
            center_y: 75,
            one_color: !g.one_color,
            brightness: 40,
            color1: g.color2.clone(),
            color2: ColorValue::Named {
                name: "Element-Background-Color".into(),
                cached: 0xFFEA_EAE8,
            },
            color_bright: ColorValue::Argb(0xFF10_2030),
        };
        doc.set_property(
            page,
            &[id],
            ids::GRADIENT,
            PropValue::Gradient(edited.clone()),
        )
        .unwrap();
        assert_eq!(
            doc.property(page, id, ids::GRADIENT).unwrap(),
            PropValue::Gradient(edited)
        );
        doc.set_property(page, &[id], ids::GRADIENT, PropValue::Gradient(g))
            .unwrap();
        let back = doc
            .page(page)
            .unwrap()
            .element(id)
            .unwrap()
            .member(ids::GRADIENT)
            .unwrap();
        // colours return to the literal form they had
        assert_eq!(back, &orig_node);
    }

    // a rectangle without gradient gets a fresh, typed one
    let (r, _) = doc
        .create_element(page, "Basis/Rechteck", Point::new(0, 600), None)
        .unwrap();
    let g = Gradient {
        kind: 2,
        angle: 90,
        ..Gradient::default()
    };
    doc.set_property(page, &[r], ids::USE_GRADIENT, PropValue::Bool(true))
        .unwrap();
    doc.set_property(page, &[r], ids::GRADIENT, PropValue::Gradient(g.clone()))
        .unwrap();
    assert_eq!(
        doc.property(page, r, ids::GRADIENT).unwrap(),
        PropValue::Gradient(g)
    );
}
