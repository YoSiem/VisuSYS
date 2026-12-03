//! CODESYS visualization text format strings (`Texts › Text` with one `%` placeholder).
//!
//! Grammar (CODESYS help, research catalog-notes §2):
//! * integers `%<flags><width><type>`, flags `-` `+` `0` `'` (thousands separator) and space,
//!   types `d i u b o x X c`, `ll` length prefix for 64-bit (`%llx`);
//! * floating point `%<width>.<precision>f`, `%e`, `%E`;
//! * strings `%s`;
//! * time/date `%t[<pattern>]` (units `dd HH hh mm ss ms us ns`, date parts `yyyy MM dd`);
//! * `%%` is a literal percent sign.
//!
//! Only **one** placeholder is allowed per text and its type must match the text variable.

use crate::diag::{DiagCode, Diagnostic, Span};
use crate::types::{Elementary, TypeClass};

/// Kind of a format placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceholderKind {
    /// `d i u b o x X c` (with `ll` for 64-bit).
    Integer {
        /// Conversion character.
        conv: char,
        /// `ll` / `l` length prefix present.
        long: bool,
    },
    /// `f e E`.
    Float {
        /// Conversion character.
        conv: char,
        /// Precision, if given.
        precision: Option<u32>,
    },
    /// `s`.
    String,
    /// `%t[...]`.
    DateTime {
        /// Pattern inside the brackets.
        pattern: String,
    },
}

/// One placeholder in a format text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placeholder {
    /// Location in the text.
    pub span: Span,
    /// Kind.
    pub kind: PlaceholderKind,
    /// Flags (`-+0' `).
    pub flags: String,
    /// Width.
    pub width: Option<u32>,
}

/// Parse result of a format text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatSpec {
    /// Placeholders (`%%` excluded).
    pub placeholders: Vec<Placeholder>,
    /// Syntax diagnostics.
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses a format text.
pub fn parse_format(text: &str) -> FormatSpec {
    let b = text.as_bytes();
    let mut ph = Vec::new();
    let mut diags = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        if i >= b.len() {
            diags.push(Diagnostic::error(
                DiagCode::FormatInvalidPlaceholder,
                Span::new(start, i),
                "'%' at the end of the text (use '%%' for a percent sign)",
            ));
            break;
        }
        if b[i] == b'%' {
            i += 1;
            continue;
        }
        if b[i] == b't' && b.get(i + 1) == Some(&b'[') {
            let open = i + 1;
            match text[open..].find(']') {
                Some(rel) => {
                    let close = open + rel;
                    ph.push(Placeholder {
                        span: Span::new(start, close + 1),
                        kind: PlaceholderKind::DateTime {
                            pattern: text[open + 1..close].to_string(),
                        },
                        flags: String::new(),
                        width: None,
                    });
                    i = close + 1;
                }
                None => {
                    diags.push(Diagnostic::error(
                        DiagCode::FormatInvalidPlaceholder,
                        Span::new(start, b.len()),
                        "'%t[' without closing ']'",
                    ));
                    i = b.len();
                }
            }
            continue;
        }
        let mut flags = String::new();
        while i < b.len() && matches!(b[i], b'-' | b'+' | b'0' | b'\'' | b' ' | b'#') {
            flags.push(b[i] as char);
            i += 1;
        }
        let num = |i: &mut usize| -> Option<u32> {
            let s = *i;
            while *i < b.len() && b[*i].is_ascii_digit() {
                *i += 1;
            }
            text[s..*i].parse().ok()
        };
        let width = num(&mut i);
        let mut precision = None;
        if i < b.len() && b[i] == b'.' {
            i += 1;
            precision = Some(num(&mut i).unwrap_or(0));
        }
        let mut long = false;
        while i < b.len() && matches!(b[i], b'l' | b'h') {
            long |= b[i] == b'l';
            i += 1;
        }
        // everything consumed so far is ASCII, so `i` is a char boundary
        let Some(conv) = text[i..].chars().next() else {
            diags.push(Diagnostic::error(
                DiagCode::FormatInvalidPlaceholder,
                Span::new(start, i),
                "incomplete placeholder",
            ));
            break;
        };
        i += conv.len_utf8();
        let kind = match conv {
            'd' | 'i' | 'u' | 'b' | 'o' | 'x' | 'X' | 'c' => {
                PlaceholderKind::Integer { conv, long }
            }
            'f' | 'e' | 'E' | 'g' | 'G' => PlaceholderKind::Float { conv, precision },
            's' => PlaceholderKind::String,
            't' => {
                diags.push(Diagnostic::error(
                    DiagCode::FormatInvalidPlaceholder,
                    Span::new(start, i),
                    "'%t' needs a pattern in brackets, e.g. %t[HH:mm:ss]",
                ));
                continue;
            }
            other => {
                diags.push(Diagnostic::error(
                    DiagCode::FormatInvalidPlaceholder,
                    Span::new(start, i),
                    format!("unknown format type '{other}' (use %d, %f, %s, %t[…] or %% for '%')"),
                ));
                continue;
            }
        };
        if precision.is_some()
            && !matches!(
                kind,
                PlaceholderKind::Float { .. } | PlaceholderKind::String
            )
        {
            diags.push(Diagnostic::warning(
                DiagCode::FormatInvalidPlaceholder,
                Span::new(start, i),
                "precision is only meaningful for floating-point placeholders",
            ));
        }
        ph.push(Placeholder {
            span: Span::new(start, i),
            kind,
            flags,
            width,
        });
    }
    if ph.len() > 1 {
        for p in &ph[1..] {
            diags.push(Diagnostic::error(
                DiagCode::FormatTooManyPlaceholders,
                p.span,
                "only one placeholder per text is allowed",
            ));
        }
    }
    FormatSpec {
        placeholders: ph,
        diagnostics: diags,
    }
}

/// Type information about the text variable for [`check_format`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VarTypeInfo {
    /// Class.
    pub class: TypeClass,
    /// Elementary type if any.
    pub elementary: Option<Elementary>,
}

/// Checks a format text against the text variable's type (`None` = no text variable).
pub fn check_format(text: &str, var: Option<VarTypeInfo>) -> Vec<Diagnostic> {
    let spec = parse_format(text);
    let mut d = spec.diagnostics;
    let Some(p) = spec.placeholders.first() else {
        if var.is_some() {
            d.push(Diagnostic::info(
                DiagCode::FormatMissingVariable,
                Span::new(0, text.len()),
                "a text variable is set but the text has no placeholder, so its value is not shown",
            ));
        }
        return d;
    };
    let Some(v) = var else {
        if !matches!(p.kind, PlaceholderKind::DateTime { .. }) {
            d.push(Diagnostic::warning(
                DiagCode::FormatMissingVariable,
                p.span,
                "placeholder without a text variable",
            ));
        }
        return d;
    };
    use TypeClass as C;
    let c = v.class;
    if c == C::Unknown {
        return d;
    }
    let mismatch = |d: &mut Vec<Diagnostic>, sev_error: bool, what: &str| {
        let msg = format!(
            "placeholder '{}' does not fit a {what} variable",
            p.span.text(text)
        );
        d.push(if sev_error {
            Diagnostic::error(DiagCode::FormatTypeMismatch, p.span, msg)
        } else {
            Diagnostic::warning(DiagCode::FormatTypeMismatch, p.span, msg)
        });
    };
    let what = class_word(c);
    match &p.kind {
        PlaceholderKind::Integer { long, .. } => match c {
            C::Integer | C::BitString | C::Enum | C::Bool => {
                if *long && v.elementary.is_some_and(|e| e.bits() < 64) {
                    d.push(Diagnostic::info(
                        DiagCode::FormatTypeMismatch,
                        p.span,
                        "'ll' is meant for 64-bit variables",
                    ));
                }
            }
            // CODESYS 4.11 reports ANY_NUM mismatches as warnings only
            C::Real => mismatch(&mut d, false, what),
            _ => mismatch(&mut d, true, what),
        },
        PlaceholderKind::Float { .. } => match c {
            C::Real => {}
            C::Integer | C::BitString | C::Enum => mismatch(&mut d, false, what),
            _ => mismatch(&mut d, true, what),
        },
        PlaceholderKind::String => {
            if c != C::String {
                mismatch(&mut d, false, what);
            }
        }
        PlaceholderKind::DateTime { .. } => {
            if !matches!(c, C::Duration | C::DateTime) {
                mismatch(&mut d, true, what);
            }
        }
    }
    d
}

fn class_word(c: TypeClass) -> &'static str {
    match c {
        TypeClass::Bool => "BOOL",
        TypeClass::BitString => "bit-string",
        TypeClass::Integer => "integer",
        TypeClass::Real => "REAL",
        TypeClass::String => "string",
        TypeClass::Duration => "TIME",
        TypeClass::DateTime => "date/time",
        TypeClass::Enum => "enumeration",
        TypeClass::Struct => "structured",
        TypeClass::FunctionBlock => "function block",
        TypeClass::Program => "program",
        TypeClass::Interface => "interface",
        TypeClass::Array => "array",
        TypeClass::Pointer => "pointer",
        TypeClass::Unknown => "unknown",
    }
}

/// Suggests a default format text for a variable type.
///
/// `hex` requests hexadecimal output for bit strings (e.g. from `{attribute 'displaymode' := 'hex'}`).
pub fn default_format(var: VarTypeInfo, hex: bool) -> String {
    use Elementary as E;
    match var.class {
        TypeClass::String => "%s".into(),
        TypeClass::Real => match var.elementary {
            Some(E::Lreal) => "%.2f".into(),
            _ => "%.1f".into(),
        },
        TypeClass::BitString if hex => match var.elementary {
            Some(E::Lword) => "%llX".into(),
            _ => "%X".into(),
        },
        TypeClass::Integer | TypeClass::BitString | TypeClass::Enum | TypeClass::Bool => {
            match var.elementary {
                Some(E::Lint | E::Ulint | E::Lword) => "%lld".into(),
                Some(E::Usint | E::Uint | E::Udint) => "%u".into(),
                _ => "%d".into(),
            }
        }
        TypeClass::Duration => "%t[HH:mm:ss]".into(),
        TypeClass::DateTime => match var.elementary {
            Some(E::Date | E::Ldate) => "%t[yyyy-MM-dd]".into(),
            Some(E::Tod | E::Ltod) => "%t[HH:mm:ss]".into(),
            _ => "%t[yyyy-MM-dd HH:mm:ss]".into(),
        },
        _ => "%s".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(class: TypeClass, e: Option<Elementary>) -> Option<VarTypeInfo> {
        Some(VarTypeInfo {
            class,
            elementary: e,
        })
    }

    #[test]
    fn parses_placeholders() {
        let s = parse_format("Temp: %2.1f °C (%%)");
        assert!(s.diagnostics.is_empty(), "{:?}", s.diagnostics);
        assert_eq!(s.placeholders.len(), 1);
        assert_eq!(
            s.placeholders[0].kind,
            PlaceholderKind::Float {
                conv: 'f',
                precision: Some(1)
            }
        );
        let s = parse_format("%t[HH:mm:ss] %-05d %llX %'d %s");
        assert_eq!(s.placeholders.len(), 5);
        assert!(
            s.diagnostics
                .iter()
                .all(|d| d.code == DiagCode::FormatTooManyPlaceholders)
        );
        assert_eq!(s.diagnostics.len(), 4);
    }

    #[test]
    fn invalid_placeholders() {
        assert!(!parse_format("100%").diagnostics.is_empty());
        assert!(!parse_format("%q").diagnostics.is_empty());
        assert!(!parse_format("%t[HH").diagnostics.is_empty());
        assert!(!parse_format("%€").diagnostics.is_empty());
        assert!(parse_format("no placeholder").placeholders.is_empty());
    }

    #[test]
    fn type_checks() {
        assert!(check_format("%d", v(TypeClass::Integer, Some(Elementary::Int))).is_empty());
        assert!(check_format("%.1f", v(TypeClass::Real, Some(Elementary::Real))).is_empty());
        assert!(check_format("%s", v(TypeClass::String, None)).is_empty());
        assert!(
            check_format("%t[HH:mm]", v(TypeClass::Duration, Some(Elementary::Time))).is_empty()
        );
        let d = check_format("%d", v(TypeClass::String, None));
        assert_eq!(d[0].code, DiagCode::FormatTypeMismatch);
        assert_eq!(d[0].severity, crate::diag::Severity::Error);
        let d = check_format("%d", v(TypeClass::Real, Some(Elementary::Real)));
        assert_eq!(d[0].severity, crate::diag::Severity::Warning);
        let d = check_format("%d", None);
        assert_eq!(d[0].code, DiagCode::FormatMissingVariable);
        assert!(check_format("%t[HH:mm]", None).is_empty());
        let d = check_format("Pump", v(TypeClass::Integer, None));
        assert_eq!(d[0].code, DiagCode::FormatMissingVariable);
    }

    #[test]
    fn defaults() {
        let f = |c, e| {
            default_format(
                VarTypeInfo {
                    class: c,
                    elementary: e,
                },
                false,
            )
        };
        assert_eq!(f(TypeClass::String, None), "%s");
        assert_eq!(f(TypeClass::Integer, Some(Elementary::Int)), "%d");
        assert_eq!(f(TypeClass::Real, Some(Elementary::Real)), "%.1f");
        assert_eq!(f(TypeClass::Real, Some(Elementary::Lreal)), "%.2f");
        assert_eq!(
            f(TypeClass::Duration, Some(Elementary::Time)),
            "%t[HH:mm:ss]"
        );
        assert_eq!(
            default_format(
                VarTypeInfo {
                    class: TypeClass::BitString,
                    elementary: Some(Elementary::Word)
                },
                true
            ),
            "%X"
        );
    }
}
