//! [`Plan`]: the result of every command — model operations applied as one
//! undo step, inspectable as a preview before applying.

use std::collections::BTreeSet;

use visusys_model::frames::FrameReference;
use visusys_model::geometry::{self, Rect};
use visusys_model::{ChangeReport, Document, ElemId, Element, PageId, PageMeta, UsageType};

use crate::error::{EditError, EditResult};

/// One model operation of a plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Moves an element by `(dx, dy)` (position, points and centre move
    /// together; a group's children follow implicitly).
    Translate {
        /// Page.
        page: PageId,
        /// Element.
        id: ElemId,
        /// Horizontal delta in pixels.
        dx: i32,
        /// Vertical delta in pixels.
        dy: i32,
    },
    /// Sets the frame rectangle in **parent** coordinates (points are mapped,
    /// the centre follows, group children are scaled).
    SetFrame {
        /// Page.
        page: PageId,
        /// Element.
        id: ElemId,
        /// New frame (parent coordinates).
        frame: Rect,
    },
    /// Replaces an element's own data (property, binding, text, name
    /// edits). The element is the in-page form (no detached children).
    Replace {
        /// Page.
        page: PageId,
        /// Element.
        id: ElemId,
        /// The new element.
        element: Box<Element>,
    },
    /// Inserts detached elements (fresh identities are assigned).
    Insert {
        /// Page.
        page: PageId,
        /// Parent group (`None` = top level).
        parent: Option<ElemId>,
        /// Index in the sibling list (`None` = in front of everything).
        index: Option<usize>,
        /// Detached elements (groups carry their children).
        elements: Vec<Element>,
    },
    /// Deletes elements (with their children).
    Delete {
        /// Page.
        page: PageId,
        /// Elements.
        ids: Vec<ElemId>,
    },
    /// Moves an element to a position in a sibling list (z-order).
    MoveInTree {
        /// Page.
        page: PageId,
        /// Element.
        id: ElemId,
        /// Parent group (`None` = top level).
        parent: Option<ElemId>,
        /// Target index.
        index: usize,
    },
    /// Adds a page (optionally with interface, usage type and elements).
    AddPage {
        /// Object name (unique).
        name: String,
        /// Size in pixels.
        size: (i32, i32),
        /// Usage type.
        usage: Option<UsageType>,
        /// Interface declaration (`VAR_IN_OUT … END_VAR`).
        interface: Option<String>,
        /// Detached elements to insert.
        elements: Vec<Element>,
    },
    /// Replaces the editor-only page metadata (guides, note).
    SetPageMeta {
        /// Page.
        page: PageId,
        /// New metadata.
        meta: PageMeta,
    },
    /// Rewrites the references (and parameters) of a frame / tab-control
    /// element ([`visusys_model::frames::set_frame_references`]).
    SetFrameReferences {
        /// Page.
        page: PageId,
        /// Element.
        id: ElemId,
        /// The references in the writer's form.
        refs: Vec<FrameReference>,
    },
}

impl Op {
    /// The page the operation works on (`None` for [`Op::AddPage`]).
    pub fn page(&self) -> Option<PageId> {
        match self {
            Op::Translate { page, .. }
            | Op::SetFrame { page, .. }
            | Op::Replace { page, .. }
            | Op::Insert { page, .. }
            | Op::Delete { page, .. }
            | Op::MoveInTree { page, .. }
            | Op::SetPageMeta { page, .. }
            | Op::SetFrameReferences { page, .. } => Some(*page),
            Op::AddPage { .. } => None,
        }
    }
}

/// Counts for the "N elements, M bindings will change" line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Distinct existing elements the plan changes.
    pub elements: usize,
    /// Elements moved.
    pub moved: usize,
    /// Elements resized.
    pub resized: usize,
    /// Expressions (bindings) changed.
    pub bindings: usize,
    /// Static texts changed.
    pub texts: usize,
    /// Elements inserted (top level of each insert, children not counted).
    pub inserted: usize,
    /// Elements deleted.
    pub deleted: usize,
    /// Pages added.
    pub pages: usize,
    /// Problems found while planning (unresolved bindings …).
    pub problems: usize,
}

impl Summary {
    /// The one-line description shown in previews.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        let n =
            |v: usize, one: &str, many: &str| format!("{v} {}", if v == 1 { one } else { many });
        if self.elements > 0 {
            parts.push(n(self.elements, "element", "elements"));
        }
        if self.bindings > 0 {
            parts.push(n(self.bindings, "binding", "bindings"));
        }
        if self.texts > 0 {
            parts.push(n(self.texts, "text", "texts"));
        }
        let mut s = if parts.is_empty() {
            String::new()
        } else {
            format!("{} will change", parts.join(", "))
        };
        let mut extra = Vec::new();
        if self.inserted > 0 {
            extra.push(format!(
                "{} new {}",
                self.inserted,
                if self.inserted == 1 {
                    "element"
                } else {
                    "elements"
                }
            ));
        }
        if self.deleted > 0 {
            extra.push(format!(
                "{} deleted",
                n(self.deleted, "element", "elements")
            ));
        }
        if self.pages > 0 {
            extra.push(format!("{} added", n(self.pages, "page", "pages")));
        }
        if self.problems > 0 {
            extra.push(n(self.problems, "problem", "problems"));
        }
        if !extra.is_empty() {
            if !s.is_empty() {
                s.push_str("; ");
            }
            s.push_str(&extra.join(", "));
        }
        if s.is_empty() {
            "no changes".to_string()
        } else {
            s
        }
    }
}

/// The would-be geometry of one element (page coordinates, unrotated
/// frame) for live previews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeometryChange {
    /// Page.
    pub page: PageId,
    /// Element.
    pub id: ElemId,
    /// Frame before.
    pub before: Rect,
    /// Frame after.
    pub after: Rect,
}

/// What [`Plan::apply`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    /// The model's change report (dirty regions, revision).
    pub report: ChangeReport,
    /// Ids of the inserted top-level elements, in plan order.
    pub inserted: Vec<ElemId>,
    /// Ids of the added pages, in plan order.
    pub pages: Vec<PageId>,
}

/// A command result: operations applied as one undo step.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Undo label (`Align left`, `Array duplicate` …).
    pub label: String,
    /// Operations in application order.
    pub ops: Vec<Op>,
    /// Extra counts the command knows (bindings, texts, problems); the
    /// geometric and structural counts are derived from `ops`.
    pub(crate) extra: Summary,
}

impl Plan {
    /// An empty plan.
    pub fn new(label: impl Into<String>) -> Plan {
        Plan {
            label: label.into(),
            ops: Vec::new(),
            extra: Summary::default(),
        }
    }

    /// Appends an operation.
    pub fn push(&mut self, op: Op) {
        self.ops.push(op);
    }

    /// `true` if the plan has no operations.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Merges another plan's operations and counts into this one.
    pub fn extend(&mut self, other: Plan) {
        self.ops.extend(other.ops);
        self.extra.bindings += other.extra.bindings;
        self.extra.texts += other.extra.texts;
        self.extra.problems += other.extra.problems;
    }

    /// Adds to the binding/text/problem counts.
    pub(crate) fn count(&mut self, bindings: usize, texts: usize, problems: usize) {
        self.extra.bindings += bindings;
        self.extra.texts += texts;
        self.extra.problems += problems;
    }

    /// Drops operations that change nothing on `doc` (zero moves, frames
    /// equal to the current ones, identical replacements); returns
    /// [`EditError::NoOp`] with `reason` if nothing is left.
    pub(crate) fn finish(mut self, doc: &Document, reason: &str) -> EditResult<Plan> {
        self.ops.retain(|op| match op {
            Op::Translate { dx, dy, .. } => *dx != 0 || *dy != 0,
            Op::SetFrame { page, id, frame } => doc
                .page(*page)
                .and_then(|p| p.element(*id))
                .is_none_or(|e| geometry::frame(e) != *frame),
            Op::Replace { page, id, element } => doc
                .page(*page)
                .and_then(|p| p.element(*id))
                .is_none_or(|e| e != element.as_ref()),
            Op::Insert { elements, .. } => !elements.is_empty(),
            Op::Delete { ids, .. } => !ids.is_empty(),
            _ => true,
        });
        if self.ops.is_empty() {
            Err(EditError::noop(reason))
        } else {
            Ok(self)
        }
    }

    /// The counts of the preview line.
    pub fn summary(&self) -> Summary {
        let mut s = self.extra.clone();
        let mut touched: BTreeSet<(PageId, ElemId)> = BTreeSet::new();
        let mut moved: BTreeSet<(PageId, ElemId)> = BTreeSet::new();
        let mut resized: BTreeSet<(PageId, ElemId)> = BTreeSet::new();
        for op in &self.ops {
            match op {
                Op::Translate { page, id, .. } => {
                    touched.insert((*page, *id));
                    moved.insert((*page, *id));
                }
                Op::SetFrame { page, id, .. } => {
                    touched.insert((*page, *id));
                    resized.insert((*page, *id));
                }
                Op::Replace { page, id, .. }
                | Op::MoveInTree { page, id, .. }
                | Op::SetFrameReferences { page, id, .. } => {
                    touched.insert((*page, *id));
                }
                Op::Insert { elements, .. } => s.inserted += elements.len(),
                Op::Delete { ids, .. } => s.deleted += ids.len(),
                Op::AddPage { elements, .. } => {
                    s.pages += 1;
                    s.inserted += elements.len();
                }
                Op::SetPageMeta { .. } => {}
            }
        }
        s.elements = touched.len();
        s.moved = moved.len();
        s.resized = resized.len();
        s
    }

    /// The would-be frames (page coordinates) of every element the plan
    /// moves or resizes, computed without mutating the document. Several
    /// operations on one element are combined; the result is sorted by page
    /// and element id.
    pub fn geometry_preview(&self, doc: &Document) -> Vec<GeometryChange> {
        let mut out: Vec<GeometryChange> = Vec::new();
        for op in &self.ops {
            let (page, id) = match op {
                Op::Translate { page, id, .. } | Op::SetFrame { page, id, .. } => (*page, *id),
                _ => continue,
            };
            let Some(p) = doc.page(page) else { continue };
            let Some(cur) = p.absolute_frame(id) else {
                continue;
            };
            let off = p.offset_of(id);
            let pos = out.iter().position(|g| g.page == page && g.id == id);
            let base = pos.map_or(cur, |i| out[i].after);
            let after = match op {
                Op::Translate { dx, dy, .. } => base.translated(*dx, *dy),
                Op::SetFrame { frame, .. } => frame.translated(off.x as i32, off.y as i32),
                _ => base,
            };
            match pos {
                Some(i) => out[i].after = after,
                None => out.push(GeometryChange {
                    page,
                    id,
                    before: cur,
                    after,
                }),
            }
        }
        out.retain(|g| g.before != g.after);
        out.sort_by_key(|g| (g.page, g.id));
        out
    }

    /// Applies the plan to `doc` as one undoable transaction labelled
    /// [`Plan::label`]. On any error the document is left unchanged.
    pub fn apply(&self, doc: &mut Document) -> EditResult<Applied> {
        let ((inserted, pages), report) = doc.transaction(&self.label, None, |tx| {
            let mut inserted = Vec::new();
            let mut pages = Vec::new();
            for op in &self.ops {
                match op {
                    Op::Translate { page, id, dx, dy } => {
                        let (dx, dy) = (*dx, *dy);
                        tx.edit_element(*page, *id, |e| {
                            geometry::translate(e, dx, dy);
                            Ok(())
                        })?;
                    }
                    Op::SetFrame { page, id, frame } => tx.set_frame(*page, *id, *frame)?,
                    Op::Replace { page, id, element } => {
                        tx.set_element(*page, *id, element.as_ref().clone())?;
                    }
                    Op::Insert {
                        page,
                        parent,
                        index,
                        elements,
                    } => inserted.extend(tx.insert_elements(
                        *page,
                        elements.clone(),
                        *parent,
                        *index,
                    )?),
                    Op::Delete { page, ids } => tx.delete_elements(*page, ids)?,
                    Op::MoveInTree {
                        page,
                        id,
                        parent,
                        index,
                    } => tx.move_in_tree(*page, *id, *parent, *index)?,
                    Op::AddPage {
                        name,
                        size,
                        usage,
                        interface,
                        elements,
                    } => {
                        let p = tx.add_page(name, *size)?;
                        if let Some(u) = usage {
                            tx.set_page_usage(p, *u)?;
                        }
                        if let Some(i) = interface {
                            tx.set_page_interface(p, i)?;
                        }
                        if !elements.is_empty() {
                            inserted.extend(tx.insert_elements(p, elements.clone(), None, None)?);
                        }
                        pages.push(p);
                    }
                    Op::SetPageMeta { page, meta } => tx.set_page_meta(*page, meta.clone())?,
                    Op::SetFrameReferences { page, id, refs } => {
                        tx.set_frame_references(*page, *id, refs)?
                    }
                }
            }
            Ok((inserted, pages))
        })?;
        Ok(Applied {
            report,
            inserted,
            pages,
        })
    }
}
