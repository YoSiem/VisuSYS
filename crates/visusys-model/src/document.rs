//! [`Document`]: pages, project settings, the native source document and
//! the undo history. Every mutation goes through a transaction of
//! reversible primitive `Edit`s; each committed transaction bumps the
//! revision counter and reports its dirty region.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use visusys_archive::Node;
use visusys_archive::xml::XmlDocument;
use visusys_schema::{Repository, Schema};

use crate::element::Element;
use crate::error::{ModelError, Result};
use crate::geometry::RectF;
use crate::page::{ElemId, Page, PageId, PageMeta, Subtree};
use crate::tree::{GuidGen, NodePath};

/// Project-level settings and editor metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    /// Selected visualization style (`Flat style` or the full reference
    /// `Flat style, 4.10.0.0 (CODESYS)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// UI language of the Properties panel (`en`, `de`, …).
    #[serde(default = "default_lang")]
    pub ui_language: String,
    /// Where symbols were last loaded from (path or project name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols_source: Option<String>,
    /// Image pools referenced by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_pools: Vec<String>,
    /// Text lists referenced by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub text_lists: Vec<String>,
    /// Unknown keys from newer project files (preserved).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_lang() -> String {
    "en".to_string()
}

impl Default for ProjectSettings {
    fn default() -> Self {
        ProjectSettings {
            style: None,
            ui_language: default_lang(),
            symbols_source: None,
            image_pools: Vec::new(),
            text_lists: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }
}

/// The native XML file a document was opened from, kept to write it back
/// with only the edited objects changed.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSource {
    /// The parsed file (all objects).
    pub doc: XmlDocument,
    /// Paths of the visualization entries found in the file, in file order.
    pub(crate) page_paths: Vec<NodePath>,
}

/// A primitive reversible edit.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    SetElement {
        page: PageId,
        id: ElemId,
        elem: Box<Element>,
    },
    InsertSubtree {
        page: PageId,
        parent: Option<ElemId>,
        index: usize,
        tree: Box<Subtree>,
    },
    RemoveSubtree {
        page: PageId,
        id: ElemId,
    },
    Reparent {
        page: PageId,
        id: ElemId,
        parent: Option<ElemId>,
        index: usize,
    },
    SetPageEntry {
        page: PageId,
        entry: Box<Node>,
        meta: Box<PageMeta>,
    },
    InsertPage {
        index: usize,
        page: Box<Page>,
    },
    RemovePage {
        page: PageId,
    },
    MovePage {
        page: PageId,
        index: usize,
    },
}

/// A region the renderer has to repaint after a change.
#[derive(Clone, Debug, PartialEq)]
pub struct Dirty {
    /// Page.
    pub page: PageId,
    /// Element concerned (`None` for page-level changes).
    pub element: Option<ElemId>,
    /// Page bounds before the change (`None` if the element did not exist).
    pub old: Option<RectF>,
    /// Page bounds after the change (`None` if the element was removed).
    pub new: Option<RectF>,
}

/// What a committed transaction (or undo/redo step) changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangeReport {
    /// Document revision after the change.
    pub revision: u64,
    /// Transaction label.
    pub label: String,
    /// Dirty regions (one per primitive edit).
    pub dirty: Vec<Dirty>,
    /// `true` if pages were added, removed or page-level data changed.
    pub pages_changed: bool,
    /// `true` if the element tree structure changed (insert, remove,
    /// reorder, regroup).
    pub structure_changed: bool,
}

impl ChangeReport {
    /// `true` if nothing changed.
    pub fn is_empty(&self) -> bool {
        self.dirty.is_empty()
    }

    /// Union of all dirty bounds per page.
    pub fn dirty_bounds(&self, page: PageId) -> Option<RectF> {
        crate::geometry::union_all(
            self.dirty
                .iter()
                .filter(|d| d.page == page)
                .flat_map(|d| [d.old, d.new])
                .flatten(),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
struct HistoryEntry {
    label: String,
    key: Option<String>,
    /// Edits to apply (in order) to perform this step.
    edits: Vec<Edit>,
}

/// Bounded undo/redo history.
#[derive(Clone, Debug, PartialEq)]
struct History {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    limit: usize,
}

/// The document.
#[derive(Clone, Debug)]
pub struct Document {
    schema: Arc<Schema>,
    pub(crate) pages: Vec<Page>,
    /// Project settings and editor metadata.
    pub settings: ProjectSettings,
    pub(crate) native: Option<NativeSource>,
    /// Unknown top-level keys of the project file (preserved).
    pub(crate) project_extra: serde_json::Map<String, serde_json::Value>,
    pub(crate) next_id: u64,
    pub(crate) guids: GuidGen,
    revision: u64,
    history: History,
}

impl PartialEq for Document {
    /// Compares the content (pages with their element trees and ids,
    /// settings), not history or revision.
    fn eq(&self, o: &Self) -> bool {
        self.pages == o.pages && self.settings == o.settings
    }
}

/// A running transaction (see [`Document::transaction`]).
pub struct Tx<'a> {
    pub(crate) doc: &'a mut Document,
    inverse: Vec<Edit>,
    report: ChangeReport,
}

impl Document {
    /// An empty document with a schema.
    pub fn new(schema: Arc<Schema>) -> Document {
        Document {
            schema,
            pages: Vec::new(),
            settings: ProjectSettings::default(),
            native: None,
            project_extra: serde_json::Map::new(),
            next_id: 1,
            guids: GuidGen::random(),
            revision: 0,
            history: History {
                undo: Vec::new(),
                redo: Vec::new(),
                limit: 500,
            },
        }
    }

    /// The active schema.
    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    /// Shared handle of the schema.
    pub fn schema_arc(&self) -> Arc<Schema> {
        self.schema.clone()
    }

    /// The element repository of the schema.
    pub fn repo(&self) -> &Repository {
        &self.schema.repository
    }

    /// Replaces the GUID generator (seed it for reproducible output).
    pub fn set_guid_generator(&mut self, g: GuidGen) {
        self.guids = g;
    }

    /// Revision counter (bumped by every committed change, undo and redo).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Pages in order.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// Page by id.
    pub fn page(&self, id: PageId) -> Option<&Page> {
        self.pages.iter().find(|p| p.id == id)
    }

    /// Page by object name.
    pub fn page_by_name(&self, name: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.name() == name)
    }

    pub(crate) fn page_mut(&mut self, id: PageId) -> Result<&mut Page> {
        self.pages
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ModelError::not_found(format!("page {id:?}")))
    }

    pub(crate) fn page_ref(&self, id: PageId) -> Result<&Page> {
        self.page(id)
            .ok_or_else(|| ModelError::not_found(format!("page {id:?}")))
    }

    /// The native source file, if the document was opened from one.
    pub fn native_source(&self) -> Option<&NativeSource> {
        self.native.as_ref()
    }

    pub(crate) fn alloc_id(&mut self) -> u64 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    /// Adds a page without history (loaders).
    pub(crate) fn push_page_raw(&mut self, page: Page) {
        self.pages.push(page);
    }

    // ------------------------------------------------------------ history

    /// Sets the maximum number of undo steps (default 500).
    pub fn set_history_limit(&mut self, n: usize) {
        self.history.limit = n.max(1);
        self.trim_history();
    }

    fn trim_history(&mut self) {
        let lim = self.history.limit;
        if self.history.undo.len() > lim {
            let n = self.history.undo.len() - lim;
            self.history.undo.drain(..n);
        }
    }

    /// `true` if there is something to undo.
    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    /// `true` if there is something to redo.
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// Label of the next undo step.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo.last().map(|e| e.label.as_str())
    }

    /// Label of the next redo step.
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo.last().map(|e| e.label.as_str())
    }

    /// Clears undo and redo.
    pub fn clear_history(&mut self) {
        self.history.undo.clear();
        self.history.redo.clear();
    }

    /// Runs `f` as one transaction labelled `label`. Consecutive
    /// transactions with the same `Some(coalesce)` key merge into one undo
    /// step. On error everything `f` did is rolled back. A transaction
    /// without edits leaves revision and history untouched.
    pub fn transaction<R>(
        &mut self,
        label: &str,
        coalesce: Option<String>,
        f: impl FnOnce(&mut Tx<'_>) -> Result<R>,
    ) -> Result<(R, ChangeReport)> {
        let mut tx = Tx {
            doc: self,
            inverse: Vec::new(),
            report: ChangeReport {
                label: label.to_string(),
                ..ChangeReport::default()
            },
        };
        let r = match f(&mut tx) {
            Ok(r) => r,
            Err(e) => {
                tx.rollback();
                return Err(e);
            }
        };
        let Tx {
            inverse,
            mut report,
            ..
        } = tx;
        if inverse.is_empty() {
            report.revision = self.revision;
            return Ok((r, report));
        }
        self.revision += 1;
        report.revision = self.revision;
        let mut undo_edits = inverse;
        undo_edits.reverse();
        self.history.redo.clear();
        let merge = coalesce.is_some()
            && self
                .history
                .undo
                .last()
                .is_some_and(|t| t.key == coalesce && t.label == label);
        if merge {
            if let Some(top) = self.history.undo.last_mut() {
                undo_edits.append(&mut top.edits);
                top.edits = undo_edits;
            }
        } else {
            self.history.undo.push(HistoryEntry {
                label: label.to_string(),
                key: coalesce,
                edits: undo_edits,
            });
            self.trim_history();
        }
        Ok((r, report))
    }

    fn replay(&mut self, edits: Vec<Edit>, label: &str) -> Result<(Vec<Edit>, ChangeReport)> {
        let mut tx = Tx {
            doc: self,
            inverse: Vec::new(),
            report: ChangeReport {
                label: label.to_string(),
                ..ChangeReport::default()
            },
        };
        for e in edits {
            if let Err(err) = tx.apply(e) {
                tx.rollback();
                return Err(err);
            }
        }
        let Tx {
            mut inverse,
            report,
            ..
        } = tx;
        inverse.reverse();
        Ok((inverse, report))
    }

    /// Undoes the last step.
    pub fn undo(&mut self) -> Result<Option<ChangeReport>> {
        let Some(entry) = self.history.undo.pop() else {
            return Ok(None);
        };
        let label = entry.label.clone();
        match self.replay(entry.edits.clone(), &label) {
            Ok((inv, mut report)) => {
                self.revision += 1;
                report.revision = self.revision;
                self.history.redo.push(HistoryEntry {
                    label,
                    key: None,
                    edits: inv,
                });
                Ok(Some(report))
            }
            Err(e) => {
                self.history.undo.push(entry);
                Err(e)
            }
        }
    }

    /// Redoes the last undone step.
    pub fn redo(&mut self) -> Result<Option<ChangeReport>> {
        let Some(entry) = self.history.redo.pop() else {
            return Ok(None);
        };
        let label = entry.label.clone();
        match self.replay(entry.edits.clone(), &label) {
            Ok((inv, mut report)) => {
                self.revision += 1;
                report.revision = self.revision;
                self.history.undo.push(HistoryEntry {
                    label,
                    key: None,
                    edits: inv,
                });
                Ok(Some(report))
            }
            Err(e) => {
                self.history.redo.push(entry);
                Err(e)
            }
        }
    }
}

impl Tx<'_> {
    /// The document (read access inside a transaction).
    pub fn doc(&self) -> &Document {
        self.doc
    }

    /// Page by id.
    pub fn page(&self, id: PageId) -> Result<&Page> {
        self.doc.page_ref(id)
    }

    fn rollback(&mut self) {
        while let Some(e) = self.inverse.pop() {
            // inverses of applied edits always apply
            let _ = apply_edit(self.doc, e);
        }
    }

    pub(crate) fn apply(&mut self, e: Edit) -> Result<()> {
        let (page, element) = match &e {
            Edit::SetElement { page, id, .. } | Edit::Reparent { page, id, .. } => {
                (Some(*page), Some(*id))
            }
            Edit::InsertSubtree { page, tree, .. } => (Some(*page), Some(tree.id)),
            Edit::RemoveSubtree { page, id } => (Some(*page), Some(*id)),
            Edit::SetPageEntry { page, .. }
            | Edit::RemovePage { page }
            | Edit::MovePage { page, .. } => (Some(*page), None),
            Edit::InsertPage { page, .. } => (Some(page.id), None),
        };
        let structural = matches!(
            e,
            Edit::InsertSubtree { .. } | Edit::RemoveSubtree { .. } | Edit::Reparent { .. }
        );
        let page_level = matches!(
            e,
            Edit::SetPageEntry { .. }
                | Edit::InsertPage { .. }
                | Edit::RemovePage { .. }
                | Edit::MovePage { .. }
        );
        let bounds = |d: &Document| -> Option<RectF> {
            let p = d.page(page?)?;
            p.absolute_bounds(element?)
        };
        let old = bounds(self.doc);
        let inv = apply_edit(self.doc, e)?;
        let new = bounds(self.doc);
        self.inverse.push(inv);
        self.report.structure_changed |= structural;
        self.report.pages_changed |= page_level;
        if let Some(page) = page {
            self.report.dirty.push(Dirty {
                page,
                element,
                old,
                new,
            });
        }
        Ok(())
    }

    /// Replaces an element (only if it differs).
    pub fn set_element(&mut self, page: PageId, id: ElemId, elem: Element) -> Result<()> {
        let cur = self
            .page(page)?
            .element(id)
            .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
        if *cur == elem {
            return Ok(());
        }
        self.apply(Edit::SetElement {
            page,
            id,
            elem: Box::new(elem),
        })
    }

    /// Edits an element through a closure on a copy.
    pub fn edit_element(
        &mut self,
        page: PageId,
        id: ElemId,
        f: impl FnOnce(&mut Element) -> Result<()>,
    ) -> Result<()> {
        let mut e = self
            .page(page)?
            .element(id)
            .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?
            .clone();
        f(&mut e)?;
        self.set_element(page, id, e)
    }

    pub(crate) fn set_page_entry(
        &mut self,
        page: PageId,
        entry: Node,
        meta: PageMeta,
    ) -> Result<()> {
        let p = self.page(page)?;
        if p.entry == entry && p.editor == meta {
            return Ok(());
        }
        self.apply(Edit::SetPageEntry {
            page,
            entry: Box::new(entry),
            meta: Box::new(meta),
        })
    }

    pub(crate) fn insert_subtree(
        &mut self,
        page: PageId,
        parent: Option<ElemId>,
        index: usize,
        tree: Subtree,
    ) -> Result<ElemId> {
        let id = tree.id;
        self.apply(Edit::InsertSubtree {
            page,
            parent,
            index,
            tree: Box::new(tree),
        })?;
        Ok(id)
    }

    pub(crate) fn remove_subtree(&mut self, page: PageId, id: ElemId) -> Result<()> {
        self.apply(Edit::RemoveSubtree { page, id })
    }

    pub(crate) fn reparent(
        &mut self,
        page: PageId,
        id: ElemId,
        parent: Option<ElemId>,
        index: usize,
    ) -> Result<()> {
        let cur = self.page(page)?.position(id);
        if cur == Some((parent, index)) {
            return Ok(());
        }
        self.apply(Edit::Reparent {
            page,
            id,
            parent,
            index,
        })
    }
}

/// Applies an edit, returning its inverse.
fn apply_edit(doc: &mut Document, e: Edit) -> Result<Edit> {
    Ok(match e {
        Edit::SetElement { page, id, elem } => {
            let p = doc.page_mut(page)?;
            let slot = p
                .element_mut(id)
                .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
            let old = std::mem::replace(slot, *elem);
            Edit::SetElement {
                page,
                id,
                elem: Box::new(old),
            }
        }
        Edit::InsertSubtree {
            page,
            parent,
            index,
            tree,
        } => {
            let p = doc.page_mut(page)?;
            let id = p.put_subtree(*tree, parent, index)?;
            Edit::RemoveSubtree { page, id }
        }
        Edit::RemoveSubtree { page, id } => {
            let p = doc.page_mut(page)?;
            let (parent, index, tree) = p.take_subtree(id)?;
            Edit::InsertSubtree {
                page,
                parent,
                index,
                tree: Box::new(tree),
            }
        }
        Edit::Reparent {
            page,
            id,
            parent,
            index,
        } => {
            let p = doc.page_mut(page)?;
            let (op, oi) = p
                .position(id)
                .ok_or_else(|| ModelError::not_found(format!("element {id:?}")))?;
            p.reparent(id, parent, index)?;
            Edit::Reparent {
                page,
                id,
                parent: op,
                index: oi,
            }
        }
        Edit::SetPageEntry { page, entry, meta } => {
            let p = doc.page_mut(page)?;
            let old_entry = std::mem::replace(&mut p.entry, *entry);
            let old_meta = std::mem::replace(&mut p.editor, *meta);
            Edit::SetPageEntry {
                page,
                entry: Box::new(old_entry),
                meta: Box::new(old_meta),
            }
        }
        Edit::InsertPage { index, page } => {
            if doc.page(page.id).is_some() {
                return Err(ModelError::invalid("duplicate page id"));
            }
            let id = page.id;
            let index = index.min(doc.pages.len());
            doc.pages.insert(index, *page);
            Edit::RemovePage { page: id }
        }
        Edit::MovePage { page, index } => {
            let from = doc
                .pages
                .iter()
                .position(|p| p.id == page)
                .ok_or_else(|| ModelError::not_found(format!("page {page:?}")))?;
            let p = doc.pages.remove(from);
            let index = index.min(doc.pages.len());
            doc.pages.insert(index, p);
            Edit::MovePage { page, index: from }
        }
        Edit::RemovePage { page } => {
            let index = doc
                .pages
                .iter()
                .position(|p| p.id == page)
                .ok_or_else(|| ModelError::not_found(format!("page {page:?}")))?;
            let p = doc.pages.remove(index);
            Edit::InsertPage {
                index,
                page: Box::new(p),
            }
        }
    })
}
