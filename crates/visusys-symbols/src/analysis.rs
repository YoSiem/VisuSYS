//! Binding-expression analysis: references, resolution, type inference, checks.
//!
//! Visualization properties hold ST expressions. [`analyze_expression`] parses one
//! tolerantly and
//! 1. extracts every variable reference with its span ([`Reference`]),
//! 2. resolves each against the application model,
//! 3. infers the result type for literals, operators and common standard functions,
//! 4. checks it against the expected [`TypeFilter`],
//! 5. reports diagnostics with spans (syntax, unknown symbol, type mismatch, not writable,
//!    not an lvalue, …).

use crate::diag::{DiagCode, Diagnostic, Severity, Span};
use crate::expr::{BinOp, Expr, ExprKind, Literal, ParsedExpr, PathStep, UnOp, parse_expression};
use crate::model::AppModel;
use crate::resolve::{Access, ReadOnlyReason, ResolveContext, Resolved, Target, resolve};
use crate::types::{Compat, Elementary, Ty, TypeClass, TypeFilter};

/// Context of an analysis.
#[derive(Debug, Clone, Default)]
pub struct ExprContext {
    /// Visu being edited (its interface variables are in scope).
    pub visu: Option<String>,
    /// Expected type of the value.
    pub expected: TypeFilter,
    /// The expression is a write target (tap/toggle/write variable): must be a writable lvalue.
    pub write_target: bool,
}

impl ExprContext {
    /// A read context expecting `expected`.
    pub fn read(expected: TypeFilter) -> Self {
        ExprContext {
            expected,
            ..Default::default()
        }
    }

    /// A write-target context expecting `expected`.
    pub fn write(expected: TypeFilter) -> Self {
        ExprContext {
            expected,
            write_target: true,
            ..Default::default()
        }
    }

    /// Sets the visu scope.
    pub fn in_visu(mut self, visu: &str) -> Self {
        self.visu = Some(visu.to_string());
        self
    }
}

/// Inferred type of an expression.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueType {
    /// A concrete type.
    Ty(Ty),
    /// Untyped integer literal (fits any numeric type).
    IntLiteral,
    /// Untyped real literal.
    RealLiteral,
    /// Unknown (opaque path, unknown function, error).
    Unknown,
}

/// One variable reference inside an expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// Location in the expression text.
    pub span: Span,
    /// Text as written.
    pub text: String,
    /// Resolution result (`None` if resolution failed).
    pub resolved: Option<Resolved>,
    /// The reference is an array index of another reference.
    pub in_index: bool,
}

/// Result of [`analyze_expression`].
#[derive(Debug, Clone)]
pub struct ExprAnalysis {
    /// Parse result.
    pub parsed: ParsedExpr,
    /// Variable references in source order.
    pub references: Vec<Reference>,
    /// Inferred type of the whole expression.
    pub value_type: ValueType,
    /// Display name of the inferred type (`"?"` if unknown).
    pub type_name: String,
    /// Class of the inferred type.
    pub class: TypeClass,
    /// All diagnostics (syntax and semantic), sorted by position.
    pub diagnostics: Vec<Diagnostic>,
}

impl ExprAnalysis {
    /// True if there is no error-severity diagnostic.
    pub fn is_ok(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}

/// Analyses a binding expression in application `app`.
pub fn analyze_expression(app: &AppModel, text: &str, ctx: &ExprContext) -> ExprAnalysis {
    let parsed = parse_expression(text);
    let mut a = Analyzer {
        app,
        text,
        rctx: ResolveContext {
            visu: ctx.visu.as_deref(),
        },
        refs: Vec::new(),
        diags: parsed.diagnostics.clone(),
    };
    let vt = a.infer(&parsed.expr, false);
    for e in &parsed.extra {
        a.infer(e, false);
    }
    let class = a.class(&vt);
    let type_name = a.vt_name(&vt);
    // expected type
    if parsed.diagnostics.is_empty() && vt != ValueType::Unknown {
        let names = match &vt {
            ValueType::Ty(t) => app.type_names(t),
            _ => Vec::new(),
        };
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let compat = match (&vt, &ctx.expected) {
            (ValueType::IntLiteral, TypeFilter::Named(_)) => Compat::Unknown,
            _ => ctx.expected.check(class, &refs),
        };
        if compat == Compat::No {
            a.diags.push(Diagnostic::error(
                DiagCode::TypeMismatch,
                parsed.expr.span,
                format!("expected {}, found {}", ctx.expected.describe(), type_name),
            ));
        }
    }
    // write target checks
    if ctx.write_target && parsed.diagnostics.is_empty() {
        let mut e = &parsed.expr;
        while let ExprKind::Paren(i) = &e.kind {
            e = i;
        }
        match e.as_path() {
            None => {
                if !matches!(e.kind, ExprKind::Placeholder { .. }) {
                    a.diags.push(Diagnostic::error(
                        DiagCode::NotAnLvalue,
                        e.span,
                        "a write target must be a variable, not an expression",
                    ));
                }
            }
            Some(_) => {
                if let Some(r) = a.refs.iter().find(|r| r.span == e.span && !r.in_index)
                    && let Some(res) = &r.resolved
                {
                    match res.access {
                        Access::ReadOnly(reason) => {
                            let why = match reason {
                                ReadOnlyReason::Constant => "it is a CONSTANT",
                                ReadOnlyReason::VisuInput => {
                                    "it is a VAR_INPUT of the visualization interface (use VAR_IN_OUT)"
                                }
                                ReadOnlyReason::GetOnlyProperty => {
                                    "the property has no SET accessor"
                                }
                                ReadOnlyReason::EnumLiteral => "it is an enumeration value",
                            };
                            let code = if reason == ReadOnlyReason::EnumLiteral {
                                DiagCode::NotAnLvalue
                            } else {
                                DiagCode::NotWritable
                            };
                            a.diags.push(Diagnostic::error(
                                code,
                                r.span,
                                format!("'{}' cannot be written: {why}", r.text),
                            ));
                        }
                        Access::ReadWrite => {}
                    }
                }
            }
        }
    }
    let mut diags = a.diags;
    diags.sort_by_key(|d| (d.span.start, d.span.end));
    diags.dedup();
    let references = a.refs;
    ExprAnalysis {
        parsed,
        references,
        value_type: vt,
        type_name,
        class,
        diagnostics: diags,
    }
}

struct Analyzer<'a> {
    app: &'a AppModel,
    text: &'a str,
    rctx: ResolveContext<'a>,
    refs: Vec<Reference>,
    diags: Vec<Diagnostic>,
}

/// Built-in operators/functions that CODESYS implements in the compiler.
fn builtin_function(name: &str) -> Option<BuiltinKind> {
    let n = name.to_ascii_uppercase();
    Some(match n.as_str() {
        "SEL" => BuiltinKind::Sel,
        "MUX" => BuiltinKind::Mux,
        "LIMIT" => BuiltinKind::Limit,
        "MIN" | "MAX" => BuiltinKind::Widest,
        "ABS" | "MOVE" | "SHL" | "SHR" | "ROL" | "ROR" => BuiltinKind::First,
        "SQRT" | "LN" | "LOG" | "EXP" | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN"
        | "EXPT" => BuiltinKind::Real,
        "TRUNC" => BuiltinKind::Fixed(Ty::Elem(Elementary::Dint)),
        "TRUNC_INT" => BuiltinKind::Fixed(Ty::Elem(Elementary::Int)),
        "SIZEOF" => BuiltinKind::Fixed(Ty::Elem(Elementary::Udint)),
        "INDEXOF" => BuiltinKind::Fixed(Ty::Elem(Elementary::Int)),
        "ADR" | "ADRINST" => BuiltinKind::Fixed(Ty::Pointer(Box::new(Ty::Elem(Elementary::Byte)))),
        "BITADR" => BuiltinKind::Fixed(Ty::Elem(Elementary::Dword)),
        "TO_STRING" | "ANY_TO_STRING" => BuiltinKind::Fixed(Ty::String {
            wide: false,
            len: None,
        }),
        "TO_WSTRING" | "ANY_TO_WSTRING" => BuiltinKind::Fixed(Ty::String {
            wide: true,
            len: None,
        }),
        _ => {
            // X_TO_Y, TO_Y
            let target = n
                .rsplit_once("_TO_")
                .map(|(_, t)| t)
                .or_else(|| n.strip_prefix("TO_"))?;
            if target == "STRING" {
                return Some(BuiltinKind::Fixed(Ty::String {
                    wide: false,
                    len: None,
                }));
            }
            if target == "WSTRING" {
                return Some(BuiltinKind::Fixed(Ty::String {
                    wide: true,
                    len: None,
                }));
            }
            BuiltinKind::Fixed(Ty::Elem(Elementary::from_name(target)?))
        }
    })
}

enum BuiltinKind {
    Sel,
    Mux,
    Limit,
    Widest,
    First,
    Real,
    Fixed(Ty),
}

impl Analyzer<'_> {
    fn class(&self, vt: &ValueType) -> TypeClass {
        match vt {
            ValueType::Ty(t) => self.app.class_of(t),
            ValueType::IntLiteral => TypeClass::Integer,
            ValueType::RealLiteral => TypeClass::Real,
            ValueType::Unknown => TypeClass::Unknown,
        }
    }

    fn vt_name(&self, vt: &ValueType) -> String {
        match vt {
            ValueType::Ty(t) => self.app.type_name(t),
            ValueType::IntLiteral => "integer literal".into(),
            ValueType::RealLiteral => "real literal".into(),
            ValueType::Unknown => "?".into(),
        }
    }

    fn elem(&self, vt: &ValueType) -> Option<Elementary> {
        match vt {
            ValueType::Ty(t) => match self.app.unalias(t) {
                Ty::Elem(e) => Some(*e),
                Ty::Subrange { base, .. } => Some(*base),
                Ty::Reference(r) => match self.app.unalias(r) {
                    Ty::Elem(e) => Some(*e),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    fn literal_type(&mut self, l: &Literal, span: Span) -> ValueType {
        match l {
            Literal::Int(_) => ValueType::IntLiteral,
            Literal::Real(_) => ValueType::RealLiteral,
            Literal::Bool(_) => ValueType::Ty(Ty::BOOL),
            Literal::String { wide, .. } => ValueType::Ty(Ty::String {
                wide: *wide,
                len: None,
            }),
            Literal::Address(a) => {
                let size = a.chars().nth(2).map(|c| c.to_ascii_uppercase());
                ValueType::Ty(Ty::Elem(match size {
                    Some('B') => Elementary::Byte,
                    Some('W') => Elementary::Word,
                    Some('D') => Elementary::Dword,
                    Some('L') => Elementary::Lword,
                    _ => Elementary::Bool,
                }))
            }
            Literal::Typed { prefix, value } => {
                let p = prefix.as_str();
                let el = match p {
                    "T" | "TIME" => Some(Elementary::Time),
                    "LT" | "LTIME" => Some(Elementary::Ltime),
                    "D" | "DATE" => Some(Elementary::Date),
                    "LD" | "LDATE" => Some(Elementary::Ldate),
                    "TOD" | "TIME_OF_DAY" => Some(Elementary::Tod),
                    "LTOD" | "LTIME_OF_DAY" => Some(Elementary::Ltod),
                    "DT" | "DATE_AND_TIME" => Some(Elementary::Dt),
                    "LDT" | "LDATE_AND_TIME" => Some(Elementary::Ldt),
                    _ => Elementary::from_name(p),
                };
                if let Some(e) = el {
                    return ValueType::Ty(Ty::Elem(e));
                }
                if p == "STRING" {
                    return ValueType::Ty(Ty::String {
                        wide: false,
                        len: None,
                    });
                }
                // enum typed literal E_Mode#Run
                let ids = self.app.registry.by_name(prefix);
                if let Some(id) = ids
                    .iter()
                    .copied()
                    .find(|id| self.app.registry.get(*id).kind == crate::model::DefKind::Enum)
                {
                    let d = self.app.registry.get(id);
                    if !d
                        .enum_values
                        .iter()
                        .any(|v| v.name.eq_ignore_ascii_case(value))
                    {
                        self.diags.push(Diagnostic::error(
                            DiagCode::UnknownMember,
                            span,
                            format!("enumeration '{}' has no value '{value}'", d.name),
                        ));
                    }
                    return ValueType::Ty(Ty::Def(id));
                }
                self.diags.push(Diagnostic::warning(
                    DiagCode::UnknownSymbol,
                    span,
                    format!("unknown literal type '{prefix}'"),
                ));
                ValueType::Unknown
            }
        }
    }

    fn reference(&mut self, e: &Expr, in_index: bool) -> ValueType {
        let Some(path) = e.as_path() else {
            return ValueType::Unknown;
        };
        // analyse index expressions first (they are references of their own)
        for s in &path.steps {
            if let PathStep::Index(ix, _) = s {
                for i in ix {
                    let vt = self.infer(i, true);
                    let c = self.class(&vt);
                    if !matches!(
                        c,
                        TypeClass::Integer
                            | TypeClass::BitString
                            | TypeClass::Enum
                            | TypeClass::Unknown
                    ) {
                        self.diags.push(Diagnostic::error(
                            DiagCode::TypeMismatch,
                            i.span,
                            format!(
                                "array index must be an integer, found {}",
                                self.vt_name(&vt)
                            ),
                        ));
                    }
                }
            }
        }
        let text = e.span.text(self.text).to_string();
        match resolve(self.app, &path, &self.rctx) {
            Ok(r) => {
                for w in &r.warnings {
                    self.diags.push(w.clone());
                }
                let vt = match r.target {
                    Target::Gvl(_) | Target::Library(_) => {
                        self.diags.push(Diagnostic::error(
                            DiagCode::NotAValue,
                            e.span,
                            format!("'{text}' is not a value"),
                        ));
                        ValueType::Unknown
                    }
                    Target::Type(_) => {
                        self.diags.push(Diagnostic::error(
                            DiagCode::NotAValue,
                            e.span,
                            format!("'{text}' is a type, not a value"),
                        ));
                        ValueType::Unknown
                    }
                    _ if !r.verified || r.ty.is_opaque() => ValueType::Unknown,
                    _ => ValueType::Ty(r.ty.clone()),
                };
                self.refs.push(Reference {
                    span: e.span,
                    text,
                    resolved: Some(r),
                    in_index,
                });
                vt
            }
            Err(d) => {
                self.diags.push(d);
                self.refs.push(Reference {
                    span: e.span,
                    text,
                    resolved: None,
                    in_index,
                });
                ValueType::Unknown
            }
        }
    }

    fn numeric_result(&self, a: &ValueType, b: &ValueType) -> Option<ValueType> {
        use ValueType::*;
        match (a, b) {
            (IntLiteral, IntLiteral) => Some(IntLiteral),
            (RealLiteral, IntLiteral) | (IntLiteral, RealLiteral) | (RealLiteral, RealLiteral) => {
                Some(RealLiteral)
            }
            (Unknown, _) | (_, Unknown) => Some(Unknown),
            _ => {
                let ca = self.class(a);
                let cb = self.class(b);
                let num = |c: TypeClass| {
                    matches!(
                        c,
                        TypeClass::Integer | TypeClass::BitString | TypeClass::Real
                    )
                };
                if matches!((a, b), (IntLiteral | RealLiteral, _)) && num(cb) {
                    return Some(if matches!(a, RealLiteral) && cb != TypeClass::Real {
                        Ty(crate::types::Ty::Elem(Elementary::Lreal))
                    } else {
                        b.clone()
                    });
                }
                if matches!((a, b), (_, IntLiteral | RealLiteral)) && num(ca) {
                    return Some(if matches!(b, RealLiteral) && ca != TypeClass::Real {
                        Ty(crate::types::Ty::Elem(Elementary::Lreal))
                    } else {
                        a.clone()
                    });
                }
                // durations: TIME +/- TIME, TIME * number
                if ca == TypeClass::Duration && (cb == TypeClass::Duration || num(cb)) {
                    return Some(a.clone());
                }
                if num(ca) && num(cb) {
                    let ea = self.elem(a)?;
                    let eb = self.elem(b)?;
                    return Some(if ea.rank() >= eb.rank() {
                        a.clone()
                    } else {
                        b.clone()
                    });
                }
                None
            }
        }
    }

    fn infer(&mut self, e: &Expr, in_index: bool) -> ValueType {
        match &e.kind {
            ExprKind::Literal(l) => self.literal_type(l, e.span),
            ExprKind::Placeholder { .. } => ValueType::Ty(Ty::BOOL),
            ExprKind::Error => ValueType::Unknown,
            ExprKind::Paren(i) => self.infer(i, in_index),
            ExprKind::Ident(_)
            | ExprKind::Member { .. }
            | ExprKind::Bit { .. }
            | ExprKind::Index { .. }
            | ExprKind::Deref(_) => {
                if e.as_path().is_some() {
                    self.reference(e, in_index)
                } else {
                    // e.g. `f(x).y`: analyse the inner parts
                    self.walk_children(e, in_index);
                    ValueType::Unknown
                }
            }
            ExprKind::Unary { op, operand } => {
                let vt = self.infer(operand, in_index);
                let c = self.class(&vt);
                match op {
                    UnOp::Not => match c {
                        TypeClass::Bool
                        | TypeClass::BitString
                        | TypeClass::Integer
                        | TypeClass::Unknown => {
                            if vt == ValueType::IntLiteral {
                                ValueType::Unknown
                            } else {
                                vt
                            }
                        }
                        _ => {
                            self.diags.push(Diagnostic::error(
                                DiagCode::TypeMismatch,
                                e.span,
                                format!(
                                    "NOT needs BOOL or a bit string, found {}",
                                    self.vt_name(&vt)
                                ),
                            ));
                            ValueType::Unknown
                        }
                    },
                    UnOp::Neg | UnOp::Plus => match c {
                        TypeClass::Integer
                        | TypeClass::BitString
                        | TypeClass::Real
                        | TypeClass::Duration
                        | TypeClass::Unknown => vt,
                        _ => {
                            self.diags.push(Diagnostic::error(
                                DiagCode::TypeMismatch,
                                e.span,
                                format!(
                                    "sign operator needs a number, found {}",
                                    self.vt_name(&vt)
                                ),
                            ));
                            ValueType::Unknown
                        }
                    },
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let a = self.infer(lhs, in_index);
                let b = self.infer(rhs, in_index);
                let ca = self.class(&a);
                let cb = self.class(&b);
                if op.is_comparison() {
                    let comparable = ca == TypeClass::Unknown
                        || cb == TypeClass::Unknown
                        || ca == cb
                        || (ca.is_numeric() && cb.is_numeric());
                    if !comparable {
                        self.diags.push(Diagnostic::warning(
                            DiagCode::TypeMismatch,
                            e.span,
                            format!("comparing {} with {}", self.vt_name(&a), self.vt_name(&b)),
                        ));
                    }
                    return ValueType::Ty(Ty::BOOL);
                }
                if op.is_logical() {
                    return match (ca, cb) {
                        (TypeClass::Bool, TypeClass::Bool) => ValueType::Ty(Ty::BOOL),
                        (TypeClass::Unknown, TypeClass::Bool)
                        | (TypeClass::Bool, TypeClass::Unknown) => ValueType::Ty(Ty::BOOL),
                        (TypeClass::Unknown, _) | (_, TypeClass::Unknown) => ValueType::Unknown,
                        (x, y)
                            if matches!(x, TypeClass::BitString | TypeClass::Integer)
                                && matches!(y, TypeClass::BitString | TypeClass::Integer) =>
                        {
                            self.numeric_result(&a, &b).unwrap_or(ValueType::Unknown)
                        }
                        _ => {
                            self.diags.push(Diagnostic::error(
                                DiagCode::TypeMismatch,
                                e.span,
                                format!(
                                    "logical operator needs BOOL or bit strings, found {} and {}",
                                    self.vt_name(&a),
                                    self.vt_name(&b)
                                ),
                            ));
                            ValueType::Unknown
                        }
                    };
                }
                // arithmetic
                if *op == BinOp::Add && ca == TypeClass::String && cb == TypeClass::String {
                    self.diags.push(Diagnostic::error(
                        DiagCode::TypeMismatch,
                        e.span,
                        "strings cannot be added with '+'; use CONCAT",
                    ));
                    return ValueType::Unknown;
                }
                match self.numeric_result(&a, &b) {
                    Some(v) => {
                        if *op == BinOp::Div && matches!(v, ValueType::IntLiteral) {
                            ValueType::IntLiteral
                        } else {
                            v
                        }
                    }
                    None => {
                        self.diags.push(Diagnostic::error(
                            DiagCode::TypeMismatch,
                            e.span,
                            format!(
                                "arithmetic needs numbers, found {} and {}",
                                self.vt_name(&a),
                                self.vt_name(&b)
                            ),
                        ));
                        ValueType::Unknown
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                let arg_types: Vec<ValueType> = args
                    .iter()
                    .map(|a| self.infer(&a.value, in_index))
                    .collect();
                match &callee.kind {
                    ExprKind::Ident(n) => {
                        if let Some(k) = builtin_function(&n.text) {
                            return self.builtin_result(k, &arg_types, e.span);
                        }
                        if let Some(f) = self.app.functions.get(&n.text.to_ascii_lowercase()) {
                            return ValueType::Ty(f.return_type.clone());
                        }
                        self.diags.push(Diagnostic::warning(
                            DiagCode::UnknownFunction,
                            n.span,
                            format!("unknown function '{}'", n.text),
                        ));
                        ValueType::Unknown
                    }
                    ExprKind::Member { base, member } => {
                        // library-qualified function `Lib.F(...)` or a method call `fb.M()`
                        if let Some(p) = crate::consteval::path_text(callee)
                            && let Some(f) = self.app.functions.get(&p.to_ascii_lowercase())
                        {
                            return ValueType::Ty(f.return_type.clone());
                        }
                        let _ = member;
                        if base.as_path().is_some() {
                            self.reference(base, in_index);
                        } else {
                            self.infer(base, in_index);
                        }
                        ValueType::Unknown
                    }
                    _ => {
                        self.infer(callee, in_index);
                        ValueType::Unknown
                    }
                }
            }
        }
    }

    fn walk_children(&mut self, e: &Expr, in_index: bool) {
        match &e.kind {
            ExprKind::Member { base, .. } | ExprKind::Bit { base, .. } | ExprKind::Deref(base) => {
                self.infer(base, in_index);
            }
            ExprKind::Index { base, indices } => {
                self.infer(base, in_index);
                for i in indices {
                    self.infer(i, true);
                }
            }
            _ => {}
        }
    }

    fn builtin_result(&mut self, k: BuiltinKind, args: &[ValueType], span: Span) -> ValueType {
        let widest = |s: &Self, v: &[ValueType]| -> ValueType {
            let mut acc: Option<ValueType> = None;
            for t in v {
                acc = Some(match acc {
                    None => t.clone(),
                    Some(a) => s.numeric_result(&a, t).unwrap_or(ValueType::Unknown),
                });
            }
            acc.unwrap_or(ValueType::Unknown)
        };
        match k {
            BuiltinKind::Sel => {
                if args.len() != 3 {
                    self.diags.push(Diagnostic::error(
                        DiagCode::ExpressionSyntax,
                        span,
                        format!("SEL takes 3 arguments, {} given", args.len()),
                    ));
                    return ValueType::Unknown;
                }
                let g = self.class(&args[0]);
                if !matches!(g, TypeClass::Bool | TypeClass::Unknown) {
                    self.diags.push(Diagnostic::error(
                        DiagCode::TypeMismatch,
                        span,
                        format!(
                            "SEL selector must be BOOL, found {}",
                            self.vt_name(&args[0])
                        ),
                    ));
                }
                widest(self, &args[1..])
            }
            BuiltinKind::Mux => {
                if args.len() < 2 {
                    return ValueType::Unknown;
                }
                widest(self, &args[1..])
            }
            BuiltinKind::Limit => {
                if args.len() != 3 {
                    return ValueType::Unknown;
                }
                args[1].clone()
            }
            BuiltinKind::Widest => widest(self, args),
            BuiltinKind::First => args.first().cloned().unwrap_or(ValueType::Unknown),
            BuiltinKind::Real => match args.first() {
                Some(ValueType::Ty(t))
                    if matches!(self.app.unalias(t), Ty::Elem(Elementary::Lreal)) =>
                {
                    ValueType::Ty(Ty::Elem(Elementary::Lreal))
                }
                Some(_) => ValueType::Ty(Ty::Elem(Elementary::Real)),
                None => ValueType::Unknown,
            },
            BuiltinKind::Fixed(t) => ValueType::Ty(t),
        }
    }
}
