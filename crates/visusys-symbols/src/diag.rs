//! Source spans and diagnostics shared by every stage of the crate.

use serde::Serialize;
use std::fmt;

/// A half-open byte range `start..end` into a source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord, Serialize)]
pub struct Span {
    /// First byte (inclusive).
    pub start: usize,
    /// One past the last byte (exclusive).
    pub end: usize,
}

impl Span {
    /// Creates a span; `end` is clamped so it is never before `start`.
    pub fn new(start: usize, end: usize) -> Self {
        Span {
            start,
            end: end.max(start),
        }
    }

    /// Smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }

    /// Byte length.
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// True for a zero-length span.
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// The span as a `Range<usize>`.
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }

    /// The text covered by this span (empty if the span is out of bounds or not on a char boundary).
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        src.get(self.range()).unwrap_or("")
    }

    /// Shifts the span by `offset` bytes (used when a fragment was parsed out of a larger text).
    pub fn shifted(self, offset: usize) -> Span {
        Span::new(self.start + offset, self.end + offset)
    }
}

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Severity {
    /// Informational note (e.g. an unevaluated conditional pragma).
    Info,
    /// Something that is probably wrong or could not be verified.
    Warning,
    /// Definitely wrong; CODESYS would reject it.
    Error,
}

/// Stable machine-readable diagnostic categories.
///
/// The string form ([`DiagCode::as_str`]) is stable and is what UIs and the corpus
/// report group by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum DiagCode {
    // ---- lexer ----
    /// `(*`/`/*` comment without its closing delimiter.
    UnterminatedComment,
    /// String literal without its closing quote.
    UnterminatedString,
    /// Pragma `{` without `}`.
    UnterminatedPragma,
    /// A character that cannot start any token.
    InvalidCharacter,
    /// Malformed numeric or typed literal.
    InvalidLiteral,
    // ---- pragmas ----
    /// `{IF}`/`{ELSIF}`/`{ELSE}`/`{END_IF}` nesting is broken.
    UnbalancedConditional,
    /// A conditional pragma whose condition could not be evaluated (treated as false).
    UnevaluableCondition,
    /// `{error '…'}` pragma in the source.
    PragmaError,
    /// `{warning '…'}` pragma in the source.
    PragmaWarning,
    // ---- declaration parser ----
    /// A token that does not fit the grammar at this point.
    UnexpectedToken,
    /// An expected token (`;`, `:`, `END_VAR`, …) is missing.
    MissingToken,
    /// A declaration is incomplete (e.g. a name without a type).
    IncompleteDeclaration,
    /// A type expression could not be parsed.
    InvalidType,
    /// A block (`VAR`, `STRUCT`, `TYPE`, POU) is not closed before the end of the text.
    UnclosedBlock,
    /// The text contains no declaration at all.
    EmptyDeclaration,
    // ---- semantic model ----
    /// Two definitions with the same name.
    DuplicateDefinition,
    /// A type name that resolves to nothing known (becomes an opaque type).
    UnresolvedType,
    /// A type name that refers to a library without a catalogue entry (opaque, expected).
    LibraryTypeOpaque,
    /// `EXTENDS` chain forms a cycle.
    InheritanceCycle,
    /// An array bound or string length that could not be folded to a constant.
    NonConstantBound,
    /// A member/method/property whose owner object could not be found.
    OrphanMember,
    // ---- expressions / bindings ----
    /// Expression syntax error.
    ExpressionSyntax,
    /// Root name of a path is unknown.
    UnknownSymbol,
    /// Member does not exist on the type.
    UnknownMember,
    /// Path walks through an opaque (library/unknown) type and cannot be verified.
    Unverified,
    /// Value type does not match what the property expects.
    TypeMismatch,
    /// Write target is not writable (CONSTANT, VAR_INPUT of a visu interface, GET-only property …).
    NotWritable,
    /// Write target is not an lvalue (literal, operator expression, call …).
    NotAnLvalue,
    /// Indexing something that is not an array.
    NotIndexable,
    /// Wrong number of array indices.
    WrongIndexCount,
    /// Constant index outside the declared bounds.
    IndexOutOfBounds,
    /// `^` applied to something that is not a pointer.
    NotAPointer,
    /// Bit access on a non-bit type or bit number out of range.
    InvalidBitAccess,
    /// Unknown function in a call.
    UnknownFunction,
    /// Property bound without `{attribute 'monitoring'}`.
    PropertyNotMonitored,
    /// Symbol hidden by `{attribute 'hide'}`.
    HiddenSymbol,
    /// Path names a type/program/namespace instead of a value.
    NotAValue,
    // ---- format strings ----
    /// More than one `%` placeholder in one text.
    FormatTooManyPlaceholders,
    /// Malformed placeholder.
    FormatInvalidPlaceholder,
    /// Placeholder does not fit the variable type.
    FormatTypeMismatch,
    /// Placeholder present but no text variable (or vice versa).
    FormatMissingVariable,
    // ---- loaders ----
    /// A file could not be read or parsed by a loader.
    LoaderError,
}

impl DiagCode {
    /// Stable kebab-case identifier.
    pub fn as_str(self) -> &'static str {
        use DiagCode::*;
        match self {
            UnterminatedComment => "unterminated-comment",
            UnterminatedString => "unterminated-string",
            UnterminatedPragma => "unterminated-pragma",
            InvalidCharacter => "invalid-character",
            InvalidLiteral => "invalid-literal",
            UnbalancedConditional => "unbalanced-conditional",
            UnevaluableCondition => "unevaluable-condition",
            PragmaError => "pragma-error",
            PragmaWarning => "pragma-warning",
            UnexpectedToken => "unexpected-token",
            MissingToken => "missing-token",
            IncompleteDeclaration => "incomplete-declaration",
            InvalidType => "invalid-type",
            UnclosedBlock => "unclosed-block",
            EmptyDeclaration => "empty-declaration",
            DuplicateDefinition => "duplicate-definition",
            UnresolvedType => "unresolved-type",
            LibraryTypeOpaque => "library-type-opaque",
            InheritanceCycle => "inheritance-cycle",
            NonConstantBound => "non-constant-bound",
            OrphanMember => "orphan-member",
            ExpressionSyntax => "expression-syntax",
            UnknownSymbol => "unknown-symbol",
            UnknownMember => "unknown-member",
            Unverified => "unverified",
            TypeMismatch => "type-mismatch",
            NotWritable => "not-writable",
            NotAnLvalue => "not-an-lvalue",
            NotIndexable => "not-indexable",
            WrongIndexCount => "wrong-index-count",
            IndexOutOfBounds => "index-out-of-bounds",
            NotAPointer => "not-a-pointer",
            InvalidBitAccess => "invalid-bit-access",
            UnknownFunction => "unknown-function",
            PropertyNotMonitored => "property-not-monitored",
            HiddenSymbol => "hidden-symbol",
            NotAValue => "not-a-value",
            FormatTooManyPlaceholders => "format-too-many-placeholders",
            FormatInvalidPlaceholder => "format-invalid-placeholder",
            FormatTypeMismatch => "format-type-mismatch",
            FormatMissingVariable => "format-missing-variable",
            LoaderError => "loader-error",
        }
    }
}

impl fmt::Display for DiagCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One finding with its location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Severity.
    pub severity: Severity,
    /// Category.
    pub code: DiagCode,
    /// Human-readable English message.
    pub message: String,
    /// Location in the text that was analysed (declaration, expression or format string).
    pub span: Span,
}

impl Diagnostic {
    /// Creates an error.
    pub fn error(code: DiagCode, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            span,
        }
    }

    /// Creates a warning.
    pub fn warning(code: DiagCode, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            code,
            message: message.into(),
            span,
        }
    }

    /// Creates an informational note.
    pub fn info(code: DiagCode, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Info,
            code,
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?}[{}] {}..{}: {}",
            self.severity, self.code, self.span.start, self.span.end, self.message
        )
    }
}

/// Maps byte offsets to 1-based line/column numbers.
#[derive(Debug, Clone)]
pub struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    /// Builds the index for `text`.
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { starts }
    }

    /// 0-based line number of `offset`.
    pub fn line(&self, offset: usize) -> usize {
        match self.starts.binary_search(&offset) {
            Ok(l) => l,
            Err(l) => l - 1,
        }
    }

    /// 1-based `(line, column)` of `offset` (column counted in bytes).
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let l = self.line(offset);
        (l + 1, offset - self.starts[l] + 1)
    }
}
