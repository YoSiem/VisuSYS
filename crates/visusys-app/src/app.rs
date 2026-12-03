//! [`AppState`]: the whole application state and the per-frame UI entry
//! point [`AppState::ui`] (hosted by eframe in `main.rs` and by
//! `egui_kittest` in the tests).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Context, Key, Modifiers, Ui};
use egui_dock::DockState;
use visusys_assets::theme::Theme;
use visusys_model::geometry::RectF;
use visusys_model::{ChangeReport, ElemId, PageId};
use visusys_schema::Schema;

use crate::canvas::CanvasState;
use crate::canvas::backend::CanvasBackend;
use crate::clip::{ClipError, ClipboardService, MemoryClipboard};
use crate::commands::{Cmd, Scope};
use crate::dialogs::{Modal, PaletteState, Then};
use crate::messages::{Message, MessageLog, Severity, Source, Toast, ToastAction, ToastKind};
use crate::panels::properties::PropsState;
use crate::panels::toolbox::ToolboxState;
use crate::project::Project;
use crate::settings::{AppPaths, Settings};
use crate::shell::dock::{self, Tab};
use crate::theme::{self, Pal, ThemePref};

/// File dialogs (real: `rfd`; tests: scripted).
pub trait FileDialogs {
    /// Pick a project or export to open.
    fn open_file(&mut self, title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf>;
    /// Pick a target file.
    fn save_file(
        &mut self,
        title: &str,
        default_name: &str,
        filters: &[(&str, &[&str])],
    ) -> Option<PathBuf>;
    /// Pick a folder.
    fn pick_folder(&mut self, title: &str) -> Option<PathBuf>;
}

/// Native Windows dialogs.
#[derive(Debug, Default)]
pub struct NativeDialogs;

impl FileDialogs for NativeDialogs {
    fn open_file(&mut self, title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title(title);
        for (n, e) in filters {
            d = d.add_filter(*n, e);
        }
        d.pick_file()
    }
    fn save_file(
        &mut self,
        title: &str,
        default_name: &str,
        filters: &[(&str, &[&str])],
    ) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(default_name);
        for (n, e) in filters {
            d = d.add_filter(*n, e);
        }
        d.save_file()
    }
    fn pick_folder(&mut self, title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }
}

/// Scripted dialogs for tests: answers are taken from the queues.
#[derive(Debug, Default)]
pub struct ScriptedDialogs {
    /// Answers of `open_file`.
    pub open: Vec<PathBuf>,
    /// Answers of `save_file`.
    pub save: Vec<PathBuf>,
}

impl FileDialogs for ScriptedDialogs {
    fn open_file(&mut self, _: &str, _: &[(&str, &[&str])]) -> Option<PathBuf> {
        (!self.open.is_empty()).then(|| self.open.remove(0))
    }
    fn save_file(&mut self, _: &str, _: &str, _: &[(&str, &[&str])]) -> Option<PathBuf> {
        (!self.save.is_empty()).then(|| self.save.remove(0))
    }
    fn pick_folder(&mut self, _: &str) -> Option<PathBuf> {
        (!self.open.is_empty()).then(|| self.open.remove(0))
    }
}

/// CODESYS link state shown in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// No CODESYS instance connected (stage 1 default).
    Disconnected,
    /// Started from CODESYS (pid known) — symbols import arrives in stage 2.
    StartedFromIde(u32),
}

/// Cached availability of plan-based commands: (revision, selection, results).
pub(crate) type PlanCache = (
    u64,
    Vec<ElemId>,
    std::collections::HashMap<Cmd, Result<(), String>>,
);

/// Options for constructing the state.
pub struct StartOptions {
    /// Schema (installed or builtin).
    pub schema: Arc<Schema>,
    /// Directories.
    pub paths: AppPaths,
    /// Clipboard transport.
    pub clipboard: Box<dyn ClipboardService>,
    /// File dialogs.
    pub dialogs: Box<dyn FileDialogs>,
    /// Render the canvas synchronously (tests, screenshots).
    pub sync_render: bool,
    /// Load the system fonts (Segoe UI); tests may skip.
    pub system_fonts: bool,
    /// Unique id of this session (recovery file name).
    pub session: String,
}

impl StartOptions {
    /// Options for tests: builtin schema, nothing persisted, in-memory
    /// clipboard, scripted dialogs, synchronous rendering.
    pub fn for_tests() -> StartOptions {
        StartOptions {
            schema: Arc::new(Schema::builtin().expect("builtin schema")),
            paths: AppPaths::under(&std::env::temp_dir().join("visusys-test"), false),
            clipboard: Box::new(MemoryClipboard::default()),
            dialogs: Box::new(ScriptedDialogs::default()),
            sync_render: true,
            system_fonts: true,
            session: "test".into(),
        }
    }
}

/// The application state.
pub struct AppState {
    /// Element schema.
    pub schema: Arc<Schema>,
    /// User settings.
    pub settings: Settings,
    /// Directories.
    pub paths: AppPaths,
    /// Active theme tokens.
    pub theme: Theme,
    /// Active palette.
    pub pal: Pal,
    applied_theme: Option<(ThemePref, bool, bool)>,
    /// Windows uses a dark app theme (for `ThemePref::System`).
    pub system_dark: Option<bool>,
    /// The open project.
    pub project: Option<Project>,
    /// Dock layout.
    pub dock: DockState<Tab>,
    /// Panels in auto-hide mode (unpinned).
    pub auto_hidden: Vec<Tab>,
    /// The auto-hidden panel currently slid in.
    pub auto_shown: Option<Tab>,
    /// Messages panel.
    pub messages: MessageLog,
    /// Toasts (max 3 visible).
    pub toasts: Vec<Toast>,
    next_toast: u64,
    /// Clipboard.
    pub clipboard: Box<dyn ClipboardService>,
    /// File dialogs.
    pub dialogs: Box<dyn FileDialogs>,
    /// Canvas backend (created on the first frame).
    pub backend: Option<Box<dyn CanvasBackend>>,
    /// Render synchronously.
    pub sync_render: bool,
    /// Canvas interaction state.
    pub canvas: CanvasState,
    /// Toolbox state.
    pub toolbox: ToolboxState,
    /// Properties state.
    pub props: PropsState,
    /// Project tree state.
    pub tree: crate::panels::project_tree::TreeState,
    /// Imported project variables.
    pub symbols: crate::symbols::SymbolsState,
    /// Variables panel state.
    pub vars: crate::panels::variables::VarsState,
    /// The egui context (set on the first frame; background threads wake it).
    pub ctx: Option<Context>,
    /// Background checks (lint).
    pub checks: crate::checks::ChecksState,
    /// Tool windows.
    pub tools: crate::tools::Tools,
    /// Element list strip state.
    pub element_list: crate::panels::element_list::RenameState,
    /// Interface editor strip state.
    pub interface: crate::panels::interface::InterfaceState,
    /// Open modal dialog.
    pub modal: Option<Modal>,
    /// Command palette.
    pub palette: Option<PaletteState>,
    /// Commands queued by the UI (executed at the end of the frame).
    pub pending: Vec<Cmd>,
    /// Status text (left of the status bar).
    pub status: String,
    /// The clipboard offers a CODESYS payload.
    pub clip_has_codesys: bool,
    clip_seq: Option<u32>,
    /// Number of pastes of the current clipboard content (cascade offset).
    pub paste_count: u32,
    paste_seq: u32,
    /// CODESYS link.
    pub link: LinkState,
    /// Window should close (after the unsaved-changes check).
    pub exit_requested: bool,
    /// Close was confirmed (no further prompt).
    pub close_confirmed: bool,
    /// Full-screen state.
    pub fullscreen: bool,
    /// Fonts found.
    pub fonts: Option<theme::FontReport>,
    load_fonts: bool,
    /// Session id (recovery file name).
    pub session: String,
    last_snapshot_time: f64,
    last_cache_time: f64,
    /// Last window title sent to the OS.
    pub window_title: String,
    /// Renderer name (glow / wgpu) for About and the log.
    pub renderer: String,
    /// Dirty page rectangles collected from change reports since the last paint.
    pub dirty: std::collections::HashMap<PageId, Option<Vec<RectF>>>,
    /// Files dropped or forwarded that wait to be opened.
    pub open_queue: Vec<PathBuf>,
    /// Symbols file handed over by CODESYS (`--symbols`), attached to the
    /// next / current project (stage 2 loads it).
    pub pending_symbols: Option<PathBuf>,
    /// Started from the CODESYS toolbar button: (CODESYS project path,
    /// the visualization export it wrote).
    pub ide_handover: Option<(String, Option<PathBuf>)>,
    /// Frame counter.
    pub frame: u64,
    /// Rectangle of the window (logical), for layout defaults.
    pub screen: egui::Rect,
    layout_initialised: bool,
    /// Availability of plan-based commands for (revision, selection).
    pub(crate) plan_cache: std::cell::RefCell<PlanCache>,
}

impl AppState {
    /// Creates the state (no project open).
    pub fn new(opts: StartOptions) -> AppState {
        let settings = opts.paths.load_settings();
        let theme = theme::resolve(settings.theme, None);
        let pal = Pal::of(&theme);
        let mut s = AppState {
            schema: opts.schema,
            settings,
            paths: opts.paths,
            theme,
            pal,
            applied_theme: None,
            system_dark: None,
            project: None,
            dock: dock::default_layout(egui::vec2(1920.0, 1080.0)),
            auto_hidden: Vec::new(),
            auto_shown: None,
            messages: MessageLog::default(),
            toasts: Vec::new(),
            next_toast: 1,
            clipboard: opts.clipboard,
            dialogs: opts.dialogs,
            backend: None,
            sync_render: opts.sync_render,
            canvas: CanvasState::default(),
            toolbox: ToolboxState::default(),
            props: PropsState::default(),
            tree: Default::default(),
            symbols: Default::default(),
            vars: Default::default(),
            ctx: None,
            checks: Default::default(),
            tools: Default::default(),
            element_list: Default::default(),
            interface: Default::default(),
            modal: None,
            palette: None,
            pending: Vec::new(),
            status: "Ready".into(),
            clip_has_codesys: false,
            clip_seq: None,
            paste_count: 0,
            paste_seq: 0,
            link: LinkState::Disconnected,
            exit_requested: false,
            close_confirmed: false,
            fullscreen: false,
            fonts: None,
            load_fonts: opts.system_fonts,
            session: opts.session,
            last_snapshot_time: 0.0,
            last_cache_time: 0.0,
            window_title: String::new(),
            renderer: "glow".into(),
            dirty: std::collections::HashMap::new(),
            open_queue: Vec::new(),
            pending_symbols: None,
            ide_handover: None,
            frame: 0,
            screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920.0, 1080.0)),
            layout_initialised: false,
            plan_cache: Default::default(),
        };
        if let Some(l) = dock::load_layout(&s.paths) {
            s.dock = l.0;
            s.auto_hidden = l.1;
            s.layout_initialised = true;
        }
        s
    }

    /// The palette.
    pub fn pal(&self) -> &Pal {
        &self.pal
    }

    // ------------------------------------------------------------ notifications

    /// Adds a toast (max 3 kept).
    pub fn toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        body: impl Into<String>,
        action: Option<(String, ToastAction)>,
    ) {
        let t = Toast {
            kind,
            title: title.into(),
            body: body.into(),
            action,
            shown_at: None,
            id: self.next_toast,
        };
        self.next_toast += 1;
        self.toasts.push(t);
        while self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// Logs a message and shows errors as toasts.
    pub fn message(&mut self, m: Message) {
        if m.severity == Severity::Error {
            self.toast(ToastKind::Error, "Error", m.text.clone(), None);
        }
        self.messages.push(m);
    }

    /// Logs an error (Messages + toast).
    pub fn error(&mut self, source: Source, text: impl Into<String>) {
        let text = text.into();
        self.status = text.clone();
        self.message(Message::new(Severity::Error, source, text));
    }

    // ------------------------------------------------------------ document access

    /// Active page id.
    pub fn active_page(&self) -> Option<PageId> {
        self.project.as_ref()?.active
    }

    /// Selection of the active page.
    pub fn selection(&self) -> Vec<ElemId> {
        self.project
            .as_ref()
            .and_then(Project::active_selection)
            .map(|x| x.1)
            .unwrap_or_default()
    }

    /// Replaces the selection of the active page.
    pub fn set_selection(&mut self, ids: Vec<ElemId>) {
        if let Some(p) = self.project.as_mut()
            && let Some(a) = p.active
        {
            p.view(a).selection = ids;
        }
        self.props.on_selection_changed();
    }

    /// Records a change report (dirty rectangles for the renderer, pruning).
    pub fn changed(&mut self, r: &ChangeReport) {
        let full = r.pages_changed;
        for d in &r.dirty {
            let e = self.dirty.entry(d.page).or_insert_with(|| Some(Vec::new()));
            if full {
                *e = None;
            }
            if let Some(v) = e {
                v.extend(d.old.iter().chain(d.new.iter()).copied());
            }
        }
        if r.dirty.is_empty() && full {
            self.dirty.clear();
        }
        if let Some(p) = self.project.as_mut() {
            p.prune();
        }
        self.props.on_document_changed();
    }

    /// Marks every page for a full repaint (undo, redo, load).
    pub fn changed_all(&mut self) {
        if let Some(p) = &self.project {
            for pg in p.doc.pages() {
                self.dirty.insert(pg.id(), None);
            }
        }
        if let Some(p) = self.project.as_mut() {
            p.prune();
        }
        self.props.on_document_changed();
    }

    /// Opens a page in a document tab and makes it active.
    pub fn open_page(&mut self, page: PageId) {
        if let Some(p) = self.project.as_mut() {
            p.active = Some(page);
            p.view(page);
        }
        dock::open_document(&mut self.dock, Tab::Page(page.0));
        self.props.on_selection_changed();
    }

    /// Re-opens the document tabs of the open project (after a layout reset).
    pub fn reopen_documents(&mut self) {
        let Some(p) = &self.project else { return };
        let mut open: Vec<PageId> = p.views.keys().copied().collect();
        open.sort();
        let active = p.active;
        for pid in open {
            dock::open_document(&mut self.dock, Tab::Page(pid.0));
        }
        if let Some(a) = active {
            dock::open_document(&mut self.dock, Tab::Page(a.0));
        }
    }

    /// Installs a freshly opened project (tabs for the first pages).
    pub fn set_project(&mut self, mut p: Project) {
        p.prune();
        let first = p
            .active
            .or_else(|| p.doc.pages().first().map(visusys_model::Page::id));
        dock::close_documents(&mut self.dock);
        self.project = Some(p);
        self.dirty.clear();
        self.canvas = CanvasState::default();
        self.props = PropsState::default();
        if let Some(b) = self.backend.as_mut() {
            b.invalidate();
        }
        if let Some(f) = first {
            self.open_page(f);
        }
        self.restore_symbols();
    }

    /// Re-imports the variables source remembered for the open project
    /// (project settings first, then the per-user map); keeps loaded
    /// symbols of the same source; links loaded symbols to a project
    /// that remembers none.
    fn restore_symbols(&mut self) {
        let Some(p) = self.project.as_mut() else {
            return;
        };
        let remembered = p
            .doc
            .settings
            .symbols_source
            .clone()
            .or_else(|| self.settings.symbols_sources.get(&p.name()).cloned())
            .map(PathBuf::from)
            .filter(|s| s.exists());
        match remembered {
            Some(src) if self.symbols.source.as_ref() != Some(&src) => {
                self.import_variables(&src);
            }
            Some(src) => p.symbols = Some(src),
            None => {
                if let Some(src) = self.symbols.source.clone()
                    && self.symbols.index().is_some()
                {
                    p.symbols = Some(src.clone());
                    p.doc.settings.symbols_source = Some(src.to_string_lossy().into_owned());
                }
            }
        }
    }

    // ------------------------------------------------------------ files

    /// Opens a file (project or CODESYS export) — no unsaved check.
    pub fn open_path(&mut self, path: &Path) -> bool {
        match crate::docio::open(path, self.schema.clone()) {
            Ok(p) => {
                let n = p.doc.pages().len();
                let native = p.imported_from.is_some();
                self.set_project(p);
                self.settings.push_recent(path);
                self.paths.save_settings(&self.settings);
                let what = if native {
                    format!(
                        "Imported {n} visualization(s) from {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )
                } else {
                    format!(
                        "Opened {} ({n} page(s))",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    )
                };
                self.status = what.clone();
                self.messages
                    .push(Message::new(Severity::Info, Source::Import, what));
                true
            }
            Err(e) => {
                self.error(Source::Import, e);
                false
            }
        }
    }

    /// Start-up from the CODESYS toolbar button with a `.project` file:
    /// reopens the VisuSYS project saved for that CODESYS project (and
    /// offers to add the project's pages), or opens the hand-over export
    /// the button wrote. Returns the path queued for opening.
    pub fn start_from_codesys(
        &mut self,
        project: &str,
        export: Option<PathBuf>,
    ) -> Option<PathBuf> {
        self.ide_handover = Some((project.to_string(), export.clone()));
        let saved = self
            .settings
            .codesys_projects
            .get(project)
            .map(PathBuf::from)
            .filter(|p| p.exists());
        if let Some(s) = saved {
            self.open_queue.push(s.clone());
            if export.is_some() {
                self.toast(
                    ToastKind::Info,
                    "Reopened your VisuSYS project for this CODESYS project",
                    "Pages added in CODESYS since then are not in it yet.",
                    Some(("Add CODESYS pages".into(), ToastAction::OpenCodesysPages)),
                );
            }
            return Some(s);
        }
        match export {
            Some(e) => {
                self.open_queue.push(e.clone());
                Some(e)
            }
            None => {
                self.messages.push(Message::new(
                    Severity::Warning,
                    Source::Import,
                    format!(
                        "No visualization export was found for the CODESYS project {project}. Use the VisuSYS button in CODESYS again."
                    ),
                ));
                None
            }
        }
    }

    /// File > Open Pages from CODESYS Project: adds the pages of the
    /// CODESYS hand-over export that the open document does not have yet
    /// (one undo step). Pages with an existing name are skipped.
    pub fn open_codesys_pages(&mut self) {
        let Some(path) = self.ide_handover.as_ref().and_then(|(_, p)| p.clone()) else {
            self.status = "VisuSYS was not started from the CODESYS toolbar button".into();
            return;
        };
        let src = match crate::docio::open(&path, self.schema.clone()) {
            Ok(p) => p,
            Err(e) => {
                self.error(Source::Import, e);
                return;
            }
        };
        let Some(p) = self.project.as_ref() else {
            return;
        };
        let mut plan = visusys_edit::Plan::new("Open pages from CODESYS project");
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for pg in src.doc.pages() {
            if p.doc.page_by_name(pg.name()).is_some() {
                skipped.push(pg.name().to_string());
                continue;
            }
            let elements = match visusys_model::clipboard::selection_elements(pg, pg.roots()) {
                Ok(e) => e,
                Err(e) => {
                    self.error(Source::Import, format!("{}: {e}", pg.name()));
                    return;
                }
            };
            let iface = pg.interface().trim();
            plan.push(visusys_edit::Op::AddPage {
                name: pg.name().to_string(),
                size: pg.size().unwrap_or((1280, 800)),
                usage: Some(pg.usage_type()),
                interface: (!iface.is_empty()).then(|| iface.to_string()),
                elements,
            });
            added.push(pg.name().to_string());
        }
        let what = if added.is_empty() {
            format!(
                "All {} page(s) of the CODESYS project are already open",
                skipped.len()
            )
        } else {
            if self.apply_plan(Ok(plan), true).is_none() {
                return;
            }
            if let Some(f) = added.first().and_then(|n| {
                self.project
                    .as_ref()?
                    .doc
                    .page_by_name(n)
                    .map(visusys_model::Page::id)
            }) {
                self.open_page(f);
            }
            let mut s = format!(
                "Added {} page(s) from the CODESYS project: {}",
                added.len(),
                added.join(", ")
            );
            if !skipped.is_empty() {
                s.push_str(&format!(" (already open: {})", skipped.join(", ")));
            }
            s
        };
        self.status = what.clone();
        self.messages
            .push(Message::new(Severity::Info, Source::Import, what));
    }

    /// Saves to the project path or asks for one. Returns `true` when saved.
    pub fn save(&mut self, ask: bool) -> bool {
        let Some(p) = self.project.as_ref() else {
            return false;
        };
        let target = match (&p.path, ask) {
            (Some(path), false) => Some(path.clone()),
            _ => {
                let name = format!("{}.visusys", p.name());
                self.dialogs
                    .save_file("Save Project", &name, &[("VisuSYS project", &["visusys"])])
            }
        };
        let Some(mut target) = target else {
            return false;
        };
        if target.extension().is_none() {
            target.set_extension("visusys");
        }
        let res = self
            .project
            .as_mut()
            .map(|p| crate::docio::save(p, &target))
            .unwrap_or(Ok(()));
        match res {
            Ok(()) => {
                self.settings.push_recent(&target);
                if let (Some((cp, _)), Some(saved)) = (
                    self.ide_handover.as_ref(),
                    self.project.as_ref().and_then(|p| p.path.clone()),
                ) {
                    self.settings
                        .codesys_projects
                        .insert(cp.clone(), saved.to_string_lossy().into_owned());
                }
                self.paths.save_settings(&self.settings);
                self.status = format!("Saved {}", target.display());
                self.messages.push(Message::new(
                    Severity::Info,
                    Source::Import,
                    format!("Project saved to {}", target.display()),
                ));
                self.remove_own_snapshot();
                true
            }
            Err(e) => {
                self.error(Source::Import, e);
                false
            }
        }
    }

    /// Runs `then` now, or after asking about unsaved changes.
    pub fn guard_unsaved(&mut self, then: Then) {
        if self.project.as_ref().is_some_and(Project::is_dirty) {
            self.modal = Some(Modal::Unsaved { then });
        } else {
            self.continue_with(then);
        }
    }

    /// The continuation of a guarded action.
    pub fn continue_with(&mut self, then: Then) {
        match then {
            Then::New => {
                let p = Project::untitled(self.schema.clone());
                self.set_project(p);
                self.status = "New project".into();
            }
            Then::Open => {
                if let Some(path) = self.dialogs.open_file(
                    "Open Project",
                    &[
                        (
                            "VisuSYS project or CODESYS export",
                            &["visusys", "export", "xml"],
                        ),
                        ("VisuSYS project", &["visusys"]),
                        ("CODESYS export", &["export", "xml"]),
                    ],
                ) {
                    self.open_path(&path);
                }
            }
            Then::Import => {
                if let Some(path) = self.dialogs.open_file(
                    "Import CODESYS Export",
                    &[("CODESYS export / PLCopenXML", &["export", "xml"])],
                ) {
                    self.open_path(&path);
                }
            }
            Then::OpenPath(path) => {
                self.open_path(&path);
            }
            Then::Demo => {
                let p = crate::demo::demo_project(self.schema.clone());
                self.set_project(p);
                if let Some(src) = crate::demo::demo_symbols_file() {
                    self.import_variables(&src);
                }
                self.status = "Demo project opened".into();
            }
            Then::Close => {
                self.remove_own_snapshot();
                self.project = None;
                dock::close_documents(&mut self.dock);
                self.status = "Ready".into();
            }
            Then::Exit => {
                self.remove_own_snapshot();
                self.close_confirmed = true;
                self.exit_requested = true;
            }
        }
    }

    fn remove_own_snapshot(&mut self) {
        if self.paths.persist {
            let p = self
                .paths
                .recovery_dir()
                .join(format!("{}.visusys", self.session));
            crate::docio::remove_recovery(&p);
        }
        crate::recovery::clear();
    }

    // ------------------------------------------------------------ clipboard flows

    /// Copies the selection to the clipboard in the CODESYS format.
    pub fn copy_for_codesys(&mut self) -> bool {
        let Some(proj) = self.project.as_ref() else {
            return false;
        };
        let Some((pid, sel)) = proj.active_selection() else {
            return false;
        };
        let Some(page) = proj.doc.page(pid) else {
            return false;
        };
        let top = page.top_level_of(&sel);
        if top.is_empty() {
            self.status = "Select the elements to copy first".into();
            return false;
        }
        let payload = visusys_model::clipboard::selection_to_payload(
            page,
            &top,
            &visusys_model::clipboard::PayloadOptions::default(),
        );
        let elems = visusys_model::clipboard::selection_elements(page, &top).unwrap_or_default();
        let summary = visusys_model::clipboard::payload_summary(&elems);
        let page_name = page.name().to_string();
        let payload = match payload {
            Ok(p) => p,
            Err(e) => {
                self.error(
                    Source::CopyPaste,
                    format!("The selection could not be encoded: {e}"),
                );
                return false;
            }
        };
        let n = top.len();
        let noun = if n == 1 { "element" } else { "elements" };
        let summary = if self.settings.copy_text_summary {
            summary
        } else {
            String::new()
        };
        let (errs, warns) = if self.settings.check_before_copy {
            crate::checks::copy_findings(self, pid, &sel)
        } else {
            (0, 0)
        };
        match self.clipboard.write_codesys(&payload, &summary) {
            Ok(()) => {
                if errs + warns > 0 {
                    self.toast(
                        ToastKind::Warning,
                        format!(
                            "Copied {n} {noun} for CODESYS — checks found {errs} error(s), {warns} warning(s)"
                        ),
                        "Press Ctrl+V in CODESYS anyway, or fix the findings first.",
                        Some(("Show".into(), ToastAction::ShowChecks)),
                    );
                } else {
                    self.toast(
                        ToastKind::Success,
                        format!("Copied {n} {noun} for CODESYS"),
                        "Press Ctrl+V in the CODESYS visualization editor.",
                        None,
                    );
                }
                self.messages.push(
                    Message::new(
                        Severity::Info,
                        Source::CopyPaste,
                        format!("{n} {noun} copied for CODESYS (format VisuElems 4.10)"),
                    )
                    .on_page(pid, &page_name),
                );
                self.status = format!("Copied {n} {noun} for CODESYS");
                self.clip_has_codesys = true;
                self.clip_seq = Some(self.clipboard.sequence());
                self.paste_count = 0;
                self.paste_seq = self.clipboard.sequence();
                true
            }
            Err(e) => {
                self.clipboard_failed(&e, "copy");
                false
            }
        }
    }

    fn clipboard_failed(&mut self, e: &ClipError, what: &str) {
        let text = match e {
            ClipError::Busy => format!(
                "The clipboard is in use by another program; VisuSYS retried for 2 seconds. \
                 Close clipboard tools or try the {what} again."
            ),
            ClipError::Other(m) => format!("Clipboard {what} failed: {m}"),
        };
        self.messages.push(Message::new(
            Severity::Error,
            Source::CopyPaste,
            text.clone(),
        ));
        self.status = text.clone();
        self.toast(
            ToastKind::Error,
            format!("Clipboard {what} failed"),
            text,
            Some(("Retry".into(), ToastAction::RetryClipboard)),
        );
        self.canvas.last_clip_op = Some(what == "copy");
    }

    /// Pastes CODESYS elements; `in_place` keeps their coordinates.
    pub fn paste_from_codesys(&mut self, in_place: bool) -> bool {
        let Some(pid) = self.active_page() else {
            return false;
        };
        let bytes = match self.clipboard.read_codesys() {
            Ok(Some(b)) => b,
            Ok(None) => {
                self.status = "The clipboard holds no visualization elements (copy them in CODESYS or VisuSYS first)".into();
                self.toast(
                    ToastKind::Info,
                    "Nothing to paste",
                    "Copy visualization elements in CODESYS or VisuSYS first.",
                    None,
                );
                return false;
            }
            Err(e) => {
                self.clipboard_failed(&e, "paste");
                return false;
            }
        };
        let elems = match visusys_model::clipboard::payload_to_elements(&bytes) {
            Ok(v) if !v.is_empty() => v,
            Ok(_) => return false,
            Err(e) => {
                self.error(
                    Source::CopyPaste,
                    format!("The clipboard data is not a CODESYS visualization payload: {e}"),
                );
                return false;
            }
        };
        // cascade offset for repeated pastes of the same clipboard content
        let seq = self.clipboard.sequence();
        if seq == self.paste_seq {
            self.paste_count += 1;
        } else {
            self.paste_seq = seq;
            self.paste_count = 1;
        }
        let bounds = elems
            .iter()
            .map(|e| visusys_model::geometry::frame(e).to_f())
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
        let at = if in_place {
            None
        } else {
            let base = self.canvas.paste_anchor(pid, &bounds);
            let off = 10 * (self.paste_count as i32 - 1);
            base.map(|(x, y)| visusys_model::Point::new(x + off, y + off))
        };
        let entered = self
            .project
            .as_ref()
            .and_then(|p| p.views.get(&pid))
            .and_then(|v| v.entered);
        let n = elems.len();
        let Some(proj) = self.project.as_mut() else {
            return false;
        };
        // inside an entered group the pasted elements become group children
        let at = match (at, entered) {
            (Some(a), Some(g)) => {
                let o = proj
                    .doc
                    .page(pid)
                    .and_then(|p| p.absolute_frame(g))
                    .unwrap_or_default();
                Some(visusys_model::Point::new(a.x - o.x, a.y - o.y))
            }
            (a, _) => a,
        };
        match proj.doc.paste(pid, elems, at, entered) {
            Ok((ids, rep)) => {
                let page_name = proj
                    .doc
                    .page(pid)
                    .map(|p| p.name().to_string())
                    .unwrap_or_default();
                self.changed(&rep);
                self.set_selection(ids);
                let noun = if n == 1 { "element" } else { "elements" };
                self.toast(
                    ToastKind::Success,
                    format!("Pasted {n} {noun} from CODESYS"),
                    "The pasted elements are selected.",
                    Some(("Undo".into(), ToastAction::Undo)),
                );
                self.messages.push(
                    Message::new(
                        Severity::Info,
                        Source::CopyPaste,
                        format!("{n} {noun} pasted"),
                    )
                    .on_page(pid, &page_name),
                );
                self.status = format!("Pasted {n} {noun}");
                true
            }
            Err(e) => {
                self.error(Source::CopyPaste, format!("Paste failed: {e}"));
                false
            }
        }
    }

    fn poll_clipboard(&mut self) {
        let seq = self.clipboard.sequence();
        if self.clip_seq != Some(seq) {
            self.clip_seq = Some(seq);
            self.clip_has_codesys = self.clipboard.has_codesys();
        }
    }

    // ------------------------------------------------------------ frame

    /// Applies a finished variables import (messages, project link).
    pub fn symbols_loaded(&mut self, r: Result<String, String>) {
        match r {
            Ok(text) => {
                self.status = text.clone();
                self.messages
                    .push(Message::new(Severity::Info, Source::Import, text));
                if let (Some(p), Some(src)) = (self.project.as_mut(), self.symbols.source.clone()) {
                    let s = src.to_string_lossy().to_string();
                    if p.doc.settings.symbols_source.as_deref() != Some(s.as_str()) {
                        p.doc.settings.symbols_source = Some(s.clone());
                    }
                    p.symbols = Some(src);
                    let key = p.name();
                    self.settings.symbols_sources.insert(key, s);
                    self.paths.save_settings(&self.settings);
                }
                crate::checks::request(self, false);
            }
            Err(e) => self.error(
                Source::Import,
                format!("Variables could not be imported: {e}"),
            ),
        }
    }

    fn poll_symbols(&mut self) {
        if let Some(r) = self.symbols.poll() {
            self.symbols_loaded(r);
        }
        if self.symbols.loading() {
            if let Some(c) = &self.ctx {
                c.request_repaint_after(std::time::Duration::from_millis(100));
            }
        } else if self.symbols.watch() {
            if self.settings.auto_reload_symbols {
                if let Some(src) = self.symbols.source.clone() {
                    self.messages.push(Message::new(
                        Severity::Info,
                        Source::Import,
                        "The symbols file changed; reloading the variables",
                    ));
                    self.import_variables(&src);
                }
            } else {
                self.symbols.stale = true;
                self.toast(
                    ToastKind::Info,
                    "Variables changed in CODESYS",
                    "The symbols file is newer than the imported variables.",
                    Some(("Reload".into(), ToastAction::ReloadSymbols)),
                );
            }
        }
    }

    fn init(&mut self, ctx: &Context) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        if self.fonts.is_none() {
            self.fonts = Some(if self.load_fonts {
                theme::install_fonts(ctx)
            } else {
                theme::FontReport::default()
            });
        }
        // "Follow Windows": pick up a theme switch while running
        if self.settings.theme == ThemePref::System
            && let Some(t) = ctx.system_theme()
        {
            self.system_dark = Some(t == egui::Theme::Dark);
        }
        let dark = matches!(self.settings.theme, ThemePref::Dark)
            || (self.settings.theme == ThemePref::System && self.system_dark.unwrap_or(false));
        let comfortable = self.settings.ui_density == "comfortable";
        if self.applied_theme != Some((self.settings.theme, dark, comfortable)) {
            self.theme = theme::resolve(self.settings.theme, self.system_dark);
            self.pal = Pal::of(&self.theme);
            theme::apply(ctx, &self.theme);
            theme::apply_density(ctx, comfortable);
            self.applied_theme = Some((self.settings.theme, dark, comfortable));
        }
        if self.backend.is_none() {
            self.backend = Some(crate::canvas::backend::create(ctx, self.sync_render));
        }
    }

    /// The whole UI for one frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.init(&ctx);
        self.screen = ctx.content_rect();
        if !self.layout_initialised {
            self.dock = dock::default_layout(self.screen.size());
            self.layout_initialised = true;
            self.reopen_documents();
        }
        self.poll_clipboard();
        self.poll_symbols();
        crate::checks::poll(self);
        self.handle_dropped_files(&ctx);
        if self.modal.is_none() && self.palette.is_none() {
            self.handle_shortcuts(&ctx);
        }
        // the shell always covers the whole window (hosts may add margins)
        let mut root = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(self.screen)
                .id_salt("visusys-root"),
        );
        crate::shell::shell_ui(self, &mut root);
        crate::dialogs::show(self, &ctx);
        crate::tools::show(self, &ctx);
        crate::shell::toasts::show(self, &ctx);
        // queued commands
        let pending = std::mem::take(&mut self.pending);
        for c in pending {
            self.execute(c, &ctx);
        }
        let queue = std::mem::take(&mut self.open_queue);
        for p in queue {
            self.guard_unsaved(Then::OpenPath(p));
        }
        if let Some(s) = self.pending_symbols.take() {
            self.import_variables(&s);
        }
        self.update_title(&ctx);
        self.autosave(&ctx);
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(p) = dropped.into_iter().next() {
            self.open_queue.push(p);
        }
    }

    fn update_title(&mut self, ctx: &Context) {
        let t = match &self.project {
            Some(p) => format!(
                "{}{} - VisuSYS",
                p.file_label(),
                if p.is_dirty() { "*" } else { "" }
            ),
            None => "VisuSYS".into(),
        };
        if t != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.window_title = t;
        }
    }

    fn autosave(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let interval = self.settings.autosave_secs as f64;
        let Some(p) = self.project.as_mut() else {
            return;
        };
        if !p.is_dirty() || interval <= 0.0 {
            return;
        }
        // wake up even when idle so the snapshots happen
        ctx.request_repaint_after(std::time::Duration::from_secs(10));
        if p.snapshot_revision == p.doc.revision() {
            return;
        }
        // in-memory copy for the panic hook: every 10 s at most
        if now - self.last_cache_time >= 10.0 || self.last_cache_time == 0.0 {
            if let Ok(json) = p.doc.to_project_json() {
                crate::recovery::update(&p.name(), json);
            }
            self.last_cache_time = now;
        }
        // recovery file on disk: every `autosave_secs` (≤ 60 s)
        if now - self.last_snapshot_time >= interval.min(60.0) || self.last_snapshot_time == 0.0 {
            if self.paths.persist {
                let _ = crate::docio::write_recovery(&self.paths.recovery_dir(), &self.session, p);
            }
            p.snapshot_revision = p.doc.revision();
            self.last_snapshot_time = now;
        }
    }

    /// Keyboard shortcuts → commands.
    fn handle_shortcuts(&mut self, ctx: &Context) {
        let text_focus = crate::app::text_input_focused(ctx);
        let events: Vec<egui::Event> = ctx.input(|i| i.events.clone());
        for ev in events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            else {
                continue;
            };
            if self.canvas.text_edit.is_some() {
                continue;
            }
            // canvas-specific keys (nudge, Esc, Space) are handled by the canvas
            if matches!(
                key,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
            ) && !modifiers.command
                && !modifiers.alt
            {
                continue;
            }
            for &cmd in Cmd::ALL {
                let s = cmd.spec();
                let hit = [s.key, s.key2]
                    .into_iter()
                    .flatten()
                    .any(|k| k.logical_key == key && mods_match(k.modifiers, modifiers));
                if !hit {
                    continue;
                }
                let allowed = match s.scope {
                    Scope::Global => {
                        !text_focus || modifiers.command && !is_text_edit_chord(key, modifiers)
                    }
                    Scope::Editor => !text_focus && self.active_page().is_some(),
                    Scope::Grid => false,
                };
                if allowed {
                    if self.availability(cmd).is_ok() {
                        self.pending.push(cmd);
                    }
                    break;
                }
            }
        }
    }

    /// Runs a command now (no-op when unavailable).
    pub fn run(&mut self, cmd: Cmd, ctx: &Context) {
        if self.availability(cmd).is_ok() {
            self.execute(cmd, ctx);
        }
    }

    /// Applies an undoable change result: records the report or shows the error.
    pub fn apply_result<T>(
        &mut self,
        r: Result<(T, ChangeReport), visusys_model::ModelError>,
        what: &str,
    ) -> Option<T> {
        match r {
            Ok((v, rep)) => {
                self.changed(&rep);
                Some(v)
            }
            Err(e) => {
                self.status = format!("{what}: {e}");
                self.messages.push(Message::new(
                    Severity::Warning,
                    Source::Checks,
                    format!("{what}: {e}"),
                ));
                None
            }
        }
    }
}

/// `true` while a text field has keyboard focus (then clipboard and
/// editing chords belong to the field, not to the canvas).
pub fn text_input_focused(ctx: &Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some())
}

fn mods_match(want: Modifiers, have: Modifiers) -> bool {
    want.command == (have.command || have.ctrl) && want.shift == have.shift && want.alt == have.alt
}

/// Chords a focused text field handles itself.
fn is_text_edit_chord(key: Key, m: Modifiers) -> bool {
    m.command
        && !m.shift
        && !m.alt
        && matches!(key, Key::A | Key::C | Key::V | Key::X | Key::Z | Key::Y)
}
