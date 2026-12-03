//! Conversion between the XML form and the binary form of a tree.
//!
//! The two serializations carry the same object model but type scalars
//! differently:
//!
//! | | XML form | binary form |
//! |---|---|---|
//! | string type name | `string` | `System.String` |
//! | primitives (`bool`, `int`, `long`, `double`, …) | text (`True`, `-5`) | typed [`Value`] (raw bytes) |
//! | strings, GUIDs, enum members | text | text (string-table reference) |
//! | `byte` arrays | base64 text | raw bytes |
//!
//! All other type names (class ids, `System.Guid`, collection types) are
//! identical. Converting a tree to the other form and back yields an equal
//! tree for everything CODESYS writes. Layout hints are dropped.
//!
//! ```
//! use visusys_archive::{convert, Node, Value};
//! let xml = Node::object(None, "{x}", vec![Node::string(Some("S"), "a"), Node::bool(Some("B"), true)]);
//! let bin = convert::to_binary_form(&xml)?;
//! assert_eq!(bin.field("S").unwrap().type_name(), Some("System.String"));
//! assert_eq!(bin.field("B").unwrap().value(), Some(&Value::Bool(true)));
//! assert_eq!(convert::to_xml_form(&bin)?, xml);
//! # Ok::<(), visusys_archive::convert::ConvertError>(())
//! ```

use crate::node::{
    Array, ArrayContent, Dictionary, Entry, Layout, List, Node, Null, Object, Scalar,
};
use crate::value::{PrimType, Value, ValueError};

/// Conversion errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConvertError {
    /// A scalar's text does not parse as its primitive type.
    #[error(transparent)]
    Value(#[from] ValueError),
    /// A construct that exists in only one of the two forms.
    #[error("{0} cannot be converted")]
    Unsupported(String),
}

/// The type name used in XML for a binary type name.
pub fn xml_type_name(ty: &str) -> &str {
    if ty == "System.String" { "string" } else { ty }
}

/// The type name used in binary archives for an XML type name.
pub fn binary_type_name(ty: &str) -> &str {
    if ty == "string" { "System.String" } else { ty }
}

/// Converts an XML-form tree (as read by [`crate::xml`]) to the binary form.
pub fn to_binary_form(node: &Node) -> Result<Node, ConvertError> {
    Ok(match node {
        Node::Scalar(s) => {
            let ty = binary_type_name(&s.ty).to_string();
            let value = match (&s.value, PrimType::from_type_name(&s.ty)) {
                (Value::Text(t), Some(p)) if p.is_dotnet_primitive() => p.parse_text(t)?,
                (v, _) => v.clone(),
            };
            Node::Scalar(Scalar {
                name: s.name.clone(),
                ty,
                value,
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
        Node::Null(n) => Node::Null(Null {
            name: n.name.clone(),
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Node::Object(o) => Node::Object(Object {
            name: o.name.clone(),
            ty: o.ty.clone(),
            method: o.method.clone(),
            fields: o
                .fields
                .iter()
                .map(to_binary_form)
                .collect::<Result<_, _>>()?,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Node::List(l) => {
            if l.ty.is_none() || l.kind != crate::ListKind::List {
                return Err(ConvertError::Unsupported(format!("List2 {:?}", l.name)));
            }
            Node::List(List {
                kind: l.kind,
                name: l.name.clone(),
                ty: l.ty.as_deref().map(|t| binary_type_name(t).to_string()),
                items: l
                    .items
                    .iter()
                    .map(to_binary_form)
                    .collect::<Result<_, _>>()?,
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
        Node::Array(a) => {
            let items = match &a.content {
                ArrayContent::Items(v) => v.iter().map(to_binary_form).collect::<Result<_, _>>()?,
                ArrayContent::Base64(t) => {
                    if a.ty != "byte" {
                        return Err(ConvertError::Unsupported(format!(
                            "base64 array of type {}",
                            a.ty
                        )));
                    }
                    base64_decode(t)
                        .ok_or_else(|| ConvertError::Unsupported("invalid base64".into()))?
                        .into_iter()
                        .map(|b| Node::Scalar(Scalar::new(None, "byte", Value::U8(b))))
                        .collect()
                }
            };
            Node::Array(Array {
                name: a.name.clone(),
                ty: binary_type_name(&a.ty).to_string(),
                content: ArrayContent::Items(items),
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
        Node::Dictionary(d) => {
            if d.ty.is_none() || d.kind != crate::DictKind::Dictionary {
                return Err(ConvertError::Unsupported(format!(
                    "Dictionary2 {:?}",
                    d.name
                )));
            }
            Node::Dictionary(Dictionary {
                kind: d.kind,
                name: d.name.clone(),
                ty: d.ty.clone(),
                entries: d
                    .entries
                    .iter()
                    .map(|e| {
                        Ok(Entry::new(
                            to_binary_form(&e.key)?,
                            to_binary_form(&e.value)?,
                        ))
                    })
                    .collect::<Result<_, ConvertError>>()?,
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
        Node::Element(e) => {
            return Err(ConvertError::Unsupported(format!(
                "XML element <{}>",
                e.tag
            )));
        }
    })
}

/// Converts a binary-form tree (as read by [`crate::binary`]) to the XML form.
pub fn to_xml_form(node: &Node) -> Result<Node, ConvertError> {
    Ok(match node {
        Node::Scalar(s) => {
            let value = match &s.value {
                Value::Text(t) => Value::Text(t.clone()),
                Value::NullRef => {
                    return Err(ConvertError::Unsupported("null string reference".into()));
                }
                Value::DateTime(_) => {
                    return Err(ConvertError::Unsupported("raw System.DateTime".into()));
                }
                v => Value::Text(v.to_text().into_owned()),
            };
            Node::Scalar(Scalar {
                name: s.name.clone(),
                ty: xml_type_name(&s.ty).to_string(),
                value,
                extra_attrs: s.extra_attrs.clone(),
                layout: Layout::default(),
            })
        }
        Node::Null(n) => Node::Null(Null {
            name: n.name.clone(),
            extra_attrs: n.extra_attrs.clone(),
            layout: Layout::default(),
        }),
        Node::Object(o) => Node::Object(Object {
            name: o.name.clone(),
            ty: o.ty.clone(),
            method: o.method.clone(),
            fields: o.fields.iter().map(to_xml_form).collect::<Result<_, _>>()?,
            extra_attrs: o.extra_attrs.clone(),
            layout: Layout::default(),
        }),
        Node::List(l) => Node::List(List {
            kind: l.kind,
            name: l.name.clone(),
            ty: l.ty.as_deref().map(|t| xml_type_name(t).to_string()),
            items: l.items.iter().map(to_xml_form).collect::<Result<_, _>>()?,
            extra_attrs: l.extra_attrs.clone(),
            layout: Layout::default(),
        }),
        Node::Array(a) => {
            let content = match &a.content {
                ArrayContent::Items(items) if a.ty == "byte" && !items.is_empty() => {
                    let bytes = items
                        .iter()
                        .map(|n| n.as_u8())
                        .collect::<Option<Vec<u8>>>()
                        .ok_or_else(|| {
                            ConvertError::Unsupported("non-byte item in byte array".into())
                        })?;
                    ArrayContent::Base64(base64_encode(&bytes))
                }
                ArrayContent::Items(items) => {
                    ArrayContent::Items(items.iter().map(to_xml_form).collect::<Result<_, _>>()?)
                }
                ArrayContent::Base64(t) => ArrayContent::Base64(t.clone()),
            };
            Node::Array(Array {
                name: a.name.clone(),
                ty: xml_type_name(&a.ty).to_string(),
                content,
                extra_attrs: a.extra_attrs.clone(),
                layout: Layout::default(),
            })
        }
        Node::Dictionary(d) => Node::Dictionary(Dictionary {
            kind: d.kind,
            name: d.name.clone(),
            ty: d.ty.clone(),
            entries: d
                .entries
                .iter()
                .map(|e| Ok(Entry::new(to_xml_form(&e.key)?, to_xml_form(&e.value)?)))
                .collect::<Result<_, ConvertError>>()?,
            extra_attrs: d.extra_attrs.clone(),
            layout: Layout::default(),
        }),
        Node::Element(e) => {
            let mut e = e.clone();
            e.layout = Layout::default();
            Node::Element(e)
        }
    })
}

/// Line-break convention for multi-line text values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineBreaks {
    /// `\n` only.
    Lf,
    /// `\r\n` only.
    Crlf,
}

/// Rewrites the line breaks of every scalar text value in the subtree.
///
/// CODESYS keeps line breaks inside strings exactly as their source had
/// them (both `\r\n` and `\n` occur, e.g. in IEC comments copied into
/// type-node attributes), and `.export` files and clipboard payloads
/// preserve them. cts `project-view` files do not: every `\r\n` inside a
/// string arrives as `\n`. Normalize both sides with [`LineBreaks::Lf`] to
/// compare content of a project-view file with clipboard or `.export`
/// content.
///
/// ```
/// use visusys_archive::{convert::{normalize_line_breaks, LineBreaks}, Node};
/// let mut n = Node::string(None, "a\nb\r\nc");
/// normalize_line_breaks(&mut n, LineBreaks::Crlf);
/// assert_eq!(n.as_str(), Some("a\r\nb\r\nc"));
/// ```
pub fn normalize_line_breaks(node: &mut Node, lb: LineBreaks) {
    fn fix(s: &mut String, lb: LineBreaks) {
        if !s.contains('\n') {
            return;
        }
        let lf = s.replace("\r\n", "\n");
        *s = match lb {
            LineBreaks::Lf => lf,
            LineBreaks::Crlf => lf.replace('\n', "\r\n"),
        };
    }
    match node {
        Node::Scalar(s) => {
            if let Value::Text(t) = &mut s.value {
                fix(t, lb);
            }
        }
        Node::Dictionary(d) => {
            for e in &mut d.entries {
                normalize_line_breaks(&mut e.key, lb);
                normalize_line_breaks(&mut e.value, lb);
            }
        }
        other => {
            if let Some(c) = other.children_mut() {
                for n in c {
                    normalize_line_breaks(n, lb);
                }
            }
        }
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (as .NET `Convert.ToBase64String`).
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Decodes standard base64 (whitespace ignored, padding optional).
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0;
    let mut pad = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if pad > 2 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            let e = base64_encode(data);
            assert_eq!(base64_decode(&e).unwrap(), data);
        }
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert!(base64_decode("Zm8=x").is_none());
        assert!(base64_decode("@@").is_none());
    }

    #[test]
    fn byte_arrays() {
        let xml = Node::Array(Array {
            name: Some("OptionData".into()),
            ty: "byte".into(),
            content: ArrayContent::Base64("//48AD8A".into()),
            extra_attrs: vec![],
            layout: Layout::default(),
        });
        let bin = to_binary_form(&xml).unwrap();
        assert_eq!(bin.children().len(), 6);
        assert_eq!(to_xml_form(&bin).unwrap(), xml);
    }
}
