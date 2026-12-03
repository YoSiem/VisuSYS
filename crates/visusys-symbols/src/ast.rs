//! Syntax tree of ST declarations (POU headers, VAR sections, DUTs).
//!
//! Produced by [`crate::parser::parse_declaration`]. Only declarations are
//! represented; implementations are skipped by the parser.

use crate::diag::{Diagnostic, Span};
use crate::expr::{Expr, Name};
use std::fmt;

/// `{attribute 'name' := 'value'}` attached to the following declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// Attribute name (as written, without quotes).
    pub name: String,
    /// Optional value (without quotes).
    pub value: Option<String>,
    /// Location of the whole pragma.
    pub span: Span,
}

/// Finds an attribute by name (case-insensitive).
pub fn find_attr<'a>(attrs: &'a [Attribute], name: &str) -> Option<&'a Attribute> {
    attrs.iter().find(|a| a.name.eq_ignore_ascii_case(name))
}

/// A possibly qualified name such as `Standard.TON`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QualName {
    /// Segments.
    pub parts: Vec<Name>,
    /// Location.
    pub span: Span,
}

impl QualName {
    /// Dotted text as written.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (i, p) in self.parts.iter().enumerate() {
            if i > 0 {
                s.push('.');
            }
            s.push_str(&p.text);
        }
        s
    }

    /// Last segment.
    pub fn last(&self) -> &str {
        self.parts.last().map_or("", |n| n.text.as_str())
    }
}

/// One dimension of an array type.
#[derive(Debug, Clone, PartialEq)]
pub enum ArrayDim {
    /// `lo..hi`
    Range {
        /// Lower bound expression.
        lo: Expr,
        /// Upper bound expression.
        hi: Expr,
    },
    /// `*` (variable-length array, `VAR_IN_OUT` only).
    Star(Span),
}

/// A type as written in a declaration.
#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    /// Named type: elementary, DUT, FB, library type.
    Named {
        /// Type name.
        name: QualName,
        /// FB_init arguments `fb : FB_X(1, 2)` kept as text.
        args: Option<String>,
    },
    /// `STRING`, `STRING(80)`, `WSTRING[cLen]`.
    String {
        /// `WSTRING`.
        wide: bool,
        /// Length expression.
        len: Option<Expr>,
        /// Location.
        span: Span,
    },
    /// `ARRAY [dims] OF elem`.
    Array {
        /// Dimensions.
        dims: Vec<ArrayDim>,
        /// Element type.
        elem: Box<TypeExpr>,
        /// Location.
        span: Span,
    },
    /// `POINTER TO T`.
    Pointer(Box<TypeExpr>, Span),
    /// `REFERENCE TO T`.
    Reference(Box<TypeExpr>, Span),
    /// `INT (0..100)`.
    Subrange {
        /// Base type name.
        base: QualName,
        /// Lower bound.
        lo: Expr,
        /// Upper bound.
        hi: Expr,
        /// Location.
        span: Span,
    },
    /// Inline enumeration `(A, B := 5) INT`.
    Enum {
        /// Values.
        values: Vec<EnumValue>,
        /// Optional base type.
        base: Option<Box<TypeExpr>>,
        /// Location.
        span: Span,
    },
    /// Unparsable type.
    Error(Span),
}

impl TypeExpr {
    /// Location of the type expression.
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Named { name, .. } => name.span,
            TypeExpr::String { span, .. }
            | TypeExpr::Array { span, .. }
            | TypeExpr::Subrange { span, .. }
            | TypeExpr::Enum { span, .. }
            | TypeExpr::Pointer(_, span)
            | TypeExpr::Reference(_, span)
            | TypeExpr::Error(span) => *span,
        }
    }
}

impl fmt::Display for TypeExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeExpr::Named { name, .. } => f.write_str(&name.text()),
            TypeExpr::String { wide, len, .. } => {
                f.write_str(if *wide { "WSTRING" } else { "STRING" })?;
                if let Some(l) = len {
                    write!(f, "({})", expr_text(l))?;
                }
                Ok(())
            }
            TypeExpr::Array { dims, elem, .. } => {
                f.write_str("ARRAY[")?;
                for (i, d) in dims.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    match d {
                        ArrayDim::Range { lo, hi } => {
                            write!(f, "{}..{}", expr_text(lo), expr_text(hi))?
                        }
                        ArrayDim::Star(_) => f.write_str("*")?,
                    }
                }
                write!(f, "] OF {elem}")
            }
            TypeExpr::Pointer(t, _) => write!(f, "POINTER TO {t}"),
            TypeExpr::Reference(t, _) => write!(f, "REFERENCE TO {t}"),
            TypeExpr::Subrange { base, lo, hi, .. } => {
                write!(f, "{}({}..{})", base.text(), expr_text(lo), expr_text(hi))
            }
            TypeExpr::Enum { values, base, .. } => {
                f.write_str("(")?;
                for (i, v) in values.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(&v.name.text)?;
                }
                f.write_str(")")?;
                if let Some(b) = base {
                    write!(f, " {b}")?;
                }
                Ok(())
            }
            TypeExpr::Error(_) => f.write_str("?"),
        }
    }
}

/// Renders a (constant) expression back to compact text for display.
pub fn expr_text(e: &Expr) -> String {
    use crate::expr::{BinOp, ExprKind, Literal, UnOp};
    match &e.kind {
        ExprKind::Ident(n) => n.text.clone(),
        ExprKind::Literal(l) => match l {
            Literal::Int(Some(v)) => v.to_string(),
            Literal::Int(None) => "?".into(),
            Literal::Real(Some(v)) => v.to_string(),
            Literal::Real(None) => "?".into(),
            Literal::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            Literal::String { value, wide } => {
                if *wide {
                    format!("\"{value}\"")
                } else {
                    format!("'{value}'")
                }
            }
            Literal::Typed { prefix, value } => format!("{prefix}#{value}"),
            Literal::Address(a) => a.clone(),
        },
        ExprKind::Member { base, member } => format!("{}.{}", expr_text(base), member.text),
        ExprKind::Bit { base, bit, .. } => format!("{}.{}", expr_text(base), bit),
        ExprKind::Index { base, indices } => format!(
            "{}[{}]",
            expr_text(base),
            indices.iter().map(expr_text).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Deref(b) => format!("{}^", expr_text(b)),
        ExprKind::Unary { op, operand } => match op {
            UnOp::Not => format!("NOT {}", expr_text(operand)),
            UnOp::Neg => format!("-{}", expr_text(operand)),
            UnOp::Plus => format!("+{}", expr_text(operand)),
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let o = match op {
                BinOp::Or => "OR",
                BinOp::OrElse => "OR_ELSE",
                BinOp::Xor => "XOR",
                BinOp::And => "AND",
                BinOp::AndThen => "AND_THEN",
                BinOp::Eq => "=",
                BinOp::Ne => "<>",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "MOD",
                BinOp::Pow => "**",
            };
            let spaced = matches!(o, "OR" | "OR_ELSE" | "XOR" | "AND" | "AND_THEN" | "MOD");
            if spaced {
                format!("{} {o} {}", expr_text(lhs), expr_text(rhs))
            } else {
                format!("{}{o}{}", expr_text(lhs), expr_text(rhs))
            }
        }
        ExprKind::Call { callee, args } => format!(
            "{}({})",
            expr_text(callee),
            args.iter()
                .map(|a| match &a.name {
                    Some(n) => format!(
                        "{} {} {}",
                        n.text,
                        if a.output { "=>" } else { ":=" },
                        expr_text(&a.value)
                    ),
                    None => expr_text(&a.value),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ExprKind::Paren(i) => format!("({})", expr_text(i)),
        ExprKind::Placeholder { negated } => if *negated {
            "<NOT toggle/tap variable>"
        } else {
            "<toggle/tap variable>"
        }
        .into(),
        ExprKind::Error => "?".into(),
    }
}

/// A value of an enumeration.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumValue {
    /// Value name.
    pub name: Name,
    /// Explicit value expression.
    pub value: Option<Expr>,
    /// Attributes before the value.
    pub attributes: Vec<Attribute>,
    /// Documentation comment.
    pub doc: Option<String>,
}

/// Kind of a VAR section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarKind {
    /// `VAR`
    Var,
    /// `VAR_INPUT`
    Input,
    /// `VAR_OUTPUT`
    Output,
    /// `VAR_IN_OUT`
    InOut,
    /// `VAR_GLOBAL`
    Global,
    /// `VAR_EXTERNAL`
    External,
    /// `VAR_TEMP`
    Temp,
    /// `VAR_STAT`
    Stat,
    /// `VAR_INST`
    Inst,
    /// `VAR_CONFIG`
    Config,
    /// `VAR_ACCESS`
    Access,
}

impl VarKind {
    /// Maps a section keyword to its kind.
    pub fn from_keyword(kw: &str) -> Option<VarKind> {
        Some(match kw.to_ascii_uppercase().as_str() {
            "VAR" => VarKind::Var,
            "VAR_INPUT" => VarKind::Input,
            "VAR_OUTPUT" => VarKind::Output,
            "VAR_IN_OUT" => VarKind::InOut,
            "VAR_GLOBAL" => VarKind::Global,
            "VAR_EXTERNAL" => VarKind::External,
            "VAR_TEMP" => VarKind::Temp,
            "VAR_STAT" => VarKind::Stat,
            "VAR_INST" => VarKind::Inst,
            "VAR_CONFIG" => VarKind::Config,
            "VAR_ACCESS" => VarKind::Access,
            _ => return None,
        })
    }

    /// Keyword text.
    pub fn keyword(self) -> &'static str {
        match self {
            VarKind::Var => "VAR",
            VarKind::Input => "VAR_INPUT",
            VarKind::Output => "VAR_OUTPUT",
            VarKind::InOut => "VAR_IN_OUT",
            VarKind::Global => "VAR_GLOBAL",
            VarKind::External => "VAR_EXTERNAL",
            VarKind::Temp => "VAR_TEMP",
            VarKind::Stat => "VAR_STAT",
            VarKind::Inst => "VAR_INST",
            VarKind::Config => "VAR_CONFIG",
            VarKind::Access => "VAR_ACCESS",
        }
    }
}

/// A `VAR… END_VAR` section.
#[derive(Debug, Clone, PartialEq)]
pub struct VarSection {
    /// Section kind.
    pub kind: VarKind,
    /// `CONSTANT` qualifier.
    pub constant: bool,
    /// `RETAIN` qualifier.
    pub retain: bool,
    /// `PERSISTENT` qualifier.
    pub persistent: bool,
    /// Attributes written before the section keyword.
    pub attributes: Vec<Attribute>,
    /// Declared variables (name lists are flattened: `a, b : INT` gives two entries).
    pub vars: Vec<VarDecl>,
    /// Location.
    pub span: Span,
}

/// One declared variable (or struct member).
#[derive(Debug, Clone, PartialEq)]
pub struct VarDecl {
    /// Variable name (last segment of `path`).
    pub name: Name,
    /// Full dotted name; longer than one segment in persistent lists / `VAR_CONFIG` (`PLC_PRG.x`).
    pub path: Vec<Name>,
    /// `AT %IX0.0` address.
    pub address: Option<String>,
    /// Declared type.
    pub ty: TypeExpr,
    /// Initialiser text after `:=` (or `REF=`), trimmed.
    pub init: Option<String>,
    /// Parsed initialiser when it is a simple expression (used for constant folding).
    pub init_expr: Option<Expr>,
    /// Attributes written before the declaration.
    pub attributes: Vec<Attribute>,
    /// Leading and trailing comments.
    pub doc: Option<String>,
    /// Location of the whole declaration (names to `;`).
    pub span: Span,
}

/// Body of a `TYPE … END_TYPE` declaration.
#[derive(Debug, Clone, PartialEq)]
pub enum TypeBody {
    /// `STRUCT … END_STRUCT`
    Struct {
        /// Members.
        members: Vec<VarDecl>,
    },
    /// `UNION … END_UNION`
    Union {
        /// Members.
        members: Vec<VarDecl>,
    },
    /// `( A := 0, B ) [base]`
    Enum {
        /// Values.
        values: Vec<EnumValue>,
        /// Base type.
        base: Option<TypeExpr>,
        /// Default value text.
        default: Option<String>,
    },
    /// `TYPE T : INT; END_TYPE`, also subranges.
    Alias {
        /// Target type.
        ty: TypeExpr,
        /// Default value text.
        init: Option<String>,
    },
}

/// One data type declaration (DUT).
#[derive(Debug, Clone, PartialEq)]
pub struct TypeDecl {
    /// Type name.
    pub name: Name,
    /// `EXTENDS` bases (structs).
    pub extends: Vec<QualName>,
    /// Body.
    pub body: TypeBody,
    /// Attributes before the type (or before `TYPE`).
    pub attributes: Vec<Attribute>,
    /// Documentation comment.
    pub doc: Option<String>,
    /// Location.
    pub span: Span,
}

/// Kind of a [`DeclUnit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitKind {
    /// `PROGRAM`
    Program,
    /// `FUNCTION_BLOCK`
    FunctionBlock,
    /// `FUNCTION`
    Function,
    /// `METHOD`
    Method,
    /// `PROPERTY`
    Property,
    /// `INTERFACE`
    Interface,
    /// `ACTION`
    Action,
    /// Property `GET` accessor.
    Getter,
    /// Property `SET` accessor.
    Setter,
    /// `TYPE … END_TYPE`
    Types,
    /// Bare VAR sections without a header (GVL, visu interface, accessor files).
    Variables,
}

/// One top-level declaration unit of a text.
#[derive(Debug, Clone, PartialEq)]
pub struct DeclUnit {
    /// Kind.
    pub kind: UnitKind,
    /// Name from the header.
    pub name: Option<Name>,
    /// Enclosing POU for METHOD/PROPERTY/ACTION/GET/SET found in the same text.
    pub owner: Option<String>,
    /// Upper-case modifiers (`ABSTRACT`, `FINAL`, `PUBLIC`, `PRIVATE`, `PROTECTED`, `INTERNAL`).
    pub modifiers: Vec<String>,
    /// Return type of FUNCTION / METHOD / PROPERTY.
    pub return_type: Option<TypeExpr>,
    /// `EXTENDS` list.
    pub extends: Vec<QualName>,
    /// `IMPLEMENTS` list.
    pub implements: Vec<QualName>,
    /// Attributes before the header (or before the first section of a header-less unit).
    pub attributes: Vec<Attribute>,
    /// Documentation comment before the header.
    pub doc: Option<String>,
    /// VAR sections.
    pub sections: Vec<VarSection>,
    /// Types declared in a `TYPE` block.
    pub types: Vec<TypeDecl>,
    /// True if implementation code followed the declarations (it was skipped).
    pub has_implementation: bool,
    /// Location of the declaration part.
    pub span: Span,
}

impl DeclUnit {
    pub(crate) fn new(kind: UnitKind, span: Span) -> Self {
        DeclUnit {
            kind,
            name: None,
            owner: None,
            modifiers: Vec::new(),
            return_type: None,
            extends: Vec::new(),
            implements: Vec::new(),
            attributes: Vec::new(),
            doc: None,
            sections: Vec::new(),
            types: Vec::new(),
            has_implementation: false,
            span,
        }
    }

    /// Name text or `""`.
    pub fn name_text(&self) -> &str {
        self.name.as_ref().map_or("", |n| n.text.as_str())
    }

    /// True if the unit or any of its sections carries attribute `name`.
    pub fn has_attr(&self, name: &str) -> bool {
        find_attr(&self.attributes, name).is_some()
            || self
                .sections
                .iter()
                .any(|s| find_attr(&s.attributes, name).is_some())
    }

    /// All variables of all sections with their section.
    pub fn vars(&self) -> impl Iterator<Item = (&VarSection, &VarDecl)> {
        self.sections
            .iter()
            .flat_map(|s| s.vars.iter().map(move |v| (s, v)))
    }
}

/// Result of parsing one declaration text.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedDecl {
    /// Units in source order.
    pub units: Vec<DeclUnit>,
    /// All diagnostics (lexer, pragmas, parser).
    pub diagnostics: Vec<Diagnostic>,
}

impl ParsedDecl {
    /// First unit with a header (PROGRAM, FB, …), if any.
    pub fn main_unit(&self) -> Option<&DeclUnit> {
        self.units
            .iter()
            .find(|u| !matches!(u.kind, UnitKind::Variables | UnitKind::Types))
            .or_else(|| self.units.first())
    }

    /// Number of declared variables, struct members and enum values (for statistics).
    pub fn declaration_count(&self) -> usize {
        self.units
            .iter()
            .map(|u| {
                u.sections.iter().map(|s| s.vars.len()).sum::<usize>()
                    + u.types
                        .iter()
                        .map(|t| match &t.body {
                            TypeBody::Struct { members } | TypeBody::Union { members } => {
                                members.len()
                            }
                            TypeBody::Enum { values, .. } => values.len(),
                            TypeBody::Alias { .. } => 1,
                        })
                        .sum::<usize>()
                    + usize::from(u.name.is_some())
            })
            .sum()
    }
}
