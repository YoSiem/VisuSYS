//! Symbol index for the UI: flat + hierarchical symbol list and completion.
//!
//! [`SymbolIndex::build`] expands every root (programs, GVLs, IO variables, visu interfaces)
//! into a tree of variable paths. Arrays of structured elements are expanded once at their
//! first index (`GVL.aPumps[1].xRun`), pointers are not followed, references are followed
//! implicitly, `EXTENDS` chains are flattened, recursion is cut by a type-cycle guard and a
//! depth limit.
//!
//! [`SymbolIndex::complete`] serves two modes:
//! * **global fuzzy search** (`pumpsoll` → `GVL_Visu.visu_rPumpeSoll`) over all indexed paths,
//!   using `nucleo-matcher` plus a character-set prefilter;
//! * **member completion** after a dot (`PLC_PRG.fbPump.`), resolved through the model so
//!   it also works below the index depth limit, on array elements (`arr[3].`), enums and
//!   library namespaces.
//!
//! Ranking: exact > prefix > word boundary > fuzzy; inside a tier the nucleo score, depth and
//! length decide. For input targets ([`Purpose::Write`]) writable symbols and `visu_`-prefixed
//! names are boosted and read-only ones sink to the end.

use crate::analysis::{ExprAnalysis, ExprContext, analyze_expression};
use crate::ast::VarKind;
use crate::model::{AppModel, DefKind, Member, SymbolModel};
use crate::resolve::{Access, ReadOnlyReason, ResolveContext, Target, resolve_str};
use crate::types::{Compat, Ty, TypeClass, TypeFilter, TypeId};
use nucleo_matcher::{Config, Matcher, Utf32Str, Utf32String};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Options for [`SymbolIndex::build`].
#[derive(Debug, Clone)]
pub struct IndexOptions {
    /// Maximum nesting below a root.
    pub max_depth: usize,
    /// Hard cap on the number of entries.
    pub max_entries: usize,
    /// Include members hidden by `{attribute 'hide'}` etc.
    pub include_hidden: bool,
    /// Expand arrays of structured elements at their first index.
    pub expand_arrays: bool,
}

impl Default for IndexOptions {
    fn default() -> Self {
        IndexOptions {
            max_depth: 8,
            max_entries: 1_000_000,
            include_hidden: false,
            expand_arrays: true,
        }
    }
}

/// Kind of an index entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    /// PROGRAM instance (root).
    Program,
    /// GVL (root container).
    Gvl,
    /// Visualization interface (root container, not insertable).
    Visu,
    /// Global variable.
    Global,
    /// IO-created variable.
    Io,
    /// Visu interface variable.
    VisuVariable,
    /// Member of a struct / FB / program.
    Member,
    /// Array element template (`arr[1]`).
    Element,
}

/// One entry of the index.
#[derive(Debug, Clone)]
pub struct SymbolEntry {
    /// Full insertable path, e.g. `PLC_PRG.fbPump.xRun`.
    pub path: String,
    /// Byte offset of the last segment in `path`.
    pub name_start: usize,
    /// Parent entry.
    pub parent: Option<usize>,
    /// Kind.
    pub kind: SymbolKind,
    /// Type.
    pub ty: Ty,
    /// Type display name.
    pub type_name: String,
    /// Type class.
    pub class: TypeClass,
    /// Write access.
    pub access: Access,
    /// False below an opaque type.
    pub verified: bool,
    /// Documentation.
    pub doc: Option<String>,
    /// Hidden by attribute (only present with `include_hidden`).
    pub hidden: bool,
    /// Depth (roots are 0).
    pub depth: usize,
    /// Visu scope: entry is only visible when editing this visu (index into `AppModel::visus`).
    pub visu: Option<usize>,
    /// Whether it can be inserted as a binding (false for visu containers).
    pub insertable: bool,
    /// Lies below an array element template.
    pub via_array: bool,
    haystack: Utf32String,
    lower: Box<str>,
    mask: u64,
    visu_prefixed: bool,
}

impl SymbolEntry {
    /// Last path segment.
    pub fn name(&self) -> &str {
        &self.path[self.name_start..]
    }

    /// True for scalar values (leaves of the tree).
    pub fn is_leaf(&self) -> bool {
        self.class.is_scalar()
            || self.class == TypeClass::Unknown
            || self.class == TypeClass::Pointer
    }
}

/// Why a completion is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchTier {
    /// Fuzzy subsequence match.
    Fuzzy = 1,
    /// Match at a word boundary (`_`, `.`, camelCase) or acronym.
    WordBoundary = 2,
    /// Prefix of the name or the path.
    Prefix = 3,
    /// Exact name.
    Exact = 4,
}

/// What the binding is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Purpose {
    /// Value is read (display, colour, visibility …).
    #[default]
    Read,
    /// Value is written by the visu (input target: tap/toggle/write variable).
    Write,
}

/// Context of a completion query.
#[derive(Debug, Clone, Default)]
pub struct CompletionContext {
    /// Visu being edited (its interface variables are in scope).
    pub visu: Option<String>,
    /// Expected type class.
    pub expected: TypeFilter,
    /// Read or write.
    pub purpose: Purpose,
    /// Offer hidden members too.
    pub include_hidden: bool,
}

/// Kind of a completion item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompletionKind {
    /// Variable or member.
    Variable,
    /// PROGRAM instance.
    Program,
    /// GVL.
    Gvl,
    /// Enum literal.
    EnumValue,
    /// Type name.
    Type,
    /// Library namespace.
    Namespace,
}

/// One completion proposal.
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    /// Text to show (member name in member mode, full path in global mode).
    pub label: String,
    /// Full text to insert in place of `replace`.
    pub insert_text: String,
    /// Byte range of the typed text to replace.
    pub replace: std::ops::Range<usize>,
    /// Type display name.
    pub detail: String,
    /// Kind.
    pub kind: CompletionKind,
    /// Documentation.
    pub doc: Option<String>,
    /// Writable.
    pub writable: bool,
    /// Verified (not below an opaque type).
    pub verified: bool,
    /// Has members to drill into.
    pub has_children: bool,
    /// Match tier.
    pub tier: MatchTier,
    /// Ranking score (higher is better).
    pub score: i64,
    /// Char indices of `label` that matched (for highlighting).
    pub highlight: Vec<u32>,
}

/// The searchable symbol index of one application.
#[derive(Debug, Clone)]
pub struct SymbolIndex {
    model: Arc<SymbolModel>,
    app: usize,
    entries: Vec<SymbolEntry>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    by_path: HashMap<String, usize>,
    /// True if `max_entries` stopped the expansion.
    pub truncated: bool,
}

fn char_mask(s: &str) -> u64 {
    let mut m = 0u64;
    for b in s.bytes() {
        let bit = match b {
            b'a'..=b'z' => b - b'a',
            b'A'..=b'Z' => b - b'A',
            b'0'..=b'9' => 26 + (b - b'0'),
            b'_' => 36,
            b'.' => 37,
            b'[' | b']' => 38,
            _ => 39,
        };
        m |= 1 << bit;
    }
    m
}

fn is_visu_prefixed(path: &str) -> bool {
    path.split(['.', '[']).any(|seg| {
        let s = seg.as_bytes();
        s.len() > 5 && s[..5].eq_ignore_ascii_case(b"visu_")
    })
}

thread_local! {
    static MATCHER: RefCell<Matcher> = RefCell::new(Matcher::new(Config::DEFAULT));
}

impl SymbolIndex {
    /// Builds the index of application `app` of `model`.
    pub fn build(model: Arc<SymbolModel>, app: usize, opts: &IndexOptions) -> SymbolIndex {
        let mut b = IndexBuilder {
            app: &model.apps[app],
            opts,
            entries: Vec::new(),
            children: Vec::new(),
            roots: Vec::new(),
            truncated: false,
        };
        b.build();
        let IndexBuilder {
            entries,
            children,
            roots,
            truncated,
            ..
        } = b;
        let mut by_path = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            if e.insertable {
                by_path.entry(e.lower.to_string()).or_insert(i);
            }
        }
        SymbolIndex {
            model,
            app,
            entries,
            children,
            roots,
            by_path,
            truncated,
        }
    }

    /// The model.
    pub fn model(&self) -> &Arc<SymbolModel> {
        &self.model
    }

    /// The application model.
    pub fn app(&self) -> &AppModel {
        &self.model.apps[self.app]
    }

    /// All entries (flat access).
    pub fn entries(&self) -> &[SymbolEntry] {
        &self.entries
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True if empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of leaf (scalar) entries.
    pub fn leaf_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.is_leaf() && e.insertable)
            .count()
    }

    /// Root entries (programs, GVLs, visu interfaces).
    pub fn roots(&self) -> &[usize] {
        &self.roots
    }

    /// Children of an entry (hierarchical access).
    pub fn children(&self, id: usize) -> &[usize] {
        self.children.get(id).map_or(&[], |v| v.as_slice())
    }

    /// Entry by id.
    pub fn entry(&self, id: usize) -> &SymbolEntry {
        &self.entries[id]
    }

    /// Finds an entry by its path (case-insensitive).
    pub fn find(&self, path: &str) -> Option<usize> {
        self.by_path.get(&path.to_ascii_lowercase()).copied()
    }

    /// Analyses a binding expression in this application (see [`analyze_expression`]).
    pub fn analyze(&self, text: &str, ctx: &ExprContext) -> ExprAnalysis {
        analyze_expression(self.app(), text, ctx)
    }

    /// Completion for `typed_text` (the text left of the caret).
    pub fn complete(
        &self,
        ctx: &CompletionContext,
        typed_text: &str,
        limit: usize,
    ) -> Vec<Completion> {
        if limit == 0 {
            return Vec::new();
        }
        let (start, in_index) = completion_start(typed_text);
        let query = &typed_text[start..];
        let mut ctx = ctx.clone();
        if in_index {
            ctx.expected = TypeFilter::Integer;
        }
        if let Some(dot) = last_top_level_dot(query) {
            let prefix = &query[..dot];
            let partial = &query[dot + 1..];
            if let Some(v) =
                self.complete_members(&ctx, prefix, partial, start..typed_text.len(), limit)
            {
                return v;
            }
        }
        self.complete_global(&ctx, query, start..typed_text.len(), limit)
    }

    fn complete_global(
        &self,
        ctx: &CompletionContext,
        query: &str,
        replace: std::ops::Range<usize>,
        limit: usize,
    ) -> Vec<Completion> {
        let app = self.app();
        let visu_idx = ctx.visu.as_deref().and_then(|v| {
            app.visus
                .iter()
                .position(|x| x.name.eq_ignore_ascii_case(v))
        });
        let q = query.trim();
        let qlower = q.to_ascii_lowercase();
        let qmask = char_mask(&qlower);
        let mut needle_buf = Vec::new();
        let needle = Utf32Str::new(&qlower, &mut needle_buf);
        let mut scored: Vec<(i64, usize, MatchTier)> = Vec::new();
        MATCHER.with(|m| {
            let mut m = m.borrow_mut();
            for (i, e) in self.entries.iter().enumerate() {
                if !e.insertable || e.visu.is_some() && e.visu != visu_idx {
                    continue;
                }
                if e.hidden && !ctx.include_hidden {
                    continue;
                }
                if qmask & !e.mask != 0 {
                    continue;
                }
                let compat = self.compat(ctx, e);
                if compat == Compat::No {
                    continue;
                }
                let (tier, base) = if q.is_empty() {
                    if e.depth > 1 {
                        continue;
                    }
                    (MatchTier::Prefix, 0i64)
                } else {
                    let Some(s) = m.fuzzy_match(e.haystack.slice(..), needle) else {
                        continue;
                    };
                    (tier_of(&qlower, &e.lower, e.name_start), i64::from(s))
                };
                let score = self.rank(ctx, e, tier, base, compat);
                scored.push((score, i, tier));
            }
        });
        let k = limit.min(scored.len());
        if k < scored.len() {
            scored.select_nth_unstable_by(k, |a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            scored.truncate(k);
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored
            .into_iter()
            .map(|(score, i, tier)| {
                let e = &self.entries[i];
                let mut hl = Vec::new();
                if !qlower.is_empty() {
                    MATCHER.with(|m| {
                        let mut nb = Vec::new();
                        let n = Utf32Str::new(&qlower, &mut nb);
                        m.borrow_mut()
                            .fuzzy_indices(e.haystack.slice(..), n, &mut hl);
                    });
                    hl.sort_unstable();
                    hl.dedup();
                }
                Completion {
                    label: e.path.clone(),
                    insert_text: e.path.clone(),
                    replace: replace.clone(),
                    detail: e.type_name.clone(),
                    kind: match e.kind {
                        SymbolKind::Program => CompletionKind::Program,
                        SymbolKind::Gvl => CompletionKind::Gvl,
                        _ => CompletionKind::Variable,
                    },
                    doc: e.doc.clone(),
                    writable: e.access.is_writable(),
                    verified: e.verified,
                    has_children: !self.children(i).is_empty(),
                    tier,
                    score,
                    highlight: hl,
                }
            })
            .collect()
    }

    fn compat(&self, ctx: &CompletionContext, e: &SymbolEntry) -> Compat {
        if ctx.expected == TypeFilter::Any {
            return Compat::Exact;
        }
        if !e.is_leaf() {
            return Compat::No;
        }
        check_filter(self.app(), &ctx.expected, e.class, &e.ty)
    }

    fn rank(
        &self,
        ctx: &CompletionContext,
        e: &SymbolEntry,
        tier: MatchTier,
        base: i64,
        compat: Compat,
    ) -> i64 {
        let mut s = tier as i64 * 1_000_000 + base * 20;
        s -= e.depth as i64 * 300;
        s -= e.path.len() as i64 * 10;
        if e.via_array {
            s -= 2_000;
        }
        if !e.verified {
            s -= 1_000;
        }
        match compat {
            Compat::Convertible => s -= 300_000,
            Compat::Unknown => s -= 100_000,
            _ => {}
        }
        if ctx.purpose == Purpose::Write {
            if e.access.is_writable() {
                if e.visu_prefixed {
                    s += 1_500_000;
                }
            } else {
                s -= 5_000_000;
            }
        }
        s
    }

    fn complete_members(
        &self,
        ctx: &CompletionContext,
        prefix: &str,
        partial: &str,
        replace: std::ops::Range<usize>,
        limit: usize,
    ) -> Option<Vec<Completion>> {
        let app = self.app();
        let rctx = ResolveContext {
            visu: ctx.visu.as_deref(),
        };
        let r = resolve_str(app, prefix.trim(), &rctx).ok()?;
        let prefix_text = r.canonical.clone();
        let mut cands: Vec<Candidate> = Vec::new();
        let base_writable = r.access.is_writable();
        match r.target {
            Target::Gvl(gi) => {
                for m in &app.gvls[gi].vars {
                    cands.push(Candidate::member(app, m, base_writable));
                }
            }
            Target::Type(id) => {
                let d = app.registry.get(id);
                if d.kind == DefKind::Enum {
                    for v in &d.enum_values {
                        cands.push(Candidate {
                            name: v.name.clone(),
                            detail: d.qualified_name(),
                            kind: CompletionKind::EnumValue,
                            doc: v.doc.clone(),
                            writable: false,
                            class: TypeClass::Enum,
                            ty: Ty::Def(id),
                            has_children: false,
                            hidden: false,
                        });
                    }
                }
            }
            Target::Library(li) => {
                let ns = &app.libraries[li].namespace;
                for (id, d) in app.registry.defs.iter().enumerate() {
                    if d.namespace.as_deref() == Some(ns.as_str()) {
                        cands.push(Candidate {
                            name: d.name.clone(),
                            detail: format!("{:?}", d.kind).to_ascii_uppercase(),
                            kind: CompletionKind::Type,
                            doc: d.doc.clone(),
                            writable: false,
                            class: TypeClass::Unknown,
                            ty: Ty::Def(id),
                            has_children: d.kind == DefKind::Enum,
                            hidden: false,
                        });
                    }
                }
                for m in &app.libraries[li].globals {
                    cands.push(Candidate::member(app, m, true));
                }
            }
            Target::Program(_) | Target::Value => {
                if !r.verified || r.ty.is_opaque() {
                    return Some(Vec::new());
                }
                for m in members_of(app, &r.ty) {
                    if !m.is_bindable() {
                        continue;
                    }
                    if m.property.as_ref().is_some_and(|p| p.monitoring.is_none())
                        && !ctx.include_hidden
                    {
                        continue;
                    }
                    let mut c = Candidate::member(app, m, base_writable);
                    if r.access == Access::ReadOnly(ReadOnlyReason::Constant) {
                        c.writable = false;
                    }
                    cands.push(c);
                }
            }
        }
        let plower = partial.trim().to_ascii_lowercase();
        let mut nb = Vec::new();
        let needle = Utf32Str::new(&plower, &mut nb);
        let mut out = Vec::new();
        MATCHER.with(|m| {
            let mut m = m.borrow_mut();
            for c in cands {
                if c.hidden && !ctx.include_hidden {
                    continue;
                }
                // type filter: leaves must fit; containers stay for navigation
                let compat = if ctx.expected == TypeFilter::Any || c.has_children {
                    Compat::Exact
                } else {
                    check_filter(app, &ctx.expected, c.class, &c.ty)
                };
                if compat == Compat::No {
                    continue;
                }
                let lower = c.name.to_ascii_lowercase();
                let mut hl = Vec::new();
                let (tier, base) = if plower.is_empty() {
                    (MatchTier::Prefix, 0)
                } else {
                    let mut hb = Vec::new();
                    let hay = Utf32Str::new(&lower, &mut hb);
                    match m.fuzzy_indices(hay, needle, &mut hl) {
                        Some(s) => (tier_of(&plower, &lower, 0), i64::from(s)),
                        None => continue,
                    }
                };
                let mut score = tier as i64 * 1_000_000 + base * 20 - c.name.len() as i64;
                if compat == Compat::Convertible {
                    score -= 300_000;
                }
                if ctx.purpose == Purpose::Write {
                    if c.writable {
                        if c.name.len() > 5 && c.name.as_bytes()[..5].eq_ignore_ascii_case(b"visu_")
                        {
                            score += 1_500_000;
                        }
                    } else if c.kind == CompletionKind::Variable && !c.has_children {
                        score -= 5_000_000;
                    }
                }
                out.push(Completion {
                    insert_text: format!("{prefix_text}.{}", c.name),
                    label: c.name,
                    replace: replace.clone(),
                    detail: c.detail,
                    kind: c.kind,
                    doc: c.doc,
                    writable: c.writable,
                    verified: true,
                    has_children: c.has_children,
                    tier,
                    score,
                    highlight: hl,
                });
            }
        });
        out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
        out.truncate(limit);
        Some(out)
    }
}

struct Candidate {
    name: String,
    detail: String,
    kind: CompletionKind,
    doc: Option<String>,
    writable: bool,
    class: TypeClass,
    ty: Ty,
    has_children: bool,
    hidden: bool,
}

impl Candidate {
    fn member(app: &AppModel, m: &Member, base_writable: bool) -> Candidate {
        let class = app.class_of(&m.ty);
        let writable = base_writable && !m.constant && m.property.as_ref().is_none_or(|p| p.set);
        Candidate {
            name: m.name.clone(),
            detail: app.type_name(&m.ty),
            kind: CompletionKind::Variable,
            doc: m.doc.clone(),
            writable,
            class,
            ty: m.ty.clone(),
            has_children: has_children(app, &m.ty),
            hidden: m.hidden,
        }
    }
}

/// Type-filter check; type names are only computed for [`TypeFilter::Named`].
fn check_filter(app: &AppModel, filter: &TypeFilter, class: TypeClass, ty: &Ty) -> Compat {
    match filter {
        TypeFilter::Named(_) => {
            let names = app.type_names(ty);
            let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
            filter.check(class, &refs)
        }
        _ => filter.check(class, &[]),
    }
}

/// Members visible through a value of type `ty` (references followed, inheritance flattened).
pub fn members_of<'a>(app: &'a AppModel, ty: &'a Ty) -> Vec<&'a Member> {
    let mut cur = app.unalias(ty);
    for _ in 0..8 {
        match cur {
            Ty::Reference(t) => cur = app.unalias(t),
            _ => break,
        }
    }
    match cur {
        Ty::Def(id) => match app.registry.get(*id).kind {
            DefKind::Struct
            | DefKind::Union
            | DefKind::FunctionBlock
            | DefKind::Program
            | DefKind::Interface => app.all_members(*id),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn has_children(app: &AppModel, ty: &Ty) -> bool {
    let mut cur = app.unalias(ty);
    for _ in 0..8 {
        match cur {
            Ty::Reference(t) => cur = app.unalias(t),
            Ty::Array { elem, .. } => cur = app.unalias(elem),
            _ => break,
        }
    }
    matches!(cur, Ty::Def(id) if matches!(app.registry.get(*id).kind,
        DefKind::Struct | DefKind::Union | DefKind::FunctionBlock | DefKind::Program | DefKind::Interface))
}

/// Start of the trailing path in `typed`, and whether it sits inside an unclosed `[`.
fn completion_start(typed: &str) -> (usize, bool) {
    let b = typed.as_bytes();
    let mut depth = 0i32;
    let mut i = b.len();
    while i > 0 {
        let c = b[i - 1];
        match c {
            b']' => depth += 1,
            b'[' => {
                if depth == 0 {
                    return (i, true);
                }
                depth -= 1;
            }
            b'.' | b'^' | b'_' => {}
            _ if c.is_ascii_alphanumeric() || c >= 0x80 => {}
            _ if depth > 0 => {}
            _ => break,
        }
        i -= 1;
    }
    // keep char boundary
    while i < b.len() && !typed.is_char_boundary(i) {
        i += 1;
    }
    (i, false)
}

fn last_top_level_dot(q: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut last = None;
    for (i, c) in q.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            '.' if depth == 0 => last = Some(i),
            _ => {}
        }
    }
    last
}

/// Ranks a match of `q` (lower-case) against `path` (lower-case) whose last segment starts at
/// `name_start`.
fn tier_of(q: &str, path: &str, name_start: usize) -> MatchTier {
    let name = &path[name_start.min(path.len())..];
    if name == q || path == q {
        return MatchTier::Exact;
    }
    if name.starts_with(q) || path.starts_with(q) {
        return MatchTier::Prefix;
    }
    // substring at a boundary (after '.', '_' or digit/letter change)
    let pb = path.as_bytes();
    let mut from = 0;
    while let Some(i) = path[from..].find(q) {
        let at = from + i;
        if at == 0 || matches!(pb[at - 1], b'.' | b'_' | b'[') {
            return MatchTier::WordBoundary;
        }
        from = at + 1;
        if from >= path.len() {
            break;
        }
    }
    MatchTier::Fuzzy
}

struct IndexBuilder<'a> {
    app: &'a AppModel,
    opts: &'a IndexOptions,
    entries: Vec<SymbolEntry>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    truncated: bool,
}

struct NewEntry {
    path: String,
    name_start: usize,
    kind: SymbolKind,
    ty: Ty,
    access: Access,
    verified: bool,
    doc: Option<String>,
    hidden: bool,
    visu: Option<usize>,
    insertable: bool,
    via_array: bool,
}

impl IndexBuilder<'_> {
    fn push(&mut self, parent: Option<usize>, depth: usize, n: NewEntry) -> Option<usize> {
        if self.entries.len() >= self.opts.max_entries {
            self.truncated = true;
            return None;
        }
        let id = self.entries.len();
        let lower = n.path.to_ascii_lowercase();
        let class = self.app.class_of(&n.ty);
        let type_name = match n.kind {
            SymbolKind::Gvl => "GVL".to_string(),
            SymbolKind::Visu => "VISU".to_string(),
            _ => self.app.type_name(&n.ty),
        };
        self.entries.push(SymbolEntry {
            haystack: Utf32String::from(lower.as_str()),
            mask: char_mask(&lower),
            visu_prefixed: is_visu_prefixed(&n.path),
            lower: lower.into_boxed_str(),
            path: n.path,
            name_start: n.name_start,
            parent,
            kind: n.kind,
            type_name,
            class,
            ty: n.ty,
            access: n.access,
            verified: n.verified,
            doc: n.doc,
            hidden: n.hidden,
            depth,
            visu: n.visu,
            insertable: n.insertable,
            via_array: n.via_array,
        });
        self.children.push(Vec::new());
        match parent {
            Some(p) => self.children[p].push(id),
            None => self.roots.push(id),
        }
        Some(id)
    }

    fn build(&mut self) {
        let app = self.app;
        for p in &app.programs {
            let d = app.registry.get(*p);
            let Some(id) = self.push(
                None,
                0,
                NewEntry {
                    path: d.name.clone(),
                    name_start: 0,
                    kind: SymbolKind::Program,
                    ty: Ty::Def(*p),
                    access: Access::ReadWrite,
                    verified: true,
                    doc: d.doc.clone(),
                    hidden: false,
                    visu: None,
                    insertable: true,
                    via_array: false,
                },
            ) else {
                return;
            };
            let mut stack = Vec::new();
            self.expand_members(
                id,
                &d.name.clone(),
                &Ty::Def(*p),
                1,
                &mut stack,
                None,
                Access::ReadWrite,
                true,
                false,
            );
        }
        for (gi, g) in app.gvls.iter().enumerate() {
            let Some(gid) = self.push(
                None,
                0,
                NewEntry {
                    path: g.name.clone(),
                    name_start: 0,
                    kind: SymbolKind::Gvl,
                    ty: Ty::Opaque {
                        name: g.name.clone(),
                        library: None,
                    },
                    access: Access::ReadOnly(ReadOnlyReason::Constant),
                    verified: true,
                    doc: None,
                    hidden: false,
                    visu: None,
                    insertable: false,
                    via_array: false,
                },
            ) else {
                return;
            };
            let _ = gi;
            for m in &g.vars {
                if m.hidden && !self.opts.include_hidden {
                    continue;
                }
                let (path, name_start) = if g.synthetic {
                    (m.name.clone(), 0)
                } else {
                    (format!("{}.{}", g.name, m.name), g.name.len() + 1)
                };
                let access = if m.constant {
                    Access::ReadOnly(ReadOnlyReason::Constant)
                } else {
                    Access::ReadWrite
                };
                let kind = if g.synthetic {
                    SymbolKind::Io
                } else {
                    SymbolKind::Global
                };
                self.member_entry(gid, 1, path, name_start, m, kind, None, access, true, false);
            }
        }
        for (vi, v) in app.visus.iter().enumerate() {
            if v.interface.is_empty() {
                continue;
            }
            let Some(vid) = self.push(
                None,
                0,
                NewEntry {
                    path: v.name.clone(),
                    name_start: 0,
                    kind: SymbolKind::Visu,
                    ty: Ty::Opaque {
                        name: v.name.clone(),
                        library: None,
                    },
                    access: Access::ReadOnly(ReadOnlyReason::VisuInput),
                    verified: true,
                    doc: None,
                    hidden: false,
                    visu: Some(vi),
                    insertable: false,
                    via_array: false,
                },
            ) else {
                return;
            };
            for m in &v.interface {
                let access = if m.section == VarKind::Input {
                    Access::ReadOnly(ReadOnlyReason::VisuInput)
                } else {
                    Access::ReadWrite
                };
                self.member_entry(
                    vid,
                    1,
                    m.name.clone(),
                    0,
                    m,
                    SymbolKind::VisuVariable,
                    Some(vi),
                    access,
                    true,
                    false,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn member_entry(
        &mut self,
        parent: usize,
        depth: usize,
        path: String,
        name_start: usize,
        m: &Member,
        kind: SymbolKind,
        visu: Option<usize>,
        access: Access,
        verified: bool,
        via_array: bool,
    ) {
        let mut access = access;
        if m.constant {
            access = Access::ReadOnly(ReadOnlyReason::Constant);
        }
        if let Some(p) = &m.property
            && !p.set
            && access.is_writable()
        {
            access = Access::ReadOnly(ReadOnlyReason::GetOnlyProperty);
        }
        let Some(id) = self.push(
            Some(parent),
            depth,
            NewEntry {
                path: path.clone(),
                name_start,
                kind,
                ty: m.ty.clone(),
                access,
                verified: verified && !m.ty.is_opaque(),
                doc: m.doc.clone(),
                hidden: m.hidden,
                visu,
                insertable: true,
                via_array,
            },
        ) else {
            return;
        };
        let mut stack = Vec::new();
        self.expand_members(
            id,
            &path,
            &m.ty,
            depth + 1,
            &mut stack,
            visu,
            access,
            verified,
            via_array,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_members(
        &mut self,
        parent: usize,
        path: &str,
        ty: &Ty,
        depth: usize,
        stack: &mut Vec<TypeId>,
        visu: Option<usize>,
        access: Access,
        verified: bool,
        via_array: bool,
    ) {
        if depth > self.opts.max_depth || self.truncated {
            return;
        }
        let app = self.app;
        let mut cur = app.unalias(ty);
        for _ in 0..8 {
            match cur {
                Ty::Reference(t) => cur = app.unalias(t),
                _ => break,
            }
        }
        match cur {
            Ty::Def(id) => {
                let d = app.registry.get(*id);
                if !matches!(
                    d.kind,
                    DefKind::Struct
                        | DefKind::Union
                        | DefKind::FunctionBlock
                        | DefKind::Program
                        | DefKind::Interface
                ) {
                    return;
                }
                if stack.contains(id) {
                    return;
                }
                stack.push(*id);
                for m in app.all_members(*id) {
                    if !m.is_bindable() {
                        continue;
                    }
                    if m.hidden && !self.opts.include_hidden {
                        continue;
                    }
                    if m.property.as_ref().is_some_and(|p| p.monitoring.is_none())
                        && !self.opts.include_hidden
                    {
                        continue;
                    }
                    let child = format!("{path}.{}", m.name);
                    let ns = path.len() + 1;
                    self.member_entry_nested(
                        parent, depth, child, ns, m, visu, access, verified, via_array, stack,
                    );
                    if self.truncated {
                        break;
                    }
                }
                stack.pop();
            }
            Ty::Array { dims, elem } if self.opts.expand_arrays && has_children(app, elem) => {
                let idx: Vec<String> = dims.iter().map(|d| d.lo.unwrap_or(0).to_string()).collect();
                let child = format!("{path}[{}]", idx.join(", "));
                let ns = path.len();
                let Some(id) = self.push(
                    Some(parent),
                    depth,
                    NewEntry {
                        path: child.clone(),
                        name_start: ns,
                        kind: SymbolKind::Element,
                        ty: (**elem).clone(),
                        access,
                        verified,
                        doc: None,
                        hidden: false,
                        visu,
                        insertable: true,
                        via_array: true,
                    },
                ) else {
                    return;
                };
                self.expand_members(
                    id,
                    &child,
                    elem,
                    depth + 1,
                    stack,
                    visu,
                    access,
                    verified,
                    true,
                );
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn member_entry_nested(
        &mut self,
        parent: usize,
        depth: usize,
        path: String,
        name_start: usize,
        m: &Member,
        visu: Option<usize>,
        access: Access,
        verified: bool,
        via_array: bool,
        stack: &mut Vec<TypeId>,
    ) {
        let mut access = access;
        if m.constant {
            access = Access::ReadOnly(ReadOnlyReason::Constant);
        }
        if let Some(p) = &m.property
            && !p.set
            && access.is_writable()
        {
            access = Access::ReadOnly(ReadOnlyReason::GetOnlyProperty);
        }
        let Some(id) = self.push(
            Some(parent),
            depth,
            NewEntry {
                path: path.clone(),
                name_start,
                kind: SymbolKind::Member,
                ty: m.ty.clone(),
                access,
                verified: verified && !m.ty.is_opaque(),
                doc: m.doc.clone(),
                hidden: m.hidden,
                visu,
                insertable: true,
                via_array,
            },
        ) else {
            return;
        };
        self.expand_members(
            id,
            &path,
            &m.ty,
            depth + 1,
            stack,
            visu,
            access,
            verified,
            via_array,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_start_finds_trailing_path() {
        assert_eq!(completion_start("NOT GVL.x"), (4, false));
        assert_eq!(completion_start("a[GVL.i"), (2, true));
        assert_eq!(completion_start("PLC_PRG.arr[1, 2].x"), (0, false));
        assert_eq!(completion_start(""), (0, false));
    }

    #[test]
    fn tiers() {
        assert_eq!(tier_of("xrun", "plc_prg.xrun", 8), MatchTier::Exact);
        assert_eq!(tier_of("xr", "plc_prg.xrun", 8), MatchTier::Prefix);
        assert_eq!(tier_of("prg", "plc_prg.xrun", 8), MatchTier::WordBoundary);
        assert_eq!(tier_of("pxn", "plc_prg.xrun", 8), MatchTier::Fuzzy);
    }

    #[test]
    fn visu_prefix() {
        assert!(is_visu_prefixed("GVL_Visu.visu_rSoll"));
        assert!(!is_visu_prefixed("GVL_Visu.rSoll"));
    }
}
