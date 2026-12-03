//! The binding validation / lint engine.
//!
//! A [`Rule`] has a stable id (`binding-unknown-symbol`, …), a default
//! [`Level`], a description, and checks one page at a time, producing
//! [`Finding`]s with an element locator and, where possible, an auto-fix
//! ([`Fix`], a ready [`Plan`]). [`run`] applies the per-rule
//! configuration (off/info/warning/error), skips rules whose inputs are
//! missing (symbols, a text measurer, the full list of visualizations) and
//! returns the findings sorted stably (page order, z-order, rule id,
//! location, message) for snapshot tests and UIs.

mod rules;

use std::collections::{BTreeMap, HashMap, HashSet};

use visusys_model::geometry::Rect;
use visusys_model::{Document, ElemId, FontValue, Page, PageId};
use visusys_schema::ResolvedStyle;
use visusys_symbols::SymbolIndex;

use crate::plan::Plan;
use crate::scope::{self, Scope};

pub use rules::all_rules;

/// Severity of a finding (or `Off` to disable a rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Rule disabled.
    Off,
    /// Hint.
    Info,
    /// Probably wrong.
    Warning,
    /// Definitely wrong (CODESYS would reject it or it cannot work).
    Error,
}

impl Level {
    /// Lower-case name (`info`, `warning`, `error`, `off`).
    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }

    /// Parses `off` / `info` / `warn` / `warning` / `error`.
    pub fn parse(s: &str) -> Option<Level> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Level::Off,
            "info" | "hint" => Level::Info,
            "warn" | "warning" => Level::Warning,
            "error" | "err" => Level::Error,
            _ => return None,
        })
    }
}

/// An auto-fix: a plan the user can apply from the finding.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    /// Button text (`Use style colour "BasicElement-Fill-Color"`).
    pub label: String,
    /// The plan.
    pub plan: Plan,
}

/// One lint result.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Rule id.
    pub rule: &'static str,
    /// Severity.
    pub level: Level,
    /// Page.
    pub page: PageId,
    /// Page name.
    pub page_name: String,
    /// Element (`None` for page-level findings).
    pub element: Option<ElemId>,
    /// Element name.
    pub element_name: String,
    /// Location inside the element (member path, binding label …).
    pub location: String,
    /// Message.
    pub message: String,
    /// Auto-fix.
    pub fix: Option<Fix>,
    /// z-order index (for sorting).
    pub(crate) z: usize,
}

/// Measures text for the text-overflow rule (the renderer implements it).
pub trait TextMeasurer {
    /// Width and height in pixels of one line of `text` in `font`.
    fn measure(&self, text: &str, font: &FontValue) -> (f64, f64);
}

/// Inputs of a lint run.
pub struct LintContext<'a> {
    /// The document.
    pub doc: &'a Document,
    /// Symbols of the project (rules that need them are skipped without).
    pub symbols: Option<&'a SymbolIndex>,
    /// Text measurement (the overflow rule is skipped without).
    pub measurer: Option<&'a dyn TextMeasurer>,
    /// The document holds every visualization of the project (then
    /// references to pages that are not in it are reported even without
    /// symbols).
    pub document_is_complete: bool,
}

impl<'a> LintContext<'a> {
    /// A context without symbols or measurer.
    pub fn new(doc: &'a Document) -> Self {
        LintContext {
            doc,
            symbols: None,
            measurer: None,
            document_is_complete: false,
        }
    }
}

/// Per-rule configuration and scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LintOptions {
    /// Level overrides by rule id (missing = the rule's default).
    pub levels: BTreeMap<String, Level>,
    /// Where to look (`None` = the whole document).
    pub scope: Option<Scope>,
}

/// The result of [`run`].
#[derive(Clone, Debug, PartialEq)]
pub struct LintReport {
    /// Findings, sorted.
    pub findings: Vec<Finding>,
    /// Rules that did not run and why.
    pub skipped: Vec<(&'static str, String)>,
}

impl LintReport {
    /// Number of findings per rule id.
    pub fn counts(&self) -> BTreeMap<&'static str, usize> {
        let mut m = BTreeMap::new();
        for f in &self.findings {
            *m.entry(f.rule).or_insert(0) += 1;
        }
        m
    }

    /// One line per finding (`level rule page/element [location]: message`)
    /// — stable text for snapshots and the CLI.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for f in &self.findings {
            s.push_str(&format!(
                "{} {} {}/{}",
                f.level.name(),
                f.rule,
                f.page_name,
                f.element_name
            ));
            if !f.location.is_empty() {
                s.push_str(&format!(" [{}]", f.location));
            }
            s.push_str(": ");
            s.push_str(&f.message);
            if let Some(fx) = &f.fix {
                s.push_str(&format!(" (fix: {})", fx.label));
            }
            s.push('\n');
        }
        s
    }
}

/// What a rule needs besides the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Needs {
    /// Symbols.
    pub symbols: bool,
    /// A text measurer.
    pub measurer: bool,
    /// The complete list of visualizations (symbols or a complete
    /// document).
    pub visu_list: bool,
}

/// A lint rule.
pub trait Rule: Send + Sync {
    /// Stable id (kebab-case).
    fn id(&self) -> &'static str;
    /// One-line description of what is checked.
    fn description(&self) -> &'static str;
    /// Default severity.
    fn default_level(&self) -> Level;
    /// Required inputs.
    fn needs(&self) -> Needs {
        Needs::default()
    }
    /// Checks one page; findings carry the rule's default level (or a
    /// per-finding level), the engine applies the configuration.
    fn check(&self, pc: &PageCx<'_>, out: &mut Vec<Finding>);
}

/// Everything a rule sees while checking one page.
pub struct PageCx<'a> {
    /// The run context.
    pub cx: &'a LintContext<'a>,
    /// The page.
    pub page: &'a Page,
    /// Element ids in pre-order (back to front), locked/hidden included.
    pub order: Vec<ElemId>,
    z: HashMap<ElemId, usize>,
    bounds: HashMap<ElemId, Rect>,
    /// Names of the visualizations known to exist (lower case), if known.
    pub visus: Option<&'a HashSet<String>>,
    /// The project style (for style-colour rules).
    pub style: Option<&'a ResolvedStyle>,
    pub(crate) cache: &'a Cache,
}

type AnalysisKey = (PageId, String, bool, visusys_symbols::TypeFilter);

/// Document-wide data computed once per run.
#[derive(Default)]
pub(crate) struct Cache {
    pub(crate) kinds: crate::bindings::KindCache,
    /// Page interfaces + project symbols (see [`crate::scoped`]).
    pub(crate) app: std::sync::OnceLock<Option<visusys_symbols::model::AppModel>>,
    /// Analyses per (page, text, write target, expected type).
    pub(crate) analyses: std::cell::RefCell<HashMap<AnalysisKey, visusys_symbols::ExprAnalysis>>,
    pub(crate) named_colors: std::sync::OnceLock<HashMap<(String, u32, u32), String>>,
}

impl<'a> PageCx<'a> {
    fn new(
        cx: &'a LintContext<'a>,
        page: &'a Page,
        visus: Option<&'a HashSet<String>>,
        style: Option<&'a ResolvedStyle>,
        cache: &'a Cache,
    ) -> Self {
        let order = page.all_ids();
        let z = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let bounds = order
            .iter()
            .filter_map(|&id| {
                page.absolute_bounds(id)
                    .map(|b| (id, scope::snap_bounds(b)))
            })
            .collect();
        PageCx {
            cx,
            page,
            order,
            z,
            bounds,
            visus,
            style,
            cache,
        }
    }

    /// Page-absolute rotation-aware bounds.
    pub fn bounds(&self, id: ElemId) -> Option<Rect> {
        self.bounds.get(&id).copied()
    }

    /// z-order index.
    pub fn z(&self, id: ElemId) -> usize {
        self.z.get(&id).copied().unwrap_or(usize::MAX)
    }

    /// A finding for an element.
    pub fn finding(
        &self,
        rule: &'static str,
        level: Level,
        id: Option<ElemId>,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Finding {
        let element_name = id
            .and_then(|i| self.page.element(i))
            .map(visusys_model::access::display_name)
            .unwrap_or_default();
        Finding {
            rule,
            level,
            page: self.page.id(),
            page_name: self.page.name().to_string(),
            element: id,
            element_name,
            location: location.into(),
            message: message.into(),
            fix: None,
            z: id.map_or(0, |i| self.z(i)),
        }
    }

    /// `true` if a visualization of this name is known to exist (library
    /// visualizations — names with a dot — always count as existing).
    /// `None` if the list of visualizations is unknown.
    pub fn visu_exists(&self, name: &str) -> Option<bool> {
        let n = name.trim();
        if n.contains('.') {
            return Some(true);
        }
        self.visus.map(|v| v.contains(&n.to_ascii_lowercase()))
    }
}

/// Runs the lint rules.
pub fn run(cx: &LintContext<'_>, opts: &LintOptions) -> LintReport {
    run_rules(cx, opts, &all_rules())
}

/// Runs the given rules (custom rule sets).
pub fn run_rules(cx: &LintContext<'_>, opts: &LintOptions, rules: &[Box<dyn Rule>]) -> LintReport {
    let doc = cx.doc;
    let visus: Option<HashSet<String>> = if cx.symbols.is_some() || cx.document_is_complete {
        let mut s: HashSet<String> = doc
            .pages()
            .iter()
            .map(|p| p.name().to_ascii_lowercase())
            .collect();
        if let Some(ix) = cx.symbols {
            s.extend(ix.app().visus.iter().map(|v| v.name.to_ascii_lowercase()));
        }
        Some(s)
    } else {
        None
    };
    let style = doc
        .schema()
        .style(doc.settings.style.as_deref().unwrap_or("Flat style"));
    let mut skipped = Vec::new();
    let mut active: Vec<(&dyn Rule, Option<Level>)> = Vec::new();
    for r in rules {
        let cfg = opts.levels.get(r.id()).copied();
        if cfg.unwrap_or(r.default_level()) == Level::Off {
            skipped.push((r.id(), "disabled".to_string()));
            continue;
        }
        let n = r.needs();
        if n.symbols && cx.symbols.is_none() {
            skipped.push((r.id(), "no symbols loaded".to_string()));
            continue;
        }
        if n.measurer && cx.measurer.is_none() {
            skipped.push((r.id(), "no text measurement available".to_string()));
            continue;
        }
        if n.visu_list && visus.is_none() {
            skipped.push((
                r.id(),
                "the list of visualizations is unknown (load symbols)".to_string(),
            ));
            continue;
        }
        active.push((r.as_ref(), cfg));
    }
    let in_scope: Option<HashSet<(PageId, ElemId)>> = opts
        .scope
        .as_ref()
        .map(|s| scope::elements(doc, s).into_iter().collect());
    let scope_pages: Option<HashSet<PageId>> = opts
        .scope
        .as_ref()
        .map(|s| scope::pages(doc, s).into_iter().collect());
    let mut findings = Vec::new();
    let cache = Cache::default();
    let page_index: HashMap<PageId, usize> = doc
        .pages()
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id(), i))
        .collect();
    for page in doc.pages() {
        if scope_pages
            .as_ref()
            .is_some_and(|s| !s.contains(&page.id()))
        {
            continue;
        }
        let pc = PageCx::new(cx, page, visus.as_ref(), style.as_ref(), &cache);
        for (r, cfg) in &active {
            let mut out = Vec::new();
            r.check(&pc, &mut out);
            for mut f in out {
                if let Some(l) = cfg {
                    f.level = *l;
                }
                if let (Some(set), Some(e)) = (&in_scope, f.element)
                    && !set.contains(&(page.id(), e))
                {
                    continue;
                }
                if let Some(e) = f.element
                    && scope::is_protected(page, e)
                {
                    continue;
                }
                findings.push(f);
            }
        }
    }
    findings.sort_by(|a, b| {
        let pa = page_index.get(&a.page).copied().unwrap_or(usize::MAX);
        let pb = page_index.get(&b.page).copied().unwrap_or(usize::MAX);
        (pa, a.z, a.rule, &a.location, &a.message).cmp(&(pb, b.z, b.rule, &b.location, &b.message))
    });
    LintReport { findings, skipped }
}
