//! VisuSYS checks: `visusys_edit::lint` on a persistent background thread
//! (the UI never waits for it), debounced after edits and symbol imports,
//! with GDI+ text measurement from `visusys-render` for the overflow rule.
//! Findings become Messages of the source *VisuSYS checks* with element,
//! location and an optional quick fix.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};

use visusys_edit::lint::{self, Fix, Level, LintContext, LintOptions, LintReport};
use visusys_model::Document;
use visusys_symbols::SymbolIndex;

use crate::app::AppState;
use crate::messages::{Message, Severity, Source};

/// Debounce after an edit.
const DEBOUNCE: Duration = Duration::from_millis(700);

struct Job {
    seq: u64,
    doc: Document,
    symbols: Option<Arc<SymbolIndex>>,
    opts: LintOptions,
}

struct Done {
    seq: u64,
    revision: u64,
    report: LintReport,
    millis: u128,
}

/// Result summary of the last run (status bar, Messages title).
#[derive(Clone, Debug)]
pub struct LastCheck {
    /// When it finished.
    pub at: SystemTime,
    /// Errors.
    pub errors: usize,
    /// Warnings.
    pub warnings: usize,
    /// Infos.
    pub infos: usize,
    /// Run time.
    pub millis: u128,
    /// Rules skipped (missing symbols / measurer) with the reason.
    pub skipped: Vec<String>,
    /// Document revision checked.
    pub revision: u64,
}

/// Check state.
#[derive(Default)]
pub struct ChecksState {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Done>>,
    running: Option<u64>,
    seq: u64,
    due: Option<Instant>,
    seen: Option<(u64, usize)>,
    /// Last finished run.
    pub last: Option<LastCheck>,
    /// Quick fixes of the current findings (`Message::fix` indexes).
    pub fixes: Vec<Fix>,
}

impl ChecksState {
    /// `true` while a run is pending or running.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.due.is_some()
    }

    /// Status bar text ("2 errors, 1 warning" / "OK" / "not run").
    pub fn summary(&self) -> String {
        match &self.last {
            None if self.busy() => "running…".into(),
            None => "not run".into(),
            Some(l) if l.errors + l.warnings + l.infos == 0 => "no findings".into(),
            Some(l) => {
                let mut parts = Vec::new();
                if l.errors > 0 {
                    parts.push(format!("{} error(s)", l.errors));
                }
                if l.warnings > 0 {
                    parts.push(format!("{} warning(s)", l.warnings));
                }
                if l.infos > 0 {
                    parts.push(format!("{} info", l.infos));
                }
                parts.join(", ")
            }
        }
    }
}

/// The configured rule levels.
pub fn options(state: &AppState) -> LintOptions {
    let levels: BTreeMap<String, Level> = state
        .settings
        .lint_levels
        .iter()
        .filter_map(|(k, v)| Level::parse(v).map(|l| (k.clone(), l)))
        .collect();
    LintOptions {
        levels,
        scope: None,
    }
}

/// Requests a run: `now` = immediately (Check Visualization), else after
/// the debounce (automatic runs only when enabled in Options).
pub fn request(state: &mut AppState, now: bool) {
    if state.project.is_none() {
        return;
    }
    if !now && !state.settings.lint_auto {
        return;
    }
    let at = if now {
        Instant::now()
    } else {
        Instant::now() + DEBOUNCE
    };
    state.checks.due = Some(state.checks.due.map_or(at, |d| d.min(at)));
    if let Some(c) = &state.ctx {
        c.request_repaint_after(DEBOUNCE);
    }
    if now {
        // an explicit run is not postponed by the edit debounce
        state.checks.seen = Some(change_key(state));
        state.messages.source = Some(Source::Lint);
        poll(state);
    }
}

fn change_key(state: &AppState) -> (u64, usize) {
    (
        state.project.as_ref().map_or(0, |p| p.doc.revision()),
        state
            .symbols
            .index()
            .map_or(0, |i| Arc::as_ptr(&i) as usize),
    )
}

/// Runs a check synchronously and returns the report (copy guard, tests).
pub fn run_now(state: &AppState) -> Option<LintReport> {
    let p = state.project.as_ref()?;
    let symbols = state.symbols.index();
    let opts = options(state);
    Some(run_job(&p.doc, symbols.as_deref(), &opts, None))
}

fn run_job(
    doc: &Document,
    symbols: Option<&SymbolIndex>,
    opts: &LintOptions,
    measurer: Option<&dyn lint::TextMeasurer>,
) -> LintReport {
    let mut cx = LintContext::new(doc);
    cx.symbols = symbols;
    cx.measurer = measurer;
    lint::run(&cx, opts)
}

fn worker(wake: Option<egui::Context>) -> (Sender<Job>, Receiver<Done>) {
    let (tx, rx) = channel::<Job>();
    let (dtx, drx) = channel::<Done>();
    let _ = std::thread::Builder::new()
        .name("visusys-checks".into())
        .spawn(move || {
            #[cfg(feature = "gdi-render")]
            let gdip = visusys_render::gdip::Gdip::new().ok();
            #[cfg(feature = "gdi-render")]
            let measurer = gdip.as_ref().map(gdi::GdiMeasurer::new);
            while let Ok(mut job) = rx.recv() {
                // only the newest queued job matters
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                let t = Instant::now();
                #[cfg(feature = "gdi-render")]
                let m: Option<&dyn lint::TextMeasurer> =
                    measurer.as_ref().map(|m| m as &dyn lint::TextMeasurer);
                #[cfg(not(feature = "gdi-render"))]
                let m: Option<&dyn lint::TextMeasurer> = None;
                let report = run_job(&job.doc, job.symbols.as_deref(), &job.opts, m);
                let done = Done {
                    seq: job.seq,
                    revision: job.doc.revision(),
                    report,
                    millis: t.elapsed().as_millis(),
                };
                if dtx.send(done).is_err() {
                    break;
                }
                if let Some(c) = &wake {
                    c.request_repaint();
                }
            }
        });
    (tx, drx)
}

/// Schedules automatic runs after edits, dispatches due runs and collects
/// results (called every frame).
pub fn poll(state: &mut AppState) {
    let Some(p) = state.project.as_ref() else {
        return;
    };
    // automatic: the document or the symbols changed
    let key = change_key(state);
    if state.checks.seen != Some(key) {
        let first = state.checks.seen.is_none();
        state.checks.seen = Some(key);
        if state.settings.lint_auto {
            let at = Instant::now() + if first { Duration::ZERO } else { DEBOUNCE };
            state.checks.due = Some(state.checks.due.map_or(at, |d| d.max(at)));
        }
    }
    // dispatch
    if let Some(due) = state.checks.due
        && Instant::now() >= due
        && state.checks.running.is_none()
    {
        state.checks.due = None;
        if state.checks.tx.is_none() {
            let (tx, rx) = worker(state.ctx.clone());
            state.checks.tx = Some(tx);
            state.checks.rx = Some(rx);
        }
        state.checks.seq += 1;
        let job = Job {
            seq: state.checks.seq,
            doc: p.doc.clone(),
            symbols: state.symbols.index(),
            opts: options(state),
        };
        if let Some(tx) = &state.checks.tx
            && tx.send(job).is_ok()
        {
            state.checks.running = Some(state.checks.seq);
        }
    }
    // collect (tests wait for the worker so results are deterministic)
    let done = match &state.checks.rx {
        Some(rx) if state.checks.running.is_some() => {
            if state.sync_render {
                rx.recv_timeout(Duration::from_secs(20)).ok()
            } else {
                rx.try_recv().ok()
            }
        }
        _ => None,
    };
    if let Some(d) = done
        && state.checks.running == Some(d.seq)
    {
        state.checks.running = None;
        apply_report(state, d);
    }
    if state.checks.busy()
        && let Some(c) = &state.ctx
    {
        c.request_repaint_after(Duration::from_millis(150));
    }
}

fn severity(l: Level) -> Option<Severity> {
    match l {
        Level::Error => Some(Severity::Error),
        Level::Warning => Some(Severity::Warning),
        Level::Info => Some(Severity::Info),
        Level::Off => None,
    }
}

fn apply_report(state: &mut AppState, d: Done) {
    state.messages.items.retain(|m| m.source != Source::Lint);
    state.messages.selected = None;
    state.checks.fixes.clear();
    let (mut e, mut w, mut i) = (0, 0, 0);
    for f in d.report.findings {
        let Some(sev) = severity(f.level) else {
            continue;
        };
        match sev {
            Severity::Error => e += 1,
            Severity::Warning => w += 1,
            Severity::Info => i += 1,
        }
        let mut m =
            Message::new(sev, Source::Lint, f.message.clone()).on_page(f.page, &f.page_name);
        if let Some(el) = f.element {
            m.element = Some((el, f.element_name.clone()));
            m.position = state
                .project
                .as_ref()
                .and_then(|p| p.doc.page(f.page))
                .and_then(|pg| pg.absolute_frame(el))
                .map(|r| (r.x, r.y));
        }
        m.rule = Some(f.rule.to_string());
        m.location = Some(f.location.clone()).filter(|s| !s.is_empty());
        if let Some(fix) = f.fix {
            m.fix = Some((state.checks.fixes.len(), fix.label.clone()));
            state.checks.fixes.push(fix);
        }
        // not through push(): findings are not log events
        state.messages.items.push(m);
    }
    state.checks.last = Some(LastCheck {
        at: SystemTime::now(),
        errors: e,
        warnings: w,
        infos: i,
        millis: d.millis,
        skipped: d
            .report
            .skipped
            .iter()
            .map(|(r, why)| format!("{r}: {why}"))
            .collect(),
        revision: d.revision,
    });
}

/// Applies the quick fix `k` of the current findings (one undo step) and
/// re-runs the checks.
pub fn apply_fix(state: &mut AppState, k: usize) {
    let Some(fix) = state.checks.fixes.get(k).cloned() else {
        return;
    };
    let stale = state
        .checks
        .last
        .as_ref()
        .zip(state.project.as_ref())
        .is_some_and(|(l, p)| l.revision != p.doc.revision());
    if stale {
        // the plan was made for an older document: re-check first
        state.status =
            "The document changed since the check — re-checking; apply the fix again.".into();
        request(state, true);
        return;
    }
    if state.apply_plan(Ok(fix.plan), false).is_some() {
        state.status = format!("Fixed: {}", fix.label);
        request(state, true);
    }
}

/// Findings that block a clean copy (used by *Check before copy*):
/// `(errors, warnings)` of the elements in `ids` on `page`.
pub fn copy_findings(
    state: &AppState,
    page: visusys_model::PageId,
    ids: &[visusys_model::ElemId],
) -> (usize, usize) {
    let Some(p) = state.project.as_ref() else {
        return (0, 0);
    };
    let mut opts = options(state);
    opts.scope = Some(visusys_edit::Scope::Selection {
        page,
        ids: ids.to_vec(),
    });
    let symbols = state.symbols.index();
    let report = run_job(&p.doc, symbols.as_deref(), &opts, None);
    let mut c = (0, 0);
    for f in report.findings.iter().filter(|f| {
        f.page == page
            && f.element
                .is_some_and(|e| ids.is_empty() || ids.contains(&e))
    }) {
        match f.level {
            Level::Error => c.0 += 1,
            Level::Warning => c.1 += 1,
            _ => {}
        }
    }
    c
}

#[cfg(feature = "gdi-render")]
mod gdi {
    use std::cell::RefCell;

    use visusys_edit::lint::TextMeasurer;
    use visusys_model::FontValue;
    use visusys_render::gdip::Gdip;
    use visusys_render::paint::Painter;
    use visusys_render::scene::{FontSpec, HAlign, TextFormat, TextOp, VAlign};
    use visusys_render::{Argb, Rect};

    /// GDI+ text measurement (the same layout the canvas uses).
    pub struct GdiMeasurer<'g> {
        painter: RefCell<Painter<'g>>,
    }

    impl<'g> GdiMeasurer<'g> {
        pub fn new(g: &'g Gdip) -> Self {
            GdiMeasurer {
                painter: RefCell::new(Painter::new(g)),
            }
        }
    }

    impl TextMeasurer for GdiMeasurer<'_> {
        fn measure(&self, text: &str, font: &FontValue) -> (f64, f64) {
            let op = TextOp {
                text: text.to_string(),
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100_000.0,
                    h: 100_000.0,
                },
                font: FontSpec {
                    family: if font.family.trim().is_empty() {
                        "Arial".into()
                    } else {
                        font.family.clone()
                    },
                    size_px: f64::from(font.size.max(1)),
                    style: font.style,
                },
                color: Argb::BLACK,
                h: HAlign::Left,
                v: VAlign::Top,
                format: TextFormat::Clip,
            };
            match self.painter.borrow_mut().measure_text(&op) {
                Ok((r, _)) => (r.w, r.h),
                // fall back to an estimate rather than skipping the rule
                Err(_) => (
                    text.chars().count() as f64 * f64::from(font.size.max(1)) * 0.55,
                    f64::from(font.size.max(1)) * 1.2,
                ),
            }
        }
    }
}
