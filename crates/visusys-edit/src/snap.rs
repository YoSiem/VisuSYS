//! The snapping engine for interactive move and resize.
//!
//! Build a [`SnapIndex`] once when a drag starts (from the page, or from
//! rectangles the caller supplies, e.g. only the visible viewport), then
//! call [`SnapIndex::snap_move`] / [`SnapIndex::snap_resize`] on every
//! mouse move with the *unsnapped* rectangle. The result is the snapped
//! rectangle plus the guide lines and distance labels to draw.
//!
//! Candidates: other elements' edges and centres, page edges and centre,
//! ruler guides, the grid, equal spacing ("this gap equals that gap") and,
//! on resize, the sizes of other elements. The tolerance is given in
//! screen pixels and divided by the zoom, so snapping feels the same at
//! every zoom level.
//!
//! Everything is integer: a snap only ever moves an edge to an integer
//! candidate, sizes come from integer edges, centres are `x + w/2` like
//! CODESYS computes them. No fractional or biased sizes (the documented
//! CODESYS "multiple of 4 plus 1" effect) can arise. The snapped rectangle
//! never differs from the unsnapped one by more than the tolerance on any
//! edge. Lookups are binary searches in sorted candidate arrays; equal
//! spacing scans the elements of the same row/column once.

use visusys_model::geometry::Rect;
use visusys_model::{ElemId, Guide, Page};

use crate::scope;

/// Snapping options.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapSettings {
    /// Tolerance in screen pixels (CODESYS uses 5).
    pub tolerance_px: f64,
    /// Zoom factor (screen pixels per document pixel).
    pub zoom: f64,
    /// Snap to other elements' edges and centres.
    pub elements: bool,
    /// Snap to the page edges and centre.
    pub page: bool,
    /// Snap to ruler guides.
    pub guides: bool,
    /// Snap to a grid of this pitch (lowest priority).
    pub grid: Option<i32>,
    /// Detect equal spacing.
    pub equal_spacing: bool,
    /// Detect equal sizes while resizing.
    pub same_size: bool,
}

impl Default for SnapSettings {
    fn default() -> Self {
        SnapSettings {
            tolerance_px: 5.0,
            zoom: 1.0,
            elements: true,
            page: true,
            guides: true,
            grid: None,
            equal_spacing: true,
            same_size: true,
        }
    }
}

impl SnapSettings {
    /// The tolerance in document pixels.
    pub fn tolerance(&self) -> f64 {
        let z = if self.zoom.is_finite() && self.zoom > 0.0 {
            self.zoom
        } else {
            1.0
        };
        let t = self.tolerance_px / z;
        if t.is_finite() && t > 0.0 { t } else { 0.0 }
    }
}

/// What a snap aligned to; also the priority order for equally distant
/// candidates (first wins).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SnapKind {
    /// Another element's edge.
    Edge,
    /// Another element's centre line.
    Center,
    /// A page edge.
    PageEdge,
    /// The page centre line.
    PageCenter,
    /// A ruler guide.
    Guide,
    /// Equal spacing to neighbours.
    EqualSpacing,
    /// The size of another element (resize only).
    SameSize,
    /// The grid.
    Grid,
}

/// A line to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLine {
    /// `true` for a vertical line (constant x).
    pub vertical: bool,
    /// x of a vertical / y of a horizontal line.
    pub pos: i32,
    /// Start of the line along its direction.
    pub from: i32,
    /// End of the line along its direction.
    pub to: i32,
    /// What it represents.
    pub kind: SnapKind,
}

/// A measured distance to draw (gap or size).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistanceLabel {
    /// `true` for a horizontal measurement (along x).
    pub horizontal: bool,
    /// Start of the measured span.
    pub from: i32,
    /// End of the measured span.
    pub to: i32,
    /// Perpendicular position at which to draw it.
    pub at: i32,
    /// The value (`to - from`).
    pub value: i32,
    /// Equal spacing or same size.
    pub kind: SnapKind,
}

/// The outcome of one snap query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapResult {
    /// The snapped rectangle.
    pub rect: Rect,
    /// Horizontal correction applied (snapped minus proposed left edge for
    /// a move).
    pub dx: i32,
    /// Vertical correction applied.
    pub dy: i32,
    /// What the x axis snapped to.
    pub snapped_x: Option<SnapKind>,
    /// What the y axis snapped to.
    pub snapped_y: Option<SnapKind>,
    /// Guide lines to draw.
    pub guides: Vec<GuideLine>,
    /// Distance labels to draw.
    pub labels: Vec<DistanceLabel>,
    /// Elements whose size the resized rectangle now equals.
    pub same_size_as: Vec<ElemId>,
}

/// Resize handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    /// Top edge.
    N,
    /// Bottom edge.
    S,
    /// Right edge.
    E,
    /// Left edge.
    W,
    /// Top-right corner.
    NE,
    /// Top-left corner.
    NW,
    /// Bottom-right corner.
    SE,
    /// Bottom-left corner.
    SW,
}

impl Handle {
    /// Which edges move: (x edge, y edge), `Some(false)` = low edge
    /// (left/top), `Some(true)` = high edge (right/bottom).
    fn edges(self) -> (Option<bool>, Option<bool>) {
        match self {
            Handle::N => (None, Some(false)),
            Handle::S => (None, Some(true)),
            Handle::E => (Some(true), None),
            Handle::W => (Some(false), None),
            Handle::NE => (Some(true), Some(false)),
            Handle::NW => (Some(false), Some(false)),
            Handle::SE => (Some(true), Some(true)),
            Handle::SW => (Some(false), Some(true)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cand {
    v: i32,
    kind: SnapKind,
    /// Index into `targets`, or `u32::MAX` for page/guide candidates.
    src: u32,
}

/// One snap target (another element).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// Element id.
    pub id: ElemId,
    /// Page-absolute (rotation-aware) bounds.
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ax {
    X,
    Y,
}

fn lo(r: &Rect, a: Ax) -> i32 {
    match a {
        Ax::X => r.x,
        Ax::Y => r.y,
    }
}
fn len(r: &Rect, a: Ax) -> i32 {
    match a {
        Ax::X => r.w,
        Ax::Y => r.h,
    }
}
fn hi(r: &Rect, a: Ax) -> i32 {
    lo(r, a) + len(r, a)
}
fn other(a: Ax) -> Ax {
    match a {
        Ax::X => Ax::Y,
        Ax::Y => Ax::X,
    }
}
fn with_span(r: Rect, a: Ax, l: i32, n: i32) -> Rect {
    match a {
        Ax::X => Rect::new(l, r.y, n, r.h),
        Ax::Y => Rect::new(r.x, l, r.w, n),
    }
}

/// Snap candidates of a page, built once per drag.
#[derive(Clone, Debug, Default)]
pub struct SnapIndex {
    targets: Vec<Target>,
    xs: Vec<Cand>,
    ys: Vec<Cand>,
    widths: Vec<(i32, u32)>,
    heights: Vec<(i32, u32)>,
    page: Option<Rect>,
}

/// The winner of one axis.
#[derive(Clone, Copy, Debug)]
struct Pick {
    dist: i32,
    kind: SnapKind,
    probe: u8,
    value: i32,
    /// For equal spacing: the gap value.
    gap: i32,
}

impl Pick {
    fn key(&self) -> (i32, SnapKind, u8, i32) {
        (self.dist.abs(), self.kind, self.probe, self.value)
    }
}

fn better(a: Option<Pick>, b: Pick) -> Option<Pick> {
    match a {
        Some(x) if x.key() <= b.key() => Some(x),
        _ => Some(b),
    }
}

impl SnapIndex {
    /// Builds the index from a page: every visible element (all levels)
    /// except `moving` (with their descendants and their enclosing groups),
    /// optionally only those intersecting `viewport`; plus the page and its
    /// ruler guides.
    pub fn build(page: &Page, moving: &[ElemId], viewport: Option<Rect>) -> SnapIndex {
        let mut skip: std::collections::HashSet<ElemId> = std::collections::HashSet::new();
        for &m in moving {
            if page.contains(m) {
                skip.extend(page.subtree_ids(m));
                skip.extend(page.ancestors(m));
            }
        }
        let mut targets = Vec::new();
        for id in page.all_ids() {
            if skip.contains(&id) {
                continue;
            }
            if page.element(id).is_some_and(|e| e.editor.hidden) {
                continue;
            }
            let Some(b) = page.absolute_bounds(id) else {
                continue;
            };
            let rect = scope::snap_bounds(b);
            if let Some(v) = viewport
                && !intersects(&v, &rect)
            {
                continue;
            }
            targets.push(Target { id, rect });
        }
        SnapIndex::from_targets(targets, page.size(), &page.editor.guides)
    }

    /// Builds the index from caller-supplied rectangles (page-absolute).
    pub fn from_targets(
        targets: Vec<Target>,
        page_size: Option<(i32, i32)>,
        guides: &[Guide],
    ) -> SnapIndex {
        let mut xs = Vec::with_capacity(targets.len() * 3 + 8);
        let mut ys = Vec::with_capacity(targets.len() * 3 + 8);
        let mut widths = Vec::with_capacity(targets.len());
        let mut heights = Vec::with_capacity(targets.len());
        for (i, t) in targets.iter().enumerate() {
            let r = t.rect;
            let src = i as u32;
            xs.push(Cand {
                v: r.x,
                kind: SnapKind::Edge,
                src,
            });
            xs.push(Cand {
                v: r.x + r.w,
                kind: SnapKind::Edge,
                src,
            });
            xs.push(Cand {
                v: r.x + r.w / 2,
                kind: SnapKind::Center,
                src,
            });
            ys.push(Cand {
                v: r.y,
                kind: SnapKind::Edge,
                src,
            });
            ys.push(Cand {
                v: r.y + r.h,
                kind: SnapKind::Edge,
                src,
            });
            ys.push(Cand {
                v: r.y + r.h / 2,
                kind: SnapKind::Center,
                src,
            });
            if r.w > 0 {
                widths.push((r.w, src));
            }
            if r.h > 0 {
                heights.push((r.h, src));
            }
        }
        let page = page_size.map(|(w, h)| Rect::new(0, 0, w, h));
        if let Some(p) = page {
            for (v, k) in [
                (0, SnapKind::PageEdge),
                (p.w, SnapKind::PageEdge),
                (p.w / 2, SnapKind::PageCenter),
            ] {
                xs.push(Cand {
                    v,
                    kind: k,
                    src: u32::MAX,
                });
            }
            for (v, k) in [
                (0, SnapKind::PageEdge),
                (p.h, SnapKind::PageEdge),
                (p.h / 2, SnapKind::PageCenter),
            ] {
                ys.push(Cand {
                    v,
                    kind: k,
                    src: u32::MAX,
                });
            }
        }
        for g in guides {
            let c = Cand {
                v: g.pos,
                kind: SnapKind::Guide,
                src: u32::MAX,
            };
            if g.vertical {
                xs.push(c);
            } else {
                ys.push(c);
            }
        }
        let key = |c: &Cand| (c.v, c.kind, c.src);
        xs.sort_by_key(key);
        ys.sort_by_key(key);
        widths.sort();
        heights.sort();
        SnapIndex {
            targets,
            xs,
            ys,
            widths,
            heights,
            page,
        }
    }

    /// Number of snap targets (elements).
    pub fn len(&self) -> usize {
        self.targets.len()
    }

    /// `true` if there are no element targets.
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    fn cands(&self, a: Ax) -> &[Cand] {
        match a {
            Ax::X => &self.xs,
            Ax::Y => &self.ys,
        }
    }

    fn allowed(kind: SnapKind, s: &SnapSettings) -> bool {
        match kind {
            SnapKind::Edge | SnapKind::Center => s.elements,
            SnapKind::PageEdge | SnapKind::PageCenter => s.page,
            SnapKind::Guide => s.guides,
            SnapKind::EqualSpacing => s.equal_spacing,
            SnapKind::SameSize => s.same_size,
            SnapKind::Grid => s.grid.is_some(),
        }
    }

    /// Candidates of axis `a` with value in `[v - tol, v + tol]`.
    fn window(&self, a: Ax, v: i32, tol: i32) -> &[Cand] {
        let c = self.cands(a);
        let start = c.partition_point(|x| x.v < v.saturating_sub(tol));
        let end = c.partition_point(|x| x.v <= v.saturating_add(tol));
        &c[start..end.max(start)]
    }

    /// Best line candidate for probe `p` (value `v`); `centre` probes only
    /// match centre lines and guides, edge probes edges, page edges and
    /// guides.
    fn best_line(&self, a: Ax, probe: u8, v: i32, tol: i32, s: &SnapSettings) -> Option<Pick> {
        let mut best = None;
        for c in self.window(a, v, tol) {
            if !Self::allowed(c.kind, s) {
                continue;
            }
            let compatible = match c.kind {
                SnapKind::Center | SnapKind::PageCenter => probe == 1,
                SnapKind::Edge | SnapKind::PageEdge => probe != 1,
                _ => true,
            };
            if !compatible {
                continue;
            }
            best = better(
                best,
                Pick {
                    dist: c.v - v,
                    kind: c.kind,
                    probe,
                    value: c.v,
                    gap: 0,
                },
            );
        }
        best
    }

    fn grid_pick(&self, probe: u8, v: i32, tol: i32, s: &SnapSettings) -> Option<Pick> {
        let g = s.grid.filter(|g| *g > 0)?;
        let near = (v + g / 2).div_euclid(g) * g;
        let d = near - v;
        (d.abs() <= tol).then_some(Pick {
            dist: d,
            kind: SnapKind::Grid,
            probe,
            value: near,
            gap: 0,
        })
    }

    /// Targets in the same row (a = X) / column (a = Y) as `r`.
    fn band(&self, a: Ax, r: &Rect) -> Vec<&Target> {
        let o = other(a);
        self.targets
            .iter()
            .filter(|t| lo(&t.rect, o) < hi(r, o) && lo(r, o) < hi(&t.rect, o))
            .collect()
    }

    /// Equal-spacing candidates for a moving rectangle along `a`.
    fn spacing_picks(&self, a: Ax, r: &Rect, tol: i32) -> Option<Pick> {
        let band = self.band(a, r);
        if band.is_empty() {
            return None;
        }
        let mid = lo(r, a) + len(r, a) / 2;
        let left = band
            .iter()
            .filter(|t| hi(&t.rect, a) <= mid)
            .max_by_key(|t| hi(&t.rect, a));
        let right = band
            .iter()
            .filter(|t| lo(&t.rect, a) >= mid)
            .min_by_key(|t| lo(&t.rect, a));
        let mut sorted: Vec<&&Target> = band.iter().collect();
        sorted.sort_by_key(|t| (lo(&t.rect, a), hi(&t.rect, a)));
        let mut gaps: Vec<i32> = sorted
            .windows(2)
            .filter_map(|w| {
                let g = lo(&w[1].rect, a) - hi(&w[0].rect, a);
                (g > 0).then_some(g)
            })
            .collect();
        gaps.sort_unstable();
        gaps.dedup();
        let mut best = None;
        let v_lo = lo(r, a);
        let v_hi = hi(r, a);
        for &g in &gaps {
            if let Some(l) = left {
                let want = hi(&l.rect, a) + g;
                if (want - v_lo).abs() <= tol {
                    best = better(
                        best,
                        Pick {
                            dist: want - v_lo,
                            kind: SnapKind::EqualSpacing,
                            probe: 0,
                            value: want,
                            gap: g,
                        },
                    );
                }
            }
            if let Some(rt) = right {
                let want = lo(&rt.rect, a) - g;
                if (want - v_hi).abs() <= tol {
                    best = better(
                        best,
                        Pick {
                            dist: want - v_hi,
                            kind: SnapKind::EqualSpacing,
                            probe: 2,
                            value: want,
                            gap: g,
                        },
                    );
                }
            }
        }
        // centred between both neighbours (exact only)
        if let (Some(l), Some(rt)) = (left, right) {
            let free = lo(&rt.rect, a) - hi(&l.rect, a) - len(r, a);
            if free >= 0 && free % 2 == 0 {
                let want = hi(&l.rect, a) + free / 2;
                if (want - v_lo).abs() <= tol {
                    best = better(
                        best,
                        Pick {
                            dist: want - v_lo,
                            kind: SnapKind::EqualSpacing,
                            probe: 0,
                            value: want,
                            gap: free / 2,
                        },
                    );
                }
            }
        }
        best
    }

    fn axis_move(&self, a: Ax, r: &Rect, tol: i32, s: &SnapSettings) -> Option<Pick> {
        let probes = [
            (0u8, lo(r, a)),
            (1u8, lo(r, a) + len(r, a) / 2),
            (2u8, hi(r, a)),
        ];
        let mut best = None;
        for (p, v) in probes {
            if let Some(c) = self.best_line(a, p, v, tol, s) {
                best = better(best, c);
            }
        }
        if s.equal_spacing
            && let Some(c) = self.spacing_picks(a, r, tol)
        {
            best = better(best, c);
        }
        if best.is_none() {
            // grid only when nothing else is in reach (top-left corner)
            best = self.grid_pick(0, lo(r, a), tol, s);
        }
        best
    }

    /// Snaps a moving rectangle (page coordinates, unsnapped position).
    pub fn snap_move(&self, proposed: Rect, s: &SnapSettings) -> SnapResult {
        let tol = s.tolerance().floor() as i32;
        let mut rect = proposed;
        let mut kinds = [None, None];
        let mut picks = [None, None];
        for (i, a) in [Ax::X, Ax::Y].into_iter().enumerate() {
            if let Some(p) = self.axis_move(a, &proposed, tol, s) {
                rect = with_span(rect, a, lo(&rect, a) + p.dist, len(&rect, a));
                kinds[i] = Some(p.kind);
                picks[i] = Some(p);
            }
        }
        let mut out = SnapResult {
            rect,
            dx: rect.x - proposed.x,
            dy: rect.y - proposed.y,
            snapped_x: kinds[0],
            snapped_y: kinds[1],
            guides: Vec::new(),
            labels: Vec::new(),
            same_size_as: Vec::new(),
        };
        for (i, a) in [Ax::X, Ax::Y].into_iter().enumerate() {
            match picks[i] {
                Some(p) if p.kind == SnapKind::EqualSpacing => {
                    self.spacing_labels(a, &rect, p.gap, &mut out.labels);
                }
                Some(p) if p.kind != SnapKind::Grid => {
                    self.guide_lines(a, &rect, [true, true, true], s, &mut out.guides);
                }
                _ => {}
            }
        }
        out
    }

    /// Snaps a rectangle being resized with `handle` (page coordinates,
    /// unsnapped). Only the edges the handle moves are snapped; a size
    /// equal to another element's is offered as a candidate (same-size
    /// detection). The result never has a negative width or height.
    pub fn snap_resize(&self, proposed: Rect, handle: Handle, s: &SnapSettings) -> SnapResult {
        let tol = s.tolerance().floor() as i32;
        let (ex, ey) = handle.edges();
        let mut rect = proposed;
        let mut kinds = [None, None];
        let mut same: Vec<ElemId> = Vec::new();
        // (axis index, target index) of the same-size matches
        let mut same_src: Vec<(usize, u32)> = Vec::new();
        let mut line_axes = [false, false];
        for (i, (a, edge)) in [(Ax::X, ex), (Ax::Y, ey)].into_iter().enumerate() {
            let Some(high) = edge else { continue };
            let (probe, v) = if high {
                (2u8, hi(&proposed, a))
            } else {
                (0u8, lo(&proposed, a))
            };
            let mut best = self.best_line(a, probe, v, tol, s);
            if s.same_size {
                let cur = len(&proposed, a);
                let sizes = match a {
                    Ax::X => &self.widths,
                    Ax::Y => &self.heights,
                };
                let start = sizes.partition_point(|x| x.0 < cur - tol);
                for &(sz, _) in sizes[start..].iter().take_while(|x| x.0 <= cur + tol) {
                    let edge_v = if high {
                        lo(&proposed, a) + sz
                    } else {
                        hi(&proposed, a) - sz
                    };
                    best = better(
                        best,
                        Pick {
                            dist: edge_v - v,
                            kind: SnapKind::SameSize,
                            probe,
                            value: edge_v,
                            gap: sz,
                        },
                    );
                }
            }
            if best.is_none() {
                best = self.grid_pick(probe, v, tol, s);
            }
            let Some(p) = best else { continue };
            let (l, n) = if high {
                (lo(&proposed, a), p.value - lo(&proposed, a))
            } else {
                (p.value, hi(&proposed, a) - p.value)
            };
            if n < 0 {
                continue;
            }
            rect = with_span(rect, a, l, n);
            kinds[i] = Some(p.kind);
            if p.kind == SnapKind::SameSize {
                let sizes = match a {
                    Ax::X => &self.widths,
                    Ax::Y => &self.heights,
                };
                let from = sizes.partition_point(|x| x.0 < p.gap);
                for &(_, src) in sizes[from..].iter().take_while(|x| x.0 == p.gap) {
                    if let Some(t) = self.targets.get(src as usize) {
                        same.push(t.id);
                        same_src.push((i, src));
                    }
                }
            } else if p.kind != SnapKind::Grid {
                line_axes[i] = true;
            }
        }
        let mut out = SnapResult {
            rect,
            dx: rect.x - proposed.x,
            dy: rect.y - proposed.y,
            snapped_x: kinds[0],
            snapped_y: kinds[1],
            guides: Vec::new(),
            labels: Vec::new(),
            same_size_as: Vec::new(),
        };
        for (i, (a, edge)) in [(Ax::X, ex), (Ax::Y, ey)].into_iter().enumerate() {
            if !line_axes[i] {
                continue;
            }
            let mask = match edge {
                Some(true) => [false, false, true],
                Some(false) => [true, false, false],
                None => [false; 3],
            };
            self.guide_lines(a, &rect, mask, s, &mut out.guides);
        }
        same.sort();
        same.dedup();
        for (i, a) in [Ax::X, Ax::Y].into_iter().enumerate() {
            if kinds[i] == Some(SnapKind::SameSize) {
                let sz = len(&rect, a);
                self.size_label(a, &rect, sz, &mut out.labels);
                for &(_, src) in same_src.iter().filter(|(ax, _)| *ax == i) {
                    if let Some(t) = self.targets.get(src as usize) {
                        self.size_label(a, &t.rect, sz, &mut out.labels);
                    }
                }
            }
        }
        out.same_size_as = same;
        out
    }

    fn size_label(&self, a: Ax, r: &Rect, value: i32, out: &mut Vec<DistanceLabel>) {
        let o = other(a);
        out.push(DistanceLabel {
            horizontal: a == Ax::X,
            from: lo(r, a),
            to: lo(r, a) + value,
            at: hi(r, o),
            value,
            kind: SnapKind::SameSize,
        });
    }

    /// Guide lines through every probe of `r` that coincides exactly with
    /// a candidate line.
    fn guide_lines(
        &self,
        a: Ax,
        r: &Rect,
        mask: [bool; 3],
        s: &SnapSettings,
        out: &mut Vec<GuideLine>,
    ) {
        let o = other(a);
        let probes = [
            (0u8, lo(r, a)),
            (1u8, lo(r, a) + len(r, a) / 2),
            (2u8, hi(r, a)),
        ];
        for (p, v) in probes {
            if !mask[p as usize] {
                continue;
            }
            let mut from = lo(r, o);
            let mut to = hi(r, o);
            let mut kind: Option<SnapKind> = None;
            for c in self.window(a, v, 0) {
                if !Self::allowed(c.kind, s) {
                    continue;
                }
                let ok = match c.kind {
                    SnapKind::Center | SnapKind::PageCenter => p == 1,
                    SnapKind::Edge | SnapKind::PageEdge => p != 1,
                    SnapKind::Guide => true,
                    _ => false,
                };
                if !ok {
                    continue;
                }
                kind = Some(kind.map_or(c.kind, |k| k.min(c.kind)));
                match self.targets.get(c.src as usize) {
                    Some(t) => {
                        from = from.min(lo(&t.rect, o));
                        to = to.max(hi(&t.rect, o));
                    }
                    None => {
                        if let Some(pg) = self.page {
                            from = from.min(lo(&pg, o));
                            to = to.max(hi(&pg, o));
                        }
                    }
                }
            }
            if let Some(kind) = kind {
                out.push(GuideLine {
                    vertical: a == Ax::X,
                    pos: v,
                    from,
                    to,
                    kind,
                });
            }
        }
    }

    /// Labels for every gap of value `gap` in the row of `r` (including the
    /// gaps adjacent to `r`).
    fn spacing_labels(&self, a: Ax, r: &Rect, gap: i32, out: &mut Vec<DistanceLabel>) {
        let o = other(a);
        let mut row: Vec<Rect> = self.band(a, r).iter().map(|t| t.rect).collect();
        row.push(*r);
        row.sort_by_key(|t| (lo(t, a), hi(t, a)));
        for w in row.windows(2) {
            let g = lo(&w[1], a) - hi(&w[0], a);
            if g == gap {
                let ov0 = lo(&w[0], o).max(lo(&w[1], o));
                let ov1 = hi(&w[0], o).min(hi(&w[1], o));
                out.push(DistanceLabel {
                    horizontal: a == Ax::X,
                    from: hi(&w[0], a),
                    to: lo(&w[1], a),
                    at: ov0 + (ov1 - ov0) / 2,
                    value: gap,
                    kind: SnapKind::EqualSpacing,
                });
            }
        }
    }
}

fn intersects(a: &Rect, b: &Rect) -> bool {
    a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}
