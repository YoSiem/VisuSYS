//! Smart duplication: duplicate with offset and array/grid duplicate with
//! per-copy rewriting of bindings and static texts.
//!
//! Each copy `n` (the original is copy 0) gets its bindings rewritten by a
//! [`Rewrite`] rule — increment array indices, increment a numeric name
//! suffix, substitute an instance path from a list, or replace the CODESYS
//! `$FIRSTDIM$` / `$SECONDDIM$` placeholders — and its static text by a
//! [`TextRewrite`]. The [`DuplicatePreview`] lists what every copy binds
//! to; with a symbol index every rewritten reference is validated before
//! anything is applied.

use visusys_model::geometry::{self, Rect};
use visusys_model::visusys_schema::Repository;
use visusys_model::{Document, ElemId, Element, PageId, PropValue, access, ids, props};
use visusys_symbols::model::AppModel;
use visusys_symbols::rewrite::{self, Occurrence};
use visusys_symbols::{ExprContext, Severity, SymbolIndex};

use crate::bindings::{self, Binding};
use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Item};

/// How the bindings of copy `n` are derived from the original.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Rewrite {
    /// Keep every binding.
    #[default]
    None,
    /// Add `n · step` to constant array indices (`aPump[1]` → `aPump[2]`),
    /// optionally only below the path `under`, in the chosen occurrence
    /// and dimension (see [`rewrite::increment_indices`]).
    IncrementIndices {
        /// Only paths starting with this prefix (`None` = all).
        under: Option<String>,
        /// Which index segments.
        occurrence: Occurrence,
        /// Dimension of multi-dimensional indices (`None` = all).
        dim: Option<usize>,
        /// Increment per copy.
        step: i64,
    },
    /// Add `n · step` to the trailing number of an instance path
    /// (`fbPump1` → `fbPump2`) wherever it is referenced.
    IncrementNameSuffix {
        /// The instance path whose suffix is incremented.
        path: String,
        /// Increment per copy.
        step: i64,
    },
    /// Replace the instance-path prefix `from` with `to[n - 1]` in copy `n`
    /// (copy 0, the original, keeps `from`).
    Substitute {
        /// Prefix in the original.
        from: String,
        /// One replacement per copy.
        to: Vec<String>,
    },
    /// Replace `$FIRSTDIM$` / `$SECONDDIM$` like CODESYS's *Multiply visu
    /// element*: 1-D arrangements use `start + n` for `$FIRSTDIM$`; 2-D
    /// ones `start + row` / `start + column`. The original is rewritten
    /// too (it is cell 0).
    Placeholders {
        /// Index of cell 0.
        start: i64,
    },
}

/// How static texts of copy `n` change.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum TextRewrite {
    /// Keep the texts.
    #[default]
    None,
    /// Replace `token` (e.g. `{n}` or `#`) by `start + n · step`, padded
    /// with zeros to `width` digits; applied to the original too.
    Counter {
        /// Token to replace.
        token: String,
        /// Number of copy 0.
        start: i64,
        /// Increment per copy.
        step: i64,
        /// Minimum digits.
        width: usize,
    },
    /// Add `n · step` to the last number in the text (`Pump 1` → `Pump 2`).
    IncrementLastNumber {
        /// Increment per copy.
        step: i64,
    },
}

/// Parameters of [`array_duplicate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArraySpec {
    /// Rows (≥ 1).
    pub rows: u32,
    /// Columns (≥ 1).
    pub cols: u32,
    /// Horizontal gap between copies (pitch = selection width + gap).
    pub gap_x: i32,
    /// Vertical gap between copies.
    pub gap_y: i32,
    /// Numbering order of the cells (`n`).
    pub order: crate::arrange::FillOrder,
    /// Binding rewrite.
    pub rewrite: Rewrite,
    /// Text rewrite.
    pub text: TextRewrite,
}

impl Default for ArraySpec {
    fn default() -> Self {
        ArraySpec {
            rows: 1,
            cols: 2,
            gap_x: 10,
            gap_y: 10,
            order: crate::arrange::FillOrder::RowMajor,
            rewrite: Rewrite::None,
            text: TextRewrite::None,
        }
    }
}

/// One binding of one copy in the preview table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingRow {
    /// Element name (`GenElemInst_3`, children as `group/child`).
    pub element: String,
    /// Location inside the element.
    pub label: String,
    /// Original expression.
    pub before: String,
    /// Expression of this copy.
    pub after: String,
    /// Problems found by validation (unknown symbol, index out of bounds …).
    pub problems: Vec<String>,
}

/// One copy in the preview table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyPreview {
    /// Cell number `n` (0 = original).
    pub n: usize,
    /// Row.
    pub row: u32,
    /// Column.
    pub col: u32,
    /// Offset from the original in pixels.
    pub offset: (i32, i32),
    /// The bindings of this copy.
    pub bindings: Vec<BindingRow>,
    /// Static texts `(before, after)` that change.
    pub texts: Vec<(String, String)>,
}

/// The preview of an array duplicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicatePreview {
    /// Cell 0 (the original, if it changes) and every copy.
    pub copies: Vec<CopyPreview>,
    /// Number of bindings with problems.
    pub problems: usize,
    /// `true` if the bindings were validated against symbols.
    pub validated: bool,
}

/// Duplicates the selection, offset by `(dx, dy)`; each copy is placed
/// directly above its original (like [`visusys_model::Document::duplicate`],
/// but as a plan).
pub fn duplicate_offset(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    dx: i32,
    dy: i32,
) -> EditResult<Plan> {
    let p = doc
        .page(page)
        .ok_or_else(|| EditError::invalid("page not found"))?;
    let items = scope::items(p, ids);
    if items.is_empty() {
        return Err(EditError::noop("nothing selected"));
    }
    let mut plan = Plan::new("Duplicate");
    // later elements first so that the earlier insert indexes stay valid
    for it in items.iter().rev() {
        let mut e = p.extract(it.id)?;
        clear_text_ids(&mut e)?;
        geometry::translate(&mut e, dx, dy);
        let index = p.position(it.id).map(|(_, i)| i + 1);
        plan.push(Op::Insert {
            page,
            parent: it.parent,
            index,
            elements: vec![e],
        });
    }
    Ok(plan)
}

fn substitute_text(t: &TextRewrite, text: &str, n: i64) -> Option<String> {
    match t {
        TextRewrite::None => None,
        TextRewrite::Counter {
            token,
            start,
            step,
            width,
        } => {
            if token.is_empty() || !text.contains(token.as_str()) {
                return None;
            }
            let v = start.saturating_add(n.saturating_mul(*step));
            let s = if v < 0 {
                format!("-{:0width$}", v.unsigned_abs(), width = *width)
            } else {
                format!("{v:0width$}", width = *width)
            };
            Some(text.replace(token.as_str(), &s))
        }
        TextRewrite::IncrementLastNumber { step } => {
            if n == 0 {
                return None;
            }
            increment_last_number(text, n.saturating_mul(*step))
        }
    }
}

/// Adds `delta` to the last run of ASCII digits in `text` (zero padding
/// kept); digits inside `%` format placeholders (`%.1f`, `%t[HH:mm]`) are
/// never touched.
pub fn increment_last_number(text: &str, delta: i64) -> Option<String> {
    let spans: Vec<(usize, usize)> = visusys_symbols::format::parse_format(text)
        .placeholders
        .iter()
        .map(|p| (p.span.start, p.span.end))
        .collect();
    let bytes = text.as_bytes();
    let mut end = bytes.len();
    loop {
        let e = bytes[..end].iter().rposition(u8::is_ascii_digit)? + 1;
        let start = bytes[..e]
            .iter()
            .rposition(|b| !b.is_ascii_digit())
            .map_or(0, |i| i + 1);
        if spans.iter().any(|&(a, b)| start < b && a < e) {
            end = start;
            continue;
        }
        let digits = &text[start..e];
        let v: i64 = digits.parse().ok()?;
        let nv = v.checked_add(delta)?;
        if nv < 0 {
            return None;
        }
        return Some(format!(
            "{}{:0w$}{}",
            &text[..start],
            nv,
            &text[e..],
            w = digits.len()
        ));
    }
}

/// The rewritten expression of copy `n` (row/col for placeholders, `dims`
/// = 1 or 2).
fn rewrite_expr(rw: &Rewrite, text: &str, n: usize, row: u32, col: u32, dims: u8) -> String {
    let n64 = n as i64;
    match rw {
        Rewrite::None => text.to_string(),
        Rewrite::IncrementIndices {
            under,
            occurrence,
            dim,
            step,
        } => {
            if n == 0 {
                return text.to_string();
            }
            rewrite::increment_indices(
                text,
                under.as_deref(),
                *occurrence,
                *dim,
                n64.saturating_mul(*step),
            )
            .text
        }
        Rewrite::IncrementNameSuffix { path, step } => {
            if n == 0 {
                return text.to_string();
            }
            rewrite::increment_name_suffix(text, path, n64.saturating_mul(*step))
                .map_or_else(|| text.to_string(), |r| r.text)
        }
        Rewrite::Substitute { from, to } => {
            if n == 0 {
                return text.to_string();
            }
            match to.get(n - 1) {
                Some(t) => rewrite::rewrite_prefix(text, from, t).text,
                None => text.to_string(),
            }
        }
        Rewrite::Placeholders { start } => {
            let (first, second) = if dims == 1 {
                (start + n64, *start)
            } else {
                (start + i64::from(row), start + i64::from(col))
            };
            text.replace("$FIRSTDIM$", &first.to_string())
                .replace("$SECONDDIM$", &second.to_string())
        }
    }
}

fn validate(sym: Option<(&AppModel, &str)>, b: &Binding, text: &str) -> Vec<String> {
    let Some((app, page)) = sym else {
        return Vec::new();
    };
    if b.is_code {
        return Vec::new();
    }
    let ctx = if b.write {
        ExprContext::write(b.expected.clone())
    } else {
        ExprContext::read(b.expected.clone())
    };
    crate::scoped::analyze_on_page(app, page, text, &ctx)
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.message.clone())
        .collect()
}

struct CopyCtx<'a> {
    repo: &'a Repository,
    rw: &'a Rewrite,
    text: &'a TextRewrite,
    sym: Option<(&'a AppModel, &'a str)>,
    n: usize,
    row: u32,
    col: u32,
    dims: u8,
}

/// Rewrites one detached element (and its children) for copy `n`; records
/// preview rows. Returns (bindings changed, texts changed).
fn rewrite_copy(
    cx: &CopyCtx<'_>,
    e: &mut Element,
    path: &str,
    rows: &mut Vec<BindingRow>,
    texts: &mut Vec<(String, String)>,
) -> EditResult<(usize, usize)> {
    let name = if path.is_empty() {
        access::display_name(e)
    } else {
        format!("{path}/{}", access::display_name(e))
    };
    let mut nb = 0;
    let mut nt = 0;
    for b in bindings::bindings(cx.repo, e) {
        let after = rewrite_expr(cx.rw, &b.text, cx.n, cx.row, cx.col, cx.dims);
        let problems = validate(cx.sym, &b, &after);
        if after != b.text {
            bindings::set_binding(cx.repo, e, &b.site, &after)?;
            nb += 1;
        }
        rows.push(BindingRow {
            element: name.clone(),
            label: b.label.clone(),
            before: b.text.clone(),
            after,
            problems,
        });
    }
    for id in [ids::TEXT, ids::TOOLTIP] {
        let Some(t) = e.member_str(id).map(str::to_string) else {
            continue;
        };
        if let Some(nt_text) = substitute_text(cx.text, &t, cx.n as i64)
            && nt_text != t
        {
            props::set(cx.repo, e, id, PropValue::Text(nt_text.clone()))?;
            texts.push((t, nt_text));
            nt += 1;
        }
    }
    let kids = e.children();
    if !kids.is_empty() {
        let mut out = Vec::with_capacity(kids.len());
        for mut k in kids {
            let (b2, t2) = rewrite_copy(cx, &mut k, &name, rows, texts)?;
            nb += b2;
            nt += t2;
            out.push(k);
        }
        e.set_children(out)?;
    }
    Ok((nb, nt))
}

/// Array/grid duplicate: fills an R×C grid with copies of the selection
/// (the selection is cell 0, top-left), pitch = selection bounds + gap,
/// rewriting bindings and texts per copy. Returns the plan and the preview
/// table; with `symbols`, every rewritten binding is validated (the plan is
/// still returned — the caller decides whether to apply it).
pub fn array_duplicate(
    doc: &Document,
    page: PageId,
    ids: &[ElemId],
    spec: &ArraySpec,
    symbols: Option<&SymbolIndex>,
) -> EditResult<(Plan, DuplicatePreview)> {
    if spec.rows == 0 || spec.cols == 0 {
        return Err(EditError::invalid("rows and columns must be at least 1"));
    }
    let cells = u64::from(spec.rows) * u64::from(spec.cols);
    if cells < 2 {
        return Err(EditError::noop("a 1×1 array has no copies"));
    }
    if cells > 10_000 {
        return Err(EditError::invalid("more than 10 000 copies"));
    }
    if let Rewrite::Substitute { from, to } = &spec.rewrite {
        if visusys_symbols::rewrite::parse_path_pattern(from).is_none() {
            return Err(EditError::invalid(format!(
                "{from:?} is not an instance path"
            )));
        }
        if (to.len() as u64) < cells - 1 {
            return Err(EditError::invalid(format!(
                "{} replacement paths for {} copies",
                to.len(),
                cells - 1
            )));
        }
    }
    let p = doc
        .page(page)
        .ok_or_else(|| EditError::invalid("page not found"))?;
    let items: Vec<Item> = scope::items(p, ids);
    if items.is_empty() {
        return Err(EditError::noop("nothing selected"));
    }
    let u = scope::union(items.iter().map(|i| i.bounds)).unwrap_or(Rect::default());
    let pitch_x = u.w + spec.gap_x;
    let pitch_y = u.h + spec.gap_y;
    let dims: u8 = if spec.rows == 1 || spec.cols == 1 {
        1
    } else {
        2
    };
    let repo = doc.repo();
    // bindings are validated in the page's scope: its interface, then symbols
    let scoped = symbols.and_then(|ix| crate::scoped::page_scoped_app(doc, Some(ix)));
    let mut plan = Plan::new(format!("Array duplicate {}×{}", spec.rows, spec.cols));
    let mut preview = DuplicatePreview {
        copies: Vec::new(),
        problems: 0,
        validated: symbols.is_some(),
    };
    let originals: Vec<(Item, Element)> = items
        .iter()
        .map(|it| p.extract(it.id).map(|e| (it.clone(), e)))
        .collect::<Result<_, _>>()?;
    let mut copies_by_parent: Vec<(Option<ElemId>, Vec<Element>)> = Vec::new();
    for n in 0..cells as usize {
        let (row, col) = match spec.order {
            crate::arrange::FillOrder::RowMajor => (n as u32 / spec.cols, n as u32 % spec.cols),
            crate::arrange::FillOrder::ColumnMajor => (n as u32 % spec.rows, n as u32 / spec.rows),
        };
        let offset = (col as i32 * pitch_x, row as i32 * pitch_y);
        let cx = CopyCtx {
            repo,
            rw: &spec.rewrite,
            text: &spec.text,
            sym: scoped.as_ref().map(|a| (a, p.name())),
            n,
            row,
            col,
            dims,
        };
        let mut cp = CopyPreview {
            n,
            row,
            col,
            offset,
            bindings: Vec::new(),
            texts: Vec::new(),
        };
        for (it, orig) in &originals {
            let mut e = orig.clone();
            let (nb, nt) = rewrite_copy(&cx, &mut e, "", &mut cp.bindings, &mut cp.texts)?;
            if n == 0 {
                // the original changes only through placeholders/counters:
                // replace its own data and its children's
                if nb + nt > 0 {
                    plan_replace_tree(&mut plan, p, page, it.id, &e)?;
                    plan.count(nb, nt, 0);
                }
                continue;
            }
            clear_text_ids(&mut e)?;
            geometry::translate(&mut e, offset.0, offset.1);
            plan.count(nb, nt, 0);
            match copies_by_parent.iter_mut().find(|(pp, _)| *pp == it.parent) {
                Some((_, v)) => v.push(e),
                None => copies_by_parent.push((it.parent, vec![e])),
            }
        }
        let probs = cp
            .bindings
            .iter()
            .filter(|b| !b.problems.is_empty())
            .count();
        preview.problems += probs;
        plan.count(0, 0, probs);
        if n > 0 || !cp.texts.is_empty() || cp.bindings.iter().any(|b| b.before != b.after) {
            preview.copies.push(cp);
        }
    }
    for (parent, elements) in copies_by_parent {
        plan.push(Op::Insert {
            page,
            parent,
            index: None,
            elements,
        });
    }
    Ok((plan, preview))
}

/// Renews the GlobalTextList ids (`_pstTextId`, `_pstTooltipId`) of a
/// detached element and its children: a copy must not share the original's
/// text id, but a non-empty text must keep an id member (CODESYS drops a
/// pasted element whose text has none) — the unregistered id `''`, which
/// the IDE replaces on paste/import (see `Element::renew_text_ids`).
pub fn clear_text_ids(e: &mut Element) -> EditResult<()> {
    e.renew_text_ids();
    Ok(())
}

/// Pushes `Replace` ops that turn the in-page subtree `id` into the
/// detached `e` (same structure: own data, then children recursively).
fn plan_replace_tree(
    plan: &mut Plan,
    p: &visusys_model::Page,
    page: PageId,
    id: ElemId,
    e: &Element,
) -> EditResult<()> {
    let mut own = e.clone();
    let kids = own.children();
    if !kids.is_empty() {
        own.set_children(Vec::new())?;
    }
    if let Some(cur) = p.element(id) {
        own.editor = cur.editor.clone();
    }
    plan.push(Op::Replace {
        page,
        id,
        element: Box::new(own),
    });
    for (k, cid) in kids.iter().zip(p.children(id)) {
        plan_replace_tree(plan, p, page, *cid, k)?;
    }
    Ok(())
}
