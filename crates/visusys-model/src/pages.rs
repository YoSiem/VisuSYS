//! Page reorder and page duplication (undoable, with [`Tx`] equivalents).

use crate::document::{ChangeReport, Document, Edit, Tx};
use crate::error::{ModelError, Result};
use crate::native;
use crate::page::{Page, PageId};
use crate::tree::{self, GuidGen};

/// `<name>_1`, `<name>_2`, … — the first name not used by `taken`.
pub fn unique_page_name(name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    // continue an existing numeric suffix (`Main_1` → `Main_2`)
    let base = match name.rsplit_once('_') {
        Some((b, n)) if !b.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => {
            b
        }
        _ => name,
    };
    (1..)
        .map(|k| format!("{base}_{k}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{base}_copy"))
}

/// A copy of `src` as a new page: fresh object GUID (replaced wherever the
/// page refers to itself, owner GUIDs included), fresh element GUIDs
/// (references inside the page remapped), fresh generated-code GUIDs, new
/// name, static text ids cleared, element ids and names kept (they are
/// unique per page), editor metadata copied. Frame references are copied
/// unchanged.
pub(crate) fn copy_page(
    src: &Page,
    id: PageId,
    name: &str,
    next_id: &mut u64,
    guids: &mut GuidGen,
) -> Result<Page> {
    let mut entry = src.to_entry();
    let old = src.guid();
    let new = guids.next_guid();
    if !old.is_nil() {
        tree::replace_guid(&mut entry, old, new);
    }
    native::renew_element_guids(&mut entry, guids);
    native::renew_generated_guids(&mut entry, guids);
    let mut page = Page::from_entry(entry, id, next_id)?;
    page.set_name_raw(name);
    page.editor = src.editor.clone();
    for (a, b) in src.all_ids().into_iter().zip(page.all_ids()) {
        if let (Some(ea), Some(eb)) = (src.element(a), page.element_mut(b)) {
            eb.editor = ea.editor.clone();
            eb.clear_text_id();
        }
    }
    Ok(page)
}

impl Tx<'_> {
    /// Moves a page to `index` in the page list.
    pub fn move_page(&mut self, page: PageId, index: usize) -> Result<()> {
        let cur = self
            .doc
            .pages()
            .iter()
            .position(|p| p.id() == page)
            .ok_or_else(|| ModelError::not_found(format!("page {page:?}")))?;
        let index = index.min(self.doc.pages().len().saturating_sub(1));
        if cur == index {
            return Ok(());
        }
        self.apply(Edit::MovePage { page, index })
    }

    /// Duplicates a page (see `copy_page`); the copy is placed after the
    /// original. Returns the new page id.
    pub fn duplicate_page(&mut self, page: PageId) -> Result<PageId> {
        let src = self.page(page)?.clone();
        let index = self
            .doc
            .pages()
            .iter()
            .position(|p| p.id() == page)
            .unwrap_or(0);
        let name = unique_page_name(src.name(), &|n| self.doc.page_by_name(n).is_some());
        let id = PageId(self.doc.alloc_id());
        let mut next = self.doc.next_id;
        let mut guids = std::mem::replace(&mut self.doc.guids, GuidGen::seeded(0));
        let copy = copy_page(&src, id, &name, &mut next, &mut guids);
        self.doc.guids = guids;
        self.doc.next_id = next;
        self.apply(Edit::InsertPage {
            index: index + 1,
            page: Box::new(copy?),
        })?;
        Ok(id)
    }
}

impl Document {
    /// Moves a page to `index` (undoable).
    pub fn move_page(&mut self, page: PageId, index: usize) -> Result<ChangeReport> {
        Ok(self
            .transaction("Move page", None, |tx| tx.move_page(page, index))?
            .1)
    }

    /// Duplicates a page as one undo step; returns the new page id.
    pub fn duplicate_page(&mut self, page: PageId) -> Result<(PageId, ChangeReport)> {
        self.transaction("Duplicate page", None, |tx| tx.duplicate_page(page))
    }
}
