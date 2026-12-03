//! Responsive helpers: anchoring elements to the right/bottom edge or
//! stretching them with the container, the CODESYS way.
//!
//! CODESYS has no anchor property. Responsive layouts use expressions in
//! *Absolute movement* and *Relative movement* with the variables
//! `Container.Width/Height` and `Visu.Width/Height` (Visualization 4.7+,
//! option *Use visualization and container size properties* in the
//! Visualization Manager; not supported in the integrated visualization).
//! For example `Container.Width - Visu.Width` as *Absolute movement › X*
//! keeps an element at a fixed distance from the right edge.

use visusys_model::ops::element_has_property;
use visusys_model::{Document, ElemId, PageId, PropValue, access, props};
use visusys_schema::property_id;

use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Scope};

/// Absolute movement X.
pub const MOVE_X: &str = "m_pAbsoluteAnimation..Data.MoveBy.iX";
/// Absolute movement Y.
pub const MOVE_Y: &str = "m_pAbsoluteAnimation..Data.MoveBy.iY";
/// Relative movement, bottom-right corner X.
pub const BOTTOM_RIGHT_X: &str = "m_pRelativeAnimation..MoveBottomRightBy.iX";
/// Relative movement, bottom-right corner Y.
pub const BOTTOM_RIGHT_Y: &str = "m_pRelativeAnimation..MoveBottomRightBy.iY";

/// The horizontal expression delta.
pub const DELTA_W: &str = "Container.Width - Visu.Width";
/// The vertical expression delta.
pub const DELTA_H: &str = "Container.Height - Visu.Height";

/// Horizontal behaviour when the container is wider than the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HAnchor {
    /// Stays at its position (default CODESYS behaviour).
    #[default]
    Left,
    /// Keeps its distance to the right edge.
    Right,
    /// Stays horizontally centred.
    Center,
    /// Left edge fixed, right edge follows the container.
    Stretch,
}

/// Vertical behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum VAnchor {
    /// Stays at its position.
    #[default]
    Top,
    /// Keeps its distance to the bottom edge.
    Bottom,
    /// Stays vertically centred.
    Center,
    /// Top edge fixed, bottom edge follows the container.
    Stretch,
}

/// An anchoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Anchor {
    /// Horizontal.
    pub h: HAnchor,
    /// Vertical.
    pub v: VAnchor,
}

/// The four member expressions of an anchor: (move X, move Y, bottom-right
/// X, bottom-right Y); empty = unset.
pub fn expressions(a: Anchor) -> [(&'static str, String); 4] {
    let (mx, rx) = match a.h {
        HAnchor::Left => (String::new(), String::new()),
        HAnchor::Right => (DELTA_W.to_string(), String::new()),
        HAnchor::Center => (format!("({DELTA_W}) / 2"), String::new()),
        HAnchor::Stretch => (String::new(), DELTA_W.to_string()),
    };
    let (my, ry) = match a.v {
        VAnchor::Top => (String::new(), String::new()),
        VAnchor::Bottom => (DELTA_H.to_string(), String::new()),
        VAnchor::Center => (format!("({DELTA_H}) / 2"), String::new()),
        VAnchor::Stretch => (String::new(), DELTA_H.to_string()),
    };
    [
        (MOVE_X, mx),
        (MOVE_Y, my),
        (BOTTOM_RIGHT_X, rx),
        (BOTTOM_RIGHT_Y, ry),
    ]
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// Detects the anchor of an element from its movement expressions
/// (`None` if it has none of the generated forms).
pub fn detect(e: &visusys_model::Element) -> Option<Anchor> {
    let get = |p: &str| {
        e.member_str(property_id(p))
            .map(norm)
            .filter(|s| !props::expression_is_empty(s))
            .unwrap_or_default()
    };
    let (mx, my, rx, ry) = (
        get(MOVE_X),
        get(MOVE_Y),
        get(BOTTOM_RIGHT_X),
        get(BOTTOM_RIGHT_Y),
    );
    let w = norm(DELTA_W);
    let h = norm(DELTA_H);
    let hc = norm(&format!("({DELTA_W})/2"));
    let vc = norm(&format!("({DELTA_H})/2"));
    let ha = if mx.is_empty() && rx.is_empty() {
        HAnchor::Left
    } else if mx == w && rx.is_empty() {
        HAnchor::Right
    } else if mx == hc && rx.is_empty() {
        HAnchor::Center
    } else if mx.is_empty() && rx == w {
        HAnchor::Stretch
    } else {
        return None;
    };
    let va = if my.is_empty() && ry.is_empty() {
        VAnchor::Top
    } else if my == h && ry.is_empty() {
        VAnchor::Bottom
    } else if my == vc && ry.is_empty() {
        VAnchor::Center
    } else if my.is_empty() && ry == h {
        VAnchor::Stretch
    } else {
        return None;
    };
    let a = Anchor { h: ha, v: va };
    (a != Anchor::default()).then_some(a)
}

/// Writes the movement expressions of `anchor` (the default anchor
/// removes them) on the top-level members of the selection that support
/// movement.
pub fn set_anchor(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    anchor: Anchor,
) -> EditResult<Plan> {
    let p = doc
        .page(page)
        .ok_or_else(|| EditError::invalid("page not found"))?;
    let items = scope::items(p, ids);
    if items.is_empty() {
        return Err(EditError::noop("nothing selected"));
    }
    let repo = doc.repo();
    let mut plan = Plan::new(if anchor == Anchor::default() {
        "Remove anchors"
    } else {
        "Anchor"
    });
    let mut unsupported = 0;
    let mut n = 0;
    for it in &items {
        let Some(cur) = p.element(it.id) else {
            continue;
        };
        let mut e = cur.clone();
        let mut ok = true;
        for (path, expr) in expressions(anchor) {
            let id = property_id(path);
            if !element_has_property(repo, &e, id) {
                if !expr.is_empty() {
                    ok = false;
                }
                continue;
            }
            if expr.is_empty() {
                if e.has_member(id) {
                    props::reset_to_default(repo, &mut e, id);
                }
            } else {
                props::set(repo, &mut e, id, PropValue::Expression(expr))?;
                n += 1;
            }
        }
        if !ok {
            unsupported += 1;
            continue;
        }
        plan.push(Op::Replace {
            page,
            id: it.id,
            element: Box::new(e),
        });
    }
    plan.count(n, 0, unsupported);
    plan.finish(
        doc,
        if unsupported > 0 {
            "the selected elements do not support movement expressions"
        } else {
            "the anchors are already set"
        },
    )
}

/// Removes anchor expressions.
pub fn clear_anchors(doc: &Document, page: PageId, ids: &[ElemId]) -> EditResult<Plan> {
    set_anchor(doc, page, ids, Anchor::default())
}

/// One anchored element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorInfo {
    /// Page.
    pub page: PageId,
    /// Element.
    pub element: ElemId,
    /// Element name.
    pub name: String,
    /// The recognised anchor (`None` for other `Container.`/`Visu.`
    /// expressions).
    pub anchor: Option<Anchor>,
    /// The movement expressions `(member path, expression)` in use.
    pub expressions: Vec<(String, String)>,
}

/// Lists elements whose movement uses `Container.*` / `Visu.*`
/// expressions.
pub fn report(doc: &Document, scope: &Scope) -> Vec<AnchorInfo> {
    let mut out = Vec::new();
    for (pid, eid) in scope::elements(doc, scope) {
        let Some(e) = doc.page(pid).and_then(|p| p.element(eid)) else {
            continue;
        };
        let exprs: Vec<(String, String)> = [MOVE_X, MOVE_Y, BOTTOM_RIGHT_X, BOTTOM_RIGHT_Y]
            .iter()
            .filter_map(|p| {
                let v = e.member_str(property_id(p))?;
                let l = v.to_ascii_lowercase();
                (l.contains("container.") || l.contains("visu.") || l.contains("currentclient."))
                    .then(|| (p.to_string(), v.to_string()))
            })
            .collect();
        if exprs.is_empty() {
            continue;
        }
        out.push(AnchorInfo {
            page: pid,
            element: eid,
            name: access::display_name(e),
            anchor: detect(e),
            expressions: exprs,
        });
    }
    out
}
