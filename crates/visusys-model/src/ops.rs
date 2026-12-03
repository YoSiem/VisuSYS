//! The core editing operations, each one undoable transaction.
//!
//! Coordinate rules: an element's stored coordinates are relative to its
//! parent group. Moving a group moves only the group's own position (the
//! children follow implicitly). Resizing a group scales its children
//! proportionally relative to the group origin (positions and sizes, at
//! every nesting level; texts and line widths are not scaled). Grouping
//! converts the children to group-relative coordinates, ungrouping back.

use visusys_archive::Node;

use crate::actions::{self, EventActions};
use crate::document::{ChangeReport, Document, Tx};
use crate::element::{EditorMeta, Element};
use crate::error::{ModelError, Result};
use crate::geometry::{self, Point, PointF, Rect};
use crate::ids;
use crate::page::{self, Background, ElemId, Page, PageId, PageMeta, UsageType};
use crate::props::{self, PropKey};
use crate::templates::TemplateStore;
use crate::tree::{self, Form};
use crate::value::PropValue;

/// Z-order change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZOrder {
    /// To the front (end of the sibling list).
    Front,
    /// To the back.
    Back,
    /// One step forward.
    Forward,
    /// One step backward.
    Backward,
}

fn key_of(prefix: &str, page: PageId, ids: &[ElemId]) -> String {
    let mut s = format!("{prefix}:{}", page.0);
    for i in ids {
        s.push(':');
        s.push_str(&i.0.to_string());
    }
    s
}

/// Inserts detached elements under `parent` at `index` (end if `None`) with
/// fresh identities; returns the new top-level ids.
pub(crate) fn insert_detached(
    tx: &mut Tx<'_>,
    page: PageId,
    elems: Vec<Element>,
    parent: Option<ElemId>,
    index: Option<usize>,
) -> Result<Vec<ElemId>> {
    let mut elems = elems
        .into_iter()
        .map(|e| e.to_form(Form::Xml))
        .collect::<Result<Vec<_>>>()?;
    let (mut next_id, mut next_n, owner, entry_meta, base_index) = {
        let p = tx.page(page)?;
        if let Some(g) = parent
            && !p.element(g).is_some_and(Element::is_group)
        {
            return Err(ModelError::invalid("parent is not a group"));
        }
        let (a, b) = p.next_identity();
        let len = match parent {
            Some(g) => p.children(g).len(),
            None => p.roots().len(),
        };
        (
            a,
            b,
            p.guid(),
            p.editor.clone(),
            index.unwrap_or(len).min(len),
        )
    };
    let taken: std::collections::HashSet<visusys_archive::Guid> = {
        let p = tx.page(page)?;
        p.all_ids()
            .into_iter()
            .filter_map(|i| p.element(i).and_then(Element::guid))
            .chain(std::iter::once(p.guid()))
            .collect()
    };
    page::assign_identity(
        &mut elems,
        owner,
        &taken,
        &mut tx.doc.guids,
        &mut next_id,
        &mut next_n,
    );
    for e in &mut elems {
        ensure_centre_rec(e);
    }
    let entry = tx.page(page)?.entry_with_counters(next_id - 1, next_n - 1);
    tx.set_page_entry(page, entry, entry_meta)?;
    let mut out = Vec::new();
    for (k, e) in elems.into_iter().enumerate() {
        let mut next = tx.doc.next_id;
        let st = Page::subtree_from_detached(e, &mut next);
        tx.doc.next_id = next;
        out.push(tx.insert_subtree(page, parent, base_index + k, st)?);
    }
    Ok(out)
}

/// Writes the centre if missing (CODESYS treats a missing centre as 0,0).
fn ensure_centre_rec(e: &mut Element) {
    if !(e.has_member(ids::CENTER_X) && e.has_member(ids::CENTER_Y)) {
        let c = geometry::pivot(e);
        geometry::set_pivot(e, c);
    }
    let form = e.form();
    let mut kids: Vec<Element> = e
        .take_child_nodes()
        .into_iter()
        .map(|n| Element::from_parts(n, form, EditorMeta::default()))
        .collect();
    for k in &mut kids {
        ensure_centre_rec(k);
    }
    e.set_child_nodes(kids.into_iter().map(Element::into_node).collect());
}

fn clear_text_ids_rec(e: &mut Element) {
    e.clear_text_id();
    let form = e.form();
    let mut kids: Vec<Element> = e
        .take_child_nodes()
        .into_iter()
        .map(|n| Element::from_parts(n, form, EditorMeta::default()))
        .collect();
    for k in &mut kids {
        clear_text_ids_rec(k);
    }
    e.set_child_nodes(kids.into_iter().map(Element::into_node).collect());
}

/// Scales the children of group `g` from its old to its new size.
pub(crate) fn scale_children(
    tx: &mut Tx<'_>,
    page: PageId,
    g: ElemId,
    old: Rect,
    new: Rect,
) -> Result<()> {
    let kids: Vec<ElemId> = tx.page(page)?.children(g).to_vec();
    for c in kids {
        let mut e = tx
            .page(page)?
            .element(c)
            .ok_or_else(|| ModelError::not_found("child"))?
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

impl Document {
    /// Runs a closure on a copy of one element as an undoable step.
    pub fn edit_element(
        &mut self,
        page: PageId,
        id: ElemId,
        label: &str,
        f: impl FnOnce(&mut Element) -> Result<()>,
    ) -> Result<ChangeReport> {
        Ok(self
            .transaction(label, None, |tx| tx.edit_element(page, id, f))?
            .1)
    }

    /// Inserts detached elements (fresh identities) as children of `parent`
    /// (top level if `None`) at `index` (front if `None`).
    pub fn insert_elements(
        &mut self,
        page: PageId,
        elems: Vec<Element>,
        parent: Option<ElemId>,
        index: Option<usize>,
    ) -> Result<(Vec<ElemId>, ChangeReport)> {
        self.transaction("Insert", None, |tx| {
            insert_detached(tx, page, elems, parent, index)
        })
    }

    /// Creates a new element from a template (`Basis/Rechteck`) with its
    /// frame's top-left at `at` (parent coordinates).
    pub fn create_element(
        &mut self,
        page: PageId,
        template_key: &str,
        at: Point,
        parent: Option<ElemId>,
    ) -> Result<(ElemId, ChangeReport)> {
        let t = TemplateStore::builtin()
            .get(template_key)
            .ok_or_else(|| ModelError::not_found(format!("template {template_key}")))?;
        let mut e = t.element()?.to_form(Form::Xml)?;
        let f = geometry::frame(&e);
        geometry::translate(&mut e, at.x - f.x, at.y - f.y);
        let (ids, r) = self.transaction("Create", None, |tx| {
            insert_detached(tx, page, vec![e], parent, None)
        })?;
        let id = ids
            .first()
            .copied()
            .ok_or_else(|| ModelError::invalid("nothing inserted"))?;
        Ok((id, r))
    }

    /// Pastes detached elements (from [`crate::clipboard::payload_to_elements`])
    /// with fresh identities. With `at`, the selection's top-left frame
    /// corner is placed there; without, coordinates are kept exactly.
    pub fn paste(
        &mut self,
        page: PageId,
        mut elems: Vec<Element>,
        at: Option<Point>,
        parent: Option<ElemId>,
    ) -> Result<(Vec<ElemId>, ChangeReport)> {
        if let (Some(at), Some(o)) = (at, page::detached_origin(&elems)) {
            for e in &mut elems {
                page::translate_detached(e, at.x - o.x, at.y - o.y);
            }
        }
        self.transaction("Paste", None, |tx| {
            insert_detached(tx, page, elems, parent, None)
        })
    }

    /// Deletes elements (and the children of deleted groups).
    pub fn delete(&mut self, page: PageId, ids: &[ElemId]) -> Result<ChangeReport> {
        Ok(self
            .transaction("Delete", None, |tx| {
                let top = tx.page(page)?.top_level_of(ids);
                for id in top {
                    tx.remove_subtree(page, id)?;
                }
                Ok(())
            })?
            .1)
    }

    /// Moves elements by `(dx, dy)`; consecutive moves of the same selection
    /// coalesce into one undo step.
    pub fn move_by(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        dx: i32,
        dy: i32,
    ) -> Result<ChangeReport> {
        let key = key_of("move", page, ids);
        Ok(self
            .transaction("Move", Some(key), |tx| {
                let top = tx.page(page)?.top_level_of(ids);
                for id in top {
                    tx.edit_element(page, id, |e| {
                        geometry::translate(e, dx, dy);
                        Ok(())
                    })?;
                }
                Ok(())
            })?
            .1)
    }

    /// Sets the frame of an element (parent coordinates). Points are mapped,
    /// the centre follows, group children are scaled.
    pub fn resize(&mut self, page: PageId, id: ElemId, new: Rect) -> Result<ChangeReport> {
        let key = key_of("resize", page, &[id]);
        Ok(self
            .transaction("Resize", Some(key), |tx| {
                let mut e = tx
                    .page(page)?
                    .element(id)
                    .ok_or_else(|| ModelError::not_found("element"))?
                    .clone();
                let old = geometry::frame(&e);
                if e.is_group() {
                    scale_children(tx, page, id, old, new)?;
                }
                geometry::set_frame(&mut e, new);
                tx.set_element(page, id, e)
            })?
            .1)
    }

    /// Scales the selection's elements by `(sx, sy)` around `origin` (page
    /// coordinates).
    pub fn scale(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        sx: f64,
        sy: f64,
        origin: PointF,
    ) -> Result<ChangeReport> {
        Ok(self
            .transaction("Scale", None, |tx| {
                let top = tx.page(page)?.top_level_of(ids);
                for id in top {
                    let p = tx.page(page)?;
                    let e = p
                        .element(id)
                        .ok_or_else(|| ModelError::not_found("element"))?;
                    let off = p.offset_of(id);
                    let f = geometry::frame(e);
                    let ox = origin.x - off.x;
                    let oy = origin.y - off.y;
                    let m = |v: i32, o: f64, s: f64| (o + (f64::from(v) - o) * s).round() as i32;
                    let x0 = m(f.x, ox, sx);
                    let y0 = m(f.y, oy, sy);
                    let x1 = m(f.x + f.w, ox, sx);
                    let y1 = m(f.y + f.h, oy, sy);
                    let nf = Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
                    let mut e = e.clone();
                    if e.is_group() {
                        scale_children(tx, page, id, f, nf)?;
                    }
                    geometry::set_frame(&mut e, nf);
                    tx.set_element(page, id, e)?;
                }
                Ok(())
            })?
            .1)
    }

    /// Sets the static rotation (degrees, clockwise) of elements.
    pub fn rotate(&mut self, page: PageId, ids: &[ElemId], degrees: i64) -> Result<ChangeReport> {
        let key = key_of("rotate", page, ids);
        Ok(self
            .transaction("Rotate", Some(key), |tx| {
                for &id in ids {
                    tx.edit_element(page, id, |e| {
                        if !(e.has_member(ids::CENTER_X) && e.has_member(ids::CENTER_Y)) {
                            let c = geometry::pivot(e);
                            geometry::set_pivot(e, c);
                        }
                        geometry::set_angle(e, degrees);
                        Ok(())
                    })?;
                }
                Ok(())
            })?
            .1)
    }

    /// Sets the rotation centre explicitly (parent coordinates).
    pub fn set_pivot(&mut self, page: PageId, id: ElemId, p: Point) -> Result<ChangeReport> {
        Ok(self
            .transaction("Set centre", None, |tx| {
                tx.edit_element(page, id, |e| {
                    geometry::set_pivot(e, p);
                    Ok(())
                })
            })?
            .1)
    }

    /// Sets a property on every element in `ids` whose type has the member
    /// (or that already stores it). Elements without it are skipped.
    pub fn set_property(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        key: impl Into<PropKey>,
        value: PropValue,
    ) -> Result<ChangeReport> {
        let key: PropKey = key.into();
        let id = key.id();
        let ck = format!("{}:{id}", key_of("prop", page, ids));
        let schema = self.schema_arc();
        Ok(self
            .transaction("Set property", Some(ck), |tx| {
                for &eid in ids {
                    let e = tx
                        .page(page)?
                        .element(eid)
                        .ok_or_else(|| ModelError::not_found("element"))?;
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

    /// Resets a property to its default on the given elements.
    pub fn reset_property(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        key: impl Into<PropKey>,
    ) -> Result<ChangeReport> {
        let id = key.into().id();
        let schema = self.schema_arc();
        Ok(self
            .transaction("Reset property", None, |tx| {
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

    /// Reads a property.
    pub fn property(&self, page: PageId, id: ElemId, key: impl Into<PropKey>) -> Result<PropValue> {
        let e = self
            .page_ref(page)?
            .element(id)
            .ok_or_else(|| ModelError::not_found("element"))?;
        Ok(props::get(self.repo(), e, key))
    }

    /// Changes the z-order of elements within their sibling lists.
    pub fn reorder(&mut self, page: PageId, ids: &[ElemId], how: ZOrder) -> Result<ChangeReport> {
        Ok(self
            .transaction("Reorder", None, |tx| {
                let mut top = tx.page(page)?.top_level_of(ids);
                // move front-most first when moving forward so relative
                // order is kept
                if matches!(how, ZOrder::Front | ZOrder::Forward) {
                    top.reverse();
                }
                let mut placed_front = 0usize;
                let mut placed_back = 0usize;
                for id in top {
                    let p = tx.page(page)?;
                    let (parent, idx) = p
                        .position(id)
                        .ok_or_else(|| ModelError::not_found("element"))?;
                    let len = match parent {
                        Some(g) => p.children(g).len(),
                        None => p.roots().len(),
                    };
                    let target = match how {
                        ZOrder::Front => {
                            placed_front += 1;
                            len - placed_front
                        }
                        ZOrder::Back => {
                            placed_back += 1;
                            placed_back - 1
                        }
                        ZOrder::Forward => (idx + 1).min(len - 1),
                        ZOrder::Backward => idx.saturating_sub(1),
                    };
                    tx.reparent(page, id, parent, target)?;
                }
                Ok(())
            })?
            .1)
    }

    /// Groups elements that share a parent into a new `VisuFbGroup` whose box
    /// is the union of their (rotation-aware) bounds; children become
    /// group-relative.
    pub fn group(&mut self, page: PageId, ids: &[ElemId]) -> Result<(ElemId, ChangeReport)> {
        let shell = TemplateStore::builtin()
            .find("VisuFbGroup", None)
            .ok_or_else(|| ModelError::not_found("group template"))?
            .element()?
            .to_form(Form::Xml)?;
        self.transaction("Group", None, |tx| {
            let p = tx.page(page)?;
            let top = p.top_level_of(ids);
            if top.is_empty() {
                return Err(ModelError::invalid("nothing to group"));
            }
            let parent = p.parent(top[0]);
            if top.iter().any(|&i| p.parent(i) != parent) {
                return Err(ModelError::invalid("elements to group must share a parent"));
            }
            let mut union: Option<geometry::RectF> = None;
            let mut max_index = 0;
            for &i in &top {
                let e = p
                    .element(i)
                    .ok_or_else(|| ModelError::not_found("element"))?;
                let b = geometry::bounds(e, PointF::default());
                union = Some(union.map_or(b, |u| u.union(&b)));
                max_index = max_index.max(p.position(i).map_or(0, |x| x.1));
            }
            let r = union.unwrap_or_default().to_rect();
            let mut g = shell.clone();
            g.take_child_nodes();
            geometry::set_stored_rect(&mut g, r);
            geometry::set_pivot(&mut g, r.center());
            let gid = insert_detached(tx, page, vec![g], parent, Some(max_index + 1))?
                .first()
                .copied()
                .ok_or_else(|| ModelError::invalid("group not inserted"))?;
            for (k, &c) in top.iter().enumerate() {
                tx.edit_element(page, c, |e| {
                    geometry::translate(e, -r.x, -r.y);
                    Ok(())
                })?;
                tx.reparent(page, c, Some(gid), k)?;
            }
            Ok(gid)
        })
    }

    /// Dissolves a group: children move to the group's parent at the
    /// group's z-position with coordinates converted back.
    pub fn ungroup(&mut self, page: PageId, group: ElemId) -> Result<(Vec<ElemId>, ChangeReport)> {
        self.transaction("Ungroup", None, |tx| {
            let p = tx.page(page)?;
            let g = p
                .element(group)
                .ok_or_else(|| ModelError::not_found("group"))?;
            if !g.is_group() {
                return Err(ModelError::invalid("not a group"));
            }
            let gf = geometry::frame(g);
            let (parent, idx) = p
                .position(group)
                .ok_or_else(|| ModelError::not_found("group"))?;
            let kids = p.children(group).to_vec();
            for (k, &c) in kids.iter().enumerate() {
                tx.edit_element(page, c, |e| {
                    geometry::translate(e, gf.x, gf.y);
                    Ok(())
                })?;
                tx.reparent(page, c, parent, idx + 1 + k)?;
            }
            tx.remove_subtree(page, group)?;
            Ok(kids)
        })
    }

    /// Duplicates elements (with children), offset by `(dx, dy)`, each
    /// placed directly above its original. Static text ids are cleared.
    pub fn duplicate(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        dx: i32,
        dy: i32,
    ) -> Result<(Vec<ElemId>, ChangeReport)> {
        self.transaction("Duplicate", None, |tx| {
            let top = tx.page(page)?.top_level_of(ids);
            let mut out = Vec::new();
            for id in top {
                let p = tx.page(page)?;
                let mut e = p.extract(id)?;
                let (parent, idx) = p
                    .position(id)
                    .ok_or_else(|| ModelError::not_found("element"))?;
                clear_text_ids_rec(&mut e);
                geometry::translate(&mut e, dx, dy);
                out.extend(insert_detached(tx, page, vec![e], parent, Some(idx + 1))?);
            }
            Ok(out)
        })
    }

    /// Renames an element (`VisualElementIdentifier`); names are unique per
    /// page.
    pub fn rename_element(&mut self, page: PageId, id: ElemId, name: &str) -> Result<ChangeReport> {
        let name = name.trim().to_string();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(ModelError::illegal(
                "element name",
                "must be an IEC identifier",
            ));
        }
        Ok(self
            .transaction("Rename", None, |tx| {
                let p = tx.page(page)?;
                if p.all_ids()
                    .iter()
                    .any(|&o| o != id && p.element(o).is_some_and(|e| e.identifier() == name))
                {
                    return Err(ModelError::illegal(
                        "element name",
                        "already used on this page",
                    ));
                }
                tx.edit_element(page, id, |e| {
                    e.set_identifier(&name);
                    Ok(())
                })
            })?
            .1)
    }

    /// Sets the editor-only metadata of an element (lock, hide, note).
    pub fn set_editor_meta(
        &mut self,
        page: PageId,
        id: ElemId,
        meta: EditorMeta,
    ) -> Result<ChangeReport> {
        Ok(self
            .transaction("Element settings", None, |tx| {
                tx.edit_element(page, id, |e| {
                    e.editor = meta;
                    Ok(())
                })
            })?
            .1)
    }

    /// Replaces the input actions of an element.
    pub fn set_input_actions(
        &mut self,
        page: PageId,
        id: ElemId,
        events: &[EventActions],
    ) -> Result<ChangeReport> {
        let schema = self.schema_arc();
        Ok(self
            .transaction("Input configuration", None, |tx| {
                tx.edit_element(page, id, |e| {
                    actions::set_input_actions(e, events)?;
                    props::apply_invariants(&schema.repository, e, &[]);
                    Ok(())
                })
            })?
            .1)
    }

    /// Sets (or with an empty variable removes) a Tap/Toggle complex input.
    pub fn set_complex_input(
        &mut self,
        page: PageId,
        id: ElemId,
        name: &str,
        variable: &str,
    ) -> Result<ChangeReport> {
        let schema = self.schema_arc();
        let description = schema
            .repository
            .complex_input(name)
            .and_then(|c| c.description.clone())
            .unwrap_or_default();
        Ok(self
            .transaction("Input configuration", None, |tx| {
                tx.edit_element(page, id, |e| {
                    actions::set_complex_input_variable(e, name, variable, &description);
                    props::apply_invariants(&schema.repository, e, &[]);
                    Ok(())
                })
            })?
            .1)
    }

    /// Applies `rewrite` to every expression-typed member, input-action
    /// field and complex-input variable of the selection (including the
    /// children of selected groups). `rewrite` returns `None` to keep an
    /// expression.
    pub fn replace_expressions(
        &mut self,
        page: PageId,
        ids: &[ElemId],
        rewrite: &dyn Fn(&str) -> Option<String>,
    ) -> Result<ChangeReport> {
        let schema = self.schema_arc();
        Ok(self
            .transaction("Replace expressions", None, |tx| {
                let p = tx.page(page)?;
                let mut all = Vec::new();
                for id in p.top_level_of(ids) {
                    all.extend(p.subtree_ids(id));
                }
                for id in all {
                    tx.edit_element(page, id, |e| {
                        let mut changed =
                            props::rewrite_expressions(&schema.repository, e, rewrite);
                        // frame/tab parameters: expression members named by
                        // the reference's type nodes
                        for r in crate::access::frame_references(e) {
                            for prm in r.parameters {
                                if let Some(cur) = prm.value
                                    && !props::expression_is_empty(&cur)
                                    && let Some(new) = rewrite(&cur)
                                    && new != cur
                                    && e.set_member_str(prm.id, &new)
                                {
                                    changed.push(prm.id);
                                }
                            }
                        }
                        let a = actions::rewrite_expressions(e, rewrite)?;
                        if !changed.is_empty() || a {
                            props::apply_invariants(&schema.repository, e, &changed);
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            })?
            .1)
    }

    // ------------------------------------------------------------ pages

    /// Adds a new, empty page from the page-level template.
    pub fn add_page(&mut self, name: &str, size: (i32, i32)) -> Result<(PageId, ChangeReport)> {
        let tpl = TemplateStore::builtin().page_template()?;
        let mut entry = tpl.root;
        entry.clear_layout();
        let old = entry
            .at("MetaObject/Guid")
            .and_then(Node::as_guid)
            .ok_or_else(|| ModelError::invalid("page template without guid"))?;
        let g = self.guids.next_guid();
        tree::replace_guid(&mut entry, old, g);
        let id = PageId(self.alloc_id());
        let mut next = self.next_id;
        let mut page = Page::from_entry(entry, id, &mut next)?;
        self.next_id = next;
        page.set_name_raw(name);
        page.set_size_raw(size.0, size.1);
        let index = self.pages.len();
        let r = self
            .transaction("Add page", None, |tx| {
                tx.apply(crate::document::Edit::InsertPage {
                    index,
                    page: Box::new(page),
                })
            })?
            .1;
        Ok((id, r))
    }

    /// Removes a page.
    pub fn remove_page(&mut self, page: PageId) -> Result<ChangeReport> {
        Ok(self
            .transaction("Remove page", None, |tx| {
                tx.page(page)?;
                tx.apply(crate::document::Edit::RemovePage { page })
            })?
            .1)
    }

    fn edit_page(
        &mut self,
        page: PageId,
        label: &str,
        f: impl FnOnce(&mut Page) -> Result<()>,
    ) -> Result<ChangeReport> {
        Ok(self
            .transaction(label, None, |tx| {
                let p = tx.page(page)?;
                // work on a light copy: entry + meta only
                let mut tmp = Page {
                    id: p.id,
                    entry: p.entry.clone(),
                    slots: Default::default(),
                    roots: Vec::new(),
                    editor: p.editor.clone(),
                    source_path: None,
                };
                f(&mut tmp)?;
                tx.set_page_entry(page, tmp.entry, tmp.editor)
            })?
            .1)
    }

    /// Renames a page (object name).
    pub fn rename_page(&mut self, page: PageId, name: &str) -> Result<ChangeReport> {
        if name.trim().is_empty() {
            return Err(ModelError::illegal("page name", "empty"));
        }
        if self.pages.iter().any(|p| p.id != page && p.name() == name) {
            return Err(ModelError::illegal("page name", "already used"));
        }
        self.edit_page(page, "Rename page", |p| {
            p.set_name_raw(name);
            Ok(())
        })
    }

    /// Sets the page size.
    pub fn resize_page(&mut self, page: PageId, w: i32, h: i32) -> Result<ChangeReport> {
        self.edit_page(page, "Page size", |p| {
            p.set_size_raw(w, h);
            Ok(())
        })
    }

    /// Sets the interface declaration text.
    pub fn set_page_interface(&mut self, page: PageId, text: &str) -> Result<ChangeReport> {
        self.edit_page(page, "Interface", |p| {
            p.set_interface_raw(text);
            Ok(())
        })
    }

    /// Sets the usage type.
    pub fn set_page_usage(&mut self, page: PageId, usage: UsageType) -> Result<ChangeReport> {
        self.edit_page(page, "Usage type", |p| {
            p.set_usage_type_raw(usage);
            Ok(())
        })
    }

    /// Sets the background.
    pub fn set_page_background(&mut self, page: PageId, bg: &Background) -> Result<ChangeReport> {
        self.edit_page(page, "Background", |p| {
            p.set_background_raw(bg);
            Ok(())
        })
    }

    /// Sets the editor-only page metadata (guides, note).
    pub fn set_page_meta(&mut self, page: PageId, meta: PageMeta) -> Result<ChangeReport> {
        self.edit_page(page, "Page settings", |p| {
            p.editor = meta;
            Ok(())
        })
    }
}

/// `true` if the element's type declares member `id` (or the element
/// stores it).
pub fn element_has_property(repo: &visusys_schema::Repository, e: &Element, id: u32) -> bool {
    if e.has_member(id) {
        return true;
    }
    if props::addresses_points(e, id) {
        return true;
    }
    repo.element(e.type_name())
        .is_some_and(|t| t.member_by_id(id).is_some() || t.template_member_by_id(id).is_some())
}
