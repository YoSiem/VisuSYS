//! App-level undoable edits.
//!
//! Every change goes through `Document::transaction` with a **label** shown
//! in Edit > Undo ("Undo Move 3 elements") and a **coalescing key** chosen
//! by the app: one key per gesture or per property-edit session, so one
//! gesture is exactly one undo step and two separate gestures never merge.
//! The geometry rules (centre follows, group children scale, points map) are
//! the model's own public functions (`geometry::*`, `props::set`).
//!
//! Arrange commands, snapping and duplication come from `visusys-edit`
//! plans (see `exec.rs`).

use visusys_model::geometry::{self, Rect};
use visusys_model::ops::element_has_property;
use visusys_model::{
    ChangeReport, Document, ElemId, ModelError, Page, PageId, PropValue, Tx, access, props,
};

/// Result alias.
pub type EditResult<T> = Result<T, ModelError>;

/// "3 elements" / "btnStart".
pub fn describe_elements(page: &Page, ids: &[ElemId]) -> String {
    match ids {
        [one] => page
            .element(*one)
            .map(access::display_name)
            .unwrap_or_else(|| "element".into()),
        many => format!("{} elements", many.len()),
    }
}

/// Moves the top-level members of `ids` by `(dx, dy)`.
pub fn move_by(
    doc: &mut Document,
    page: PageId,
    ids: &[ElemId],
    dx: i32,
    dy: i32,
    key: Option<String>,
) -> EditResult<ChangeReport> {
    let p = doc
        .page(page)
        .ok_or_else(|| ModelError::NotFound("page".into()))?;
    let top = p.top_level_of(ids);
    let label = format!("Move {}", describe_elements(p, &top));
    Ok(doc
        .transaction(&label, key, |tx| {
            for &id in &top {
                tx.edit_element(page, id, |e| {
                    geometry::translate(e, dx, dy);
                    Ok(())
                })?;
            }
            Ok(())
        })?
        .1)
}

/// Moves each element by its own delta (align, distribute) in one step.
pub fn move_each(
    doc: &mut Document,
    page: PageId,
    moves: &[(ElemId, i32, i32)],
    label: &str,
) -> EditResult<ChangeReport> {
    Ok(doc
        .transaction(label, None, |tx| {
            for &(id, dx, dy) in moves {
                if dx != 0 || dy != 0 {
                    tx.edit_element(page, id, |e| {
                        geometry::translate(e, dx, dy);
                        Ok(())
                    })?;
                }
            }
            Ok(())
        })?
        .1)
}

fn scale_children(
    tx: &mut Tx<'_>,
    page: PageId,
    g: ElemId,
    old: Rect,
    new: Rect,
) -> EditResult<()> {
    let kids: Vec<ElemId> = tx.page(page)?.children(g).to_vec();
    for c in kids {
        let mut e = tx
            .page(page)?
            .element(c)
            .ok_or_else(|| ModelError::NotFound("child".into()))?
            .clone();
        let cf = geometry::frame(&e);
        let x0 = geometry::map_coord(cf.x, 0, old.w, 0, new.w);
        let x1 = geometry::map_coord(cf.x + cf.w, 0, old.w, 0, new.w);
        let y0 = geometry::map_coord(cf.y, 0, old.h, 0, new.h);
        let y1 = geometry::map_coord(cf.y + cf.h, 0, old.h, 0, new.h);
        let nf = Rect::new(x0, y0, x1 - x0, y1 - y0);
        if e.is_group() {
            scale_children(tx, page, c, cf, nf)?;
        }
        geometry::set_frame(&mut e, nf);
        tx.set_element(page, c, e)?;
    }
    Ok(())
}

fn resize_in(tx: &mut Tx<'_>, page: PageId, id: ElemId, new: Rect) -> EditResult<()> {
    let mut e = tx
        .page(page)?
        .element(id)
        .ok_or_else(|| ModelError::NotFound("element".into()))?
        .clone();
    let old = geometry::frame(&e);
    if old == new {
        return Ok(());
    }
    if e.is_group() {
        scale_children(tx, page, id, old, new)?;
    }
    geometry::set_frame(&mut e, new);
    tx.set_element(page, id, e)
}

/// Sets the frames (parent coordinates) of several elements in one step.
pub fn set_frames(
    doc: &mut Document,
    page: PageId,
    frames: &[(ElemId, Rect)],
    label: &str,
    key: Option<String>,
) -> EditResult<ChangeReport> {
    Ok(doc
        .transaction(label, key, |tx| {
            for &(id, r) in frames {
                resize_in(tx, page, id, Rect::new(r.x, r.y, r.w.max(1), r.h.max(1)))?;
            }
            Ok(())
        })?
        .1)
}

/// Sets the static rotation of elements (degrees, clockwise).
pub fn rotate_to(
    doc: &mut Document,
    page: PageId,
    angles: &[(ElemId, i64)],
    key: Option<String>,
) -> EditResult<ChangeReport> {
    let label = {
        let p = doc
            .page(page)
            .ok_or_else(|| ModelError::NotFound("page".into()))?;
        let ids: Vec<ElemId> = angles.iter().map(|a| a.0).collect();
        format!("Rotate {}", describe_elements(p, &ids))
    };
    Ok(doc
        .transaction(&label, key, |tx| {
            for &(id, deg) in angles {
                tx.edit_element(page, id, |e| {
                    let c = geometry::pivot(e);
                    geometry::set_pivot(e, c);
                    geometry::set_angle(e, deg.rem_euclid(360));
                    Ok(())
                })?;
            }
            Ok(())
        })?
        .1)
}

/// Sets a property on every element of `ids` that has it.
pub fn set_property(
    doc: &mut Document,
    page: PageId,
    ids: &[ElemId],
    id: u32,
    value: &PropValue,
    label: &str,
    key: Option<String>,
) -> EditResult<ChangeReport> {
    let schema = doc.schema_arc();
    Ok(doc
        .transaction(label, key, |tx| {
            for &eid in ids {
                let e = tx
                    .page(page)?
                    .element(eid)
                    .ok_or_else(|| ModelError::NotFound("element".into()))?;
                if !element_has_property(&schema.repository, e, id) {
                    continue;
                }
                let v = value.clone();
                tx.edit_element(page, eid, |e| {
                    props::set(&schema.repository, e, id, v).map(|_| ())
                })?;
            }
            Ok(())
        })?
        .1)
}

/// Sets per-element values of one property (relative edits like `+10` on a
/// mixed selection) in one step.
pub fn set_property_each(
    doc: &mut Document,
    page: PageId,
    values: &[(ElemId, PropValue)],
    id: u32,
    label: &str,
    key: Option<String>,
) -> EditResult<ChangeReport> {
    let schema = doc.schema_arc();
    Ok(doc
        .transaction(label, key, |tx| {
            for (eid, v) in values {
                let v = v.clone();
                tx.edit_element(page, *eid, |e| {
                    props::set(&schema.repository, e, id, v).map(|_| ())
                })?;
            }
            Ok(())
        })?
        .1)
}

/// Resets a property to its default on `ids`.
pub fn reset_property(
    doc: &mut Document,
    page: PageId,
    ids: &[ElemId],
    id: u32,
    label: &str,
) -> EditResult<ChangeReport> {
    let schema = doc.schema_arc();
    Ok(doc
        .transaction(label, None, |tx| {
            for &eid in ids {
                tx.edit_element(page, eid, |e| {
                    props::reset_to_default(&schema.repository, e, id);
                    Ok(())
                })?;
            }
            Ok(())
        })?
        .1)
}

/// Renames an element after checking the IEC identifier rules (message for
/// the user on failure).
pub fn rename(
    doc: &mut Document,
    page: PageId,
    id: ElemId,
    name: &str,
) -> Result<ChangeReport, String> {
    doc.rename_element(page, id, name).map_err(|e| match e {
        ModelError::IllegalValue { why, .. } => format!("Element name {why}."),
        other => other.to_string(),
    })
}
