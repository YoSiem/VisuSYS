//! XML escaping and unescaping.

use std::borrow::Cow;

/// Appends `s` escaped for element content (`&`, `<`, `>`).
pub(crate) fn escape_text(s: &str, out: &mut String) {
    let mut last = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

/// Appends `s` escaped for a double-quoted attribute value.
pub(crate) fn escape_attr(s: &str, out: &mut String) {
    let mut last = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\r' => "&#xD;",
            '\n' => "&#xA;",
            '\t' => "&#x9;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

/// Returns `true` if [`escape_text`] of the unescaped value reproduces `raw`
/// (fast path without allocation for the common case).
pub(crate) fn text_is_canonical(raw: &str, value: &str) -> bool {
    if !raw.contains(['&', '>', '<']) {
        return raw == value;
    }
    let mut s = String::with_capacity(raw.len());
    escape_text(value, &mut s);
    s == raw
}

/// Decodes element content: entity and character references, CDATA
/// sections; comments and processing instructions are dropped.
/// On error returns the byte offset (relative to `raw`) and a message.
pub(crate) fn decode_text(raw: &str) -> Result<Cow<'_, str>, (usize, &'static str)> {
    if !raw.contains(['&', '<']) {
        return Ok(Cow::Borrowed(raw));
    }
    let mut out = String::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        match b[i] {
            b'&' => {
                out.push_str(&raw[last..i]);
                let (c, n) = decode_entity(&raw[i..]).ok_or((i, "invalid entity reference"))?;
                out.push(c);
                i += n;
                last = i;
            }
            b'<' => {
                out.push_str(&raw[last..i]);
                let rest = &raw[i..];
                if let Some(r) = rest.strip_prefix("<![CDATA[") {
                    let end = r.find("]]>").ok_or((i, "unterminated CDATA section"))?;
                    out.push_str(&r[..end]);
                    i += 9 + end + 3;
                } else if let Some(r) = rest.strip_prefix("<!--") {
                    let end = r.find("-->").ok_or((i, "unterminated comment"))?;
                    i += 4 + end + 3;
                } else if let Some(r) = rest.strip_prefix("<?") {
                    let end = r
                        .find("?>")
                        .ok_or((i, "unterminated processing instruction"))?;
                    i += 2 + end + 2;
                } else {
                    return Err((i, "unexpected '<' in text"));
                }
                last = i;
            }
            _ => i += 1,
        }
    }
    out.push_str(&raw[last..]);
    Ok(Cow::Owned(out))
}

/// Decodes an attribute value (entity/character references only).
pub(crate) fn decode_attr(raw: &str) -> Result<Cow<'_, str>, (usize, &'static str)> {
    if !raw.contains('&') {
        if raw.contains('<') {
            return Err((raw.find('<').unwrap_or(0), "'<' in attribute value"));
        }
        return Ok(Cow::Borrowed(raw));
    }
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let b = raw.as_bytes();
    let mut last = 0;
    while i < b.len() {
        if b[i] == b'&' {
            out.push_str(&raw[last..i]);
            let (c, n) = decode_entity(&raw[i..]).ok_or((i, "invalid entity reference"))?;
            out.push(c);
            i += n;
            last = i;
        } else if b[i] == b'<' {
            return Err((i, "'<' in attribute value"));
        } else {
            i += 1;
        }
    }
    out.push_str(&raw[last..]);
    Ok(Cow::Owned(out))
}

/// Decodes one reference at the start of `s` (`&amp;`, `&#10;`, `&#xA;` …).
/// Returns the character and the consumed byte length.
fn decode_entity(s: &str) -> Option<(char, usize)> {
    let end = s.as_bytes().iter().take(12).position(|&c| c == b';')?;
    let name = &s[1..end];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let num = name.strip_prefix('#')?;
            let v = if let Some(h) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(h, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            char::from_u32(v)?
        }
    };
    Some((c, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut s = String::new();
        escape_text("a<b>&c\"'", &mut s);
        assert_eq!(s, "a&lt;b&gt;&amp;c\"'");
        assert_eq!(decode_text(&s).unwrap(), "a<b>&c\"'");
        assert!(text_is_canonical(&s, "a<b>&c\"'"));
        assert!(!text_is_canonical("a>b", "a>b"));
    }

    #[test]
    fn references() {
        assert_eq!(decode_text("&#10;&#xD;&apos;").unwrap(), "\n\r'");
        assert_eq!(
            decode_text("x<![CDATA[<a>]]>y<!-- c -->z").unwrap(),
            "x<a>yz"
        );
        assert!(decode_text("&bogus;").is_err());
        assert!(decode_text("&#xFFFFFFFF;").is_err());
        assert!(decode_text("a <b").is_err());
        assert_eq!(decode_attr("&quot;x&quot;").unwrap(), "\"x\"");
        assert!(decode_attr("a<b").is_err());
    }
}
