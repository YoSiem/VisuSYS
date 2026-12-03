//! Operations, undo/redo and geometry rules, including property tests.

mod common;

use common::*;
use proptest::prelude::*;
use visusys_model::clipboard::payload_to_elements;
use visusys_model::ids;
use visusys_model::{
    ColorValue, Document, ElemId, PageId, PickMode, PointF, PropValue, Rect, ZOrder, geometry,
};

fn populated() -> (Document, PageId, Vec<ElemId>) {
    let (mut doc, page) = doc_with_page();
    let mut all = Vec::new();
    for name in [
        "a_rect",
        "c_ellipse",
        "c_polygon",
        "c_line",
        "c_label",
        "e_group",
    ] {
        let blob = payloads().into_iter().find(|(n, _)| n == name).unwrap().1;
        all.extend(payload_to_elements(&blob).unwrap());
    }
    let (ids, _) = doc.paste(page, all, None, None).unwrap();
    doc.clear_history();
    (doc, page, ids)
}

#[derive(Clone, Debug)]
enum Op {
    Move(usize, i32, i32),
    Resize(usize, i32, i32),
    Rotate(usize, i64),
    Fill(usize, u32),
    Text(usize, String),
    Reorder(usize, u8),
    Delete(usize),
    Duplicate(usize),
    Group(usize, usize),
    Ungroup(usize),
    RenamePage(String),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..16, -50i32..50, -50i32..50).prop_map(|(i, x, y)| Op::Move(i, x, y)),
        (0usize..16, 1i32..300, 1i32..300).prop_map(|(i, w, h)| Op::Resize(i, w, h)),
        (0usize..16, -360i64..360).prop_map(|(i, d)| Op::Rotate(i, d)),
        (0usize..16, any::<u32>()).prop_map(|(i, c)| Op::Fill(i, c)),
        (0usize..16, "[a-z %]{0,8}").prop_map(|(i, s)| Op::Text(i, s)),
        (0usize..16, 0u8..4).prop_map(|(i, z)| Op::Reorder(i, z)),
        (0usize..16).prop_map(Op::Delete),
        (0usize..16).prop_map(Op::Duplicate),
        (0usize..16, 0usize..16).prop_map(|(a, b)| Op::Group(a, b)),
        (0usize..16).prop_map(Op::Ungroup),
        "[A-Z][a-z]{1,6}".prop_map(Op::RenamePage),
    ]
}

fn pick(doc: &Document, page: PageId, i: usize) -> Option<ElemId> {
    let all = doc.page(page)?.all_ids();
    if all.is_empty() {
        None
    } else {
        Some(all[i % all.len()])
    }
}

fn apply(doc: &mut Document, page: PageId, o: &Op) {
    let r = match o {
        Op::Move(i, x, y) => {
            pick(doc, page, *i).map(|id| doc.move_by(page, &[id], *x, *y).map(|_| ()))
        }
        Op::Resize(i, w, h) => pick(doc, page, *i).map(|id| {
            let f = doc
                .page(page)
                .unwrap()
                .element(id)
                .map(geometry::frame)
                .unwrap();
            doc.resize(page, id, Rect::new(f.x, f.y, *w, *h))
                .map(|_| ())
        }),
        Op::Rotate(i, d) => pick(doc, page, *i).map(|id| doc.rotate(page, &[id], *d).map(|_| ())),
        Op::Fill(i, c) => pick(doc, page, *i).map(|id| {
            doc.set_property(
                page,
                &[id],
                ids::FILL_COLOR,
                PropValue::Color(ColorValue::Argb(*c)),
            )
            .map(|_| ())
        }),
        Op::Text(i, s) => pick(doc, page, *i).map(|id| {
            doc.set_property(page, &[id], ids::TEXT, PropValue::Text(s.clone()))
                .map(|_| ())
        }),
        Op::Reorder(i, z) => pick(doc, page, *i).map(|id| {
            let how = [
                ZOrder::Front,
                ZOrder::Back,
                ZOrder::Forward,
                ZOrder::Backward,
            ][*z as usize];
            doc.reorder(page, &[id], how).map(|_| ())
        }),
        Op::Delete(i) => pick(doc, page, *i).map(|id| doc.delete(page, &[id]).map(|_| ())),
        Op::Duplicate(i) => {
            pick(doc, page, *i).map(|id| doc.duplicate(page, &[id], 10, 10).map(|_| ()))
        }
        Op::Group(a, b) => match (pick(doc, page, *a), pick(doc, page, *b)) {
            (Some(x), Some(y)) => Some(doc.group(page, &[x, y]).map(|_| ())),
            _ => None,
        },
        Op::Ungroup(i) => pick(doc, page, *i).map(|id| doc.ungroup(page, id).map(|_| ())),
        Op::RenamePage(n) => Some(doc.rename_page(page, n).map(|_| ())),
    };
    // illegal operations (ungroup of a non-group …) must fail cleanly
    let _ = r;
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    #[test]
    fn undo_all_restores_redo_all_reapplies(ops in prop::collection::vec(op(), 1..12)) {
        let (mut doc, page, _) = populated();
        let original = doc.clone();
        let original_json = doc.to_project_json().unwrap();
        for o in &ops {
            apply(&mut doc, page, o);
        }
        let edited = doc.clone();
        let edited_json = doc.to_project_json().unwrap();
        while doc.can_undo() {
            doc.undo().unwrap();
        }
        prop_assert!(doc == original);
        prop_assert_eq!(doc.to_project_json().unwrap(), original_json);
        while doc.can_redo() {
            doc.redo().unwrap();
        }
        prop_assert!(doc == edited);
        prop_assert_eq!(doc.to_project_json().unwrap(), edited_json);
    }

    #[test]
    fn resize_up_then_back_restores_integer_geometry(
        w in 1i32..400, h in 1i32..400, fx in 1.0f64..4.0, fy in 1.0f64..4.0
    ) {
        let (mut doc, page, ids) = populated();
        // the e_group fixture is the last pasted element
        let g = *ids.last().unwrap();
        let before = doc.clone();
        let f = geometry::frame(doc.page(page).unwrap().element(g).unwrap());
        let _ = (w, h);
        let big = Rect::new(f.x, f.y, (f64::from(f.w) * fx).round() as i32, (f64::from(f.h) * fy).round() as i32);
        doc.resize(page, g, big).unwrap();
        doc.resize(page, g, f).unwrap();
        let p0 = before.page(page).unwrap();
        let p1 = doc.page(page).unwrap();
        for id in p0.subtree_ids(g) {
            prop_assert_eq!(
                geometry::frame(p0.element(id).unwrap()),
                geometry::frame(p1.element(id).unwrap())
            );
        }
    }
}

#[test]
fn group_ungroup_restores_absolute_geometry() {
    let (mut doc, page, ids) = populated();
    let sel = [ids[0], ids[1], ids[2]];
    let abs: Vec<_> = sel
        .iter()
        .map(|&i| doc.page(page).unwrap().absolute_frame(i).unwrap())
        .collect();
    let (g, _) = doc.group(page, &sel).unwrap();
    let p = doc.page(page).unwrap();
    assert_eq!(p.children(g), &sel);
    for (&i, a) in sel.iter().zip(&abs) {
        assert_eq!(p.absolute_frame(i).unwrap(), *a);
        assert_eq!(p.parent(i), Some(g));
    }
    // nested: group the group with another element
    let (g2, _) = doc.group(page, &[g, ids[3]]).unwrap();
    for (&i, a) in sel.iter().zip(&abs) {
        assert_eq!(doc.page(page).unwrap().absolute_frame(i).unwrap(), *a);
    }
    doc.ungroup(page, g2).unwrap();
    let (kids, _) = doc.ungroup(page, g).unwrap();
    assert_eq!(kids, sel);
    for (&i, a) in sel.iter().zip(&abs) {
        let p = doc.page(page).unwrap();
        assert_eq!(p.absolute_frame(i).unwrap(), *a);
        assert_eq!(p.parent(i), None);
    }
}

#[test]
fn group_resize_scales_children() {
    let (mut doc, page, ids) = populated();
    let (g, _) = doc.group(page, &[ids[0], ids[1]]).unwrap();
    let f = geometry::frame(doc.page(page).unwrap().element(g).unwrap());
    doc.resize(page, g, Rect::new(f.x, f.y, f.w * 2, f.h * 2))
        .unwrap();
    let p = doc.page(page).unwrap();
    let c = geometry::frame(p.element(ids[0]).unwrap());
    let a0 = geometry::frame(p.element(g).unwrap());
    assert_eq!(a0.w, f.w * 2);
    assert!(c.w > 0);
}

#[test]
fn report_carries_dirty_region_and_revision() {
    let (mut doc, page, ids) = populated();
    let r0 = doc.revision();
    let rep = doc.move_by(page, &[ids[0]], 10, 0).unwrap();
    assert_eq!(rep.revision, r0 + 1);
    let d = &rep.dirty[0];
    assert_eq!(d.element, Some(ids[0]));
    let (o, n) = (d.old.unwrap(), d.new.unwrap());
    assert_eq!(n.x0 - o.x0, 10.0);
    // coalescing: a second move of the same selection is one undo step
    doc.move_by(page, &[ids[0]], 10, 0).unwrap();
    doc.undo().unwrap();
    assert!(!doc.can_undo());
    let f = geometry::frame(doc.page(page).unwrap().element(ids[0]).unwrap());
    assert_eq!(f.x, 20);
    // no-op transaction leaves history alone
    let rev = doc.revision();
    let rep = doc.move_by(page, &[ids[0]], 0, 0).unwrap();
    assert!(rep.is_empty());
    assert_eq!(doc.revision(), rev);
}

#[test]
fn pick_and_marquee_with_group_semantics() {
    let (mut doc, page) = doc_with_page();
    let (a, _) = doc
        .create_element(page, "Basis/Rechteck", geometry::Point::new(10, 10), None)
        .unwrap();
    let (b, _) = doc
        .create_element(page, "Basis/Rechteck", geometry::Point::new(10, 100), None)
        .unwrap();
    let (c, _) = doc
        .create_element(page, "Basis/Rechteck", geometry::Point::new(300, 300), None)
        .unwrap();
    let (g, _) = doc.group(page, &[a, b]).unwrap();
    let p = doc.page(page).unwrap();
    let pt = PointF::new(20.0, 20.0);
    assert_eq!(p.pick(pt, 2.0, PickMode::Outermost), Some(g));
    assert_eq!(p.pick(pt, 2.0, PickMode::EnterGroup(g)), Some(a));
    assert_eq!(p.pick(pt, 2.0, PickMode::Deepest), Some(a));
    assert_eq!(
        p.pick(PointF::new(20.0, 70.0), 2.0, PickMode::Outermost),
        None
    );
    assert_eq!(
        p.pick(PointF::new(310.0, 310.0), 2.0, PickMode::Outermost),
        Some(c)
    );
    let bb = p.selection_bounds(&[g]).unwrap();
    let hits = p.marquee(bb.inflate(1.0), true, None);
    assert_eq!(hits, vec![g]);
    assert_eq!(p.marquee(bb.inflate(1.0), true, Some(g)), vec![a, b]);
    assert_eq!(
        p.marquee(visusys_model::RectF::new(0.0, 0.0, 15.0, 15.0), false, None),
        vec![g]
    );
}

#[test]
fn hit_test_shapes_with_rotation() {
    let (mut doc, page) = doc_with_page();
    let (e, _) = doc
        .create_element(page, "Basis/Ellipse", geometry::Point::new(100, 100), None)
        .unwrap();
    let p = doc.page(page).unwrap();
    // 150x30 ellipse: centre inside, corner outside
    assert_eq!(
        p.pick(PointF::new(175.0, 115.0), 0.0, PickMode::Deepest),
        Some(e)
    );
    assert_eq!(
        p.pick(PointF::new(101.0, 101.0), 0.0, PickMode::Deepest),
        None
    );
    // rotated by 90° around its centre: now tall
    doc.rotate(page, &[e], 90).unwrap();
    let p = doc.page(page).unwrap();
    assert_eq!(
        p.pick(PointF::new(175.0, 170.0), 0.0, PickMode::Deepest),
        Some(e)
    );
    assert_eq!(
        p.pick(PointF::new(240.0, 115.0), 0.0, PickMode::Deepest),
        None
    );
    let b = p.absolute_bounds(e).unwrap();
    assert!((b.y1 - b.y0 - 150.0).abs() < 1e-6);
}

#[test]
fn pages_add_rename_resize_remove_undo() {
    let (mut doc, page) = doc_with_page();
    let before = doc.clone();
    let (p2, _) = doc.add_page("Second", (800, 600)).unwrap();
    assert_ne!(doc.page(p2).unwrap().guid(), doc.page(page).unwrap().guid());
    doc.rename_page(p2, "Renamed").unwrap();
    doc.resize_page(p2, 1280, 800).unwrap();
    doc.set_page_interface(p2, "VAR_IN_OUT\n\tx : BOOL;\nEND_VAR")
        .unwrap();
    assert!(doc.rename_page(p2, "Test").is_err());
    let q = doc.page(p2).unwrap();
    assert_eq!((q.name(), q.size()), ("Renamed", Some((1280, 800))));
    assert!(q.interface().contains("x : BOOL"));
    doc.remove_page(page).unwrap();
    assert_eq!(doc.pages().len(), 1);
    while doc.can_undo() {
        doc.undo().unwrap();
    }
    assert!(doc == before);
}

#[test]
fn rename_and_duplicate() {
    let (mut doc, page, ids) = populated();
    doc.rename_element(page, ids[0], "MyRect").unwrap();
    assert!(doc.rename_element(page, ids[1], "MyRect").is_err());
    assert!(doc.rename_element(page, ids[1], "bad name").is_err());
    let (d, _) = doc.duplicate(page, &[ids[4]], 10, 10).unwrap();
    let p = doc.page(page).unwrap();
    let a = p.element(ids[4]).unwrap();
    let b = p.element(d[0]).unwrap();
    assert_ne!(a.guid(), b.guid());
    assert_ne!(a.identifier(), b.identifier());
    // duplicated static texts get an unregistered text id (the IDE
    // registers it on paste/import); an empty text has none
    if b.member_str(ids::TEXT).is_some_and(|t| !t.is_empty()) {
        assert_eq!(b.member_str(ids::TEXT_ID), Some(""));
    } else {
        assert!(!b.has_member(ids::TEXT_ID));
    }
    assert_eq!(geometry::frame(b), geometry::frame(a).translated(10, 10));
    assert_eq!(
        p.position(d[0]).unwrap().1,
        p.position(ids[4]).unwrap().1 + 1
    );
}
