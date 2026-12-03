//! Selections and scopes: which elements a command works on.
//!
//! Locked and hidden elements (editor metadata, also inherited from a
//! locked/hidden group) are never part of a working set.

use visusys_model::geometry::{self, Point, Rect};
use visusys_model::{Document, ElemId, Page, PageId};

/// Where a document-wide tool (find & replace, lint, style and text
/// helpers) looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Selected elements of one page (group children included).
    Selection {
        /// Page.
        page: PageId,
        /// Selected element ids.
        ids: Vec<ElemId>,
    },
    /// Every element of one page.
    Page(PageId),
    /// Every element of every page.
    Document,
}

/// One element of a working set with its geometry in page coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Element id.
    pub id: ElemId,
    /// Rotation-aware bounds (page coordinates, enclosing integer box).
    pub bounds: Rect,
    /// Unrotated frame (page coordinates).
    pub frame: Rect,
    /// Offset of the parent coordinate system (sum of the enclosing group
    /// positions).
    pub offset: Point,
    /// Parent group.
    pub parent: Option<ElemId>,
    /// Pre-order index in the page (back-to-front z-order); used for
    /// deterministic tie-breaking.
    pub z: usize,
}

impl Item {
    /// Centre of the bounds as CODESYS computes centres (`x + w/2`).
    pub fn center(&self) -> Point {
        self.bounds.center()
    }
}

/// `true` if the element or one of its ancestors is locked or hidden in
/// the editor.
pub fn is_protected(page: &Page, id: ElemId) -> bool {
    std::iter::once(id).chain(page.ancestors(id)).any(|a| {
        page.element(a)
            .is_some_and(|e| e.editor.locked || e.editor.hidden)
    })
}

/// The top-level members of a selection (descendants of selected groups
/// dropped) that are not locked/hidden, in z-order, with their geometry.
pub fn items(page: &Page, ids: &[ElemId]) -> Vec<Item> {
    let order: std::collections::HashMap<ElemId, usize> = page
        .all_ids()
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let top = page.top_level_of(ids);
    top.into_iter()
        .filter(|&id| !is_protected(page, id))
        .filter_map(|id| item(page, id, &order))
        .collect()
}

fn item(page: &Page, id: ElemId, order: &std::collections::HashMap<ElemId, usize>) -> Option<Item> {
    let b = page.absolute_bounds(id)?;
    let frame = page.absolute_frame(id)?;
    let off = page.offset_of(id);
    Some(Item {
        id,
        bounds: snap_bounds(b),
        frame,
        offset: Point::new(off.x as i32, off.y as i32),
        parent: page.parent(id),
        z: order.get(&id).copied().unwrap_or(usize::MAX),
    })
}

/// Integer bounds of float bounds: exact for unrotated elements (whose
/// bounds are integers already), enclosing for rotated ones (tiny float
/// noise of 1e-9 is ignored so that 90° rotations stay exact).
pub fn snap_bounds(b: geometry::RectF) -> Rect {
    let fl = |v: f64| {
        let r = v.round();
        if (v - r).abs() < 1e-6 { r } else { v.floor() }
    };
    let cl = |v: f64| {
        let r = v.round();
        if (v - r).abs() < 1e-6 { r } else { v.ceil() }
    };
    let x0 = fl(b.x0) as i32;
    let y0 = fl(b.y0) as i32;
    let x1 = cl(b.x1) as i32;
    let y1 = cl(b.y1) as i32;
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Union of rectangles.
pub fn union(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    rects.into_iter().reduce(|a, b| {
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let x1 = (a.x + a.w).max(b.x + b.w);
        let y1 = (a.y + a.h).max(b.y + b.h);
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    })
}

/// Every element (all levels) of a scope that is not locked/hidden, as
/// `(page, element)` in document order (pages in order, elements in
/// pre-order).
pub fn elements(doc: &Document, scope: &Scope) -> Vec<(PageId, ElemId)> {
    let mut out = Vec::new();
    match scope {
        Scope::Selection { page, ids } => {
            if let Some(p) = doc.page(*page) {
                let set: std::collections::HashSet<ElemId> = page_subtrees(p, ids);
                for id in p.all_ids() {
                    if set.contains(&id) && !is_protected(p, id) {
                        out.push((*page, id));
                    }
                }
            }
        }
        Scope::Page(page) => {
            if let Some(p) = doc.page(*page) {
                out.extend(
                    p.all_ids()
                        .into_iter()
                        .filter(|&id| !is_protected(p, id))
                        .map(|id| (*page, id)),
                );
            }
        }
        Scope::Document => {
            for p in doc.pages() {
                out.extend(
                    p.all_ids()
                        .into_iter()
                        .filter(|&id| !is_protected(p, id))
                        .map(|id| (p.id(), id)),
                );
            }
        }
    }
    out
}

fn page_subtrees(p: &Page, ids: &[ElemId]) -> std::collections::HashSet<ElemId> {
    let mut set = std::collections::HashSet::new();
    for &id in ids {
        if p.contains(id) {
            set.extend(p.subtree_ids(id));
        }
    }
    set
}

/// The pages a scope touches.
pub fn pages(doc: &Document, scope: &Scope) -> Vec<PageId> {
    match scope {
        Scope::Selection { page, .. } | Scope::Page(page) => {
            doc.page(*page).map(|p| vec![p.id()]).unwrap_or_default()
        }
        Scope::Document => doc.pages().iter().map(Page::id).collect(),
    }
}
