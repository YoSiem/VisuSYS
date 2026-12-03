mod common;

use std::time::Instant;

use proptest::prelude::*;
use visusys_edit::snap::{Handle, SnapIndex, SnapKind, SnapSettings, Target};
use visusys_model::geometry::Rect;
use visusys_model::{ElemId, Guide};

fn t(id: u64, x: i32, y: i32, w: i32, h: i32) -> Target {
    Target {
        id: ElemId(id),
        rect: Rect::new(x, y, w, h),
    }
}

fn idx(ts: Vec<Target>) -> SnapIndex {
    SnapIndex::from_targets(ts, Some((1024, 768)), &[])
}

#[test]
fn edge_snap_with_guide_line() {
    let ix = idx(vec![t(1, 100, 100, 50, 50)]);
    let r = ix.snap_move(Rect::new(153, 300, 40, 20), &SnapSettings::default());
    assert_eq!(r.rect, Rect::new(150, 300, 40, 20));
    assert_eq!((r.dx, r.dy), (-3, 0));
    assert_eq!(r.snapped_x, Some(SnapKind::Edge));
    assert_eq!(r.snapped_y, None);
    let g = r
        .guides
        .iter()
        .find(|g| g.vertical && g.pos == 150)
        .unwrap();
    assert_eq!((g.from, g.to), (100, 320));
}

#[test]
fn centre_page_guide_and_grid() {
    let ix = idx(vec![t(1, 100, 100, 50, 50)]); // centre x 125
    let r = ix.snap_move(Rect::new(108, 400, 30, 20), &SnapSettings::default()); // centre 123
    assert_eq!(r.rect.x, 110);
    assert_eq!(r.snapped_x, Some(SnapKind::Center));
    let r = ix.snap_move(Rect::new(503, 3, 20, 20), &SnapSettings::default());
    assert_eq!(r.rect.x, 502); // page centre 512 = 502 + 10
    assert_eq!(r.rect.y, 0);
    assert_eq!(r.snapped_y, Some(SnapKind::PageEdge));

    let guides = [Guide {
        vertical: true,
        pos: 300,
    }];
    let ix = SnapIndex::from_targets(vec![], None, &guides);
    let r = ix.snap_move(Rect::new(298, 0, 10, 10), &SnapSettings::default());
    assert_eq!(r.rect.x, 300);
    assert_eq!(r.snapped_x, Some(SnapKind::Guide));

    let s = SnapSettings {
        grid: Some(10),
        ..Default::default()
    };
    let r = ix.snap_move(Rect::new(613, 47, 10, 10), &s);
    assert_eq!((r.rect.x, r.rect.y), (610, 50));
    assert_eq!(r.snapped_x, Some(SnapKind::Grid));
    assert!(r.guides.is_empty());
}

#[test]
fn equal_spacing_detection() {
    let ix = idx(vec![t(1, 0, 0, 50, 20), t(2, 70, 0, 50, 20)]);
    let s = SnapSettings {
        page: false,
        ..Default::default()
    };
    let r = ix.snap_move(Rect::new(138, 0, 50, 20), &s);
    assert_eq!(r.rect.x, 140);
    assert_eq!(r.snapped_x, Some(SnapKind::EqualSpacing));
    let gaps: Vec<_> = r.labels.iter().map(|l| (l.from, l.to, l.value)).collect();
    assert_eq!(gaps, vec![(50, 70, 20), (120, 140, 20)]);
}

#[test]
fn same_size_on_resize() {
    let ix = idx(vec![t(1, 0, 0, 80, 20), t(2, 0, 100, 120, 40)]);
    let s = SnapSettings {
        elements: false,
        page: false,
        ..Default::default()
    };
    let r = ix.snap_resize(Rect::new(300, 300, 78, 37), Handle::SE, &s);
    assert_eq!(r.rect, Rect::new(300, 300, 80, 40));
    assert_eq!(r.snapped_x, Some(SnapKind::SameSize));
    assert_eq!(r.same_size_as, vec![ElemId(1), ElemId(2)]);
    // left handle keeps the right edge
    let r = ix.snap_resize(Rect::new(302, 300, 118, 37), Handle::W, &s);
    assert_eq!(r.rect, Rect::new(300, 300, 120, 37));
}

#[test]
fn tolerance_scales_with_zoom() {
    let ix = idx(vec![t(1, 100, 100, 50, 50)]);
    let s = SnapSettings {
        zoom: 2.0,
        page: false,
        ..Default::default()
    };
    // 5 screen px at 200 % = 2.5 document px
    let r = ix.snap_move(Rect::new(153, 300, 40, 20), &s);
    assert_eq!(r.rect.x, 153);
    let r = ix.snap_move(Rect::new(152, 300, 40, 20), &s);
    assert_eq!(r.rect.x, 150);
    // degenerate zoom does not panic
    let s = SnapSettings {
        zoom: 0.0,
        tolerance_px: f64::NAN,
        ..Default::default()
    };
    let r = ix.snap_move(Rect::new(152, 300, 40, 20), &s);
    assert_eq!(r.rect.x, 152);
}

#[test]
fn build_from_page_excludes_moving_and_hidden() {
    let (mut d, p) = common::doc();
    let a = common::rect(&mut d, p, 10, 10, 50, 50);
    let b = common::rect(&mut d, p, 200, 10, 50, 50);
    let ix = SnapIndex::build(d.page(p).unwrap(), &[a], None);
    assert_eq!(ix.len(), 1);
    let r = ix.snap_move(Rect::new(253, 100, 10, 10), &SnapSettings::default());
    assert_eq!(r.rect.x, 250);
    let _ = b;
    let ix = SnapIndex::build(d.page(p).unwrap(), &[], Some(Rect::new(0, 0, 100, 100)));
    assert_eq!(ix.len(), 1);
}

fn random_targets(n: usize, seed: u64) -> Vec<Target> {
    // small LCG, deterministic
    let mut s = seed;
    let mut next = |m: u64| {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((s >> 33) % m) as i32
    };
    (0..n)
        .map(|i| {
            t(
                i as u64,
                next(1900),
                next(1000),
                10 + next(140),
                10 + next(60),
            )
        })
        .collect()
}

proptest! {
    #[test]
    fn snapping_stays_within_tolerance(
        x in -50i32..2000, y in -50i32..1100, w in 0i32..200, h in 0i32..120,
        zoom in 0.25f64..4.0, grid in prop::option::of(1i32..40), seed in 0u64..50,
        handle in 0usize..8,
    ) {
        let ix = SnapIndex::from_targets(random_targets(60, seed), Some((1920, 1080)), &[]);
        let s = SnapSettings { zoom, grid, ..Default::default() };
        let tol = s.tolerance();
        let p = Rect::new(x, y, w, h);
        let r = ix.snap_move(p, &s);
        prop_assert_eq!((r.rect.w, r.rect.h), (w, h));
        prop_assert!(f64::from((r.rect.x - x).abs()) <= tol);
        prop_assert!(f64::from((r.rect.y - y).abs()) <= tol);
        let hs = [Handle::N, Handle::S, Handle::E, Handle::W, Handle::NE, Handle::NW, Handle::SE, Handle::SW];
        let r = ix.snap_resize(p, hs[handle], &s);
        prop_assert!(r.rect.w >= 0 && r.rect.h >= 0);
        for (a, b) in [(r.rect.x, p.x), (r.rect.y, p.y), (r.rect.x + r.rect.w, p.x + p.w), (r.rect.y + r.rect.h, p.y + p.h)] {
            prop_assert!(f64::from((a - b).abs()) <= tol, "{:?} -> {:?}", p, r.rect);
        }
    }
}

#[test]
fn timing_2000_elements_per_mouse_move() {
    let targets = random_targets(2000, 42);
    let t0 = Instant::now();
    let ix = SnapIndex::from_targets(targets, Some((1920, 1080)), &[]);
    let build = t0.elapsed();
    let s = SnapSettings::default();
    let n = 2000;
    let t1 = Instant::now();
    let mut acc = 0i64;
    for k in 0..n {
        let r = ix.snap_move(Rect::new((k * 7) % 1900, (k * 13) % 1000, 80, 30), &s);
        acc += i64::from(r.rect.x) + r.guides.len() as i64;
        let r = ix.snap_resize(
            Rect::new((k * 5) % 1900, (k * 11) % 1000, 60 + k % 50, 30),
            Handle::SE,
            &s,
        );
        acc += i64::from(r.rect.w);
    }
    let per = t1.elapsed() / (2 * n as u32);
    println!(
        "snap index build (2000 elements): {build:?}; per query (move or resize): {per:?} (acc {acc})"
    );
    // generous bound for unoptimised CI builds; the criterion bench reports
    // the release numbers
    assert!(per.as_micros() < 2000, "{per:?}");
}
