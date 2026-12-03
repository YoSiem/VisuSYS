//! Minimal streaming XML scanner for CODESYS CompactXml files.
//!
//! Only what the CTS loader needs: element starts with their `Name` and `Type`
//! attributes, element ends and decoded text. Tolerant: malformed markup ends the
//! scan with an error but everything reported until then stays valid.

use std::borrow::Cow;
use std::ops::ControlFlow;

/// One scanner event.
#[derive(Debug, Clone, PartialEq)]
pub enum XmlEvent<'a> {
    /// `<tag Name=".." Type="..">` (also emitted for empty elements, followed by `End`).
    Start {
        /// Tag name.
        tag: &'a str,
        /// `Name` attribute (decoded).
        name: Option<Cow<'a, str>>,
        /// `Type` attribute (decoded).
        ty: Option<Cow<'a, str>>,
    },
    /// End of the current element.
    End,
    /// Text content (entities decoded, CRLF normalised to LF).
    Text(Cow<'a, str>),
}

/// Scan error with byte offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset.
    pub offset: usize,
    /// Message.
    pub message: String,
}

/// Decodes XML entities and normalises line ends.
pub fn decode_text(raw: &str) -> Cow<'_, str> {
    if !raw.contains('&') && !raw.contains('\r') {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find(['&', '\r']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(after_cr) = tail.strip_prefix('\r') {
            out.push('\n');
            rest = after_cr.strip_prefix('\n').unwrap_or(after_cr);
            continue;
        }
        match tail.find(';') {
            Some(end) if end <= 12 => {
                let ent = &tail[1..end];
                let ch = match ent {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if ent.starts_with('#') => {
                        ent[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                match ch {
                    Some('\r') => {
                        // &#13; followed by a newline: normalise CRLF
                        let after = &tail[end + 1..];
                        if !after.starts_with('\n') && !after.starts_with("&#10;") {
                            out.push('\n');
                        }
                        rest = after;
                    }
                    Some(c) => {
                        out.push(c);
                        rest = &tail[end + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &tail[1..];
                    }
                }
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn attr<'a>(attrs: &'a str, key: &str) -> Option<Cow<'a, str>> {
    let mut s = attrs;
    loop {
        let i = s.find(key)?;
        let before_ok = i == 0 || s.as_bytes()[i - 1].is_ascii_whitespace();
        let after = s[i + key.len()..].trim_start();
        if before_ok && let Some(v) = after.strip_prefix('=') {
            let v = v.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(decode_text(&v[1..1 + end]));
            }
            return None;
        }
        s = &s[i + key.len()..];
    }
}

/// Scans `xml`, calling `f` for every event. `f` may stop the scan with `ControlFlow::Break`.
pub fn scan<'a>(
    xml: &'a str,
    mut f: impl FnMut(XmlEvent<'a>) -> ControlFlow<()>,
) -> Result<(), XmlError> {
    let b = xml.as_bytes();
    let mut pos = 0;
    let err = |offset: usize, m: &str| XmlError {
        offset,
        message: m.to_string(),
    };
    while pos < b.len() {
        let lt = match xml[pos..].find('<') {
            Some(i) => pos + i,
            None => {
                let t = &xml[pos..];
                if !t.trim().is_empty() && f(XmlEvent::Text(decode_text(t))).is_break() {
                    return Ok(());
                }
                return Ok(());
            }
        };
        if lt > pos {
            // whitespace-only text between elements is irrelevant (blank leaf text is
            // reported by the leaf handling below)
            let t = &xml[pos..lt];
            if !t.trim().is_empty() && f(XmlEvent::Text(decode_text(t))).is_break() {
                return Ok(());
            }
        }
        let rest = &xml[lt..];
        if rest.starts_with("<!--") {
            pos = match rest.find("-->") {
                Some(i) => lt + i + 3,
                None => return Err(err(lt, "unterminated comment")),
            };
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = rest
                .find("]]>")
                .ok_or_else(|| err(lt, "unterminated CDATA"))?;
            if f(XmlEvent::Text(Cow::Borrowed(&rest[9..end]))).is_break() {
                return Ok(());
            }
            pos = lt + end + 3;
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            pos = match rest.find('>') {
                Some(i) => lt + i + 1,
                None => return Err(err(lt, "unterminated declaration")),
            };
            continue;
        }
        // find the end of the tag honouring quotes
        let mut i = lt + 1;
        let mut quote = 0u8;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            i += 1;
        }
        if i >= b.len() {
            return Err(err(lt, "unterminated tag"));
        }
        let inner = &xml[lt + 1..i];
        pos = i + 1;
        if let Some(_end_tag) = inner.strip_prefix('/') {
            if f(XmlEvent::End).is_break() {
                return Ok(());
            }
            continue;
        }
        let (inner, empty) = match inner.strip_suffix('/') {
            Some(x) => (x, true),
            None => (inner, false),
        };
        let name_end = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let tag = &inner[..name_end];
        let attrs = &inner[name_end..];
        let ev = XmlEvent::Start {
            tag,
            name: attr(attrs, "Name"),
            ty: attr(attrs, "Type"),
        };
        if f(ev).is_break() {
            return Ok(());
        }
        if empty {
            if f(XmlEvent::End).is_break() {
                return Ok(());
            }
            continue;
        }
        // leaf text: report it even if it is whitespace only (declarations may be blank lines)
        if let Some(next_lt) = xml[pos..].find('<') {
            let t = &xml[pos..pos + next_lt];
            if xml[pos + next_lt..].starts_with("</") && !t.is_empty() && t.trim().is_empty() {
                if f(XmlEvent::Text(decode_text(t))).is_break() {
                    return Ok(());
                }
                pos += next_lt;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_compact_xml() {
        let x = r#"<?xml version='1.0' encoding='utf-8'?>
<Single Type="{x}" Method="IArchivable">
  <Single Name="Name" Type="string">A &amp; B</Single>
  <Null Name="Nothing" />
  <Single Name="Text" Type="string">VAR&#13;
 a : INT; (* &lt;x&gt; *)
END_VAR</Single>
  <!-- c -->
</Single>"#;
        let mut ev = Vec::new();
        scan(x, |e| {
            ev.push(format!("{e:?}"));
            ControlFlow::Continue(())
        })
        .unwrap();
        let all = ev.join("\n");
        assert!(all.contains("A & B"), "{all}");
        assert!(all.contains("VAR\\n a : INT; (* <x> *)\\nEND_VAR"), "{all}");
        assert_eq!(ev.iter().filter(|e| e.starts_with("Start")).count(), 4);
        assert_eq!(ev.iter().filter(|e| *e == "End").count(), 4);
    }

    #[test]
    fn broken_xml_errors_without_panic() {
        assert!(scan("<a Name=\"x", |_| ControlFlow::Continue(())).is_err());
        assert!(scan("<a><!-- x", |_| ControlFlow::Continue(())).is_err());
        assert!(scan("plain", |_| ControlFlow::Continue(())).is_ok());
    }
}
