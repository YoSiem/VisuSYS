mod common;

use common::*;
use proptest::prelude::*;
use visusys_edit::arrange::{self, *};
use visusys_edit::{EditError, Op};
use visusys_model::geometry::Rect;
use visusys_model::{EditorMeta, Point};

fn apply(doc: &mut visusys_model::Document, plan: &visusys_edit::Plan) {
    plan.apply(doc).unwrap();
}

#[test]
fn align_left_to_selection_and_idempotent() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 50, 10, 100, 30);
    let b = rect(&mut d, p, 80, 60, 40, 30);
    let c = rect(&mut d, p, 20, 120, 60, 20);
    let plan = arrange::align(&d, p, &[a, b, c], AlignEdge::Left, AlignTo::Selection).unwrap();
    assert_eq!(plan.summary().moved, 2);
    assert_eq!(plan.summary().describe(), "2 elements will change");
    let prev = plan.geometry_preview(&d);
    assert_eq!(prev.len(), 2);
    apply(&mut d, &plan);
    for id in [a, b, c] {
        assert_eq!(frame(&d, p, id).x, 20);
    }
    let again = arrange::align(&d, p, &[a, b, c], AlignEdge::Left, AlignTo::Selection);
    assert!(matches!(again, Err(EditError::NoOp(_))));
    // one undo step
    d.undo().unwrap();
    assert_eq!(frame(&d, p, a).x, 50);
    assert_eq!(frame(&d, p, b).x, 80);
}

#[test]
fn align_to_key_and_page() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 50, 10, 100, 30);
    let b = rect(&mut d, p, 300, 60, 40, 31);
    let plan = arrange::align(&d, p, &[a, b], AlignEdge::VCenter, AlignTo::Key(b)).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, b), Rect::new(300, 60, 40, 31));
    // centre of b = 60 + 31/2 = 75; a: y + 15 = 75
    assert_eq!(frame(&d, p, a).y, 60);
    let plan = arrange::align(&d, p, &[a], AlignEdge::Right, AlignTo::Page).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a).x, 1024 - 100);
    let plan = arrange::align(&d, p, &[a], AlignEdge::HCenter, AlignTo::Page).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a).x, 512 - 50);
}

#[test]
fn single_and_empty_selection_are_noops() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 50, 10, 100, 30);
    let e = arrange::align(&d, p, &[a], AlignEdge::Left, AlignTo::Selection).unwrap_err();
    assert!(e.to_string().contains("at least 2"), "{e}");
    let e = arrange::align(&d, p, &[], AlignEdge::Left, AlignTo::Page).unwrap_err();
    assert_eq!(e, EditError::NoOp("nothing selected".into()));
    assert!(arrange::distribute_gaps(&d, p, &[a], Axis::Horizontal).is_err());
    assert!(arrange::zorder(&d, p, &[], ZMove::Front).is_err());
}

#[test]
fn rotated_elements_align_by_their_bounds() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 100, 100, 100, 20); // centre 150,110
    d.rotate(p, &[a], 90).unwrap();
    let b = rect(&mut d, p, 10, 300, 50, 50);
    // rotated bounds: 140..160 x 60..160
    assert_eq!(bounds(&d, p, a), Rect::new(140, 60, 20, 100));
    let plan = arrange::align(&d, p, &[a, b], AlignEdge::Left, AlignTo::Selection).unwrap();
    apply(&mut d, &plan);
    assert_eq!(bounds(&d, p, a).x, 10);
    assert_eq!(bounds(&d, p, b).x, 10);
    let plan = arrange::align(&d, p, &[a, b], AlignEdge::Top, AlignTo::Selection).unwrap();
    apply(&mut d, &plan);
    assert_eq!(bounds(&d, p, a).y, 60);
    assert_eq!(bounds(&d, p, b).y, 60);
}

#[test]
fn nested_group_children_use_page_coordinates() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 100, 100, 50, 20);
    let b = rect(&mut d, p, 200, 150, 50, 20);
    let (g, _) = d.group(p, &[a, b]).unwrap();
    let c = rect(&mut d, p, 400, 400, 30, 30);
    let (outer, _) = d.group(p, &[g, c]).unwrap();
    let _ = outer;
    // align the inner children (enter-group selection) to the right
    let plan = arrange::align(&d, p, &[a, b], AlignEdge::Right, AlignTo::Selection).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a).x + 50, 250);
    assert_eq!(frame(&d, p, b).x + 50, 250);
    // a selection of a group and one of its children acts on the group
    let plan = arrange::align(&d, p, &[g, a, c], AlignEdge::Top, AlignTo::Selection).unwrap();
    apply(&mut d, &plan);
    assert_eq!(bounds(&d, p, g).y, bounds(&d, p, c).y);
}

#[test]
fn locked_and_hidden_elements_are_skipped() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 50, 10, 100, 30);
    let b = rect(&mut d, p, 80, 60, 40, 30);
    let c = rect(&mut d, p, 20, 120, 60, 20);
    d.set_editor_meta(
        p,
        b,
        EditorMeta {
            locked: true,
            ..Default::default()
        },
    )
    .unwrap();
    let plan = arrange::align(&d, p, &[a, b, c], AlignEdge::Left, AlignTo::Selection).unwrap();
    assert!(
        plan.ops
            .iter()
            .all(|o| !matches!(o, Op::Translate { id, .. } if *id == b))
    );
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, b).x, 80);
    assert_eq!(frame(&d, p, a).x, 20);
}

#[test]
fn distribute_and_spacing() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 0, 0, 10, 10);
    let b = rect(&mut d, p, 13, 0, 20, 10);
    let c = rect(&mut d, p, 50, 0, 10, 10);
    let e = rect(&mut d, p, 100, 0, 10, 10);
    let ids = [a, b, c, e];
    let plan = arrange::distribute_gaps(&d, p, &ids, Axis::Horizontal).unwrap();
    apply(&mut d, &plan);
    // total 110, widths 50, free 60 -> 20 each
    assert_eq!(frame(&d, p, b).x, 30);
    assert_eq!(frame(&d, p, c).x, 70);
    assert_eq!(frame(&d, p, e).x, 100);
    let plan = arrange::set_spacing(&d, p, &ids, Axis::Horizontal, 5).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, b).x, 15);
    assert_eq!(frame(&d, p, c).x, 40);
    assert_eq!(frame(&d, p, e).x, 55);
    let plan = arrange::remove_spacing(&d, p, &ids, Axis::Horizontal).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, e).x, 40);
    let plan = arrange::distribute_centers(&d, p, &[a, b, e], Axis::Horizontal);
    // centres 5, 20, 45 -> 5, 25, 45
    apply(&mut d, &plan.unwrap());
    assert_eq!(frame(&d, p, b).x + 10, 25);
}

#[test]
fn same_size_grid_center_flip_swap_tidy() {
    let (mut d, p) = doc();
    let a = rect(&mut d, p, 10, 10, 100, 30);
    let b = rect(&mut d, p, 200, 10, 40, 60);
    let plan = arrange::same_size(&d, p, &[a, b], Dimension::Both, SizeRef::Largest).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a), Rect::new(10, 10, 100, 60));
    assert_eq!(frame(&d, p, b), Rect::new(200, 10, 100, 60));
    let plan = arrange::same_size(&d, p, &[a, b], Dimension::Width, SizeRef::Key(b)).unwrap_err();
    assert!(plan.is_noop());

    let c = rect(&mut d, p, 500, 300, 20, 20);
    let g = GridPack {
        rows: 2,
        cols: 2,
        gap_x: 5,
        gap_y: 7,
        order: FillOrder::RowMajor,
        origin: Some(Point::new(0, 0)),
    };
    let plan = arrange::pack_grid(&d, p, &[a, b, c], g).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a), Rect::new(0, 0, 100, 60));
    assert_eq!(frame(&d, p, b), Rect::new(105, 0, 100, 60));
    assert_eq!(frame(&d, p, c), Rect::new(0, 67, 20, 20));
    let too_small = GridPack {
        rows: 1,
        cols: 2,
        ..g
    };
    assert!(arrange::pack_grid(&d, p, &[a, b, c], too_small).is_err());

    let plan = arrange::center_on_page(&d, p, &[a], Dimension::Both).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, a), Rect::new(462, 354, 100, 60));

    let plan = arrange::flip_positions(&d, p, &[b, c], Axis::Horizontal).unwrap();
    // union x 0..205: b 105..205 -> 0..100, c 0..20 -> 185..205
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, b).x, 0);
    assert_eq!(frame(&d, p, c).x, 185);

    let plan = arrange::swap(&d, p, b, c).unwrap();
    apply(&mut d, &plan);
    assert_eq!((frame(&d, p, b).x, frame(&d, p, b).y), (185, 67));
    assert_eq!((frame(&d, p, c).x, frame(&d, p, c).y), (0, 0));

    let x = rect(&mut d, p, 13, 27, 41, 19);
    let plan = arrange::tidy(&d, p, &[x], 10, true).unwrap();
    apply(&mut d, &plan);
    assert_eq!(frame(&d, p, x), Rect::new(10, 30, 40, 20));
    assert!(arrange::tidy(&d, p, &[x], 10, true).unwrap_err().is_noop());
}

#[test]
fn zorder_preserves_relative_order() {
    let (mut d, p) = doc();
    let ids: Vec<_> = (0..5).map(|k| rect(&mut d, p, k * 10, 0, 10, 10)).collect();
    let roots = |d: &visusys_model::Document| d.page(p).unwrap().roots().to_vec();
    let plan = arrange::zorder(&d, p, &[ids[0], ids[2]], ZMove::Front).unwrap();
    apply(&mut d, &plan);
    assert_eq!(roots(&d), vec![ids[1], ids[3], ids[4], ids[0], ids[2]]);
    let plan = arrange::zorder(&d, p, &[ids[0], ids[2]], ZMove::Back).unwrap();
    apply(&mut d, &plan);
    assert_eq!(roots(&d), vec![ids[0], ids[2], ids[1], ids[3], ids[4]]);
    // the selected run [0, 2] moves one step past the next unselected sibling
    let plan = arrange::zorder(&d, p, &[ids[0], ids[2]], ZMove::Forward).unwrap();
    apply(&mut d, &plan);
    assert_eq!(roots(&d), vec![ids[1], ids[0], ids[2], ids[3], ids[4]]);
    let plan = arrange::zorder(&d, p, &[ids[1], ids[2]], ZMove::Forward).unwrap();
    apply(&mut d, &plan);
    assert_eq!(roots(&d), vec![ids[0], ids[1], ids[3], ids[2], ids[4]]);
    let plan = arrange::zorder(&d, p, &[ids[1], ids[2]], ZMove::Backward).unwrap();
    apply(&mut d, &plan);
    assert_eq!(roots(&d), vec![ids[1], ids[0], ids[2], ids[3], ids[4]]);
    assert!(
        arrange::zorder(&d, p, &[ids[4]], ZMove::Front)
            .unwrap_err()
            .is_noop()
    );
}

// ------------------------------------------------------------------ properties

fn arb_rects() -> impl Strategy<Value = Vec<(i32, i32, i32, i32)>> {
    prop::collection::vec((0i32..900, 0i32..700, 1i32..120, 1i32..80), 2..7)
}

fn build(
    rs: &[(i32, i32, i32, i32)],
) -> (
    visusys_model::Document,
    visusys_model::PageId,
    Vec<visusys_model::ElemId>,
) {
    let (mut d, p) = doc();
    let ids = rs
        .iter()
        .map(|&(x, y, w, h)| rect(&mut d, p, x, y, w, h))
        .collect();
    (d, p, ids)
}

fn arb_edge() -> impl Strategy<Value = AlignEdge> {
    prop_oneof![
        Just(AlignEdge::Left),
        Just(AlignEdge::HCenter),
        Just(AlignEdge::Right),
        Just(AlignEdge::Top),
        Just(AlignEdge::VCenter),
        Just(AlignEdge::Bottom),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn align_is_idempotent(rs in arb_rects(), edge in arb_edge()) {
        let (mut d, p, ids) = build(&rs);
        if let Ok(plan) = arrange::align(&d, p, &ids, edge, AlignTo::Selection) {
            plan.apply(&mut d).unwrap();
        }
        let again = arrange::align(&d, p, &ids, edge, AlignTo::Selection);
        prop_assert!(matches!(again, Err(EditError::NoOp(_))), "{:?}", again);
    }

    #[test]
    fn distribute_gaps_preserves_outer_bounds(rs in arb_rects(), vertical in any::<bool>()) {
        let (mut d, p, ids) = build(&rs);
        let axis = if vertical { Axis::Vertical } else { Axis::Horizontal };
        let before = visusys_edit::scope::union(ids.iter().map(|&i| bounds(&d, p, i))).unwrap();
        let applied = match arrange::distribute_gaps(&d, p, &ids, axis) {
            Ok(plan) => { plan.apply(&mut d).unwrap(); true }
            Err(e) => e.is_noop(),
        };
        prop_assume!(applied);
        let after = visusys_edit::scope::union(ids.iter().map(|&i| bounds(&d, p, i))).unwrap();
        match axis {
            Axis::Horizontal => prop_assert_eq!((before.x, before.x + before.w), (after.x, after.x + after.w)),
            Axis::Vertical => prop_assert_eq!((before.y, before.y + before.h), (after.y, after.y + after.h)),
        }
        // gaps differ by at most one pixel
        let mut rs: Vec<Rect> = ids.iter().map(|&i| bounds(&d, p, i)).collect();
        if ids.len() >= 3 {
            match axis {
                Axis::Horizontal => rs.sort_by_key(|r| (r.x, r.x + r.w)),
                Axis::Vertical => rs.sort_by_key(|r| (r.y, r.y + r.h)),
            }
            let gaps: Vec<i32> = rs.windows(2).map(|w| match axis {
                Axis::Horizontal => w[1].x - (w[0].x + w[0].w),
                Axis::Vertical => w[1].y - (w[0].y + w[0].h),
            }).collect();
            let (mn, mx) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
            prop_assert!(mx - mn <= 1, "{:?}", gaps);
        }
    }

    #[test]
    fn grid_pack_never_overlaps(rs in arb_rects(), cols in 1u32..4, gx in 0i32..12, gy in 0i32..12) {
        let (mut d, p, ids) = build(&rs);
        let rows = (ids.len() as u32).div_ceil(cols);
        let g = GridPack { rows, cols, gap_x: gx, gap_y: gy, order: FillOrder::RowMajor, origin: None };
        if let Ok(plan) = arrange::pack_grid(&d, p, &ids, g) {
            plan.apply(&mut d).unwrap();
        }
        let rs: Vec<Rect> = ids.iter().map(|&i| bounds(&d, p, i)).collect();
        for i in 0..rs.len() {
            for j in i + 1..rs.len() {
                let (a, b) = (rs[i], rs[j]);
                let overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                prop_assert!(!overlap, "{:?} overlaps {:?}", a, b);
            }
        }
    }

    #[test]
    fn every_plan_undoes_exactly(rs in arb_rects(), cmd in 0usize..9) {
        let (mut d, p, ids) = build(&rs);
        let original = d.clone();
        let plan = match cmd {
            0 => arrange::align(&d, p, &ids, AlignEdge::Right, AlignTo::Selection),
            1 => arrange::distribute_centers(&d, p, &ids, Axis::Vertical),
            2 => arrange::same_size(&d, p, &ids, Dimension::Both, SizeRef::Smallest),
            3 => arrange::pack_grid(&d, p, &ids, GridPack { rows: 3, cols: 3, gap_x: 2, gap_y: 2, order: FillOrder::ColumnMajor, origin: None }),
            4 => arrange::tidy(&d, p, &ids, 8, true),
            5 => arrange::zorder(&d, p, &ids[..1], ZMove::Front),
            6 => arrange::flip_positions(&d, p, &ids, Axis::Vertical),
            7 => visusys_edit::duplicate::duplicate_offset(&d, p, &ids, 10, 10),
            _ => arrange::set_spacing(&d, p, &ids, Axis::Horizontal, 3),
        };
        if let Ok(plan) = plan {
            let rev = d.revision();
            plan.apply(&mut d).unwrap();
            prop_assert!(d.revision() == rev + 1);
            d.undo().unwrap();
            prop_assert!(d == original);
        }
    }
}
