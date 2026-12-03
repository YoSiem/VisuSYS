//! Batch primitives: the structural operations of [`crate::ops`] as
//! methods of a running transaction ([`Tx`]), so that a caller (the
//! `visusys-edit` command plans) can combine any number of them into **one
//! undo step** with [`Document::transaction`].
//!
//! Every method keeps the same invariants as its `Document` counterpart
//! (fresh identities on insert, centre written, counters raised, group
//! children scaled on resize).

use visusys_archive::Node;

use crate::document::{Edit, Tx};
use crate::element::Element;
use crate::error::{ModelError, Result};
use crate::geometry::{self, Rect};
use crate::ops;
use crate::page::{ElemId, Page, PageId, PageMeta, UsageType};
use crate::templates::TemplateStore;
use crate::tree;

impl Tx<'_> {
    /// Inserts detached elements (fresh identities) as children of `parent`
    /// (top level if `None`) at `index` (front if `None`); returns the new
    /// top-level ids. Same as [`crate::Document::insert_elements`].
    pub fn insert_elements(
        &mut self,
        page: PageId,
        elems: Vec<Element>,
        parent: Option<ElemId>,
        index: Option<usize>,
    ) -> Result<Vec<ElemId>> {
        ops::insert_detached(self, page, elems, parent, index)
    }

    /// Deletes elements (and the children of deleted groups).
    pub fn delete_elements(&mut self, page: PageId, ids: &[ElemId]) -> Result<()> {
        let top = self.page(page)?.top_level_of(ids);
        for id in top {
            self.remove_subtree(page, id)?;
        }
        Ok(())
    }

    /// Moves an element to position `index` of the sibling list of `parent`
    /// (z-order change or re-parenting; coordinates are not converted).
    pub fn move_in_tree(
        &mut self,
        page: PageId,
        id: ElemId,
        parent: Option<ElemId>,
        index: usize,
    ) -> Result<()> {
        if let Some(g) = parent
            && !self.page(page)?.element(g).is_some_and(Element::is_group)
        {
            return Err(ModelError::invalid("parent is not a group"));
        }
        self.reparent(page, id, parent, index)
    }

    /// Sets the frame of an element (parent coordinates): points are mapped,
    /// the centre follows, group children are scaled. Same as
    /// [`crate::Document::resize`].
    pub fn set_frame(&mut self, page: PageId, id: ElemId, new: Rect) -> Result<()> {
        let mut e = self
            .page(page)?
            .element(id)
            .ok_or_else(|| ModelError::not_found("element"))?
            .clone();
        let old = geometry::frame(&e);
        if old == new {
            return Ok(());
        }
        if e.is_group() {
            ops::scale_children(self, page, id, old, new)?;
        }
        geometry::set_frame(&mut e, new);
        self.set_element(page, id, e)
    }

    /// Adds a new, empty page from the page-level template (name must be
    /// unique); returns its id. Same as [`crate::Document::add_page`].
    pub fn add_page(&mut self, name: &str, size: (i32, i32)) -> Result<PageId> {
        if name.trim().is_empty() {
            return Err(ModelError::illegal("page name", "empty"));
        }
        if self.doc.pages.iter().any(|p| p.name() == name) {
            return Err(ModelError::illegal("page name", "already used"));
        }
        let tpl = TemplateStore::builtin().page_template()?;
        let mut entry = tpl.root;
        entry.clear_layout();
        let old = entry
            .at("MetaObject/Guid")
            .and_then(Node::as_guid)
            .ok_or_else(|| ModelError::invalid("page template without guid"))?;
        let g = self.doc.guids.next_guid();
        tree::replace_guid(&mut entry, old, g);
        let id = PageId(self.doc.alloc_id());
        let mut next = self.doc.next_id;
        let mut page = Page::from_entry(entry, id, &mut next)?;
        self.doc.next_id = next;
        page.set_name_raw(name);
        page.set_size_raw(size.0, size.1);
        let index = self.doc.pages.len();
        self.apply(Edit::InsertPage {
            index,
            page: Box::new(page),
        })?;
        Ok(id)
    }

    fn edit_page_entry(&mut self, page: PageId, f: impl FnOnce(&mut Page)) -> Result<()> {
        let p = self.page(page)?;
        let mut tmp = Page {
            id: p.id,
            entry: p.entry.clone(),
            slots: Default::default(),
            roots: Vec::new(),
            editor: p.editor.clone(),
            source_path: None,
        };
        f(&mut tmp);
        self.set_page_entry(page, tmp.entry, tmp.editor)
    }

    /// Sets the interface declaration text of a page.
    pub fn set_page_interface(&mut self, page: PageId, text: &str) -> Result<()> {
        self.edit_page_entry(page, |p| {
            p.set_interface_raw(text);
        })
    }

    /// Sets the usage type of a page.
    pub fn set_page_usage(&mut self, page: PageId, usage: UsageType) -> Result<()> {
        self.edit_page_entry(page, |p| {
            p.set_usage_type_raw(usage);
        })
    }

    /// Sets the size of a page.
    pub fn set_page_size(&mut self, page: PageId, w: i32, h: i32) -> Result<()> {
        self.edit_page_entry(page, |p| {
            p.set_size_raw(w, h);
        })
    }

    /// Sets the editor-only page metadata (guides, note).
    pub fn set_page_meta(&mut self, page: PageId, meta: PageMeta) -> Result<()> {
        self.edit_page_entry(page, |p| p.editor = meta)
    }
}

impl Element {
    /// Replaces the detached children (the `Elements` list) of a group
    /// element; the children are converted to this element's form. Used to
    /// build groups outside a page (generators); inside a page the children
    /// live in the page tree instead.
    pub fn set_children(&mut self, kids: Vec<Element>) -> Result<()> {
        let form = self.form();
        let nodes = kids
            .into_iter()
            .map(|k| k.to_form(form).map(Element::into_node))
            .collect::<Result<Vec<_>>>()?;
        self.set_child_nodes(nodes);
        Ok(())
    }
}
