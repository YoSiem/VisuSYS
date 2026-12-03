//! Text patching of CODESYS toolbar files (`UserOptions-*\*.opt.tbar`).
//!
//! These are IArchivable XML files (UTF-16 LE with BOM and CRLF on the
//! installations seen so far). They are edited as text so that everything we
//! do not touch stays byte-identical: encoding, BOM, line endings, indent.
//! A button is one item in the `Items` list of the toolbar named `Standard`:
//!
//! ```xml
//! <Single Type="{d7c09fff-b12f-47d8-bd4f-3d60b8672b7f}" Method="IArchivable">
//!   <Single Name="CommandGuid" Type="System.Guid">…command guid…</Single>
//!   <Single Name="InfoCache" Type="string">…base64…</Single>
//! </Single>
//! ```
//!
//! Approach and constants re-implemented from cds-text-sync's
//! `ToolbarFile.cs` (MIT, © 2026 Arthur).

/// Serializer type of a toolbar.
pub const TOOLBAR_TYPE: &str = "{66f789cf-103c-4468-9061-8f9f2c328b4f}";
/// Serializer type of a command item on a toolbar.
pub const ITEM_TYPE: &str = "{d7c09fff-b12f-47d8-bd4f-3d60b8672b7f}";
const STANDARD_NAME: &str = "<Single Name=\"Name\" Type=\"string\">Standard</Single>";

/// Why a toolbar file cannot be patched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolbarError {
    #[error("unsupported text encoding (not UTF-16/UTF-8, or not byte-exact on re-encoding)")]
    Encoding,
    #[error("no Standard toolbar")]
    NoStandardToolbar,
    #[error("no item list on the Standard toolbar")]
    NoItemList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Enc {
    Utf16Le,
    Utf16Be,
    Utf8,
}

/// A decoded toolbar file that re-encodes to the same bytes.
#[derive(Debug, Clone)]
struct Doc {
    enc: Enc,
    bom: Vec<u8>,
    text: String,
}

impl Doc {
    fn decode(bytes: &[u8]) -> Result<Self, ToolbarError> {
        let (enc, bom_len) = match bytes {
            [0xFF, 0xFE, ..] => (Enc::Utf16Le, 2),
            [0xFE, 0xFF, ..] => (Enc::Utf16Be, 2),
            [0xEF, 0xBB, 0xBF, ..] => (Enc::Utf8, 3),
            _ => (Enc::Utf8, 0),
        };
        let body = &bytes[bom_len..];
        let text = match enc {
            Enc::Utf8 => String::from_utf8(body.to_vec()).map_err(|_| ToolbarError::Encoding)?,
            Enc::Utf16Le | Enc::Utf16Be => {
                if !body.len().is_multiple_of(2) {
                    return Err(ToolbarError::Encoding);
                }
                let units: Vec<u16> = body
                    .chunks_exact(2)
                    .map(|c| match enc {
                        Enc::Utf16Le => u16::from_le_bytes([c[0], c[1]]),
                        _ => u16::from_be_bytes([c[0], c[1]]),
                    })
                    .collect();
                String::from_utf16(&units).map_err(|_| ToolbarError::Encoding)?
            }
        };
        let doc = Self {
            enc,
            bom: bytes[..bom_len].to_vec(),
            text,
        };
        if doc.encode() != bytes {
            return Err(ToolbarError::Encoding);
        }
        Ok(doc)
    }

    fn encode_text(&self, text: &str) -> Vec<u8> {
        let mut out = self.bom.clone();
        match self.enc {
            Enc::Utf8 => out.extend_from_slice(text.as_bytes()),
            Enc::Utf16Le => text
                .encode_utf16()
                .for_each(|u| out.extend_from_slice(&u.to_le_bytes())),
            Enc::Utf16Be => text
                .encode_utf16()
                .for_each(|u| out.extend_from_slice(&u.to_be_bytes())),
        }
        out
    }

    fn encode(&self) -> Vec<u8> {
        self.encode_text(&self.text)
    }
}

fn guid_line(guid: &str) -> String {
    format!(
        "<Single Name=\"CommandGuid\" Type=\"System.Guid\">{}</Single>",
        guid.trim_matches(['{', '}']).to_ascii_lowercase()
    )
}

/// [`guid_line`] lower-cased, for searching in lower-cased text (ASCII
/// lower-casing keeps byte offsets).
fn needle(guid: &str) -> String {
    guid_line(guid).to_ascii_lowercase()
}

/// Byte offsets (start, end) of the `<Single …>` element opened at `start`,
/// counting nested `<Single>` open/close tags, ignoring self-closing ones.
fn block_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = start;
    while let Some(rel) = text[i..].find("<") {
        let at = i + rel;
        let rest = &text[at..];
        let close = rest.find('>')? + at + 1;
        let tag = &text[at..close];
        let is_single_open = tag.starts_with("<Single") && tag[7..].starts_with([' ', '>', '/']);
        let is_single_close = tag.starts_with("</Single");
        if is_single_open && !tag.ends_with("/>") {
            depth += 1;
        } else if is_single_close {
            depth -= 1;
            if depth == 0 {
                return Some(close);
            }
        }
        i = close;
    }
    None
}

fn line_start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map(|p| p + 1).unwrap_or(0)
}

/// End of the line containing `pos`, including its line break.
fn line_end_incl(text: &str, pos: usize) -> usize {
    text[pos..]
        .find('\n')
        .map(|p| pos + p + 1)
        .unwrap_or(text.len())
}

/// Whether a button for `guid` is anywhere in the file.
pub fn contains_button(bytes: &[u8], guid: &str) -> Result<bool, ToolbarError> {
    let doc = Doc::decode(bytes)?;
    Ok(doc.text.to_ascii_lowercase().contains(&needle(guid)))
}

/// The file with a button for `guid` appended to the Standard toolbar, or
/// `Ok(None)` when a button for `guid` is already there (idempotent).
pub fn with_button(
    bytes: &[u8],
    guid: &str,
    name: &str,
    description: &str,
) -> Result<Option<Vec<u8>>, ToolbarError> {
    let doc = Doc::decode(bytes)?;
    let text = &doc.text;
    if text.to_ascii_lowercase().contains(&needle(guid)) {
        return Ok(None);
    }
    let name_pos = text
        .find(STANDARD_NAME)
        .ok_or(ToolbarError::NoStandardToolbar)?;
    let start = text[..name_pos]
        .rfind("<Single Type=")
        .ok_or(ToolbarError::NoStandardToolbar)?;
    let end = block_end(text, start).ok_or(ToolbarError::NoStandardToolbar)?;
    let block = &text[start..end];
    if !block.contains(TOOLBAR_TYPE) {
        return Err(ToolbarError::NoStandardToolbar);
    }
    let items = block
        .find("<List Name=\"Items\"")
        .ok_or(ToolbarError::NoItemList)?;
    let close = block[items..]
        .find("</List>")
        .ok_or(ToolbarError::NoItemList)?
        + items
        + start;
    let ls = line_start(text, close);
    let close_indent: String = text[ls..close]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    if close_indent.len() != close - ls {
        // `</List>` shares its line with other content: unknown layout.
        return Err(ToolbarError::NoItemList);
    }
    let step = if close_indent.contains('\t') {
        "\t"
    } else {
        "  "
    };
    let indent = format!("{close_indent}{step}");
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let entry = format!(
        "{indent}<Single Type=\"{ITEM_TYPE}\" Method=\"IArchivable\">{nl}\
         {indent}{step}{}{nl}\
         {indent}{step}<Single Name=\"InfoCache\" Type=\"string\">{}</Single>{nl}\
         {indent}</Single>{nl}",
        guid_line(guid),
        info_cache(name, description)
    );
    let mut patched = String::with_capacity(text.len() + entry.len());
    patched.push_str(&text[..ls]);
    patched.push_str(&entry);
    patched.push_str(&text[ls..]);
    Ok(Some(doc.encode_text(&patched)))
}

/// The file without any button for `guid` (whole item lines removed), or
/// `Ok(None)` when there is none.
pub fn without_button(bytes: &[u8], guid: &str) -> Result<Option<Vec<u8>>, ToolbarError> {
    let doc = Doc::decode(bytes)?;
    let needle = needle(guid);
    let mut text = doc.text.clone();
    let mut removed = false;
    loop {
        let lower = text.to_ascii_lowercase();
        let Some(at) = lower.find(&needle) else { break };
        let opener = format!("<Single Type=\"{ITEM_TYPE}\"");
        let Some(start) = text[..at].rfind(&opener) else {
            break;
        };
        let Some(end) = block_end(&text, start) else {
            break;
        };
        if end < at {
            break; // the guid is not inside that item: unknown layout, stop
        }
        let ls = line_start(&text, start);
        let only_ws_before = text[ls..start].chars().all(|c| c == ' ' || c == '\t');
        let from = if only_ws_before { ls } else { start };
        let to = if only_ws_before {
            line_end_incl(&text, end)
        } else {
            end
        };
        text.replace_range(from..to, "");
        removed = true;
    }
    Ok(removed.then(|| doc.encode_text(&text)))
}

/// What CODESYS caches for a command button: header `01 00 00 00 1d 3e b7
/// 8e`, the name and the tooltip as .NET `BinaryWriter` strings (7-bit
/// length prefix + UTF-8), four zero bytes; base64. CODESYS regenerates the
/// cache itself, the GUID is what matters.
pub fn info_cache(name: &str, description: &str) -> String {
    let mut b = vec![0x01, 0x00, 0x00, 0x00, 0x1d, 0x3e, 0xb7, 0x8e];
    for s in [name, description] {
        let mut n = s.len();
        loop {
            let byte = (n & 0x7F) as u8;
            n >>= 7;
            if n == 0 {
                b.push(byte);
                break;
            }
            b.push(byte | 0x80);
        }
        b.extend_from_slice(s.as_bytes());
    }
    b.extend_from_slice(&[0, 0, 0, 0]);
    base64(&b)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn info_cache_layout() {
        // header + 0x01 'A' + 0x00 + 4 zero bytes
        assert_eq!(
            info_cache("A", ""),
            base64(&[1, 0, 0, 0, 0x1d, 0x3e, 0xb7, 0x8e, 1, b'A', 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn block_end_counts_nesting() {
        let t = "<Single Type=\"x\"><Single Name=\"a\" /><Single>b</Single></Single>tail";
        assert_eq!(&t[block_end(t, 0).unwrap()..], "tail");
    }
}
