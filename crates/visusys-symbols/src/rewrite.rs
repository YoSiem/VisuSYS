//! Rewriting variable references inside binding expressions.
//!
//! Works on the token stream, so it is robust against expressions that do not parse, and
//! it never touches string literals, comments or unrelated text: only the exact byte
//! ranges of matching path segments are replaced.
//!
//! * [`rewrite_prefix`] — replace an instance path prefix: `PLC_PRG.fbPump1` →
//!   `PLC_PRG.fbPump2` changes `PLC_PRG.fbPump1.xRun` but not `PLC_PRG.fbPump10.xRun`;
//! * [`increment_indices`] — "duplicate with increment" for array indices
//!   (`GVL.aPump[1].x` → `GVL.aPump[2].x`);
//! * [`increment_name_suffix`] — `fbPump1` → `fbPump2`, keeping zero padding;
//! * [`rewrite_paths`] — general callback per path.

use crate::diag::Span;
use crate::expr::placeholder_kind;
use crate::lexer::{Token, TokenKind, lex, parse_int_literal};

/// One segment of a path found in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegKind {
    /// Identifier (as written).
    Name(String),
    /// `[...]` with whitespace-free, upper-cased inner text.
    Index(String),
    /// `^`
    Deref,
    /// `.3`
    Bit(String),
}

/// A path segment with its location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Kind and normalised content.
    pub kind: SegKind,
    /// Span of the segment's own text (identifier, `[...]`, `^`, bit number).
    pub span: Span,
    /// For index segments: span of the inner text between the brackets.
    pub inner: Option<Span>,
}

/// A variable path occurring in an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRef {
    /// Segments.
    pub segments: Vec<Segment>,
    /// Whole path.
    pub span: Span,
}

impl PathRef {
    /// Path text as written.
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        self.span.text(src)
    }
}

/// A single replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// Replaced range in the original text.
    pub span: Span,
    /// New text.
    pub replacement: String,
}

/// Result of a rewrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewriteResult {
    /// The new text.
    pub text: String,
    /// Applied edits (non-overlapping, in source order, spans refer to the original text).
    pub edits: Vec<TextEdit>,
}

impl RewriteResult {
    /// Number of replacements.
    pub fn count(&self) -> usize {
        self.edits.len()
    }

    /// True if anything changed.
    pub fn changed(&self) -> bool {
        !self.edits.is_empty()
    }
}

const OPERATOR_WORDS: &[&str] = &[
    "AND", "OR", "XOR", "NOT", "MOD", "TRUE", "FALSE", "AND_THEN", "OR_ELSE",
];

/// Finds every variable path in `text` (including paths nested in indices).
pub fn scan_paths(text: &str) -> Vec<PathRef> {
    if placeholder_kind(text).is_some() {
        return Vec::new();
    }
    let toks: Vec<Token> = lex(text)
        .tokens
        .into_iter()
        .filter(|t| !t.kind.is_trivia())
        .collect();
    let mut out = Vec::new();
    for i in 0..toks.len() {
        let t = toks[i];
        if t.kind != TokenKind::Ident {
            continue;
        }
        let word = t.text(text);
        if OPERATOR_WORDS.iter().any(|w| w.eq_ignore_ascii_case(word)) {
            continue;
        }
        if i > 0 && toks[i - 1].kind == TokenKind::Dot {
            continue; // continuation of a previous path
        }
        let mut segs = vec![Segment {
            kind: SegKind::Name(word.to_string()),
            span: t.span,
            inner: None,
        }];
        let mut j = i + 1;
        while let Some(n) = toks.get(j) {
            match n.kind {
                TokenKind::Dot => match toks.get(j + 1) {
                    Some(m) if m.kind == TokenKind::Ident => {
                        segs.push(Segment {
                            kind: SegKind::Name(m.text(text).to_string()),
                            span: m.span,
                            inner: None,
                        });
                        j += 2;
                    }
                    Some(m) if m.kind == TokenKind::Int => {
                        segs.push(Segment {
                            kind: SegKind::Bit(m.text(text).to_string()),
                            span: m.span,
                            inner: None,
                        });
                        j += 2;
                    }
                    _ => break,
                },
                TokenKind::LBracket => {
                    let mut depth = 0;
                    let mut k = j;
                    let mut close = None;
                    while k < toks.len() {
                        match toks[k].kind {
                            TokenKind::LBracket => depth += 1,
                            TokenKind::RBracket => {
                                depth -= 1;
                                if depth == 0 {
                                    close = Some(k);
                                    break;
                                }
                            }
                            TokenKind::Eof => break,
                            _ => {}
                        }
                        k += 1;
                    }
                    let Some(c) = close else { break };
                    let inner = Span::new(n.span.end, toks[c].span.start);
                    let norm: String = inner
                        .text(text)
                        .chars()
                        .filter(|ch| !ch.is_whitespace())
                        .collect::<String>()
                        .to_ascii_uppercase();
                    segs.push(Segment {
                        kind: SegKind::Index(norm),
                        span: Span::new(n.span.start, toks[c].span.end),
                        inner: Some(inner),
                    });
                    j = c + 1;
                }
                TokenKind::Caret => {
                    segs.push(Segment {
                        kind: SegKind::Deref,
                        span: n.span,
                        inner: None,
                    });
                    j += 1;
                }
                _ => break,
            }
        }
        let span = Span::new(segs[0].span.start, segs[segs.len() - 1].span.end);
        out.push(PathRef {
            segments: segs,
            span,
        });
    }
    out
}

fn seg_eq(a: &SegKind, b: &SegKind) -> bool {
    match (a, b) {
        (SegKind::Name(x), SegKind::Name(y)) => x.eq_ignore_ascii_case(y),
        (SegKind::Index(x), SegKind::Index(y)) => x == y,
        (SegKind::Bit(x), SegKind::Bit(y)) => parse_int_literal(x) == parse_int_literal(y),
        (SegKind::Deref, SegKind::Deref) => true,
        _ => false,
    }
}

/// Parses a path pattern such as `PLC_PRG.fbPump1` or `GVL.a[1]`. `None` if `pattern`
/// is not exactly one path.
pub fn parse_path_pattern(pattern: &str) -> Option<Vec<SegKind>> {
    let p = scan_paths(pattern);
    let first = p.first()?;
    if first.span.start != pattern.len() - pattern.trim_start().len()
        || first.span.end != pattern.trim_end().len()
    {
        return None;
    }
    Some(first.segments.iter().map(|s| s.kind.clone()).collect())
}

/// Number of leading segments of `path` matching `pattern`, if all of `pattern` matches.
pub fn match_prefix(path: &PathRef, pattern: &[SegKind]) -> Option<usize> {
    if pattern.is_empty() || path.segments.len() < pattern.len() {
        return None;
    }
    pattern
        .iter()
        .zip(&path.segments)
        .all(|(p, s)| seg_eq(p, &s.kind))
        .then_some(pattern.len())
}

fn apply(text: &str, mut edits: Vec<TextEdit>) -> RewriteResult {
    edits.sort_by_key(|e| (e.span.start, std::cmp::Reverse(e.span.end)));
    let mut kept: Vec<TextEdit> = Vec::new();
    for e in edits {
        if kept.last().is_some_and(|k| e.span.start < k.span.end) {
            continue; // overlaps an outer edit
        }
        if e.span.text(text) == e.replacement {
            continue;
        }
        kept.push(e);
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for e in &kept {
        out.push_str(&text[pos..e.span.start]);
        out.push_str(&e.replacement);
        pos = e.span.end;
    }
    out.push_str(&text[pos..]);
    RewriteResult {
        text: out,
        edits: kept,
    }
}

/// Calls `f` for every path; `Some(new)` replaces the whole path text.
pub fn rewrite_paths(
    text: &str,
    mut f: impl FnMut(&PathRef, &str) -> Option<String>,
) -> RewriteResult {
    let edits = scan_paths(text)
        .iter()
        .filter_map(|p| {
            f(p, text).map(|r| TextEdit {
                span: p.span,
                replacement: r,
            })
        })
        .collect();
    apply(text, edits)
}

/// Replaces the instance-path prefix `from` with `to` in every reference of `text`.
///
/// Matching is segment-wise and case-insensitive (`fbPump1` does not match `fbPump10`);
/// index segments match when their text is equal ignoring whitespace. Returns the text
/// unchanged if `from` is not a valid path.
pub fn rewrite_prefix(text: &str, from: &str, to: &str) -> RewriteResult {
    let Some(pattern) = parse_path_pattern(from) else {
        return apply(text, Vec::new());
    };
    let to = to.trim();
    let edits = scan_paths(text)
        .iter()
        .filter_map(|p| {
            let n = match_prefix(p, &pattern)?;
            Some(TextEdit {
                span: Span::new(p.span.start, p.segments[n - 1].span.end),
                replacement: to.to_string(),
            })
        })
        .collect();
    apply(text, edits)
}

/// Which index occurrences [`increment_indices`] changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Occurrence {
    /// First constant index after the prefix.
    #[default]
    First,
    /// Last constant index of the path.
    Last,
    /// Every constant index after the prefix.
    All,
}

/// Increments constant array indices by `delta`.
///
/// Only paths starting with `under` (if given) are touched, and only index segments after
/// that prefix. `dim` selects one dimension of multi-dimensional indices (0-based); `None`
/// changes every dimension that is an integer literal. Non-literal indices (`arr[i]`) are
/// left alone.
pub fn increment_indices(
    text: &str,
    under: Option<&str>,
    occurrence: Occurrence,
    dim: Option<usize>,
    delta: i64,
) -> RewriteResult {
    let pattern = match under {
        Some(u) => match parse_path_pattern(u) {
            Some(p) => Some(p),
            None => return apply(text, Vec::new()),
        },
        None => None,
    };
    let mut edits = Vec::new();
    for p in scan_paths(text) {
        let skip = match &pattern {
            Some(pat) => match match_prefix(&p, pat) {
                Some(n) => n,
                None => continue,
            },
            None => 0,
        };
        let idx: Vec<&Segment> = p.segments[skip..]
            .iter()
            .filter(|s| matches!(s.kind, SegKind::Index(_)))
            .collect();
        let chosen: Vec<&Segment> = match occurrence {
            Occurrence::First => idx.first().copied().into_iter().collect(),
            Occurrence::Last => idx.last().copied().into_iter().collect(),
            Occurrence::All => idx,
        };
        for s in chosen {
            let Some(inner) = s.inner else { continue };
            // split the inner text by top-level commas
            let inner_text = inner.text(text);
            let mut parts = Vec::new();
            let mut depth = 0i32;
            let mut start = 0;
            for (i, c) in inner_text.char_indices() {
                match c {
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    ',' if depth == 0 => {
                        parts.push((start, i));
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            parts.push((start, inner_text.len()));
            for (d, (a, b)) in parts.into_iter().enumerate() {
                if dim.is_some_and(|x| x != d) {
                    continue;
                }
                let raw = &inner_text[a..b];
                let t = raw.trim();
                let lead = raw.len() - raw.trim_start().len();
                let (neg, digits) = match t.strip_prefix('-') {
                    Some(r) => (true, r.trim_start()),
                    None => (false, t),
                };
                if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit() || c == b'_') {
                    continue;
                }
                let Some(v) = parse_int_literal(digits).and_then(|v| i64::try_from(v).ok()) else {
                    continue;
                };
                let v = if neg { -v } else { v };
                let nv = v.saturating_add(delta);
                let s0 = inner.start + a + lead;
                edits.push(TextEdit {
                    span: Span::new(s0, s0 + t.len()),
                    replacement: nv.to_string(),
                });
            }
        }
    }
    apply(text, edits)
}

/// Increments the trailing number of the last segment of `path` (keeping zero padding)
/// and rewrites every reference with that prefix: `PLC_PRG.fbPump1` + 1 → `PLC_PRG.fbPump2`,
/// `Pump09` + 1 → `Pump10`. Returns `None` if the last segment has no trailing digits.
pub fn increment_name_suffix(text: &str, path: &str, delta: i64) -> Option<RewriteResult> {
    let new_path = increment_path_suffix(path, delta)?;
    Some(rewrite_prefix(text, path, &new_path))
}

/// `PLC_PRG.fbPump1` → `PLC_PRG.fbPump2` (pure string helper).
pub fn increment_path_suffix(path: &str, delta: i64) -> Option<String> {
    let p = path.trim();
    let digits_start = p
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()
        .map(|(i, _)| i)?;
    let (head, num) = p.split_at(digits_start);
    if head.is_empty() || head.ends_with('.') || head.ends_with('[') {
        return None;
    }
    let v: i64 = num.parse().ok()?;
    let nv = v.checked_add(delta)?;
    if nv < 0 {
        return None;
    }
    Some(format!("{head}{:0width$}", nv, width = num.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_rewrite_is_segment_exact() {
        let t = "PLC_PRG.fbPump1.xRun AND NOT plc_prg.FBPUMP1.xErr OR PLC_PRG.fbPump10.xRun";
        let r = rewrite_prefix(t, "PLC_PRG.fbPump1", "PLC_PRG.fbPump2");
        assert_eq!(
            r.text,
            "PLC_PRG.fbPump2.xRun AND NOT PLC_PRG.fbPump2.xErr OR PLC_PRG.fbPump10.xRun"
        );
        assert_eq!(r.count(), 2);
    }

    #[test]
    fn strings_and_comments_untouched() {
        let t = "SEL(GVL.x (* GVL.x *), 'GVL.x', GVL.x)";
        let r = rewrite_prefix(t, "GVL.x", "GVL.y");
        assert_eq!(r.text, "SEL(GVL.y (* GVL.x *), 'GVL.x', GVL.y)");
    }

    #[test]
    fn nested_index_paths() {
        let t = "arr[GVL.i].x + arr[ GVL.i ].y";
        let r = rewrite_prefix(t, "GVL.i", "GVL.j");
        assert_eq!(r.text, "arr[GVL.j].x + arr[ GVL.j ].y");
        let r = rewrite_prefix(t, "arr[GVL.i]", "brr[1]");
        assert_eq!(r.text, "brr[1].x + brr[1].y");
    }

    #[test]
    fn index_increment() {
        let t = "GVL.aPump[1].xRun AND GVL.aPump[1, 2].a[3] AND other[1]";
        let r = increment_indices(t, Some("GVL.aPump"), Occurrence::First, None, 1);
        assert_eq!(
            r.text,
            "GVL.aPump[2].xRun AND GVL.aPump[2, 3].a[3] AND other[1]"
        );
        let r = increment_indices(t, Some("GVL.aPump"), Occurrence::All, Some(1), 5);
        assert_eq!(
            r.text,
            "GVL.aPump[1].xRun AND GVL.aPump[1, 7].a[3] AND other[1]"
        );
        let r = increment_indices("a[i].b[-1]", None, Occurrence::All, None, 1);
        assert_eq!(r.text, "a[i].b[0]");
    }

    #[test]
    fn name_suffix() {
        assert_eq!(
            increment_path_suffix("PLC_PRG.fbPump09", 1).as_deref(),
            Some("PLC_PRG.fbPump10")
        );
        assert_eq!(increment_path_suffix("PLC_PRG.fb", 1), None);
        let r = increment_name_suffix("PLC_PRG.fbPump1.x", "PLC_PRG.fbPump1", 1).unwrap();
        assert_eq!(r.text, "PLC_PRG.fbPump2.x");
    }

    #[test]
    fn broken_and_placeholder_text() {
        let r = rewrite_prefix("GVL.x + + (", "GVL.x", "GVL.y");
        assert_eq!(r.text, "GVL.y + + (");
        let r = rewrite_prefix("<toggle/tap variable>", "variable", "x");
        assert!(!r.changed());
        assert!(!rewrite_prefix("a", "not a path +", "b").changed());
    }
}
