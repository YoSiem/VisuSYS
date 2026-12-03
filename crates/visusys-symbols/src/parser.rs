//! Error-tolerant parser for CODESYS ST declarations.
//!
//! Entry point: [`parse_declaration`]. The parser handles everything listed in the
//! crate documentation (POU headers, VAR sections, DUTs, pragmas, conditional
//! compilation). Implementations are skipped. On malformed input it records a
//! diagnostic, resynchronises at the next `;` or structural keyword and keeps
//! everything it could recover — it never panics and never drops the text.

use crate::ast::*;
use crate::diag::{DiagCode, Diagnostic, LineIndex, Span};
use crate::expr::{Expr, ExprParser, Name};
use crate::lexer::{self, Token, TokenKind};
use std::collections::BTreeMap;

/// Options for [`parse_declaration_with`].
#[derive(Debug, Clone, Default)]
pub struct ParseOptions {
    /// Compiler defines for `{IF defined(X)}` (keys are matched case-insensitively,
    /// values are used by `hasvalue`).
    pub defines: BTreeMap<String, String>,
}

impl ParseOptions {
    /// Adds a define.
    pub fn define(mut self, name: &str, value: &str) -> Self {
        self.defines
            .insert(name.to_ascii_uppercase(), value.to_string());
        self
    }
}

/// Parses a declaration text with default options (no defines).
pub fn parse_declaration(text: &str) -> ParsedDecl {
    parse_declaration_with(text, &ParseOptions::default())
}

/// Parses a declaration text.
pub fn parse_declaration_with(text: &str, opts: &ParseOptions) -> ParsedDecl {
    let lexed = lexer::lex(text);
    let mut diags = lexed.diagnostics;
    let mut comments = Vec::new();
    let mut sig = Vec::with_capacity(lexed.tokens.len());
    for t in lexed.tokens {
        if t.kind.is_trivia() {
            comments.push(t.span);
        } else {
            sig.push(t);
        }
    }
    let toks = preprocess(text, sig, opts, &mut diags);
    let mut p = Parser {
        src: text,
        toks,
        pos: 0,
        comments,
        lines: LineIndex::new(text),
        diags,
        pending: Vec::new(),
        type_depth: 0,
    };
    let units = p.parse_file();
    if units.is_empty() && !text.trim().is_empty() && p.diags.is_empty() {
        p.diags.push(Diagnostic::info(
            DiagCode::EmptyDeclaration,
            Span::new(0, 0),
            "text contains no declaration",
        ));
    }
    ParsedDecl {
        units,
        diagnostics: p.diags,
    }
}

// ---------------------------------------------------------------------------
// pragma helpers

/// Classified pragma.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PragmaKind {
    Attribute(Attribute),
    If(String),
    Elsif(String),
    Else,
    EndIf,
    Define(String, String),
    Undefine(String),
    Message(DiagCode, String),
    Other,
}

pub(crate) fn classify_pragma(src: &str, tok: Token) -> PragmaKind {
    let raw = tok.text(src);
    let inner = raw
        .strip_prefix('{')
        .unwrap_or(raw)
        .strip_suffix('}')
        .unwrap_or(raw.strip_prefix('{').unwrap_or(raw))
        .trim();
    let (word, rest) = match inner.find(|c: char| c.is_whitespace() || c == '(' || c == '\'') {
        Some(i) => (&inner[..i], inner[i..].trim()),
        None => (inner, ""),
    };
    match word.to_ascii_lowercase().as_str() {
        "attribute" => {
            let l = lexer::lex(rest);
            let toks: Vec<Token> = l
                .tokens
                .into_iter()
                .filter(|t| !t.kind.is_trivia() && t.kind != TokenKind::Eof)
                .collect();
            let val = |t: &Token| -> String {
                let s = t.text(rest);
                match t.kind {
                    TokenKind::String | TokenKind::WString => lexer::unescape_string(s),
                    _ => s.to_string(),
                }
            };
            let name = toks.first().map(&val).unwrap_or_default();
            let value = if toks.get(1).map(|t| t.kind) == Some(TokenKind::Assign) {
                // value may be several tokens when unquoted
                if toks.len() == 3 {
                    Some(val(&toks[2]))
                } else if toks.len() > 3 {
                    Some(rest[toks[2].span.start..toks[toks.len() - 1].span.end].to_string())
                } else {
                    Some(String::new())
                }
            } else {
                None
            };
            PragmaKind::Attribute(Attribute {
                name,
                value,
                span: tok.span,
            })
        }
        "if" => PragmaKind::If(rest.to_string()),
        "elsif" => PragmaKind::Elsif(rest.to_string()),
        "else" => PragmaKind::Else,
        "end_if" => PragmaKind::EndIf,
        "define" => {
            let mut it = rest.splitn(2, char::is_whitespace);
            let n = it.next().unwrap_or("").trim().to_string();
            let v = it.next().unwrap_or("").trim().to_string();
            PragmaKind::Define(n, v)
        }
        "undefine" => PragmaKind::Undefine(rest.trim().to_string()),
        "warning" | "info" | "message" => {
            PragmaKind::Message(DiagCode::PragmaWarning, unquote(rest))
        }
        "error" => PragmaKind::Message(DiagCode::PragmaError, unquote(rest)),
        _ => PragmaKind::Other,
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('\'') || t.starts_with('"')) && t.len() >= 2 {
        lexer::unescape_string(t)
    } else {
        t.to_string()
    }
}

/// Evaluates a conditional-pragma condition. `None` = cannot be evaluated offline.
pub(crate) fn eval_condition(cond: &str, defines: &BTreeMap<String, String>) -> Option<bool> {
    let l = lexer::lex(cond);
    let toks: Vec<Token> = l
        .tokens
        .into_iter()
        .filter(|t| !t.kind.is_trivia())
        .collect();
    let mut c = Cond {
        src: cond,
        toks: &toks,
        pos: 0,
        defines,
        depth: 0,
    };
    let v = c.or();
    if c.toks.get(c.pos).map(|t| t.kind) != Some(TokenKind::Eof) {
        return None;
    }
    v
}

struct Cond<'a> {
    src: &'a str,
    toks: &'a [Token],
    pos: usize,
    defines: &'a BTreeMap<String, String>,
    depth: usize,
}

impl Cond<'_> {
    fn peek(&self) -> Token {
        self.toks[self.pos.min(self.toks.len() - 1)]
    }
    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != TokenKind::Eof {
            self.pos += 1;
        }
        t
    }
    fn or(&mut self) -> Option<bool> {
        let mut v = self.and();
        while self.peek().is_kw(self.src, "OR") {
            self.bump();
            let r = self.and();
            v = match (v, r) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
        }
        v
    }
    fn and(&mut self) -> Option<bool> {
        let mut v = self.not();
        while self.peek().is_kw(self.src, "AND") {
            self.bump();
            let r = self.not();
            v = match (v, r) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
        }
        v
    }
    fn not(&mut self) -> Option<bool> {
        if self.peek().is_kw(self.src, "NOT") {
            self.bump();
            self.depth += 1;
            if self.depth > 64 {
                return None;
            }
            let r = self.not().map(|b| !b);
            self.depth -= 1;
            return r;
        }
        self.atom()
    }
    fn atom(&mut self) -> Option<bool> {
        let t = self.bump();
        match t.kind {
            TokenKind::LParen => {
                self.depth += 1;
                if self.depth > 64 {
                    return None;
                }
                let v = self.or();
                self.depth -= 1;
                if self.peek().kind == TokenKind::RParen {
                    self.bump();
                    v
                } else {
                    None
                }
            }
            TokenKind::Ident => {
                let word = t.text(self.src).to_ascii_lowercase();
                if word == "true" {
                    return Some(true);
                }
                if word == "false" {
                    return Some(false);
                }
                if self.peek().kind != TokenKind::LParen {
                    return None;
                }
                self.bump();
                // collect raw argument tokens up to the closing paren
                let start = self.pos;
                let mut depth = 1;
                while self.peek().kind != TokenKind::Eof {
                    match self.peek().kind {
                        TokenKind::LParen => depth += 1,
                        TokenKind::RParen => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    self.bump();
                }
                let args: Vec<Token> = self.toks[start..self.pos].to_vec();
                if self.peek().kind != TokenKind::RParen {
                    return None;
                }
                self.bump();
                // `kind: name` forms (variable:, type:, pou:, task:) cannot be evaluated offline
                if args.iter().any(|a| a.kind == TokenKind::Colon) {
                    return None;
                }
                let text = |i: usize| args.get(i).map(|a| a.text(self.src)).unwrap_or("");
                match word.as_str() {
                    "defined" | "project_defined" => {
                        if args.len() != 1 {
                            return None;
                        }
                        Some(self.defines.contains_key(&text(0).to_ascii_uppercase()))
                    }
                    "hasvalue" | "project_hasvalue" => {
                        if args.len() != 3 {
                            return None;
                        }
                        let v = lexer::unescape_string(text(2));
                        Some(
                            self.defines
                                .get(&text(0).to_ascii_uppercase())
                                .is_some_and(|d| *d == v),
                        )
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Applies conditional pragmas and `{define}`s: returns the active tokens only.
fn preprocess(
    src: &str,
    toks: Vec<Token>,
    opts: &ParseOptions,
    diags: &mut Vec<Diagnostic>,
) -> Vec<Token> {
    if !toks.iter().any(|t| t.kind == TokenKind::Pragma) {
        return toks;
    }
    struct Frame {
        parent_active: bool,
        taken: bool,
        active: bool,
        span: Span,
    }
    let mut defines = opts.defines.clone();
    let mut stack: Vec<Frame> = Vec::new();
    let mut out = Vec::with_capacity(toks.len());
    let active = |stack: &Vec<Frame>| stack.last().is_none_or(|f| f.active);
    fn eval(
        cond: &str,
        span: Span,
        defines: &BTreeMap<String, String>,
        diags: &mut Vec<Diagnostic>,
    ) -> bool {
        match eval_condition(cond, defines) {
            Some(b) => b,
            None => {
                diags.push(Diagnostic::info(
                    DiagCode::UnevaluableCondition,
                    span,
                    format!("condition '{cond}' cannot be evaluated offline; treated as false"),
                ));
                false
            }
        }
    }
    for t in toks {
        if t.kind != TokenKind::Pragma {
            if active(&stack) {
                out.push(t);
            }
            continue;
        }
        match classify_pragma(src, t) {
            PragmaKind::If(c) => {
                let parent_active = active(&stack);
                let v = parent_active && eval(&c, t.span, &defines, diags);
                stack.push(Frame {
                    parent_active,
                    taken: v,
                    active: v,
                    span: t.span,
                });
            }
            PragmaKind::Elsif(c) => match stack.last_mut() {
                Some(f) => {
                    if f.taken || !f.parent_active {
                        f.active = false;
                    } else {
                        let v = eval(&c, t.span, &defines, diags);
                        f.active = v;
                        f.taken |= v;
                    }
                }
                None => diags.push(Diagnostic::error(
                    DiagCode::UnbalancedConditional,
                    t.span,
                    "{ELSIF} without {IF}",
                )),
            },
            PragmaKind::Else => match stack.last_mut() {
                Some(f) => {
                    f.active = f.parent_active && !f.taken;
                    f.taken = true;
                }
                None => diags.push(Diagnostic::error(
                    DiagCode::UnbalancedConditional,
                    t.span,
                    "{ELSE} without {IF}",
                )),
            },
            PragmaKind::EndIf => {
                if stack.pop().is_none() {
                    diags.push(Diagnostic::error(
                        DiagCode::UnbalancedConditional,
                        t.span,
                        "{END_IF} without {IF}",
                    ));
                }
            }
            PragmaKind::Define(n, v) => {
                if active(&stack) {
                    defines.insert(n.to_ascii_uppercase(), v);
                }
            }
            PragmaKind::Undefine(n) => {
                if active(&stack) {
                    defines.remove(&n.to_ascii_uppercase());
                }
            }
            _ => {
                if active(&stack) {
                    out.push(t);
                }
            }
        }
    }
    for f in stack {
        diags.push(Diagnostic::error(
            DiagCode::UnbalancedConditional,
            f.span,
            "{IF} without {END_IF}",
        ));
    }
    if out.last().map(|t| t.kind) != Some(TokenKind::Eof) {
        out.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(src.len(), src.len()),
        });
    }
    out
}

// ---------------------------------------------------------------------------
// parser

const POU_HEADERS: &[&str] = &[
    "PROGRAM",
    "FUNCTION_BLOCK",
    "FUNCTION",
    "INTERFACE",
    "METHOD",
    "PROPERTY",
    "ACTION",
];
const MAX_TYPE_DEPTH: usize = 32;
const LINE_START_HEADERS: &[&str] = &["METHOD", "PROPERTY", "ACTION"];
const POU_ENDS: &[&str] = &[
    "END_PROGRAM",
    "END_FUNCTION_BLOCK",
    "END_FUNCTION",
    "END_INTERFACE",
    "END_METHOD",
    "END_PROPERTY",
    "END_ACTION",
    "END_GET",
    "END_SET",
];
const VAR_KWS: &[&str] = &[
    "VAR",
    "VAR_INPUT",
    "VAR_OUTPUT",
    "VAR_IN_OUT",
    "VAR_GLOBAL",
    "VAR_EXTERNAL",
    "VAR_TEMP",
    "VAR_STAT",
    "VAR_INST",
    "VAR_CONFIG",
    "VAR_ACCESS",
];
const MODIFIERS: &[&str] = &[
    "ABSTRACT",
    "FINAL",
    "PUBLIC",
    "PRIVATE",
    "PROTECTED",
    "INTERNAL",
];
const ELEMENTARY_INTS: &[&str] = &[
    "SINT", "USINT", "INT", "UINT", "DINT", "UDINT", "LINT", "ULINT", "BYTE", "WORD", "DWORD",
    "LWORD", "BOOL", "BIT", "__XWORD", "__UXINT", "__XINT",
];

fn one_of(s: &str, list: &[&str]) -> bool {
    list.iter().any(|k| k.eq_ignore_ascii_case(s))
}

struct Parser<'a> {
    src: &'a str,
    toks: Vec<Token>,
    pos: usize,
    comments: Vec<Span>,
    lines: LineIndex,
    diags: Vec<Diagnostic>,
    pending: Vec<Attribute>,
    type_depth: usize,
}

impl<'a> Parser<'a> {
    // ---- token access

    fn peek(&self) -> Token {
        self.peek_at(0)
    }

    fn peek_at(&self, n: usize) -> Token {
        self.toks[(self.pos + n).min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != TokenKind::Eof {
            self.pos += 1;
        }
        t
    }

    fn at(&self, k: TokenKind) -> bool {
        self.peek().kind == k
    }

    fn text(&self, t: Token) -> &'a str {
        t.text(self.src)
    }

    fn kw(&self, kw: &str) -> bool {
        self.peek().is_kw(self.src, kw)
    }

    fn word(&self) -> Option<&'a str> {
        let t = self.peek();
        (t.kind == TokenKind::Ident).then(|| self.text(t))
    }

    fn eat(&mut self, k: TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn prev_end(&self) -> usize {
        if self.pos == 0 {
            0
        } else {
            self.toks[self.pos - 1].span.end
        }
    }

    fn first_on_line(&self, idx: usize) -> bool {
        if idx == 0 {
            return true;
        }
        let prev = self.toks[idx - 1].span.end.saturating_sub(1);
        self.lines.line(prev) < self.lines.line(self.toks[idx].span.start)
    }

    fn last_on_line(&self, idx: usize) -> bool {
        let next = self.toks[(idx + 1).min(self.toks.len() - 1)];
        next.kind == TokenKind::Eof
            || self.lines.line(next.span.start) > self.lines.line(self.toks[idx].span.start)
    }

    fn error(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diags.push(Diagnostic::error(code, span, msg));
    }

    /// Structural keyword: starts or ends a block at file level.
    fn is_structural(&self, idx: usize) -> bool {
        let t = self.toks[idx.min(self.toks.len() - 1)];
        if t.kind == TokenKind::Eof {
            return true;
        }
        if t.kind != TokenKind::Ident {
            return false;
        }
        let s = self.text(t);
        if one_of(s, VAR_KWS) || one_of(s, POU_ENDS) {
            return true;
        }
        if s.eq_ignore_ascii_case("TYPE") || s.eq_ignore_ascii_case("END_TYPE") {
            return true;
        }
        if one_of(s, LINE_START_HEADERS) {
            return self.first_on_line(idx);
        }
        if one_of(s, POU_HEADERS) {
            return true;
        }
        if s.eq_ignore_ascii_case("GET") || s.eq_ignore_ascii_case("SET") {
            return self.is_accessor_start(idx);
        }
        false
    }

    /// `GET`/`SET` alone on a line (or followed by VAR/END_GET) starts a property accessor block.
    fn is_accessor_start(&self, idx: usize) -> bool {
        if !self.first_on_line(idx) {
            return false;
        }
        if self.last_on_line(idx) {
            return true;
        }
        let n = self.toks[(idx + 1).min(self.toks.len() - 1)];
        n.kind == TokenKind::Pragma
            || (n.kind == TokenKind::Ident
                && (one_of(self.text(n), VAR_KWS) || one_of(self.text(n), POU_ENDS)))
    }

    // ---- comments / docs

    fn comments_between(&self, start: usize, end: usize) -> Vec<Span> {
        let i = self.comments.partition_point(|c| c.start < start);
        self.comments[i..]
            .iter()
            .take_while(|c| c.end <= end)
            .copied()
            .collect()
    }

    /// Leading comments before token `first` that do not trail the previous token's line,
    /// plus trailing comments on the line of `last_end`.
    fn doc_for(
        &self,
        prev_end: usize,
        first_start: usize,
        last_end: usize,
        next_start: usize,
    ) -> Option<String> {
        let mut parts = Vec::new();
        let prev_line = if prev_end == 0 {
            None
        } else {
            Some(self.lines.line(prev_end - 1))
        };
        for c in self.comments_between(prev_end, first_start) {
            if prev_line == Some(self.lines.line(c.start)) {
                continue;
            }
            let raw = c.text(self.src);
            if is_implementation_marker(raw) || is_cts_pragma_comment(raw) {
                continue;
            }
            parts.push(clean_comment(raw));
        }
        let last_line = self.lines.line(last_end.saturating_sub(1));
        for c in self.comments_between(last_end, next_start) {
            if self.lines.line(c.start) != last_line {
                break;
            }
            parts.push(clean_comment(c.text(self.src)));
        }
        parts.retain(|p| !p.is_empty());
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    }

    // ---- pragmas inside blocks

    /// Consumes a pragma token: attributes go to `pending`, messages to diagnostics.
    fn take_pragma(&mut self) {
        let t = self.bump();
        match classify_pragma(self.src, t) {
            PragmaKind::Attribute(a) => self.pending.push(a),
            PragmaKind::Message(code, m) => {
                let d = if code == DiagCode::PragmaError {
                    Diagnostic::warning(code, t.span, m)
                } else {
                    Diagnostic::info(code, t.span, m)
                };
                self.diags.push(d);
            }
            _ => {}
        }
    }

    // ---- file level

    fn parse_file(&mut self) -> Vec<DeclUnit> {
        let mut units: Vec<DeclUnit> = Vec::new();
        let mut current: Option<usize> = None;
        let mut owner: Option<String> = None;
        let mut last_property: Option<String> = None;
        loop {
            let t = self.peek();
            if t.kind == TokenKind::Eof {
                break;
            }
            if t.kind == TokenKind::Pragma {
                self.take_pragma();
                continue;
            }
            let word = self.word().unwrap_or("");
            let idx = self.pos;
            if one_of(word, POU_HEADERS)
                && (!one_of(word, LINE_START_HEADERS)
                    || self.first_on_line(idx)
                    || current.is_none())
            {
                let mut u = self.parse_header();
                let is_member = matches!(
                    u.kind,
                    UnitKind::Method | UnitKind::Property | UnitKind::Action
                );
                if is_member {
                    u.owner = owner.clone();
                    if u.kind == UnitKind::Property {
                        last_property = u.name.as_ref().map(|n| n.text.clone());
                    }
                } else {
                    owner = u.name.as_ref().map(|n| n.text.clone());
                    last_property = None;
                }
                units.push(u);
                current = Some(units.len() - 1);
                continue;
            }
            if (word.eq_ignore_ascii_case("GET") || word.eq_ignore_ascii_case("SET"))
                && self.is_accessor_start(idx)
            {
                let tok = self.bump();
                let kind = if word.eq_ignore_ascii_case("GET") {
                    UnitKind::Getter
                } else {
                    UnitKind::Setter
                };
                let mut u = DeclUnit::new(kind, tok.span);
                u.name = Some(Name {
                    text: if kind == UnitKind::Getter {
                        "Get"
                    } else {
                        "Set"
                    }
                    .to_string(),
                    span: tok.span,
                });
                u.owner = last_property.clone().or_else(|| owner.clone());
                u.attributes = std::mem::take(&mut self.pending);
                units.push(u);
                current = Some(units.len() - 1);
                continue;
            }
            if word.eq_ignore_ascii_case("TYPE") {
                let start = self.pos;
                let types = self.parse_type_block();
                let span = Span::new(self.toks[start].span.start, self.prev_end());
                // merge consecutive TYPE blocks into one unit
                match units.last_mut() {
                    Some(u) if u.kind == UnitKind::Types && current.is_none() => {
                        u.types.extend(types);
                        u.span = u.span.to(span);
                    }
                    _ => {
                        let mut u = DeclUnit::new(UnitKind::Types, span);
                        u.types = types;
                        units.push(u);
                    }
                }
                current = None;
                continue;
            }
            if one_of(word, VAR_KWS) {
                let sec = self.parse_var_section();
                match current {
                    Some(i) => {
                        units[i].span = units[i].span.to(sec.span);
                        units[i].sections.push(sec);
                    }
                    None => {
                        let mut u = DeclUnit::new(UnitKind::Variables, sec.span);
                        u.attributes = sec.attributes.clone();
                        u.sections.push(sec);
                        units.push(u);
                        current = Some(units.len() - 1);
                    }
                }
                continue;
            }
            if one_of(word, POU_ENDS) {
                self.bump();
                let w = word.to_ascii_uppercase();
                if matches!(
                    w.as_str(),
                    "END_PROGRAM" | "END_FUNCTION_BLOCK" | "END_FUNCTION" | "END_INTERFACE"
                ) {
                    owner = None;
                    last_property = None;
                } else if w == "END_PROPERTY" {
                    last_property = None;
                }
                current = None;
                continue;
            }
            if word.eq_ignore_ascii_case("END_VAR")
                || word.eq_ignore_ascii_case("END_TYPE")
                || word.eq_ignore_ascii_case("END_STRUCT")
            {
                let t = self.bump();
                self.error(
                    DiagCode::UnexpectedToken,
                    t.span,
                    format!("'{}' without matching opening keyword", self.text(t)),
                );
                continue;
            }
            // implementation code (or garbage)
            let marker = self.implementation_marker_before(self.pos);
            match current {
                Some(i)
                    if units[i].kind != UnitKind::Types
                        && (units[i].kind != UnitKind::Variables || marker) =>
                {
                    units[i].has_implementation = true;
                }
                None if marker => {}
                _ => {
                    let t = self.peek();
                    self.error(
                        DiagCode::UnexpectedToken,
                        t.span,
                        format!("unexpected '{}', expected a declaration", self.text(t)),
                    );
                }
            }
            self.pending.clear();
            self.skip_implementation();
        }
        if !self.pending.is_empty() {
            // attributes at the very end belong to nothing
            self.pending.clear();
        }
        units
    }

    /// True if a `// --- implementation ---` comment (CTS layout) precedes token `idx`.
    fn implementation_marker_before(&self, idx: usize) -> bool {
        let start = if idx == 0 {
            0
        } else {
            self.toks[idx - 1].span.end
        };
        let end = self.toks[idx].span.start;
        self.comments_between(start, end)
            .iter()
            .any(|c| is_implementation_marker(c.text(self.src)))
    }

    fn skip_implementation(&mut self) {
        // always make progress
        self.bump();
        while !self.is_structural(self.pos) {
            self.bump();
        }
    }

    fn parse_qualname(&mut self) -> Option<QualName> {
        let t = self.peek();
        if t.kind != TokenKind::Ident {
            return None;
        }
        self.bump();
        let mut parts = vec![Name {
            text: self.text(t).to_string(),
            span: t.span,
        }];
        while self.at(TokenKind::Dot) && self.peek_at(1).kind == TokenKind::Ident {
            self.bump();
            let n = self.bump();
            parts.push(Name {
                text: self.text(n).to_string(),
                span: n.span,
            });
        }
        let span = parts[0].span.to(parts[parts.len() - 1].span);
        Some(QualName { parts, span })
    }

    fn parse_qualname_list(&mut self) -> Vec<QualName> {
        let mut v = Vec::new();
        loop {
            match self.parse_qualname() {
                Some(q) => v.push(q),
                None => {
                    let t = self.peek();
                    self.error(
                        DiagCode::IncompleteDeclaration,
                        t.span,
                        "expected a type name",
                    );
                    break;
                }
            }
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        v
    }

    fn parse_header(&mut self) -> DeclUnit {
        let prev_end = self.prev_end();
        let kw = self.bump();
        let kind = match self.text(kw).to_ascii_uppercase().as_str() {
            "PROGRAM" => UnitKind::Program,
            "FUNCTION_BLOCK" => UnitKind::FunctionBlock,
            "FUNCTION" => UnitKind::Function,
            "INTERFACE" => UnitKind::Interface,
            "METHOD" => UnitKind::Method,
            "PROPERTY" => UnitKind::Property,
            _ => UnitKind::Action,
        };
        let mut u = DeclUnit::new(kind, kw.span);
        u.attributes = std::mem::take(&mut self.pending);
        while let Some(w) = self.word() {
            if one_of(w, MODIFIERS) {
                u.modifiers.push(w.to_ascii_uppercase());
                self.bump();
            } else {
                break;
            }
        }
        let name_tok = self.peek();
        if name_tok.kind == TokenKind::Ident
            && !self.is_structural(self.pos)
            && !self.kw("EXTENDS")
            && !self.kw("IMPLEMENTS")
        {
            self.bump();
            u.name = Some(Name {
                text: self.text(name_tok).to_string(),
                span: name_tok.span,
            });
        } else {
            self.error(
                DiagCode::IncompleteDeclaration,
                Span::new(kw.span.end, kw.span.end),
                format!("{} without a name", self.text(kw).to_ascii_uppercase()),
            );
        }
        loop {
            if self.kw("EXTENDS") {
                self.bump();
                u.extends.extend(self.parse_qualname_list());
            } else if self.kw("IMPLEMENTS") {
                self.bump();
                u.implements.extend(self.parse_qualname_list());
            } else {
                break;
            }
        }
        if self.at(TokenKind::Colon) {
            self.bump();
            if kind == UnitKind::Action {
                // `ACTION A:` (CTS combined layout)
            } else if self.is_structural(self.pos) {
                self.error(
                    DiagCode::InvalidType,
                    self.peek().span,
                    "missing return type",
                );
            } else {
                u.return_type = Some(self.parse_type());
            }
        } else if kind == UnitKind::Property {
            self.error(
                DiagCode::MissingToken,
                Span::new(self.prev_end(), self.prev_end()),
                "PROPERTY needs ': <type>'",
            );
        }
        self.eat(TokenKind::Semi);
        u.span = Span::new(kw.span.start, self.prev_end());
        u.doc = self.doc_for(
            prev_end,
            kw.span.start,
            self.prev_end(),
            self.peek().span.start,
        );
        u
    }

    // ---- VAR sections

    fn parse_var_section(&mut self) -> VarSection {
        let kw = self.bump();
        let kind = VarKind::from_keyword(self.text(kw)).unwrap_or(VarKind::Var);
        let mut sec = VarSection {
            kind,
            constant: false,
            retain: false,
            persistent: false,
            attributes: std::mem::take(&mut self.pending),
            vars: Vec::new(),
            span: kw.span,
        };
        while let Some(w) = self.word() {
            match w.to_ascii_uppercase().as_str() {
                "CONSTANT" => sec.constant = true,
                "RETAIN" => sec.retain = true,
                "PERSISTENT" => sec.persistent = true,
                "NON_RETAIN" => {}
                _ => break,
            }
            self.bump();
        }
        sec.vars = self.parse_decl_list(&["END_VAR"], "VAR");
        sec.span = Span::new(kw.span.start, self.prev_end());
        sec
    }

    /// Parses declarations until one of `ends` (consumed). Stops without consuming at a
    /// structural keyword (reporting the missing end keyword).
    fn parse_decl_list(&mut self, ends: &[&str], block: &str) -> Vec<VarDecl> {
        let mut vars = Vec::new();
        let open = self.toks[self.pos.saturating_sub(1)].span;
        loop {
            let t = self.peek();
            match t.kind {
                TokenKind::Eof => {
                    self.error(
                        DiagCode::UnclosedBlock,
                        open,
                        format!("{block} block is not closed with {}", ends[0]),
                    );
                    break;
                }
                TokenKind::Pragma => {
                    self.take_pragma();
                    continue;
                }
                TokenKind::Semi => {
                    self.bump();
                    continue;
                }
                _ => {}
            }
            if let Some(w) = self.word()
                && one_of(w, ends)
            {
                self.bump();
                self.eat(TokenKind::Semi);
                break;
            }
            if self.is_structural(self.pos)
                || self.kw("END_STRUCT")
                || self.kw("END_UNION")
                || self.kw("END_VAR")
            {
                self.error(
                    DiagCode::MissingToken,
                    Span::new(self.prev_end(), self.prev_end()),
                    format!("missing {} before '{}'", ends[0], self.text(t)),
                );
                break;
            }
            if t.kind == TokenKind::Ident {
                let before = self.pos;
                self.parse_var_decl(&mut vars, ends);
                if self.pos == before {
                    self.bump();
                }
            } else {
                self.error(
                    DiagCode::UnexpectedToken,
                    t.span,
                    format!("unexpected '{}' in declaration list", self.text(t)),
                );
                self.recover_to_semi(ends);
            }
        }
        self.pending.clear();
        vars
    }

    /// Skips to just after the next `;` (or stops before an end keyword / structural token).
    fn recover_to_semi(&mut self, ends: &[&str]) {
        loop {
            let t = self.peek();
            if t.kind == TokenKind::Eof {
                return;
            }
            if t.kind == TokenKind::Semi {
                self.bump();
                return;
            }
            if let Some(w) = self.word()
                && (one_of(w, ends)
                    || w.eq_ignore_ascii_case("END_STRUCT")
                    || w.eq_ignore_ascii_case("END_UNION")
                    || w.eq_ignore_ascii_case("END_VAR"))
            {
                return;
            }
            if self.is_structural(self.pos) {
                return;
            }
            self.bump();
        }
    }

    fn parse_var_decl(&mut self, out: &mut Vec<VarDecl>, ends: &[&str]) {
        let prev_end = self.prev_end();
        let first = self.peek();
        let attrs = std::mem::take(&mut self.pending);
        // name list with optional AT per name
        let mut names: Vec<(Vec<Name>, Option<String>)> = Vec::new();
        loop {
            let t = self.peek();
            if t.kind != TokenKind::Ident {
                self.error(
                    DiagCode::IncompleteDeclaration,
                    t.span,
                    "expected a variable name",
                );
                self.recover_to_semi(ends);
                return;
            }
            self.bump();
            let mut path = vec![Name {
                text: self.text(t).to_string(),
                span: t.span,
            }];
            while self.at(TokenKind::Dot) && self.peek_at(1).kind == TokenKind::Ident {
                self.bump();
                let n = self.bump();
                path.push(Name {
                    text: self.text(n).to_string(),
                    span: n.span,
                });
            }
            let mut addr = None;
            if self.kw("AT") {
                self.bump();
                let a = self.peek();
                if a.kind == TokenKind::Address {
                    self.bump();
                    addr = Some(self.text(a).to_string());
                } else {
                    self.error(
                        DiagCode::IncompleteDeclaration,
                        a.span,
                        "expected an address after AT",
                    );
                }
            }
            names.push((path, addr));
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let ty = if self.eat(TokenKind::Colon) {
            if self.at(TokenKind::Semi)
                || self.at(TokenKind::Assign)
                || self.is_structural(self.pos)
            {
                self.error(
                    DiagCode::IncompleteDeclaration,
                    self.peek().span,
                    "missing type after ':'",
                );
                TypeExpr::Error(Span::new(self.prev_end(), self.prev_end()))
            } else {
                self.parse_type()
            }
        } else {
            let t = self.peek();
            self.error(
                DiagCode::MissingToken,
                Span::new(self.prev_end(), self.prev_end()),
                format!("expected ':' before '{}'", self.text(t)),
            );
            // `a INT;` — try to take the type anyway when it is a single name followed by `;`
            if t.kind == TokenKind::Ident
                && !self.is_structural(self.pos)
                && matches!(self.peek_at(1).kind, TokenKind::Semi | TokenKind::Assign)
            {
                self.parse_type()
            } else {
                self.recover_to_semi(ends);
                let span = Span::new(first.span.start, self.prev_end());
                for (path, address) in names {
                    let name = path.last().cloned().unwrap_or(Name {
                        text: String::new(),
                        span: first.span,
                    });
                    out.push(VarDecl {
                        name,
                        path,
                        address,
                        ty: TypeExpr::Error(span),
                        init: None,
                        init_expr: None,
                        attributes: attrs.clone(),
                        doc: None,
                        span,
                    });
                }
                return;
            }
        };
        // initialiser
        let mut init = None;
        let mut init_expr = None;
        let ref_init = self.kw("REF") && self.peek_at(1).kind == TokenKind::Eq;
        if self.at(TokenKind::Assign) || ref_init {
            self.bump();
            if ref_init {
                self.bump();
            }
            let start_idx = self.pos;
            let start = self.peek().span.start;
            let mut depth = 0i32;
            loop {
                let t = self.peek();
                match t.kind {
                    TokenKind::Eof => break,
                    TokenKind::LParen | TokenKind::LBracket => depth += 1,
                    TokenKind::RParen | TokenKind::RBracket => depth -= 1,
                    TokenKind::Semi if depth <= 0 => break,
                    _ => {}
                }
                if let Some(w) = self.word()
                    && (one_of(w, ends)
                        || w.eq_ignore_ascii_case("END_STRUCT")
                        || w.eq_ignore_ascii_case("END_VAR"))
                {
                    break;
                }
                if self.pos > start_idx && self.is_structural(self.pos) {
                    break;
                }
                // missing ';': a new `name :` declaration starts on the next line
                if depth <= 0
                    && self.pos > start_idx
                    && t.kind == TokenKind::Ident
                    && self.first_on_line(self.pos)
                    && matches!(self.peek_at(1).kind, TokenKind::Colon | TokenKind::Comma)
                {
                    break;
                }
                self.bump();
            }
            let end = self.prev_end().max(start);
            let text = self.src[start..end].trim().to_string();
            if text.is_empty() {
                self.error(
                    DiagCode::IncompleteDeclaration,
                    Span::new(start, start),
                    "missing initial value after ':='",
                );
            } else {
                // keep a parsed expression for simple initialisers (constant folding)
                let mut sub: Vec<Token> = self.toks[start_idx..self.pos].to_vec();
                sub.push(Token {
                    kind: TokenKind::Eof,
                    span: Span::new(end, end),
                });
                let mut ep = ExprParser::new(self.src, &sub, 0);
                let e = ep.parse_expr();
                if ep.pos == sub.len() - 1 && ep.diags.is_empty() {
                    init_expr = Some(e);
                }
                init = Some(text);
            }
        }
        let last_end = self.prev_end();
        if !self.eat(TokenKind::Semi) {
            let t = self.peek();
            let at_end = self.word().is_some_and(|w| one_of(w, ends));
            if at_end {
                // CODESYS accepts the last declaration of a block without ';'
                self.diags.push(Diagnostic::info(
                    DiagCode::MissingToken,
                    Span::new(last_end, last_end),
                    format!("missing ';' before {}", self.text(t).to_ascii_uppercase()),
                ));
            } else {
                self.error(
                    DiagCode::MissingToken,
                    Span::new(last_end, last_end),
                    "missing ';'",
                );
            }
            if !at_end && !self.is_structural(self.pos) && !self.first_on_line(self.pos) {
                // garbage on the same line: skip it
                let _ = t;
                self.recover_to_semi(ends);
            }
        }
        let semi_end = self.prev_end();
        let next_start = self.peek().span.start;
        let doc = self.doc_for(prev_end, first.span.start, semi_end, next_start);
        let span = Span::new(first.span.start, semi_end.max(first.span.end));
        for (path, address) in names {
            let name = path.last().cloned().unwrap_or(Name {
                text: String::new(),
                span: first.span,
            });
            out.push(VarDecl {
                name,
                path,
                address,
                ty: ty.clone(),
                init: init.clone(),
                init_expr: init_expr.clone(),
                attributes: attrs.clone(),
                doc: doc.clone(),
                span,
            });
        }
    }

    // ---- types

    fn parse_const_expr(&mut self) -> Expr {
        let (e, pos, diags) = {
            let mut ep = ExprParser::new(self.src, &self.toks, self.pos);
            let e = ep.parse_expr();
            (e, ep.pos, ep.diags)
        };
        self.pos = pos;
        self.diags.extend(diags);
        e
    }

    fn expect(&mut self, k: TokenKind, what: &str) -> bool {
        if self.eat(k) {
            true
        } else {
            let t = self.peek();
            self.error(
                DiagCode::MissingToken,
                t.span,
                format!("expected {what} before '{}'", self.text(t)),
            );
            false
        }
    }

    fn parse_type(&mut self) -> TypeExpr {
        if self.type_depth >= MAX_TYPE_DEPTH {
            let t = self.peek();
            self.error(DiagCode::InvalidType, t.span, "type nested too deeply");
            return TypeExpr::Error(Span::new(t.span.start, t.span.start));
        }
        self.type_depth += 1;
        let r = self.parse_type_inner();
        self.type_depth -= 1;
        r
    }

    fn parse_type_inner(&mut self) -> TypeExpr {
        let t = self.peek();
        let start = t.span.start;
        if t.kind == TokenKind::LParen {
            let values = self.parse_enum_values();
            let base = self.parse_enum_base().map(Box::new);
            return TypeExpr::Enum {
                values,
                base,
                span: Span::new(start, self.prev_end()),
            };
        }
        if t.kind != TokenKind::Ident || self.is_structural(self.pos) {
            self.error(
                DiagCode::InvalidType,
                t.span,
                format!("expected a type, found '{}'", self.text(t)),
            );
            return TypeExpr::Error(Span::new(t.span.start, t.span.start));
        }
        let w = self.text(t).to_ascii_uppercase();
        match w.as_str() {
            "ARRAY" => {
                self.bump();
                let mut dims = Vec::new();
                if self.expect(TokenKind::LBracket, "'['") {
                    loop {
                        if self.at(TokenKind::Star) {
                            let s = self.bump();
                            dims.push(ArrayDim::Star(s.span));
                        } else if self.at(TokenKind::RBracket) {
                            break;
                        } else {
                            let lo = self.parse_const_expr();
                            if self.expect(TokenKind::DotDot, "'..'") {
                                let hi = self.parse_const_expr();
                                dims.push(ArrayDim::Range { lo, hi });
                            } else {
                                dims.push(ArrayDim::Range { hi: lo.clone(), lo });
                            }
                        }
                        if !self.eat(TokenKind::Comma) {
                            break;
                        }
                    }
                    if !self.eat(TokenKind::RBracket) {
                        let t = self.peek();
                        self.error(DiagCode::MissingToken, t.span, "expected ']'");
                        // skip to OF
                        while !self.kw("OF")
                            && !self.at(TokenKind::Semi)
                            && !self.is_structural(self.pos)
                        {
                            self.bump();
                        }
                    }
                }
                let elem = if self.kw("OF") {
                    self.bump();
                    self.parse_type()
                } else {
                    let t = self.peek();
                    self.error(DiagCode::MissingToken, t.span, "expected OF");
                    TypeExpr::Error(Span::new(t.span.start, t.span.start))
                };
                TypeExpr::Array {
                    dims,
                    elem: Box::new(elem),
                    span: Span::new(start, self.prev_end()),
                }
            }
            "POINTER" | "REFERENCE" => {
                self.bump();
                if self.kw("TO") {
                    self.bump();
                } else {
                    let t = self.peek();
                    self.error(
                        DiagCode::MissingToken,
                        t.span,
                        format!("expected TO after {w}"),
                    );
                }
                let inner = Box::new(self.parse_type());
                let span = Span::new(start, self.prev_end());
                if w == "POINTER" {
                    TypeExpr::Pointer(inner, span)
                } else {
                    TypeExpr::Reference(inner, span)
                }
            }
            "STRING" | "WSTRING" => {
                self.bump();
                let mut len = None;
                if self.at(TokenKind::LParen) || self.at(TokenKind::LBracket) {
                    let close = if self.at(TokenKind::LParen) {
                        TokenKind::RParen
                    } else {
                        TokenKind::RBracket
                    };
                    self.bump();
                    len = Some(self.parse_const_expr());
                    self.expect(close, "closing bracket of the string length");
                }
                TypeExpr::String {
                    wide: w == "WSTRING",
                    len,
                    span: Span::new(start, self.prev_end()),
                }
            }
            "STRUCT" | "UNION" => {
                self.error(
                    DiagCode::InvalidType,
                    t.span,
                    format!("{w} is only allowed in a TYPE declaration"),
                );
                self.bump();
                let end = if w == "STRUCT" {
                    "END_STRUCT"
                } else {
                    "END_UNION"
                };
                let _ = self.parse_decl_list(&[end], &w);
                TypeExpr::Error(Span::new(start, self.prev_end()))
            }
            _ => {
                let name = self.parse_qualname().expect("ident checked above");
                if self.at(TokenKind::LParen) {
                    // subrange `INT (0..100)` or FB_init arguments `FB_X(1, 2)`
                    let is_range = self.paren_contains_dotdot();
                    if is_range {
                        self.bump();
                        let lo = self.parse_const_expr();
                        self.expect(TokenKind::DotDot, "'..'");
                        let hi = self.parse_const_expr();
                        self.expect(TokenKind::RParen, "')'");
                        return TypeExpr::Subrange {
                            base: name,
                            lo,
                            hi,
                            span: Span::new(start, self.prev_end()),
                        };
                    }
                    let open = self.pos;
                    let mut depth = 0;
                    loop {
                        let t = self.peek();
                        match t.kind {
                            TokenKind::LParen => depth += 1,
                            TokenKind::RParen => {
                                depth -= 1;
                                if depth == 0 {
                                    self.bump();
                                    break;
                                }
                            }
                            TokenKind::Eof | TokenKind::Semi => break,
                            _ => {}
                        }
                        self.bump();
                    }
                    let a = self.toks[open].span.start;
                    let args = self.src[a..self.prev_end().max(a)].to_string();
                    if one_of(name.last(), ELEMENTARY_INTS) {
                        self.error(DiagCode::InvalidType, name.span, "subrange needs 'lo..hi'");
                    }
                    return TypeExpr::Named {
                        name,
                        args: Some(args),
                    };
                }
                TypeExpr::Named { name, args: None }
            }
        }
    }

    fn paren_contains_dotdot(&self) -> bool {
        let mut depth = 0;
        let mut i = self.pos;
        while i < self.toks.len() {
            match self.toks[i].kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return false;
                    }
                }
                TokenKind::DotDot if depth == 1 => return true,
                TokenKind::Semi | TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn parse_enum_values(&mut self) -> Vec<EnumValue> {
        let open = self.bump(); // (
        let mut values = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                TokenKind::RParen => {
                    self.bump();
                    break;
                }
                TokenKind::Eof | TokenKind::Semi => {
                    self.error(
                        DiagCode::MissingToken,
                        open.span,
                        "enumeration is not closed with ')'",
                    );
                    break;
                }
                TokenKind::Pragma => {
                    self.take_pragma();
                    continue;
                }
                TokenKind::Comma => {
                    self.bump();
                    continue;
                }
                TokenKind::Ident if !self.is_structural(self.pos) => {
                    let prev_end = self.prev_end();
                    self.bump();
                    let name = Name {
                        text: self.text(t).to_string(),
                        span: t.span,
                    };
                    let value = if self.eat(TokenKind::Assign) {
                        Some(self.parse_const_expr())
                    } else {
                        None
                    };
                    let last = self.prev_end();
                    // trailing doc belongs after the comma
                    let after = if self.at(TokenKind::Comma) {
                        self.peek().span.end
                    } else {
                        last
                    };
                    let next = self
                        .peek_at(usize::from(self.at(TokenKind::Comma)))
                        .span
                        .start;
                    let doc = self.doc_for(prev_end, t.span.start, after, next);
                    values.push(EnumValue {
                        name,
                        value,
                        attributes: std::mem::take(&mut self.pending),
                        doc,
                    });
                    if !self.at(TokenKind::Comma) && !self.at(TokenKind::RParen) {
                        let t = self.peek();
                        self.error(
                            DiagCode::UnexpectedToken,
                            t.span,
                            format!("unexpected '{}' in enumeration", self.text(t)),
                        );
                        if self.is_structural(self.pos) {
                            break;
                        }
                        self.bump();
                    }
                }
                _ => {
                    self.error(
                        DiagCode::UnexpectedToken,
                        t.span,
                        format!("unexpected '{}' in enumeration", self.text(t)),
                    );
                    if self.is_structural(self.pos) {
                        break;
                    }
                    self.bump();
                }
            }
        }
        values
    }

    fn parse_enum_base(&mut self) -> Option<TypeExpr> {
        let t = self.peek();
        if t.kind == TokenKind::Ident && !self.is_structural(self.pos) {
            Some(self.parse_type())
        } else {
            None
        }
    }

    fn parse_type_block(&mut self) -> Vec<TypeDecl> {
        let kw = self.bump(); // TYPE
        let block_attrs = std::mem::take(&mut self.pending);
        let mut out = Vec::new();
        let mut first = true;
        loop {
            let t = self.peek();
            match t.kind {
                TokenKind::Eof => {
                    self.error(
                        DiagCode::UnclosedBlock,
                        kw.span,
                        "TYPE is not closed with END_TYPE",
                    );
                    break;
                }
                TokenKind::Pragma => {
                    self.take_pragma();
                    continue;
                }
                TokenKind::Semi => {
                    self.bump();
                    continue;
                }
                _ => {}
            }
            if self.kw("END_TYPE") {
                self.bump();
                self.eat(TokenKind::Semi);
                break;
            }
            if self.is_structural(self.pos) {
                self.error(
                    DiagCode::MissingToken,
                    Span::new(self.prev_end(), self.prev_end()),
                    "missing END_TYPE",
                );
                break;
            }
            if t.kind != TokenKind::Ident {
                self.error(
                    DiagCode::UnexpectedToken,
                    t.span,
                    format!("unexpected '{}' in TYPE", self.text(t)),
                );
                self.recover_to_semi(&["END_TYPE"]);
                continue;
            }
            let mut attrs = std::mem::take(&mut self.pending);
            if first {
                let mut b = block_attrs.clone();
                b.append(&mut attrs);
                attrs = b;
                first = false;
            }
            let prev_end = if out.is_empty() {
                kw.span.start
            } else {
                self.prev_end()
            };
            let name_tok = self.bump();
            let name = Name {
                text: self.text(name_tok).to_string(),
                span: name_tok.span,
            };
            let mut extends = Vec::new();
            if self.kw("EXTENDS") {
                self.bump();
                extends = self.parse_qualname_list();
            }
            if !self.eat(TokenKind::Colon) {
                let t = self.peek();
                self.error(
                    DiagCode::MissingToken,
                    t.span,
                    format!("expected ':' after type name '{}'", name.text),
                );
                if !(self.kw("STRUCT") || self.kw("UNION") || self.at(TokenKind::LParen)) {
                    self.recover_to_semi(&["END_TYPE"]);
                    continue;
                }
            }
            if self.kw("EXTENDS") {
                self.bump();
                extends.extend(self.parse_qualname_list());
            }
            let header_end = self.prev_end();
            let body = if self.kw("STRUCT") || self.kw("UNION") {
                let is_struct = self.kw("STRUCT");
                let open = self.bump();
                let end = if is_struct { "END_STRUCT" } else { "END_UNION" };
                let members = self.parse_decl_list(&[end], self.text(open));
                // optional `EXTENDS` after END_STRUCT is not CODESYS syntax; ignore
                if is_struct {
                    TypeBody::Struct { members }
                } else {
                    TypeBody::Union { members }
                }
            } else if self.at(TokenKind::LParen) {
                let values = self.parse_enum_values();
                let base = self.parse_enum_base();
                let default = if self.eat(TokenKind::Assign) {
                    let s = self.peek().span.start;
                    while !self.at(TokenKind::Semi) && !self.is_structural(self.pos) {
                        self.bump();
                    }
                    Some(self.src[s..self.prev_end().max(s)].trim().to_string())
                } else {
                    None
                };
                if !self.eat(TokenKind::Semi) && !self.kw("END_TYPE") {
                    self.error(
                        DiagCode::MissingToken,
                        Span::new(self.prev_end(), self.prev_end()),
                        "missing ';'",
                    );
                }
                TypeBody::Enum {
                    values,
                    base,
                    default,
                }
            } else {
                let ty = self.parse_type();
                let init = if self.eat(TokenKind::Assign) {
                    let s = self.peek().span.start;
                    while !self.at(TokenKind::Semi) && !self.is_structural(self.pos) {
                        self.bump();
                    }
                    Some(self.src[s..self.prev_end().max(s)].trim().to_string())
                } else {
                    None
                };
                if !self.eat(TokenKind::Semi) && !self.kw("END_TYPE") {
                    self.error(
                        DiagCode::MissingToken,
                        Span::new(self.prev_end(), self.prev_end()),
                        "missing ';'",
                    );
                    self.recover_to_semi(&["END_TYPE"]);
                }
                TypeBody::Alias { ty, init }
            };
            let doc = self
                .doc_for(
                    prev_end,
                    name_tok.span.start,
                    header_end,
                    self.peek().span.start,
                )
                .or_else(|| {
                    // comment directly before TYPE
                    if out.is_empty() {
                        self.doc_for(0, kw.span.start, kw.span.start, kw.span.start)
                    } else {
                        None
                    }
                });
            out.push(TypeDecl {
                name,
                extends,
                body,
                attributes: attrs,
                doc,
                span: Span::new(name_tok.span.start, self.prev_end()),
            });
        }
        out
    }
}

/// `// --- implementation ---` separator written by cds-text-sync.
pub fn is_implementation_marker(comment: &str) -> bool {
    let c = clean_comment(comment);
    c.trim_matches(|ch: char| ch == '-' || ch.is_whitespace())
        .eq_ignore_ascii_case("implementation")
}

/// `(* cds-text-sync: TypeGuid=… *)` metadata comment written by cds-text-sync.
pub fn is_cts_pragma_comment(comment: &str) -> bool {
    clean_comment(comment)
        .to_ascii_lowercase()
        .starts_with("cds-text-sync:")
}

/// Strips comment delimiters and surrounding whitespace.
pub fn clean_comment(raw: &str) -> String {
    let body = if let Some(r) = raw.strip_prefix("//") {
        r
    } else if raw.starts_with("(*") || raw.starts_with("/*") {
        let r = &raw[2..];
        r.strip_suffix("*)")
            .or_else(|| r.strip_suffix("*/"))
            .unwrap_or(r)
    } else {
        raw
    };
    let lines: Vec<&str> = body
        .lines()
        .map(|l| {
            let t = l.trim();
            t.strip_prefix('*').map(str::trim).unwrap_or(t)
        })
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}
