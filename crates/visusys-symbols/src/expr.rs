//! ST expression syntax tree and a tolerant Pratt parser.
//!
//! The same parser is used for binding expressions of visualization properties
//! (`NOT GVL.xRun`, `SEL(GVL.x, 16#FF00FF00, 16#FFFF0000)`), for array bounds and
//! string lengths in declarations (`0..GVL.cMax-1`) and for enum values.
//!
//! The parser never panics and always returns a tree; unparsable parts become
//! [`ExprKind::Error`] nodes plus diagnostics.

use crate::diag::{DiagCode, Diagnostic, Span};
use crate::lexer::{self, Token, TokenKind};

/// An identifier with its location.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name {
    /// Identifier text as written.
    pub text: String,
    /// Location.
    pub span: Span,
}

/// Literal values.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    /// Integer literal (value `None` if it overflows).
    Int(Option<i128>),
    /// Real literal.
    Real(Option<f64>),
    /// `TRUE` / `FALSE`.
    Bool(bool),
    /// `'…'` (wide = false) or `"…"` (wide = true), unescaped value.
    String {
        /// Decoded value.
        value: String,
        /// `"…"` WSTRING literal.
        wide: bool,
    },
    /// Typed literal such as `T#5s`, `INT#5`, `E_Mode#Run`.
    Typed {
        /// Upper-cased prefix before `#` (`T`, `INT`, `E_MODE`).
        prefix: String,
        /// Text after `#`.
        value: String,
    },
    /// Direct address `%IX0.0`.
    Address(String),
}

/// Unary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// `NOT`
    Not,
    /// `-`
    Neg,
    /// `+`
    Plus,
}

/// Binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `OR`
    Or,
    /// `OR_ELSE`
    OrElse,
    /// `XOR`
    Xor,
    /// `AND` / `&`
    And,
    /// `AND_THEN`
    AndThen,
    /// `=`
    Eq,
    /// `<>`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `MOD`
    Mod,
    /// `**`
    Pow,
}

impl BinOp {
    /// True for comparison operators (result BOOL).
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }

    /// True for logical/bitwise operators.
    pub fn is_logical(self) -> bool {
        matches!(
            self,
            BinOp::Or | BinOp::OrElse | BinOp::Xor | BinOp::And | BinOp::AndThen
        )
    }
}

/// A call argument: positional `e`, named input `x := e` or output `x => v`.
#[derive(Debug, Clone, PartialEq)]
pub struct CallArg {
    /// Formal parameter name for named arguments.
    pub name: Option<Name>,
    /// `=>` output binding.
    pub output: bool,
    /// Actual value.
    pub value: Expr,
}

/// Expression node kinds.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// Identifier.
    Ident(Name),
    /// Literal.
    Literal(Literal),
    /// `base.member`
    Member {
        /// Left side.
        base: Box<Expr>,
        /// Member name.
        member: Name,
    },
    /// `base.3` bit access.
    Bit {
        /// Left side.
        base: Box<Expr>,
        /// Bit number.
        bit: u32,
        /// Span of the bit number.
        bit_span: Span,
    },
    /// `base[i, j]`
    Index {
        /// Left side.
        base: Box<Expr>,
        /// Index expressions.
        indices: Vec<Expr>,
    },
    /// `base^`
    Deref(Box<Expr>),
    /// Unary operation.
    Unary {
        /// Operator.
        op: UnOp,
        /// Operand.
        operand: Box<Expr>,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: BinOp,
        /// Left operand.
        lhs: Box<Expr>,
        /// Right operand.
        rhs: Box<Expr>,
    },
    /// Function / method / FB call.
    Call {
        /// Callee.
        callee: Box<Expr>,
        /// Arguments.
        args: Vec<CallArg>,
    },
    /// `( e )`
    Paren(Box<Expr>),
    /// `<toggle/tap variable>` / `<NOT toggle/tap variable>` editor placeholder.
    Placeholder {
        /// `<NOT …>` form.
        negated: bool,
    },
    /// Unparsable part.
    Error,
}

/// An expression with its location.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// Node kind.
    pub kind: ExprKind,
    /// Location.
    pub span: Span,
}

impl Expr {
    fn new(kind: ExprKind, span: Span) -> Self {
        Expr { kind, span }
    }

    /// An error node.
    pub fn error(span: Span) -> Self {
        Expr::new(ExprKind::Error, span)
    }

    /// True if the tree contains an error node.
    pub fn has_error(&self) -> bool {
        let mut err = false;
        self.walk(&mut |e| {
            if matches!(e.kind, ExprKind::Error) {
                err = true;
            }
        });
        err
    }

    /// Pre-order walk over all nodes.
    pub fn walk(&self, f: &mut dyn FnMut(&Expr)) {
        f(self);
        match &self.kind {
            ExprKind::Member { base, .. } | ExprKind::Bit { base, .. } | ExprKind::Deref(base) => {
                base.walk(f)
            }
            ExprKind::Index { base, indices } => {
                base.walk(f);
                for i in indices {
                    i.walk(f);
                }
            }
            ExprKind::Unary { operand, .. } => operand.walk(f),
            ExprKind::Binary { lhs, rhs, .. } => {
                lhs.walk(f);
                rhs.walk(f);
            }
            ExprKind::Call { callee, args } => {
                callee.walk(f);
                for a in args {
                    a.value.walk(f);
                }
            }
            ExprKind::Paren(e) => e.walk(f),
            _ => {}
        }
    }

    /// Flattens a path expression (`a.b[1]^.c.3`) into root + steps; `None` if this is not a path.
    pub fn as_path(&self) -> Option<Path> {
        let mut steps = Vec::new();
        let mut cur = self;
        loop {
            match &cur.kind {
                ExprKind::Ident(n) => {
                    steps.reverse();
                    return Some(Path {
                        root: n.clone(),
                        steps,
                        span: self.span,
                    });
                }
                ExprKind::Member { base, member } => {
                    steps.push(PathStep::Member(member.clone()));
                    cur = base;
                }
                ExprKind::Bit {
                    base,
                    bit,
                    bit_span,
                } => {
                    steps.push(PathStep::Bit(*bit, *bit_span));
                    cur = base;
                }
                ExprKind::Index { base, indices } => {
                    let open = base.span.end;
                    steps.push(PathStep::Index(
                        indices.clone(),
                        Span::new(open, cur.span.end),
                    ));
                    cur = base;
                }
                ExprKind::Deref(base) => {
                    steps.push(PathStep::Deref(Span::new(base.span.end, cur.span.end)));
                    cur = base;
                }
                _ => return None,
            }
        }
    }
}

/// One step of a [`Path`].
#[derive(Debug, Clone, PartialEq)]
pub enum PathStep {
    /// `.name`
    Member(Name),
    /// `[i, j]` with the span of the brackets.
    Index(Vec<Expr>, Span),
    /// `^`
    Deref(Span),
    /// `.3`
    Bit(u32, Span),
}

impl PathStep {
    /// Location of the step.
    pub fn span(&self) -> Span {
        match self {
            PathStep::Member(n) => n.span,
            PathStep::Index(_, s) | PathStep::Deref(s) | PathStep::Bit(_, s) => *s,
        }
    }
}

/// A flattened variable path.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// First identifier.
    pub root: Name,
    /// Following steps.
    pub steps: Vec<PathStep>,
    /// Whole path.
    pub span: Span,
}

impl Path {
    /// Leading identifier chain (`a.b.c` of `a.b.c[1].d`) — names until the first non-member step.
    pub fn leading_names(&self) -> Vec<&Name> {
        let mut v = vec![&self.root];
        for s in &self.steps {
            match s {
                PathStep::Member(n) => v.push(n),
                _ => break,
            }
        }
        v
    }
}

/// Result of [`parse_expression`].
#[derive(Debug, Clone)]
pub struct ParsedExpr {
    /// Main expression.
    pub expr: Expr,
    /// Further expressions found after garbage (kept so references in them are not lost).
    pub extra: Vec<Expr>,
    /// Syntax diagnostics (lexer + parser).
    pub diagnostics: Vec<Diagnostic>,
    /// Comments inside the expression text.
    pub comments: Vec<Span>,
}

impl ParsedExpr {
    /// The main expression followed by recovered extra expressions.
    pub fn all(&self) -> impl Iterator<Item = &Expr> {
        std::iter::once(&self.expr).chain(self.extra.iter())
    }
}

/// Recognises the visu editor placeholders `<toggle/tap variable>` and `<NOT toggle/tap variable>`.
pub fn placeholder_kind(text: &str) -> Option<bool> {
    let t = text.trim();
    let norm: String = t
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    match norm.as_str() {
        "<toggle/tapvariable>" => Some(false),
        "<nottoggle/tapvariable>" => Some(true),
        _ => None,
    }
}

/// Parses a complete expression text.
pub fn parse_expression(text: &str) -> ParsedExpr {
    if let Some(negated) = placeholder_kind(text) {
        let start = text.len() - text.trim_start().len();
        let span = Span::new(start, start + text.trim().len());
        return ParsedExpr {
            expr: Expr::new(ExprKind::Placeholder { negated }, span),
            extra: Vec::new(),
            diagnostics: Vec::new(),
            comments: Vec::new(),
        };
    }
    let lexed = lexer::lex(text);
    let mut comments = Vec::new();
    let mut toks = Vec::with_capacity(lexed.tokens.len());
    let mut diags = lexed.diagnostics;
    for t in lexed.tokens {
        match t.kind {
            k if k.is_trivia() => comments.push(t.span),
            TokenKind::Pragma => {}
            _ => toks.push(t),
        }
    }
    let mut p = ExprParser::new(text, &toks, 0);
    let expr = if p.at(TokenKind::Eof) {
        p.diags.push(Diagnostic::error(
            DiagCode::ExpressionSyntax,
            Span::new(0, text.len()),
            "empty expression",
        ));
        Expr::error(Span::new(0, text.len()))
    } else {
        p.parse_expr()
    };
    let mut extra = Vec::new();
    while !p.at(TokenKind::Eof) {
        let t = p.peek();
        p.diags.push(Diagnostic::error(
            DiagCode::ExpressionSyntax,
            t.span,
            format!("unexpected '{}' after expression", t.text(text)),
        ));
        p.bump();
        if !p.at(TokenKind::Eof) && p.starts_expr() {
            extra.push(p.parse_expr());
        }
    }
    diags.append(&mut p.diags);
    ParsedExpr {
        expr,
        extra,
        diagnostics: diags,
        comments,
    }
}

/// Pratt parser over a slice of significant tokens (comments removed). Must end with `Eof`.
pub struct ExprParser<'s, 't> {
    src: &'s str,
    toks: &'t [Token],
    /// Current token index.
    pub pos: usize,
    /// Collected diagnostics.
    pub diags: Vec<Diagnostic>,
    depth: usize,
}

const MAX_DEPTH: usize = 128;

impl<'s, 't> ExprParser<'s, 't> {
    /// Creates a parser starting at token `pos`.
    pub fn new(src: &'s str, toks: &'t [Token], pos: usize) -> Self {
        ExprParser {
            src,
            toks,
            pos,
            diags: Vec::new(),
            depth: 0,
        }
    }

    fn peek(&self) -> Token {
        self.peek_at(0)
    }

    fn peek_at(&self, n: usize) -> Token {
        let i = (self.pos + n).min(self.toks.len().saturating_sub(1));
        self.toks.get(i).copied().unwrap_or(Token {
            kind: TokenKind::Eof,
            span: Span::new(self.src.len(), self.src.len()),
        })
    }

    fn at(&self, k: TokenKind) -> bool {
        self.peek().kind == k
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != TokenKind::Eof {
            self.pos += 1;
        }
        t
    }

    fn kw(&self, kw: &str) -> bool {
        self.peek().is_kw(self.src, kw)
    }

    /// True if the current token can start an expression.
    pub fn starts_expr(&self) -> bool {
        let t = self.peek();
        match t.kind {
            TokenKind::Ident => !is_reserved_non_expr(t.text(self.src)),
            TokenKind::Int
            | TokenKind::Real
            | TokenKind::Typed
            | TokenKind::String
            | TokenKind::WString
            | TokenKind::Address
            | TokenKind::LParen
            | TokenKind::Minus
            | TokenKind::Plus => true,
            _ => false,
        }
    }

    fn binop(&self) -> Option<(BinOp, u8)> {
        let t = self.peek();
        Some(match t.kind {
            TokenKind::Eq => (BinOp::Eq, 4),
            TokenKind::Ne => (BinOp::Ne, 4),
            TokenKind::Lt => (BinOp::Lt, 5),
            TokenKind::Le => (BinOp::Le, 5),
            TokenKind::Gt => (BinOp::Gt, 5),
            TokenKind::Ge => (BinOp::Ge, 5),
            TokenKind::Plus => (BinOp::Add, 6),
            TokenKind::Minus => (BinOp::Sub, 6),
            TokenKind::Star => (BinOp::Mul, 7),
            TokenKind::Slash => (BinOp::Div, 7),
            TokenKind::Power => (BinOp::Pow, 8),
            TokenKind::Amp => (BinOp::And, 3),
            TokenKind::Ident => {
                let s = t.text(self.src);
                if s.eq_ignore_ascii_case("OR") {
                    (BinOp::Or, 1)
                } else if s.eq_ignore_ascii_case("OR_ELSE") {
                    (BinOp::OrElse, 1)
                } else if s.eq_ignore_ascii_case("XOR") {
                    (BinOp::Xor, 2)
                } else if s.eq_ignore_ascii_case("AND") {
                    (BinOp::And, 3)
                } else if s.eq_ignore_ascii_case("AND_THEN") {
                    (BinOp::AndThen, 3)
                } else if s.eq_ignore_ascii_case("MOD") {
                    (BinOp::Mod, 7)
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    /// Parses one expression.
    pub fn parse_expr(&mut self) -> Expr {
        self.parse_bp(0)
    }

    fn parse_bp(&mut self, min_bp: u8) -> Expr {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            let t = self.bump();
            self.diags.push(Diagnostic::error(
                DiagCode::ExpressionSyntax,
                t.span,
                "expression nested too deeply",
            ));
            return Expr::error(t.span);
        }
        let mut lhs = self.parse_unary();
        while let Some((op, bp)) = self.binop() {
            if bp <= min_bp {
                break;
            }
            self.bump();
            let rhs = if self.starts_expr() {
                self.parse_bp(bp)
            } else {
                let t = self.peek();
                self.diags.push(Diagnostic::error(
                    DiagCode::ExpressionSyntax,
                    t.span,
                    "missing operand",
                ));
                Expr::error(Span::new(t.span.start, t.span.start))
            };
            let span = lhs.span.to(rhs.span);
            lhs = Expr::new(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            );
        }
        self.depth -= 1;
        lhs
    }

    fn parse_unary(&mut self) -> Expr {
        let t = self.peek();
        let op = if t.is_kw(self.src, "NOT") {
            Some(UnOp::Not)
        } else if t.kind == TokenKind::Minus {
            Some(UnOp::Neg)
        } else if t.kind == TokenKind::Plus {
            Some(UnOp::Plus)
        } else {
            None
        };
        if let Some(op) = op {
            self.bump();
            self.depth += 1;
            let operand = if self.depth > MAX_DEPTH {
                Expr::error(t.span)
            } else if self.starts_expr() || self.kw("NOT") {
                self.parse_unary()
            } else {
                let n = self.peek();
                self.diags.push(Diagnostic::error(
                    DiagCode::ExpressionSyntax,
                    n.span,
                    "missing operand",
                ));
                Expr::error(Span::new(n.span.start, n.span.start))
            };
            self.depth -= 1;
            let span = t.span.to(operand.span);
            // fold -literal into a literal so `-5` is a constant
            if op == UnOp::Neg {
                match &operand.kind {
                    ExprKind::Literal(Literal::Int(Some(v))) => {
                        return Expr::new(ExprKind::Literal(Literal::Int(Some(-v))), span);
                    }
                    ExprKind::Literal(Literal::Real(Some(v))) => {
                        return Expr::new(ExprKind::Literal(Literal::Real(Some(-v))), span);
                    }
                    _ => {}
                }
            }
            return Expr::new(
                ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span,
            );
        }
        let prim = self.parse_primary();
        self.parse_postfix(prim)
    }

    fn parse_primary(&mut self) -> Expr {
        let t = self.peek();
        let text = t.text(self.src);
        match t.kind {
            TokenKind::Int => {
                self.bump();
                Expr::new(
                    ExprKind::Literal(Literal::Int(lexer::parse_int_literal(text))),
                    t.span,
                )
            }
            TokenKind::Real => {
                self.bump();
                let v = text.replace('_', "").parse::<f64>().ok();
                Expr::new(ExprKind::Literal(Literal::Real(v)), t.span)
            }
            TokenKind::Typed => {
                self.bump();
                let (p, v) = text.split_once('#').unwrap_or((text, ""));
                Expr::new(
                    ExprKind::Literal(Literal::Typed {
                        prefix: p.to_ascii_uppercase(),
                        value: v.to_string(),
                    }),
                    t.span,
                )
            }
            TokenKind::String | TokenKind::WString => {
                self.bump();
                Expr::new(
                    ExprKind::Literal(Literal::String {
                        value: lexer::unescape_string(text),
                        wide: t.kind == TokenKind::WString,
                    }),
                    t.span,
                )
            }
            TokenKind::Address => {
                self.bump();
                Expr::new(
                    ExprKind::Literal(Literal::Address(text.to_string())),
                    t.span,
                )
            }
            TokenKind::Ident if !is_reserved_non_expr(text) => {
                self.bump();
                if text.eq_ignore_ascii_case("TRUE") {
                    return Expr::new(ExprKind::Literal(Literal::Bool(true)), t.span);
                }
                if text.eq_ignore_ascii_case("FALSE") {
                    return Expr::new(ExprKind::Literal(Literal::Bool(false)), t.span);
                }
                Expr::new(
                    ExprKind::Ident(Name {
                        text: text.to_string(),
                        span: t.span,
                    }),
                    t.span,
                )
            }
            TokenKind::LParen => {
                self.bump();
                let inner = if self.starts_expr() {
                    self.parse_expr()
                } else {
                    let n = self.peek();
                    self.diags.push(Diagnostic::error(
                        DiagCode::ExpressionSyntax,
                        n.span,
                        "expected an expression after '('",
                    ));
                    Expr::error(Span::new(n.span.start, n.span.start))
                };
                let end = if self.at(TokenKind::RParen) {
                    self.bump().span.end
                } else {
                    self.diags.push(Diagnostic::error(
                        DiagCode::ExpressionSyntax,
                        self.peek().span,
                        "missing ')'",
                    ));
                    inner.span.end
                };
                Expr::new(
                    ExprKind::Paren(Box::new(inner)),
                    Span::new(t.span.start, end),
                )
            }
            _ => {
                // do not swallow structural tokens: the caller may need them
                if matches!(t.kind, TokenKind::Unknown) {
                    self.bump();
                }
                self.diags.push(Diagnostic::error(
                    DiagCode::ExpressionSyntax,
                    t.span,
                    if t.kind == TokenKind::Eof {
                        "unexpected end of expression".to_string()
                    } else {
                        format!("unexpected '{text}'")
                    },
                ));
                Expr::error(t.span)
            }
        }
    }

    fn parse_postfix(&mut self, mut e: Expr) -> Expr {
        loop {
            let t = self.peek();
            match t.kind {
                TokenKind::Dot => {
                    let n = self.peek_at(1);
                    match n.kind {
                        TokenKind::Ident => {
                            self.bump();
                            self.bump();
                            let span = e.span.to(n.span);
                            e = Expr::new(
                                ExprKind::Member {
                                    base: Box::new(e),
                                    member: Name {
                                        text: n.text(self.src).to_string(),
                                        span: n.span,
                                    },
                                },
                                span,
                            );
                        }
                        TokenKind::Int => {
                            self.bump();
                            self.bump();
                            let bit = lexer::parse_int_literal(n.text(self.src))
                                .and_then(|v| u32::try_from(v).ok())
                                .unwrap_or(u32::MAX);
                            let span = e.span.to(n.span);
                            e = Expr::new(
                                ExprKind::Bit {
                                    base: Box::new(e),
                                    bit,
                                    bit_span: n.span,
                                },
                                span,
                            );
                        }
                        TokenKind::Real => {
                            // `a.1.2` lexed as Real "1.2" is never valid; report and skip
                            self.bump();
                            self.bump();
                            self.diags.push(Diagnostic::error(
                                DiagCode::ExpressionSyntax,
                                n.span,
                                "invalid bit access",
                            ));
                            let span = e.span.to(n.span);
                            e = Expr::new(
                                ExprKind::Bit {
                                    base: Box::new(e),
                                    bit: u32::MAX,
                                    bit_span: n.span,
                                },
                                span,
                            );
                        }
                        _ => {
                            self.bump();
                            self.diags.push(Diagnostic::error(
                                DiagCode::ExpressionSyntax,
                                Span::new(t.span.end, t.span.end),
                                "expected a member name after '.'",
                            ));
                            let span = e.span.to(t.span);
                            e = Expr::new(
                                ExprKind::Member {
                                    base: Box::new(e),
                                    member: Name {
                                        text: String::new(),
                                        span: Span::new(t.span.end, t.span.end),
                                    },
                                },
                                span,
                            );
                            return e;
                        }
                    }
                }
                TokenKind::LBracket => {
                    self.bump();
                    let mut indices = Vec::new();
                    loop {
                        if self.at(TokenKind::RBracket) || self.at(TokenKind::Eof) {
                            break;
                        }
                        if self.starts_expr() {
                            indices.push(self.parse_expr());
                        } else {
                            let b = self.peek();
                            self.diags.push(Diagnostic::error(
                                DiagCode::ExpressionSyntax,
                                b.span,
                                "expected an index expression",
                            ));
                            if matches!(
                                b.kind,
                                TokenKind::Semi | TokenKind::RParen | TokenKind::Assign
                            ) {
                                break;
                            }
                            self.bump();
                        }
                        if self.at(TokenKind::Comma) {
                            self.bump();
                        } else if !self.at(TokenKind::RBracket) {
                            break;
                        }
                    }
                    let end = if self.at(TokenKind::RBracket) {
                        self.bump().span.end
                    } else {
                        self.diags.push(Diagnostic::error(
                            DiagCode::ExpressionSyntax,
                            self.peek().span,
                            "missing ']'",
                        ));
                        indices.last().map_or(t.span.end, |i| i.span.end)
                    };
                    if indices.is_empty() {
                        self.diags.push(Diagnostic::error(
                            DiagCode::ExpressionSyntax,
                            Span::new(t.span.start, end),
                            "empty index",
                        ));
                    }
                    let span = Span::new(e.span.start, end);
                    e = Expr::new(
                        ExprKind::Index {
                            base: Box::new(e),
                            indices,
                        },
                        span,
                    );
                }
                TokenKind::Caret => {
                    self.bump();
                    let span = e.span.to(t.span);
                    e = Expr::new(ExprKind::Deref(Box::new(e)), span);
                }
                TokenKind::LParen => {
                    self.bump();
                    let args = self.parse_args();
                    let end = if self.at(TokenKind::RParen) {
                        self.bump().span.end
                    } else {
                        self.diags.push(Diagnostic::error(
                            DiagCode::ExpressionSyntax,
                            self.peek().span,
                            "missing ')' after arguments",
                        ));
                        args.last().map_or(t.span.end, |a| a.value.span.end)
                    };
                    let span = Span::new(e.span.start, end);
                    e = Expr::new(
                        ExprKind::Call {
                            callee: Box::new(e),
                            args,
                        },
                        span,
                    );
                }
                _ => return e,
            }
        }
    }

    fn parse_args(&mut self) -> Vec<CallArg> {
        let mut args = Vec::new();
        while !self.at(TokenKind::RParen) && !self.at(TokenKind::Eof) {
            let t = self.peek();
            let n = self.peek_at(1);
            let named = t.kind == TokenKind::Ident
                && matches!(n.kind, TokenKind::Assign | TokenKind::OutAssign);
            let name = if named {
                self.bump();
                self.bump();
                Some(Name {
                    text: t.text(self.src).to_string(),
                    span: t.span,
                })
            } else {
                None
            };
            let output = named && n.kind == TokenKind::OutAssign;
            let value = if self.starts_expr() {
                self.parse_expr()
            } else {
                let b = self.peek();
                self.diags.push(Diagnostic::error(
                    DiagCode::ExpressionSyntax,
                    b.span,
                    "expected an argument",
                ));
                if !matches!(
                    b.kind,
                    TokenKind::Comma | TokenKind::RParen | TokenKind::Eof
                ) {
                    self.bump();
                }
                Expr::error(Span::new(b.span.start, b.span.start))
            };
            args.push(CallArg {
                name,
                output,
                value,
            });
            if self.at(TokenKind::Comma) {
                self.bump();
            } else if !self.at(TokenKind::RParen) {
                break;
            }
        }
        args
    }
}

/// Reserved words that can never start an operand.
fn is_reserved_non_expr(s: &str) -> bool {
    const R: &[&str] = &[
        "AND",
        "OR",
        "XOR",
        "MOD",
        "AND_THEN",
        "OR_ELSE",
        "OF",
        "TO",
        "END_VAR",
        "END_TYPE",
        "END_STRUCT",
        "THEN",
        "DO",
        "ELSE",
        "ELSIF",
        "END_IF",
        "VAR",
        "AT",
    ];
    R.iter().any(|k| k.eq_ignore_ascii_case(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Expr {
        let p = parse_expression(text);
        assert!(p.diagnostics.is_empty(), "{text}: {:?}", p.diagnostics);
        p.expr
    }

    #[test]
    fn precedence() {
        let e = ok("a + b * c > 3 AND NOT x OR y");
        match e.kind {
            ExprKind::Binary {
                op: BinOp::Or, lhs, ..
            } => match lhs.kind {
                ExprKind::Binary {
                    op: BinOp::And,
                    lhs,
                    ..
                } => {
                    assert!(matches!(lhs.kind, ExprKind::Binary { op: BinOp::Gt, .. }))
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn paths() {
        let e = ok("PLC_PRG.fb.arr[3, i].x^.w.3");
        let p = e.as_path().unwrap();
        assert_eq!(p.root.text, "PLC_PRG");
        assert_eq!(p.steps.len(), 7);
        assert!(matches!(p.steps[6], PathStep::Bit(3, _)));
        assert_eq!(p.leading_names().len(), 3);
    }

    #[test]
    fn calls_with_named_args() {
        let e = ok("SEL(GVL.x, 16#FF00FF00, 16#FFFF0000)");
        match e.kind {
            ExprKind::Call { args, .. } => assert_eq!(args.len(), 3),
            other => panic!("{other:?}"),
        }
        let e = ok("LIMIT(MN := 0, IN := a, MX => b)");
        match e.kind {
            ExprKind::Call { args, .. } => {
                assert_eq!(args[0].name.as_ref().unwrap().text, "MN");
                assert!(args[2].output);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn placeholders() {
        assert!(matches!(
            parse_expression(" <toggle/tap variable> ").expr.kind,
            ExprKind::Placeholder { negated: false }
        ));
        assert!(matches!(
            parse_expression("<NOT toggle/tap variable>").expr.kind,
            ExprKind::Placeholder { negated: true }
        ));
    }

    #[test]
    fn negative_literal_folds() {
        assert_eq!(ok("-5").kind, ExprKind::Literal(Literal::Int(Some(-5))));
    }

    #[test]
    fn recovers_from_garbage() {
        let p = parse_expression("a + ) b.c");
        assert!(!p.diagnostics.is_empty());
        let mut names = Vec::new();
        for e in p.all() {
            e.walk(&mut |n| {
                if let ExprKind::Ident(n) = &n.kind {
                    names.push(n.text.clone());
                }
            });
        }
        assert!(names.contains(&"a".to_string()));
        assert!(names.contains(&"b".to_string()));
    }

    #[test]
    fn unclosed_index_and_trailing_dot() {
        let p = parse_expression("arr[1");
        assert!(!p.diagnostics.is_empty());
        let p = parse_expression("PLC_PRG.");
        assert!(!p.diagnostics.is_empty());
        assert!(matches!(p.expr.kind, ExprKind::Member { .. }));
    }

    #[test]
    fn comments_are_ignored() {
        let p = parse_expression("a (* c *) + // x\n b");
        assert!(p.diagnostics.is_empty());
        assert_eq!(p.comments.len(), 2);
    }
}
