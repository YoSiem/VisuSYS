//! Project variables: loading `symbols.json` / a cds-text-sync folder with
//! `visusys-symbols` on a background thread, the symbol index, file watching
//! and the helpers the editors use (type filters, binding validation).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use visusys_symbols::{
    BuildOptions, Catalog, CompletionContext, ExprContext, IndexOptions, ParseCache, Purpose,
    SymbolIndex, SymbolModel, TypeFilter,
};

/// What a symbols source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// `symbols.json` written by the CODESYS script.
    Json,
    /// A cds-text-sync folder.
    CtsFolder,
}

/// A finished load.
pub struct Loaded {
    /// The index of the active application.
    pub index: Arc<SymbolIndex>,
    /// Project name from the source.
    pub project: String,
    /// CODESYS project file path, if the source names it.
    pub project_path: Option<String>,
    /// Number of leaf symbols.
    pub count: usize,
    /// Build time in ms.
    pub millis: u128,
    /// Parse cache to reuse on the next reload.
    pub cache: ParseCache,
}

/// Background load state.
enum Job {
    Idle,
    Running {
        rx: Receiver<Result<Loaded, String>>,
        started: Instant,
        path: PathBuf,
    },
}

/// The variables of the open project.
pub struct SymbolsState {
    /// Source path (file or folder).
    pub source: Option<PathBuf>,
    /// Source kind.
    pub kind: Option<SourceKind>,
    /// The index (None until loaded).
    pub index: Option<Arc<SymbolIndex>>,
    /// Project name of the loaded symbols.
    pub project: String,
    /// CODESYS project path of the loaded symbols.
    pub project_path: Option<String>,
    /// Leaf symbol count.
    pub count: usize,
    /// When the last import finished.
    pub imported_at: Option<SystemTime>,
    /// Modification time of the source at the last import.
    pub source_mtime: Option<SystemTime>,
    /// Last error.
    pub error: Option<String>,
    /// A newer source file was detected (not auto-reloaded).
    pub stale: bool,
    cache: Arc<Mutex<ParseCache>>,
    job: Job,
    last_watch: Option<Instant>,
}

impl Default for SymbolsState {
    fn default() -> Self {
        SymbolsState {
            source: None,
            kind: None,
            index: None,
            project: String::new(),
            project_path: None,
            count: 0,
            imported_at: None,
            source_mtime: None,
            error: None,
            stale: false,
            cache: Arc::new(Mutex::new(ParseCache::default())),
            job: Job::Idle,
            last_watch: None,
        }
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    if p.is_dir() {
        // a cts folder: newest file directly below project-view (cheap check)
        let pv = p.join("project-view");
        let dir = if pv.is_dir() { pv } else { p.to_path_buf() };
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter_map(|e| e.metadata().ok()?.modified().ok())
            .max()
    } else {
        std::fs::metadata(p).ok()?.modified().ok()
    }
}

/// Loads and indexes a source synchronously (used by the worker and tests).
pub fn load_now(path: &Path, cache: &mut ParseCache) -> Result<Loaded, String> {
    let t0 = Instant::now();
    let src = if path.is_dir() {
        visusys_symbols::load_cts_folder(path)
    } else {
        visusys_symbols::load_symbols_json(path)
    }
    .map_err(|e| e.to_string())?;
    let model = Arc::new(SymbolModel::build_with(
        &src,
        &Catalog::builtin(),
        cache,
        &BuildOptions::default(),
    ));
    let app = model.active_app();
    let index = Arc::new(SymbolIndex::build(model, app, &IndexOptions::default()));
    let count = index.leaf_count();
    Ok(Loaded {
        index,
        project: src.project.name.clone(),
        project_path: src.project.path.clone(),
        count,
        millis: t0.elapsed().as_millis(),
        cache: std::mem::take(cache),
    })
}

impl SymbolsState {
    /// The index if loaded.
    pub fn index(&self) -> Option<Arc<SymbolIndex>> {
        self.index.clone()
    }

    /// `true` while a load runs.
    pub fn loading(&self) -> bool {
        matches!(self.job, Job::Running { .. })
    }

    /// Progress text for the status bar.
    pub fn progress(&self) -> Option<String> {
        match &self.job {
            Job::Running { started, path, .. } => Some(format!(
                "Importing variables from {} … {:.1} s",
                path.file_name().unwrap_or_default().to_string_lossy(),
                started.elapsed().as_secs_f32()
            )),
            Job::Idle => None,
        }
    }

    /// Starts loading `path` on a background thread (`wake` repaints the UI).
    pub fn start(&mut self, path: &Path, wake: impl Fn() + Send + 'static) {
        let (tx, rx) = channel();
        let p = path.to_path_buf();
        let cache = self.cache.clone();
        std::thread::Builder::new()
            .name("visusys-symbols".into())
            .spawn(move || {
                let mut c = cache
                    .lock()
                    .map(|mut g| std::mem::take(&mut *g))
                    .unwrap_or_default();
                let r = load_now(&p, &mut c);
                let _ = tx.send(r);
                wake();
            })
            .ok();
        self.kind = Some(if path.is_dir() {
            SourceKind::CtsFolder
        } else {
            SourceKind::Json
        });
        self.source = Some(path.to_path_buf());
        self.error = None;
        self.stale = false;
        self.job = Job::Running {
            rx,
            started: Instant::now(),
            path: path.to_path_buf(),
        };
    }

    /// Collects a finished load; returns `Some(Ok(text))` / `Some(Err)` once.
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let Job::Running { rx, path, .. } = &self.job else {
            return None;
        };
        let r = rx.try_recv().ok()?;
        let path = path.clone();
        self.job = Job::Idle;
        Some(match r {
            Ok(l) => {
                if let Ok(mut g) = self.cache.lock() {
                    *g = l.cache;
                }
                // the duration only when it is noticeable
                let took = if l.millis >= 100 {
                    format!(" in {} ms", l.millis)
                } else {
                    String::new()
                };
                let text = format!(
                    "Imported {} variables of {}{took}",
                    l.count,
                    if l.project.is_empty() {
                        "the project"
                    } else {
                        &l.project
                    },
                );
                self.index = Some(l.index);
                self.project = l.project;
                self.project_path = l.project_path;
                self.count = l.count;
                self.imported_at = Some(SystemTime::now());
                self.source_mtime = mtime(&path);
                Ok(text)
            }
            Err(e) => {
                self.error = Some(e.clone());
                Err(e)
            }
        })
    }

    /// Checks (at most every 2 s) whether the source changed on disk.
    /// Returns `true` when a reload should start / be offered.
    pub fn watch(&mut self) -> bool {
        if self.loading() || self.index.is_none() {
            return false;
        }
        if self
            .last_watch
            .is_some_and(|t| t.elapsed().as_secs_f32() < 2.0)
        {
            return false;
        }
        self.last_watch = Some(Instant::now());
        let Some(src) = &self.source else {
            return false;
        };
        let now = mtime(src);
        now.is_some() && now != self.source_mtime && !self.stale
    }

    /// Forgets the loaded symbols.
    pub fn clear(&mut self) {
        *self = SymbolsState::default();
    }

    /// "PLC project · 2 481 symbols · imported 10:42" for the status bar.
    pub fn summary(&self) -> Option<String> {
        self.index.as_ref()?;
        let when = self
            .imported_at
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| {
                let s = visusys_platform::utc_timestamp(d.as_secs());
                s.get(11..16).map(|x| format!("{x} UTC")).unwrap_or(s)
            })
            .unwrap_or_default();
        Some(format!(
            "{} · {} symbols · imported {when}",
            if self.project.is_empty() {
                "Variables"
            } else {
                &self.project
            },
            self.count
        ))
    }
}

/// Maps a schema type class (`Bool`, `Int`, `Real`, `String`, …) of a
/// property to the symbol type filter.
pub fn filter_for(type_class: &str) -> TypeFilter {
    let t = type_class.to_ascii_lowercase();
    match t.as_str() {
        "bool" | "bit" => TypeFilter::Bool,
        "real" | "lreal" => TypeFilter::Numeric,
        "string" | "wstring" => TypeFilter::String,
        "time" | "ltime" | "date" | "dateandtime" | "dt" | "timeofday" | "tod" => {
            TypeFilter::TimeOrDate
        }
        "sint" | "int" | "dint" | "lint" | "usint" | "uint" | "udint" | "ulint" | "byte"
        | "word" | "dword" | "lword" => TypeFilter::Numeric,
        _ => TypeFilter::Any,
    }
}

/// The filter for property `id` of type class `type_class`: text and tooltip
/// variables take any scalar (the `%` format converts), the rest per class.
pub fn filter_for_prop(id: u32, type_class: &str) -> TypeFilter {
    use visusys_model::ids;
    if id == ids::TEXT_VARIABLE || id == ids::TOOLTIP_VARIABLE {
        TypeFilter::Any
    } else {
        filter_for(type_class)
    }
}

/// Completion context for a property.
pub fn completion_context(
    filter: TypeFilter,
    write: bool,
    page: Option<&str>,
) -> CompletionContext {
    CompletionContext {
        visu: page.map(str::to_string),
        expected: filter,
        purpose: if write { Purpose::Write } else { Purpose::Read },
        include_hidden: false,
    }
}

/// Validation of an expression: `None` = fine (or nothing to check),
/// `Some((is_error, message))` otherwise.
pub fn validate(
    index: &SymbolIndex,
    text: &str,
    filter: TypeFilter,
    write: bool,
) -> Option<(bool, String)> {
    let t = text.trim();
    if t.is_empty() || visusys_model::props::expression_is_empty(t) {
        return None;
    }
    let ctx = if write {
        ExprContext::write(filter)
    } else {
        ExprContext::read(filter)
    };
    let a = index.analyze(t, &ctx);
    let d = a.diagnostics.first()?;
    let err = d.severity == visusys_symbols::Severity::Error;
    Some((err, d.message.clone()))
}
