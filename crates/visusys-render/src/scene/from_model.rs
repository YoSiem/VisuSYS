//! Scenes from `visusys-model` pages.
//!
//! The model keeps every element as its lossless archive tree (the source of
//! truth) with group children in separate slots. The builder reads each
//! element tree directly (the same code path as for export files) and walks
//! the model's slot tree for children, so every [`DrawItem`] carries the
//! model's `ElemId` in [`DrawItem::source_id`].

use visusys_model::{ElemId, Page};

use super::{DrawItem, ElementKey, Scene, SceneBuilder};
use crate::geom::Affine;

impl SceneBuilder {
    /// Builds the scene of a model page.
    pub fn build_model_page(&self, page: &Page, revision: u64) -> Scene {
        let items: Vec<DrawItem> = page
            .roots()
            .iter()
            .enumerate()
            .filter_map(|(i, &id)| {
                self.build_model_element(page, id, ElementKey::top(i as u32), &Affine::IDENTITY, 0)
            })
            .collect();
        let size = page
            .size()
            .filter(|(w, h)| *w > 0 && *h > 0)
            .map(|(w, h)| (w.min(16384) as u32, h.min(16384) as u32))
            .unwrap_or_else(|| {
                let b = items
                    .iter()
                    .map(|i| i.bounds)
                    .reduce(|a, b| a.union(&b))
                    .unwrap_or_default();
                (
                    b.right().clamp(1.0, 8192.0) as u32,
                    b.bottom().clamp(1.0, 8192.0) as u32,
                )
            });
        let background =
            self.page_background(page.entry_node().at("Object/VisualElemList/Background"));
        Scene {
            size,
            background,
            items,
            revision,
        }
    }

    /// Builds one model element (with its group children) under a parent
    /// transform.
    pub fn build_model_element(
        &self,
        page: &Page,
        id: ElemId,
        key: ElementKey,
        parent: &Affine,
        depth: usize,
    ) -> Option<DrawItem> {
        let el = page.element(id)?;
        let kids = |b: &Self, gt: &Affine, key: &ElementKey, depth: usize| -> Vec<DrawItem> {
            page.children(id)
                .iter()
                .enumerate()
                .filter_map(|(i, &c)| {
                    b.build_model_element(page, c, key.child(i as u32), gt, depth + 1)
                })
                .collect()
        };
        self.build_node(el.node(), key, parent, depth, Some(id.0), &kids)
    }
}
