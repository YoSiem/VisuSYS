//! The open project: the model document plus editor session state (file
//! paths, dirty tracking, per-page view and selection).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::Vec2;
use visusys_model::{Document, ElemId, PageId};
use visusys_schema::Schema;

/// The collapsible upper area of a visualization editor (CODESYS places
/// these above the canvas).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Strip {
    /// The page's interface declaration.
    Interface,
    /// Hotkeys configuration (stage 2).
    Hotkeys,
    /// Element list.
    ElementList,
}

/// View and selection of one page.
#[derive(Clone, Debug)]
pub struct PageView {
    /// Selected elements; the first one is the *primary* (blue handles).
    pub selection: Vec<ElemId>,
    /// Zoom factor (1.0 = 100 %).
    pub zoom: f32,
    /// Screen offset of the page origin from the canvas' top-left corner.
    pub offset: Vec2,
    /// Group entered with double-click / Enter (`None` = page level).
    pub entered: Option<ElemId>,
    /// Open upper-area pane.
    pub strip: Option<Strip>,
    /// Height of the upper-area pane.
    pub strip_height: f32,
}

impl Default for PageView {
    fn default() -> Self {
        PageView {
            selection: Vec::new(),
            zoom: 1.0,
            offset: egui::vec2(8.0, 8.0),
            entered: None,
            strip: None,
            strip_height: 180.0,
        }
    }
}

/// An open project.
pub struct Project {
    /// The document (pages, elements, history).
    pub doc: Document,
    /// The `.visusys` file the project is saved to.
    pub path: Option<PathBuf>,
    /// The CODESYS export it was imported from, if any.
    pub imported_from: Option<PathBuf>,
    /// Revision at the last save (dirty = differs).
    pub saved_revision: u64,
    /// Display name for untitled projects.
    pub untitled_name: String,
    /// Per-page view state.
    pub views: HashMap<PageId, PageView>,
    /// Page shown in the active document tab.
    pub active: Option<PageId>,
    /// Revision of the last recovery snapshot.
    pub snapshot_revision: u64,
    /// Symbols file handed over by CODESYS (`--symbols`, stage 2).
    pub symbols: Option<PathBuf>,
}

impl Project {
    /// Wraps a document.
    pub fn new(doc: Document, name: &str) -> Project {
        let rev = doc.revision();
        Project {
            doc,
            path: None,
            imported_from: None,
            saved_revision: rev,
            untitled_name: name.to_string(),
            views: HashMap::new(),
            active: None,
            snapshot_revision: rev,
            symbols: None,
        }
    }

    /// An empty project with one page.
    pub fn untitled(schema: Arc<Schema>) -> Project {
        let mut doc = Document::new(schema);
        let _ = doc.add_page("Visualization", (800, 480));
        doc.clear_history();
        let mut p = Project::new(doc, "Untitled");
        p.saved_revision = p.doc.revision();
        p.active = p.doc.pages().first().map(visusys_model::Page::id);
        p
    }

    /// Display name: file stem of the project file, else of the import,
    /// else the untitled name.
    pub fn name(&self) -> String {
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_string());
        self.path
            .as_deref()
            .and_then(stem)
            .or_else(|| self.imported_from.as_deref().and_then(stem))
            .unwrap_or_else(|| self.untitled_name.clone())
    }

    /// File name shown at the tree root (`AHU_Plant.visusys`).
    pub fn file_label(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            None => format!("{}.visusys", self.name()),
        }
    }

    /// Unsaved changes?
    pub fn is_dirty(&self) -> bool {
        self.doc.revision() != self.saved_revision
    }

    /// Marks the current revision as saved.
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.doc.revision();
    }

    /// View of a page (created on demand).
    pub fn view(&mut self, page: PageId) -> &mut PageView {
        self.views.entry(page).or_default()
    }

    /// Selection of a page.
    pub fn selection(&self, page: PageId) -> &[ElemId] {
        self.views
            .get(&page)
            .map(|v| v.selection.as_slice())
            .unwrap_or(&[])
    }

    /// Active page and its selection.
    pub fn active_selection(&self) -> Option<(PageId, Vec<ElemId>)> {
        let p = self.active?;
        Some((p, self.selection(p).to_vec()))
    }

    /// Drops selected ids that no longer exist (after undo, delete, …) and
    /// views of removed pages.
    pub fn prune(&mut self) {
        let doc = &self.doc;
        self.views.retain(|pid, _| doc.page(*pid).is_some());
        for (pid, v) in &mut self.views {
            if let Some(p) = doc.page(*pid) {
                v.selection.retain(|e| p.contains(*e));
                if v.entered.is_some_and(|g| !p.contains(g)) {
                    v.entered = None;
                }
            }
        }
        if self.active.is_some_and(|a| doc.page(a).is_none()) {
            self.active = doc.pages().first().map(visusys_model::Page::id);
        }
    }
}
