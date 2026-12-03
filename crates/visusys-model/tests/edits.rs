//! Edit-then-serialize: only the expected members change in the encoded
//! tree.

mod common;

use common::*;
use visusys_model::access;
use visusys_model::actions::{EventActions, InputAction};
use visusys_model::clipboard::{PayloadOptions, payload_to_elements, selection_to_payload};
use visusys_model::ids;
use visusys_model::{ColorValue, ElemId, Element, PageId, PropValue, Rect, geometry};

fn fixture(name: &str) -> Vec<Element> {
    let blob = payloads().into_iter().find(|(n, _)| n == name).unwrap().1;
    payload_to_elements(&blob).unwrap()
}

/// Pastes a fixture; returns doc, page, id and the element as encoded
/// before the edit (from a keep-identity payload).
fn setup(name: &str) -> (visusys_model::Document, PageId, ElemId, Element) {
    let (mut doc, page) = doc_with_page();
    let (ids, _) = doc.paste(page, fixture(name), None, None).unwrap();
    let before = encoded(&doc, page, ids[0]);
    (doc, page, ids[0], before)
}

fn encoded(doc: &visusys_model::Document, page: PageId, id: ElemId) -> Element {
    let blob = selection_to_payload(
        doc.page(page).unwrap(),
        &[id],
        &PayloadOptions::keep_identity(),
    )
    .unwrap();
    payload_to_elements(&blob).unwrap().remove(0)
}

fn changed(doc: &visusys_model::Document, page: PageId, id: ElemId, before: &Element) -> Vec<u32> {
    let after = encoded(doc, page, id);
    let (m, fields) = diff(before, &after);
    assert!(fields.is_empty(), "trailer changed: {fields:?}");
    m
}

#[test]
fn move_changes_position_and_centre_only() {
    let (mut doc, page, id, before) = setup("a_rect");
    doc.move_by(page, &[id], 37, 13).unwrap();
    assert_eq!(
        changed(&doc, page, id, &before),
        vec![ids::Y, ids::CENTER_X, ids::CENTER_Y, ids::X]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    );
    let e = doc.page(page).unwrap().element(id).unwrap();
    assert_eq!(geometry::frame(e), Rect::new(57, 33, 100, 60));
    assert_eq!(geometry::pivot(e), geometry::Point::new(107, 63));
}

#[test]
fn move_matches_codesys_capture() {
    // a2 is a_rect moved to (57,33) and recoloured in CODESYS
    let (mut doc, page, id, _) = setup("a_rect");
    doc.move_by(page, &[id], 37, 13).unwrap();
    doc.set_property(
        page,
        &[id],
        ids::FILL_COLOR,
        PropValue::Color(ColorValue::Argb(0xFF12_3456)),
    )
    .unwrap();
    let mine = encoded(&doc, page, id);
    let theirs = fixture("a2_rect_moved_recolored").remove(0);
    let (m, _) = diff(&mine, &theirs);
    assert!(m.is_empty(), "differs from the CODESYS capture in {m:?}");
}

#[test]
fn resize_changes_size_and_centre() {
    let (mut doc, page, id, before) = setup("a_rect");
    doc.resize(page, id, Rect::new(20, 20, 200, 30)).unwrap();
    let mut want = vec![ids::WIDTH, ids::HEIGHT, ids::CENTER_X, ids::CENTER_Y];
    want.sort();
    assert_eq!(changed(&doc, page, id, &before), want);
}

#[test]
fn set_text_colour_variable() {
    let (mut doc, page, id, before) = setup("b_rect_text_vars");
    let had_text_id = before.has_member(ids::TEXT_ID);
    doc.set_property(page, &[id], ids::TEXT, PropValue::Text("Hello %s".into()))
        .unwrap();
    let mut want = vec![ids::TEXT];
    if had_text_id {
        want.push(ids::TEXT_ID);
    }
    want.sort();
    assert_eq!(changed(&doc, page, id, &before), want);

    let (mut doc, page, id, before) = setup("b_rect_text_vars");
    doc.set_property(
        page,
        &[id],
        ids::FRAME_COLOR,
        PropValue::Color(ColorValue::Argb(0xFF00_FF00)),
    )
    .unwrap();
    assert_eq!(changed(&doc, page, id, &before), vec![ids::FRAME_COLOR]);

    let (mut doc, page, id, before) = setup("b_rect_text_vars");
    doc.set_property(
        page,
        &[id],
        ids::TEXT_VARIABLE,
        PropValue::Expression("GVL.rOther".into()),
    )
    .unwrap();
    let c = changed(&doc, page, id, &before);
    assert!(c.contains(&ids::TEXT_VARIABLE));
    assert!(
        c.iter()
            .all(|&i| i == ids::TEXT_VARIABLE || i == ids::STATIC_ELEMENT)
    );
    let e = doc.page(page).unwrap().element(id).unwrap();
    assert_eq!(access::text_variable(e), Some("GVL.rOther"));
}

#[test]
fn named_colour_and_enum_validation() {
    let (mut doc, page, id, _) = setup("a_rect");
    let named = ColorValue::Named {
        name: "BasicElement-Fill-Color".into(),
        cached: 0xFFFF_FFFF,
    };
    doc.set_property(
        page,
        &[id],
        ids::FILL_COLOR,
        PropValue::Color(named.clone()),
    )
    .unwrap();
    assert_eq!(
        doc.property(page, id, ids::FILL_COLOR).unwrap(),
        PropValue::Color(named)
    );
    doc.set_property(page, &[id], ids::H_ALIGN, PropValue::Enum("LEFT".into()))
        .unwrap();
    assert!(
        doc.set_property(
            page,
            &[id],
            ids::H_ALIGN,
            PropValue::Enum("SIDEWAYS".into())
        )
        .is_err()
    );
    assert_eq!(
        doc.property(page, id, ids::H_ALIGN).unwrap(),
        PropValue::Enum("LEFT".into())
    );
}

#[test]
fn polygon_move_changes_points_only() {
    let (mut doc, page, id, before) = setup("c_polygon");
    let pts = access::points(doc.page(page).unwrap().element(id).unwrap());
    assert_eq!(pts.len(), 5);
    doc.move_by(page, &[id], 5, -3).unwrap();
    let c = changed(&doc, page, id, &before);
    assert!(c.contains(&ids::CENTER_X));
    let pts2 = access::points(doc.page(page).unwrap().element(id).unwrap());
    for (a, b) in pts.iter().zip(&pts2) {
        assert_eq!((b.x - a.x, b.y - a.y), (5, -3));
    }
    // only point members and the centre changed
    let base = "m_StaticPosition";
    let point_ids: Vec<u32> = (0..5)
        .flat_map(|k| {
            [
                Element::point_id(base, k, false),
                Element::point_id(base, k, true),
            ]
        })
        .collect();
    assert!(
        c.iter()
            .all(|i| point_ids.contains(i) || *i == ids::CENTER_X || *i == ids::CENTER_Y),
        "{c:?}"
    );
}

#[test]
fn polygon_point_count_change_updates_type_node() {
    let (mut doc, page, id, _) = setup("c_polygon");
    let mut pts = access::points(doc.page(page).unwrap().element(id).unwrap());
    pts.push(geometry::Point::new(300, 300));
    pts.push(geometry::Point::new(310, 280));
    doc.set_property(
        page,
        &[id],
        ids::POLYGON_POSITION,
        PropValue::Points(pts.clone()),
    )
    .unwrap();
    let e = doc.page(page).unwrap().element(id).unwrap();
    assert_eq!(access::points(e), pts);
    let tn = e.member(ids::POLYGON_POSITION).unwrap();
    let mut counts = Vec::new();
    tn.walk(&mut |n| {
        if n.field("TypeNodeName").and_then(|x| x.as_str()) == Some("iPointCount") {
            counts.push(n.field("BasicTypeNodeValue").and_then(|x| x.as_i64()));
        }
    });
    assert!(!counts.is_empty());
    assert!(counts.iter().all(|c| *c == Some(7)), "{counts:?}");
    // and back to 5
    pts.truncate(5);
    doc.set_property(
        page,
        &[id],
        ids::POLYGON_POSITION,
        PropValue::Points(pts.clone()),
    )
    .unwrap();
    assert_eq!(
        access::points(doc.page(page).unwrap().element(id).unwrap()),
        pts
    );
}

#[test]
fn line_keeps_position_members_in_sync() {
    let (mut doc, page, id, _) = setup("c_line");
    let e = doc.page(page).unwrap().element(id).unwrap();
    let consistent = geometry::stored_rect(e) == geometry::frame(e);
    doc.move_by(page, &[id], 10, 10).unwrap();
    let e = doc.page(page).unwrap().element(id).unwrap();
    if consistent {
        assert_eq!(geometry::stored_rect(e), geometry::frame(e));
    }
    assert!(matches!(access::kind(e), geometry::ShapeKind::Line { .. }));
}

#[test]
fn input_actions_typed_roundtrip() {
    let (mut doc, page, id, before) = setup("c_button");
    let e = doc.page(page).unwrap().element(id).unwrap();
    let mut ev = access::input_actions(e);
    assert_eq!(ev[0].event, "OnMouseClick");
    assert!(matches!(
        ev[0].actions[0],
        InputAction::ToggleVariable { .. }
    ));
    // unchanged write-back is a no-op
    let r = doc.set_input_actions(page, id, &ev).unwrap();
    assert!(r.is_empty());
    if let InputAction::ToggleVariable { variable } = &mut ev[0].actions[0] {
        *variable = "GVL.xOther".into();
    }
    ev[0].actions.push(InputAction::ChangeVisu {
        kind: "Assignment".into(),
        target: "Visu2".into(),
        expr: String::new(),
    });
    ev.push(EventActions {
        event: "OnMouseDown".into(),
        actions: vec![InputAction::ExecuteSt {
            code: "x := x + 1;".into(),
        }],
    });
    doc.set_input_actions(page, id, &ev).unwrap();
    let e = doc.page(page).unwrap().element(id).unwrap();
    assert_eq!(access::input_actions(e), ev);
    let (m, fields) = diff(&before, &encoded(&doc, page, id));
    assert!(m.iter().all(|&i| i == ids::STATIC_ELEMENT), "{m:?}");
    assert_eq!(fields, vec!["VisualElementInputActions".to_string()]);
}

#[test]
fn replace_expressions_rewrites_members_and_actions() {
    let (mut doc, page) = doc_with_page();
    let mut all = fixture("b_rect_text_vars");
    all.extend(fixture("c_button"));
    let (ids_, _) = doc.paste(page, all, None, None).unwrap();
    doc.replace_expressions(page, &ids_, &|s| {
        s.contains("GVL_Clip")
            .then(|| s.replace("GVL_Clip", "GVL_New"))
    })
    .unwrap();
    let p = doc.page(page).unwrap();
    let a = p.element(ids_[0]).unwrap();
    assert_eq!(access::text_variable(a), Some("GVL_New.sText"));
    assert_eq!(a.member_str(ids::TOGGLE_COLOR), Some("GVL_New.xToggle"));
    let b = p.element(ids_[1]).unwrap();
    match &access::input_actions(b)[0].actions[0] {
        InputAction::ToggleVariable { variable } => assert_eq!(variable, "GVL_New.xToggle"),
        other => panic!("{other:?}"),
    }
    // undo restores
    doc.undo().unwrap();
    let a = doc.page(page).unwrap().element(ids_[0]).unwrap();
    assert_eq!(access::text_variable(a), Some("GVL_Clip.sText"));
}

#[test]
fn frame_references_are_read() {
    let (doc, page, id, _) = setup("c_frame");
    let e = doc.page(page).unwrap().element(id).unwrap();
    let refs = access::frame_references(e);
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].visualization, "Visu2");
}

#[test]
fn font_write_clears_named_colour_and_syncs_flat_leaves() {
    let (mut doc, page, id, _) = setup("c_label");
    let PropValue::Font(mut f) = doc.property(page, id, ids::FONT).unwrap() else {
        panic!("font expected");
    };
    f.style_name = None;
    f.size = 24;
    f.style = 1;
    f.color = ColorValue::Argb(0xFFFF_FFFF);
    doc.set_property(page, &[id], ids::FONT, PropValue::Font(f.clone()))
        .unwrap();
    let e = doc.page(page).unwrap().element(id).unwrap();
    let PropValue::Font(g) = doc.property(page, id, ids::FONT).unwrap() else {
        panic!()
    };
    assert_eq!(g.size, 24);
    assert_eq!(g.color, ColorValue::Argb(0xFFFF_FFFF));
    let font_obj = &e.member(ids::FONT).unwrap().children()[0];
    assert!(font_obj.field("NamedColor").unwrap().is_null());
    if e.has_member(ids::FONT_HEIGHT) {
        assert_eq!(e.member_i64(ids::FONT_HEIGHT), Some(24));
    }
}
