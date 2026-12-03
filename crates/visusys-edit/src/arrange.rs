//! Arrange commands: align, distribute, spacing, same size, grid pack,
//! centre on page, flip, swap, tidy-up and z-order.
//!
//! All commands work on the top-level members of the selection (children
//! of a selected group move with it) and use rotation-aware bounds in page
//! coordinates; locked and hidden elements are skipped. Moves are integer
//! deltas, so positions stay exact pixels; resizes keep the frame's
//! top-left. Ties (equal positions) are broken by z-order, so every result
//! is deterministic.

use std::collections::BTreeMap;

use visusys_model::geometry::Rect;
use visusys_model::{Document, ElemId, Page, PageId};

use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Item};

/// Horizontal or vertical.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Along x.
    Horizontal,
    /// Along y.
    Vertical,
}

/// Which edge or centre line to align.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignEdge {
    /// Left edges.
    Left,
    /// Vertical centre lines.
    HCenter,
    /// Right edges.
    Right,
    /// Top edges.
    Top,
    /// Horizontal centre lines.
    VCenter,
    /// Bottom edges.
    Bottom,
}

/// What to align to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlignTo {
    /// The bounds of the whole selection.
    Selection,
    /// A key object (stays where it is).
    Key(ElemId),
    /// The page.
    Page,
}

/// Which dimension(s) to equalise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dimension {
    /// Width.
    Width,
    /// Height.
    Height,
    /// Width and height.
    Both,
}

/// The reference size for [`same_size`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeRef {
    /// The size of a key object.
    Key(ElemId),
    /// The largest value per dimension.
    Largest,
    /// The smallest value per dimension.
    Smallest,
}

/// Fill order of [`pack_grid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FillOrder {
    /// Row by row.
    #[default]
    RowMajor,
    /// Column by column.
    ColumnMajor,
}

/// Z-order change for a multi-selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZMove {
    /// To the front (relative order of the selection kept).
    Front,
    /// To the back.
    Back,
    /// One step forward (past the next unselected sibling).
    Forward,
    /// One step backward.
    Backward,
}

fn page_of(doc: &Document, page: PageId) -> EditResult<&Page> {
    doc.page(page)
        .ok_or_else(|| EditError::invalid(format!("page {} not found", page.0)))
}

fn working_set(page: &Page, ids: &[ElemId], min: usize, what: &str) -> EditResult<Vec<Item>> {
    let items = scope::items(page, ids);
    if items.is_empty() {
        return Err(EditError::noop(if ids.is_empty() {
            "nothing selected".to_string()
        } else {
            "the selection contains only locked or hidden elements".to_string()
        }));
    }
    if items.len() < min {
        return Err(EditError::noop(format!(
            "{what} needs at least {min} elements"
        )));
    }
    Ok(items)
}

fn page_rect(page: &Page) -> EditResult<Rect> {
    page.size()
        .map(|(w, h)| Rect::new(0, 0, w, h))
        .ok_or_else(|| EditError::invalid("the page has no size"))
}

fn translate(plan: &mut Plan, page: PageId, it: &Item, dx: i32, dy: i32) {
    plan.push(Op::Translate {
        page,
        id: it.id,
        dx,
        dy,
    });
}

/// Sets an item's page-absolute frame (converted to parent coordinates).
fn set_frame_abs(plan: &mut Plan, page: PageId, it: &Item, abs: Rect) {
    plan.push(Op::SetFrame {
        page,
        id: it.id,
        frame: abs.translated(-it.offset.x, -it.offset.y),
    });
}

fn edge_value(r: Rect, edge: AlignEdge) -> i32 {
    match edge {
        AlignEdge::Left => r.x,
        AlignEdge::HCenter => r.x + r.w / 2,
        AlignEdge::Right => r.x + r.w,
        AlignEdge::Top => r.y,
        AlignEdge::VCenter => r.y + r.h / 2,
        AlignEdge::Bottom => r.y + r.h,
    }
}

fn is_horizontal(edge: AlignEdge) -> bool {
    matches!(
        edge,
        AlignEdge::Left | AlignEdge::HCenter | AlignEdge::Right
    )
}

/// Aligns the selection's left/centre/right/top/middle/bottom to the
/// selection bounds, a key object or the page.
pub fn align(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    edge: AlignEdge,
    to: AlignTo,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let min = if matches!(to, AlignTo::Selection) {
        2
    } else {
        1
    };
    let items = working_set(p, ids, min, "aligning to the selection")?;
    let reference = match to {
        AlignTo::Selection => scope::union(items.iter().map(|i| i.bounds))
            .ok_or_else(|| EditError::noop("nothing selected"))?,
        AlignTo::Page => page_rect(p)?,
        // a locked key object is fine: it does not move
        AlignTo::Key(k) => p
            .absolute_bounds(k)
            .map(scope::snap_bounds)
            .ok_or_else(|| EditError::invalid("key object not found on this page"))?,
    };
    let target = edge_value(reference, edge);
    let mut plan = Plan::new(format!("Align {}", edge_name(edge)));
    for it in &items {
        if let AlignTo::Key(k) = to
            && it.id == k
        {
            continue;
        }
        let d = target - edge_value(it.bounds, edge);
        if is_horizontal(edge) {
            translate(&mut plan, page, it, d, 0);
        } else {
            translate(&mut plan, page, it, 0, d);
        }
    }
    plan.finish(doc, "already aligned")
}

fn edge_name(e: AlignEdge) -> &'static str {
    match e {
        AlignEdge::Left => "left",
        AlignEdge::HCenter => "centre",
        AlignEdge::Right => "right",
        AlignEdge::Top => "top",
        AlignEdge::VCenter => "middle",
        AlignEdge::Bottom => "bottom",
    }
}

fn lo(r: Rect, axis: Axis) -> i32 {
    match axis {
        Axis::Horizontal => r.x,
        Axis::Vertical => r.y,
    }
}

fn size(r: Rect, axis: Axis) -> i32 {
    match axis {
        Axis::Horizontal => r.w,
        Axis::Vertical => r.h,
    }
}

fn center(r: Rect, axis: Axis) -> i32 {
    lo(r, axis) + size(r, axis) / 2
}

fn delta(axis: Axis, d: i32) -> (i32, i32) {
    match axis {
        Axis::Horizontal => (d, 0),
        Axis::Vertical => (0, d),
    }
}

/// Sorts items along an axis by `key`, ties broken by z-order.
fn sorted_by(items: &mut [Item], key: impl Fn(&Item) -> i32) {
    items.sort_by(|a, b| key(a).cmp(&key(b)).then(a.z.cmp(&b.z)));
}

/// Distributes the centres evenly between the first and the last element
/// (by centre position); the outermost two stay in place.
pub fn distribute_centers(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    axis: Axis,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let mut items = working_set(p, ids, 3, "distributing")?;
    sorted_by(&mut items, |i| center(i.bounds, axis));
    let n = (items.len() - 1) as i64;
    let c0 = i64::from(center(items[0].bounds, axis));
    let cn = i64::from(center(items[items.len() - 1].bounds, axis));
    let mut plan = Plan::new("Distribute centres");
    for (k, it) in items.iter().enumerate() {
        // round half up of c0 + (cn - c0)·k/n (cn >= c0)
        let target = c0 + ((cn - c0) * 2 * k as i64 + n) / (2 * n);
        let d = (target - i64::from(center(it.bounds, axis))) as i32;
        let (dx, dy) = delta(axis, d);
        translate(&mut plan, page, it, dx, dy);
    }
    plan.finish(doc, "the centres are already evenly distributed")
}

/// Makes the gaps between neighbours equal while keeping the outer bounds
/// (leftmost edge and rightmost edge stay); a remainder of the integer
/// division goes to the first gaps (one pixel each).
pub fn distribute_gaps(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    axis: Axis,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let mut items = working_set(p, ids, 3, "distributing")?;
    sorted_by(&mut items, |i| lo(i.bounds, axis));
    let start = items.iter().map(|i| lo(i.bounds, axis)).min().unwrap_or(0);
    let end = items
        .iter()
        .map(|i| lo(i.bounds, axis) + size(i.bounds, axis))
        .max()
        .unwrap_or(0);
    // the element reaching the far end goes last (keeps the outer bounds)
    if let Some(last) = items
        .iter()
        .enumerate()
        .filter(|(_, i)| lo(i.bounds, axis) + size(i.bounds, axis) == end)
        .max_by(|a, b| {
            lo(a.1.bounds, axis)
                .cmp(&lo(b.1.bounds, axis))
                .then(a.1.z.cmp(&b.1.z))
        })
        .map(|(k, _)| k)
        && last != 0
    {
        let it = items.remove(last);
        items.push(it);
    }
    let total: i64 = items.iter().map(|i| i64::from(size(i.bounds, axis))).sum();
    let gaps = (items.len() - 1) as i64;
    let free = i64::from(end) - i64::from(start) - total;
    if free < 0 {
        return Err(EditError::invalid(
            "the elements are wider than the space between the outermost edges (use distribute centres)",
        ));
    }
    let base = free.div_euclid(gaps);
    let rem = free.rem_euclid(gaps);
    let mut plan = Plan::new("Distribute spacing");
    let mut pos = i64::from(start);
    for (k, it) in items.iter().enumerate() {
        let d = (pos - i64::from(lo(it.bounds, axis))) as i32;
        let (dx, dy) = delta(axis, d);
        translate(&mut plan, page, it, dx, dy);
        pos += i64::from(size(it.bounds, axis)) + base + i64::from((k as i64) < rem);
    }
    plan.finish(doc, "the gaps are already equal")
}

/// Places the elements one after another with exactly `gap` pixels between
/// neighbours; the first element (by position) stays. `gap = 0` removes the
/// spacing.
pub fn set_spacing(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    axis: Axis,
    gap: i32,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let mut items = working_set(p, ids, 2, "setting the spacing")?;
    sorted_by(&mut items, |i| lo(i.bounds, axis));
    let mut plan = Plan::new(if gap == 0 {
        "Remove spacing".to_string()
    } else {
        format!("Spacing {gap} px")
    });
    let mut pos = lo(items[0].bounds, axis);
    for it in &items {
        let d = pos - lo(it.bounds, axis);
        let (dx, dy) = delta(axis, d);
        translate(&mut plan, page, it, dx, dy);
        pos += size(it.bounds, axis) + gap;
    }
    plan.finish(doc, "the spacing is already as requested")
}

/// Removes the spacing (neighbours touch).
pub fn remove_spacing(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    axis: Axis,
) -> EditResult<Plan> {
    set_spacing(doc, page, ids, axis, 0)
}

/// Gives the elements the same width and/or height (unrotated frame size),
/// keeping each frame's top-left corner. Groups scale their children.
pub fn same_size(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    dim: Dimension,
    reference: SizeRef,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let min = if matches!(reference, SizeRef::Key(_)) {
        1
    } else {
        2
    };
    let items = working_set(p, ids, min, "making sizes equal")?;
    let (w, h) = match reference {
        SizeRef::Key(k) => {
            let f = p
                .absolute_frame(k)
                .ok_or_else(|| EditError::invalid("key object not found on this page"))?;
            (f.w, f.h)
        }
        SizeRef::Largest => (
            items.iter().map(|i| i.frame.w).max().unwrap_or(0),
            items.iter().map(|i| i.frame.h).max().unwrap_or(0),
        ),
        SizeRef::Smallest => (
            items.iter().map(|i| i.frame.w).min().unwrap_or(0),
            items.iter().map(|i| i.frame.h).min().unwrap_or(0),
        ),
    };
    let mut plan = Plan::new(match dim {
        Dimension::Width => "Same width",
        Dimension::Height => "Same height",
        Dimension::Both => "Same size",
    });
    for it in &items {
        let mut f = it.frame;
        if matches!(dim, Dimension::Width | Dimension::Both) {
            f.w = w;
        }
        if matches!(dim, Dimension::Height | Dimension::Both) {
            f.h = h;
        }
        set_frame_abs(&mut plan, page, it, f);
    }
    plan.finish(doc, "the sizes are already equal")
}

/// Parameters of [`pack_grid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridPack {
    /// Rows.
    pub rows: u32,
    /// Columns.
    pub cols: u32,
    /// Horizontal gap between cells.
    pub gap_x: i32,
    /// Vertical gap between cells.
    pub gap_y: i32,
    /// Fill order.
    pub order: FillOrder,
    /// Top-left of the grid (`None` = top-left of the selection bounds).
    pub origin: Option<visusys_model::Point>,
}

/// Packs the elements into an R×C grid: each cell is as large as the
/// largest element (rotation-aware bounds), elements are placed at their
/// cell's top-left in reading order (top to bottom, left to right, then
/// z-order). Cells never overlap for non-negative gaps.
pub fn pack_grid(doc: &Document, page: PageId, ids: &[ElemId], g: GridPack) -> EditResult<Plan> {
    if g.rows == 0 || g.cols == 0 {
        return Err(EditError::invalid(
            "the grid needs at least one row and one column",
        ));
    }
    if g.gap_x < 0 || g.gap_y < 0 {
        return Err(EditError::invalid("grid gaps must not be negative"));
    }
    let p = page_of(doc, page)?;
    let mut items = working_set(p, ids, 1, "packing")?;
    let cells = u64::from(g.rows) * u64::from(g.cols);
    if (items.len() as u64) > cells {
        return Err(EditError::invalid(format!(
            "a {}×{} grid has room for {cells} of {} elements",
            g.rows,
            g.cols,
            items.len()
        )));
    }
    items.sort_by_key(|a| (a.bounds.y, a.bounds.x, a.z));
    let cw = items.iter().map(|i| i.bounds.w).max().unwrap_or(0);
    let ch = items.iter().map(|i| i.bounds.h).max().unwrap_or(0);
    let origin = match g.origin {
        Some(o) => o,
        None => {
            let u = scope::union(items.iter().map(|i| i.bounds)).unwrap_or_default();
            visusys_model::Point::new(u.x, u.y)
        }
    };
    let mut plan = Plan::new(format!("Pack {}×{}", g.rows, g.cols));
    for (k, it) in items.iter().enumerate() {
        let k = k as u32;
        let (r, c) = match g.order {
            FillOrder::RowMajor => (k / g.cols, k % g.cols),
            FillOrder::ColumnMajor => (k % g.rows, k / g.rows),
        };
        let x = origin.x + c as i32 * (cw + g.gap_x);
        let y = origin.y + r as i32 * (ch + g.gap_y);
        translate(&mut plan, page, it, x - it.bounds.x, y - it.bounds.y);
    }
    plan.finish(doc, "the elements are already packed")
}

/// Centres the selection (as a whole) on the page.
pub fn center_on_page(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    dim: Dimension,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let items = working_set(p, ids, 1, "centring")?;
    let pr = page_rect(p)?;
    let u = scope::union(items.iter().map(|i| i.bounds)).unwrap_or_default();
    let dx = if matches!(dim, Dimension::Width | Dimension::Both) {
        (pr.w - u.w) / 2 - u.x
    } else {
        0
    };
    let dy = if matches!(dim, Dimension::Height | Dimension::Both) {
        (pr.h - u.h) / 2 - u.y
    } else {
        0
    };
    let mut plan = Plan::new("Centre on page");
    for it in &items {
        translate(&mut plan, page, it, dx, dy);
    }
    plan.finish(doc, "already centred on the page")
}

/// Mirrors the positions of the elements within the selection bounds
/// (the shapes themselves are not mirrored).
pub fn flip_positions(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    axis: Axis,
) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let items = working_set(p, ids, 2, "flipping positions")?;
    let u = scope::union(items.iter().map(|i| i.bounds)).unwrap_or_default();
    let mut plan = Plan::new(match axis {
        Axis::Horizontal => "Flip positions horizontally",
        Axis::Vertical => "Flip positions vertically",
    });
    for it in &items {
        let b = it.bounds;
        let d = match axis {
            Axis::Horizontal => (u.x + u.x + u.w) - (b.x + b.w) - b.x,
            Axis::Vertical => (u.y + u.y + u.h) - (b.y + b.h) - b.y,
        };
        let (dx, dy) = delta(axis, d);
        translate(&mut plan, page, it, dx, dy);
    }
    plan.finish(doc, "the arrangement is symmetric")
}

/// Swaps the positions (bounds top-left corners) of exactly two elements.
pub fn swap(doc: &Document, page: PageId, a: ElemId, b: ElemId) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let items = scope::items(p, &[a, b]);
    if items.len() != 2 {
        return Err(EditError::invalid(
            "swap needs two unlocked elements that are not inside each other",
        ));
    }
    let (ia, ib) = (&items[0], &items[1]);
    let mut plan = Plan::new("Swap positions");
    translate(
        &mut plan,
        page,
        ia,
        ib.bounds.x - ia.bounds.x,
        ib.bounds.y - ia.bounds.y,
    );
    translate(
        &mut plan,
        page,
        ib,
        ia.bounds.x - ib.bounds.x,
        ia.bounds.y - ib.bounds.y,
    );
    plan.finish(doc, "both elements are at the same position")
}

fn round_to(v: i32, grid: i32) -> i32 {
    // nearest multiple, halves rounded up (towards +∞)
    (v + grid / 2).div_euclid(grid) * grid
}

/// Snaps every coordinate to a grid: frame positions (page coordinates)
/// and, with `sizes`, widths and heights (never below one grid step).
pub fn tidy(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    grid: i32,
    sizes: bool,
) -> EditResult<Plan> {
    if grid <= 0 {
        return Err(EditError::invalid("the grid must be at least 1 px"));
    }
    let p = page_of(doc, page)?;
    let items = working_set(p, ids, 1, "tidying")?;
    let mut plan = Plan::new(format!("Snap to {grid} px grid"));
    for it in &items {
        let f = it.frame;
        let mut n = Rect::new(round_to(f.x, grid), round_to(f.y, grid), f.w, f.h);
        if sizes {
            if f.w > 0 {
                n.w = round_to(f.w, grid).max(grid);
            }
            if f.h > 0 {
                n.h = round_to(f.h, grid).max(grid);
            }
        }
        if n.w == f.w && n.h == f.h {
            translate(&mut plan, page, it, n.x - f.x, n.y - f.y);
        } else {
            set_frame_abs(&mut plan, page, it, n);
        }
    }
    plan.finish(doc, "everything is already on the grid")
}

/// Changes the z-order of a multi-selection, keeping the selection's
/// relative order. Works per sibling list (elements of different groups
/// move within their own group).
pub fn zorder(doc: &Document, page: PageId, ids: &[ElemId], how: ZMove) -> EditResult<Plan> {
    let p = page_of(doc, page)?;
    let items = working_set(p, ids, 1, "changing the z-order")?;
    let mut by_parent: BTreeMap<Option<ElemId>, Vec<ElemId>> = BTreeMap::new();
    for it in &items {
        by_parent.entry(it.parent).or_default().push(it.id);
    }
    let mut plan = Plan::new(match how {
        ZMove::Front => "Bring to front",
        ZMove::Back => "Send to back",
        ZMove::Forward => "Bring forward",
        ZMove::Backward => "Send backward",
    });
    for (parent, sel) in by_parent {
        let current: Vec<ElemId> = match parent {
            Some(g) => p.children(g).to_vec(),
            None => p.roots().to_vec(),
        };
        let is_sel = |id: &ElemId| sel.contains(id);
        let target: Vec<ElemId> = match how {
            ZMove::Front => current
                .iter()
                .filter(|i| !is_sel(i))
                .chain(current.iter().filter(|i| is_sel(i)))
                .copied()
                .collect(),
            ZMove::Back => current
                .iter()
                .filter(|i| is_sel(i))
                .chain(current.iter().filter(|i| !is_sel(i)))
                .copied()
                .collect(),
            ZMove::Forward => {
                let mut v = current.clone();
                let mut i = v.len();
                while i >= 2 {
                    i -= 1;
                    // v[i-1] selected and v[i] not: swap (scan from the front)
                    if is_sel(&v[i - 1]) && !is_sel(&v[i]) {
                        v.swap(i - 1, i);
                    }
                }
                v
            }
            ZMove::Backward => {
                let mut v = current.clone();
                for i in 1..v.len() {
                    if is_sel(&v[i]) && !is_sel(&v[i - 1]) {
                        v.swap(i - 1, i);
                    }
                }
                v
            }
        };
        // emit moves that turn `current` into `target` (simulated)
        let mut sim = current.clone();
        for (k, id) in target.iter().enumerate() {
            if sim.get(k) == Some(id) {
                continue;
            }
            if let Some(pos) = sim.iter().position(|x| x == id) {
                let x = sim.remove(pos);
                sim.insert(k, x);
                plan.push(Op::MoveInTree {
                    page,
                    id: *id,
                    parent,
                    index: k,
                });
            }
        }
    }
    plan.finish(doc, "the z-order would not change")
}
