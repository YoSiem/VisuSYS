//! Lexer for CODESYS Structured Text (declarations and expressions).
//!
//! * comments `// …`, `(* … *)` and `/* … */`, block comments **nest**;
//! * pragmas `{ … }` are one token (quotes inside are honoured);
//! * keywords are not distinguished from identifiers here — the parser compares
//!   identifier text case-insensitively ([`Token::is_kw`]);
//! * typed literals (`T#5s`, `INT#5`, `16#FF`, `DT#2024-01-01-12:00:00`, `E_Mode#Run`) are one token;
//! * direct addresses (`%IX0.0`, `%QW3`, `%I*`) are one token.
//!
//! The lexer never fails: malformed input yields [`TokenKind::Unknown`] tokens and
//! diagnostics, and the token stream always ends with [`TokenKind::Eof`].

use crate::diag::{DiagCode, Diagnostic, Span};

/// Kind of a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// Identifier or keyword.
    Ident,
    /// Integer literal, including based literals `16#FF`, `2#1010`.
    Int,
    /// Real literal `1.5`, `1E3`.
    Real,
    /// Typed literal `T#5s`, `INT#5`, `TRUE`/`FALSE` are identifiers.
    Typed,
    /// `'…'` string.
    String,
    /// `"…"` wide string.
    WString,
    /// `%IX0.0` direct address.
    Address,
    /// `{ … }` pragma.
    Pragma,
    /// `// …` comment.
    LineComment,
    /// `(* … *)` or `/* … */` comment.
    BlockComment,
    /// `:=`
    Assign,
    /// `=>`
    OutAssign,
    /// `:`
    Colon,
    /// `;`
    Semi,
    /// `,`
    Comma,
    /// `.`
    Dot,
    /// `..`
    DotDot,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `[`
    LBracket,
    /// `]`
    RBracket,
    /// `^`
    Caret,
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `**`
    Power,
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
    /// `&`
    Amp,
    /// Anything that is not valid ST.
    Unknown,
    /// End of input (always the last token).
    Eof,
}

impl TokenKind {
    /// Comments are trivia.
    pub fn is_trivia(self) -> bool {
        matches!(self, TokenKind::LineComment | TokenKind::BlockComment)
    }

    /// Literal token kinds.
    pub fn is_literal(self) -> bool {
        matches!(
            self,
            TokenKind::Int
                | TokenKind::Real
                | TokenKind::Typed
                | TokenKind::String
                | TokenKind::WString
        )
    }
}

/// One token with its byte span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// Kind.
    pub kind: TokenKind,
    /// Location in the source.
    pub span: Span,
}

impl Token {
    /// Token text.
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        self.span.text(src)
    }

    /// True if this is an identifier equal (ASCII case-insensitively) to `kw`.
    pub fn is_kw(&self, src: &str, kw: &str) -> bool {
        self.kind == TokenKind::Ident && self.text(src).eq_ignore_ascii_case(kw)
    }
}

/// Result of lexing a text.
#[derive(Debug, Clone)]
pub struct Lexed {
    /// All tokens including comments, ending with `Eof`.
    pub tokens: Vec<Token>,
    /// Lexical diagnostics.
    pub diagnostics: Vec<Diagnostic>,
}

/// Lexes `src` completely.
pub fn lex(src: &str) -> Lexed {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        pos: 0,
        tokens: Vec::with_capacity(src.len() / 4 + 1),
        diags: Vec::new(),
    };
    lx.run();
    Lexed {
        tokens: lx.tokens,
        diagnostics: lx.diags,
    }
}

/// Words that may prefix a typed literal and allow date/time punctuation (`-`, `:`).
fn is_datetime_prefix(p: &str) -> bool {
    const P: &[&str] = &[
        "D",
        "DATE",
        "LDATE",
        "DT",
        "DATE_AND_TIME",
        "LDT",
        "LDATE_AND_TIME",
        "TOD",
        "TIME_OF_DAY",
        "LTOD",
        "LTIME_OF_DAY",
    ];
    P.iter().any(|k| k.eq_ignore_ascii_case(p))
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    tokens: Vec<Token>,
    diags: Vec<Diagnostic>,
}

impl Lexer<'_> {
    fn peek(&self, off: usize) -> u8 {
        *self.bytes.get(self.pos + off).unwrap_or(&0)
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            span: Span::new(start, self.pos),
        });
    }

    fn run(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            let start = self.pos;
            if b.is_ascii_whitespace() {
                self.pos += 1;
                continue;
            }
            match b {
                b'/' if self.peek(1) == b'/' => {
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                    // do not include a trailing '\r'
                    let mut end = self.pos;
                    if end > start && self.bytes[end - 1] == b'\r' {
                        end -= 1;
                    }
                    self.tokens.push(Token {
                        kind: TokenKind::LineComment,
                        span: Span::new(start, end),
                    });
                }
                b'(' if self.peek(1) == b'*' => self.block_comment(b'(', b')'),
                b'/' if self.peek(1) == b'*' => self.block_comment(b'/', b'/'),
                b'{' => self.pragma(),
                b'\'' => self.string(b'\'', TokenKind::String),
                b'"' => self.string(b'"', TokenKind::WString),
                b'%' => self.address(),
                b'0'..=b'9' => self.number(),
                _ if is_ident_start(b) => self.ident_or_typed(),
                _ => self.punct(),
            }
        }
        let end = self.bytes.len();
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            span: Span::new(end, end),
        });
    }

    /// Nested block comment. `open`/`close` are the outer characters: `(*`…`*)` or `/*`…`*/`.
    fn block_comment(&mut self, open: u8, close: u8) {
        let start = self.pos;
        self.pos += 2;
        let mut depth = 1usize;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == open && self.peek(1) == b'*' {
                depth += 1;
                self.pos += 2;
            } else if b == b'*' && self.peek(1) == close {
                depth -= 1;
                self.pos += 2;
                if depth == 0 {
                    break;
                }
            } else {
                self.pos += 1;
            }
        }
        if depth > 0 {
            self.diags.push(Diagnostic::error(
                DiagCode::UnterminatedComment,
                Span::new(start, start + 2),
                "comment is not closed",
            ));
        }
        self.push(TokenKind::BlockComment, start);
    }

    fn pragma(&mut self) {
        let start = self.pos;
        self.pos += 1;
        let mut quote: Option<u8> = None;
        let mut closed = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match quote {
                Some(q) => {
                    if b == b'$' {
                        self.pos += 1;
                    } else if b == q {
                        quote = None;
                    } else if b == b'\n' {
                        // a quote never spans lines inside a pragma
                        quote = None;
                    }
                }
                None => {
                    if b == b'\'' || b == b'"' {
                        quote = Some(b);
                    } else if b == b'}' {
                        self.pos += 1;
                        closed = true;
                        break;
                    } else if b == b'{' {
                        // a new pragma starts: the previous one was not closed
                        break;
                    }
                }
            }
            self.pos += 1;
        }
        self.pos = self.pos.min(self.bytes.len());
        if !closed {
            // recover: end the pragma at the end of its first line
            let line_end = self.src[start..]
                .find('\n')
                .map(|i| start + i)
                .unwrap_or(self.bytes.len());
            if line_end < self.pos {
                self.pos = line_end;
            }
            self.diags.push(Diagnostic::error(
                DiagCode::UnterminatedPragma,
                Span::new(start, start + 1),
                "pragma is not closed with '}'",
            ));
        }
        self.push(TokenKind::Pragma, start);
    }

    /// String literal. CODESYS accepts literals spanning several lines; an unterminated
    /// literal is cut at the end of its first line so the rest of the text is still lexed.
    fn string(&mut self, q: u8, kind: TokenKind) {
        let start = self.pos;
        self.pos += 1;
        let mut closed = false;
        let mut first_nl = None;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'$' {
                self.pos += 2;
                continue;
            }
            if b == q {
                self.pos += 1;
                closed = true;
                break;
            }
            if b == b'\n' && first_nl.is_none() {
                first_nl = Some(self.pos);
            }
            self.pos += 1;
        }
        self.pos = self.pos.min(self.bytes.len());
        if !closed {
            if let Some(nl) = first_nl {
                self.pos = nl;
            }
            self.diags.push(Diagnostic::error(
                DiagCode::UnterminatedString,
                Span::new(start, self.pos),
                "string literal is not closed",
            ));
        }
        self.push(kind, start);
    }

    fn address(&mut self) {
        let start = self.pos;
        self.pos += 1;
        let loc = self.peek(0).to_ascii_uppercase();
        if matches!(loc, b'I' | b'Q' | b'M') {
            self.pos += 1;
            if matches!(
                self.peek(0).to_ascii_uppercase(),
                b'X' | b'B' | b'W' | b'D' | b'L'
            ) {
                self.pos += 1;
            }
            if self.peek(0) == b'*' {
                self.pos += 1;
            } else {
                while self.peek(0).is_ascii_digit()
                    || (self.peek(0) == b'.' && self.peek(1).is_ascii_digit())
                {
                    self.pos += 1;
                }
            }
            self.push(TokenKind::Address, start);
        } else {
            self.diags.push(Diagnostic::error(
                DiagCode::InvalidCharacter,
                Span::new(start, start + 1),
                "'%' must start a direct address such as %IX0.0",
            ));
            self.push(TokenKind::Unknown, start);
        }
    }

    fn digits(&mut self, radix_ok: fn(u8) -> bool) {
        while radix_ok(self.peek(0)) || self.peek(0) == b'_' {
            self.pos += 1;
        }
    }

    fn number(&mut self) {
        let start = self.pos;
        self.digits(|b| b.is_ascii_digit());
        // based literal 16#FF
        if self.peek(0) == b'#' {
            self.pos += 1;
            let s = self.pos;
            self.digits(|b| b.is_ascii_alphanumeric());
            if self.pos == s {
                self.diags.push(Diagnostic::error(
                    DiagCode::InvalidLiteral,
                    Span::new(start, self.pos),
                    "based literal without digits",
                ));
            }
            self.push(TokenKind::Int, start);
            return;
        }
        let mut real = false;
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            real = true;
            self.pos += 1;
            self.digits(|b| b.is_ascii_digit());
        }
        if matches!(self.peek(0), b'e' | b'E') {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.peek(0), b'+' | b'-') {
                self.pos += 1;
            }
            if self.peek(0).is_ascii_digit() {
                real = true;
                self.digits(|b| b.is_ascii_digit());
            } else {
                self.pos = save;
            }
        }
        self.push(
            if real {
                TokenKind::Real
            } else {
                TokenKind::Int
            },
            start,
        );
    }

    fn ident_or_typed(&mut self) {
        let start = self.pos;
        while self.pos < self.bytes.len() && is_ident_continue(self.bytes[self.pos]) {
            self.pos += 1;
        }
        // keep char boundaries intact for non-ASCII identifiers
        while !self.src.is_char_boundary(self.pos) {
            self.pos += 1;
        }
        if self.peek(0) == b'#' {
            let prefix = &self.src[start..self.pos];
            let datetime = is_datetime_prefix(prefix);
            self.pos += 1;
            let body = self.pos;
            if matches!(self.peek(0), b'+' | b'-') {
                self.pos += 1;
            }
            loop {
                let b = self.peek(0);
                let ok = b.is_ascii_alphanumeric()
                    || b == b'_'
                    || (b == b'.' && self.peek(1).is_ascii_digit())
                    || (b == b'#') // INT#16#FF
                    || (datetime && (b == b':' || (b == b'-' && self.peek(1).is_ascii_digit())))
                    || ((b == b'+' || b == b'-')
                        && matches!(self.bytes.get(self.pos.wrapping_sub(1)), Some(b'e' | b'E'))
                        && self.pos > body
                        && self.bytes[body].is_ascii_digit());
                if !ok {
                    break;
                }
                self.pos += 1;
            }
            if self.pos == body {
                self.diags.push(Diagnostic::error(
                    DiagCode::InvalidLiteral,
                    Span::new(start, self.pos),
                    "typed literal without a value",
                ));
            }
            self.push(TokenKind::Typed, start);
            return;
        }
        self.push(TokenKind::Ident, start);
    }

    fn punct(&mut self) {
        use TokenKind::*;
        let start = self.pos;
        let b = self.peek(0);
        let n = self.peek(1);
        let (kind, len) = match (b, n) {
            (b':', b'=') => (Assign, 2),
            (b'=', b'>') => (OutAssign, 2),
            (b'.', b'.') => (DotDot, 2),
            (b'<', b'=') => (Le, 2),
            (b'>', b'=') => (Ge, 2),
            (b'<', b'>') => (Ne, 2),
            (b'*', b'*') => (Power, 2),
            (b':', _) => (Colon, 1),
            (b';', _) => (Semi, 1),
            (b',', _) => (Comma, 1),
            (b'.', _) => (Dot, 1),
            (b'(', _) => (LParen, 1),
            (b')', _) => (RParen, 1),
            (b'[', _) => (LBracket, 1),
            (b']', _) => (RBracket, 1),
            (b'^', _) => (Caret, 1),
            (b'+', _) => (Plus, 1),
            (b'-', _) => (Minus, 1),
            (b'*', _) => (Star, 1),
            (b'/', _) => (Slash, 1),
            (b'=', _) => (Eq, 1),
            (b'<', _) => (Lt, 1),
            (b'>', _) => (Gt, 1),
            (b'&', _) => (Amp, 1),
            _ => (Unknown, 0),
        };
        if kind == Unknown {
            let ch_len = self.src[start..].chars().next().map_or(1, |c| c.len_utf8());
            self.pos += ch_len;
            self.diags.push(Diagnostic::error(
                DiagCode::InvalidCharacter,
                Span::new(start, self.pos),
                format!("unexpected character '{}'", &self.src[start..self.pos]),
            ));
            self.push(Unknown, start);
        } else {
            self.pos += len;
            self.push(kind, start);
        }
    }
}

/// Decodes the body of an ST string literal token (including its quotes) into its value.
///
/// Handles `$$ $' $" $L $N $P $R $T $hh` (and `$hhhh` for wide strings).
pub fn unescape_string(tok_text: &str) -> String {
    let wide = tok_text.starts_with('"');
    let quote = if wide { '"' } else { '\'' };
    let inner = tok_text.get(1..).unwrap_or("");
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == quote {
            break; // closing quote
        }
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('$') => out.push('$'),
            Some('\'') => out.push('\''),
            Some('"') => out.push('"'),
            Some('L' | 'l' | 'N' | 'n') => out.push('\n'),
            Some('P' | 'p') => out.push('\x0c'),
            Some('R' | 'r') => out.push('\r'),
            Some('T' | 't') => out.push('\t'),
            Some(h) if h.is_ascii_hexdigit() => {
                let mut hex = String::from(h);
                let digits = if wide { 4 } else { 2 };
                while hex.len() < digits {
                    match chars.peek() {
                        Some(n) if n.is_ascii_hexdigit() => {
                            hex.push(*n);
                            chars.next();
                        }
                        _ => break,
                    }
                }
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => {
                out.push('$');
                out.push(other);
            }
            None => out.push('$'),
        }
    }
    out
}

/// Parses an integer literal token text (`123`, `1_000`, `16#FF`, `2#1010`) into a value.
pub fn parse_int_literal(text: &str) -> Option<i128> {
    let clean: String = text.chars().filter(|c| *c != '_').collect();
    if let Some((base, digits)) = clean.split_once('#') {
        let radix: u32 = base.parse().ok()?;
        if !(2..=36).contains(&radix) {
            return None;
        }
        i128::from_str_radix(digits, radix).ok()
    } else {
        clean.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src).tokens.iter().map(|t| t.kind).collect()
    }

    #[test]
    fn nested_comments() {
        let src = "(* a (* nested *) still *) x /* c /* d */ e */ y";
        let l = lex(src);
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        let k: Vec<_> = l.tokens.iter().map(|t| t.kind).collect();
        assert_eq!(
            k,
            vec![
                TokenKind::BlockComment,
                TokenKind::Ident,
                TokenKind::BlockComment,
                TokenKind::Ident,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn unterminated_comment_reports() {
        let l = lex("x (* never closed");
        assert_eq!(l.diagnostics[0].code, DiagCode::UnterminatedComment);
        assert_eq!(l.tokens.last().unwrap().kind, TokenKind::Eof);
    }

    #[test]
    fn typed_literals() {
        let src = "T#1h2m3s4ms INT#-5 16#FF_FF 2#1010 DT#2024-01-02-12:30:00 TOD#12:00:00.5 REAL#1.5E-3 E_Mode#Run LTIME#5ns";
        let l = lex(src);
        let toks: Vec<_> = l
            .tokens
            .iter()
            .filter(|t| t.kind != TokenKind::Eof)
            .map(|t| (t.kind, t.text(src)))
            .collect();
        assert_eq!(
            toks,
            vec![
                (TokenKind::Typed, "T#1h2m3s4ms"),
                (TokenKind::Typed, "INT#-5"),
                (TokenKind::Int, "16#FF_FF"),
                (TokenKind::Int, "2#1010"),
                (TokenKind::Typed, "DT#2024-01-02-12:30:00"),
                (TokenKind::Typed, "TOD#12:00:00.5"),
                (TokenKind::Typed, "REAL#1.5E-3"),
                (TokenKind::Typed, "E_Mode#Run"),
                (TokenKind::Typed, "LTIME#5ns"),
            ]
        );
    }

    #[test]
    fn time_minus_time_is_two_literals() {
        assert_eq!(
            kinds("T#5s-T#2s"),
            vec![
                TokenKind::Typed,
                TokenKind::Minus,
                TokenKind::Typed,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn ranges_and_reals() {
        assert_eq!(
            kinds("0..10 1.5 1E3 a.3"),
            vec![
                TokenKind::Int,
                TokenKind::DotDot,
                TokenKind::Int,
                TokenKind::Real,
                TokenKind::Real,
                TokenKind::Ident,
                TokenKind::Dot,
                TokenKind::Int,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn strings_and_escapes() {
        let src = r#"'it$'s $$5 $N' "wide$"" 'open"#;
        let l = lex(src);
        assert_eq!(l.tokens[0].kind, TokenKind::String);
        assert_eq!(unescape_string(l.tokens[0].text(src)), "it's $5 \n");
        assert_eq!(l.tokens[1].kind, TokenKind::WString);
        assert_eq!(unescape_string(l.tokens[1].text(src)), "wide\"");
        assert_eq!(l.diagnostics.len(), 1);
        assert_eq!(l.diagnostics[0].code, DiagCode::UnterminatedString);
    }

    #[test]
    fn pragmas_and_addresses() {
        let src = "{attribute 'x' := '}'} a AT %IX1.2 : BOOL; b AT %QW3 : WORD; c AT %I* : BOOL;";
        let l = lex(src);
        assert!(l.diagnostics.is_empty(), "{:?}", l.diagnostics);
        assert_eq!(l.tokens[0].kind, TokenKind::Pragma);
        assert_eq!(l.tokens[0].text(src), "{attribute 'x' := '}'}");
        let addrs: Vec<_> = l
            .tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Address)
            .map(|t| t.text(src))
            .collect();
        assert_eq!(addrs, vec!["%IX1.2", "%QW3", "%I*"]);
    }

    #[test]
    fn unicode_identifier_and_garbage() {
        let src = "Größe ? @";
        let l = lex(src);
        assert_eq!(l.tokens[0].text(src), "Größe");
        assert_eq!(l.diagnostics.len(), 2);
    }

    #[test]
    fn int_literal_values() {
        assert_eq!(parse_int_literal("16#FF"), Some(255));
        assert_eq!(parse_int_literal("1_000"), Some(1000));
        assert_eq!(parse_int_literal("2#1010"), Some(10));
        assert_eq!(parse_int_literal("99#1"), None);
    }
}
