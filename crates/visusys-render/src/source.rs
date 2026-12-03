//! Reading pages and elements from archive trees (`visusys-archive`).
//!
//! The scene builder works on the lossless archive tree of a visual element
//! (`{f86c2928…}` objects with a flat `VisualElemMemberList` of `(Id, Value)`
//! pairs). This module finds those trees in a native export / project-view
//! XML file or a clipboard payload and gives typed access to the members.

use std::collections::HashMap;

use visusys_archive::xml::XmlDocument;
use visusys_archive::{Node, Value};

/// Class id of a visual element object.
pub const ELEMENT_CLASS: &str = "{f86c2928-8614-4cca-824b-e819ac4d58c4}";
/// Class id of a visualization object (page).
pub const VISU_CLASS: &str = "{f18bec89-9fef-401d-9953-2f11739a6808}";
/// Class id of `NamedStyleColor`.
pub const NAMED_COLOR_CLASS: &str = "{fa491db2-51ff-4bc1-9cd0-ce8c94ff6216}";
/// Class id of `FontDescription`.
pub const FONT_DESCRIPTION_CLASS: &str = "{896a5e54";
/// Class id prefix of `NamedStyleFont`.
pub const NAMED_FONT_CLASS: &str = "{9e842eb2";

/// Errors while locating pages/elements.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The XML could not be parsed.
    #[error("XML: {0}")]
    Xml(#[from] visusys_archive::xml::XmlError),
    /// The clipboard payload could not be decoded.
    #[error("clipboard: {0}")]
    Clipboard(#[from] visusys_archive::clipboard::ClipboardError),
    /// No visualization object was found.
    #[error("no visualization object found")]
    NoPage,
    /// File error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// A page as found in a file: its elements (z-order) and page settings.
#[derive(Clone, Debug, Default)]
pub struct PageSource {
    /// Element trees in z-order (bottom first).
    pub elements: Vec<Node>,
    /// Page size from the object meta data (`SizeX`, `SizeY`), if known.
    pub size: Option<(u32, u32)>,
    /// The page background object (`VisualElemList.Background`), if present.
    pub background: Option<Node>,
}

fn find_object<'a>(n: &'a Node, class: &str, out: &mut Vec<&'a Node>) {
    if let Node::Object(o) = n
        && o.ty.eq_ignore_ascii_case(class)
    {
        out.push(n);
        return;
    }
    for c in n.children() {
        find_object(c, class, out);
    }
    for e in n.entries() {
        find_object(&e.key, class, out);
        find_object(&e.value, class, out);
    }
}

fn find_scalar_i64(n: &Node, name: &str) -> Option<i64> {
    if n.name() == Some(name)
        && let Some(v) = n.as_i64()
    {
        return Some(v);
    }
    for c in n.children() {
        if let Some(v) = find_scalar_i64(c, name) {
            return Some(v);
        }
    }
    for e in n.entries() {
        if let Some(v) = find_scalar_i64(&e.value, name) {
            return Some(v);
        }
    }
    None
}

impl PageSource {
    /// Reads the first visualization in an `.export`, project-view XML file
    /// or bare `<Single Name="Object">` fragment.
    pub fn from_xml(bytes: &[u8]) -> Result<PageSource, SourceError> {
        let doc = XmlDocument::parse(bytes)?;
        let mut pages = Vec::new();
        for r in doc.archive_roots() {
            find_object(r, VISU_CLASS, &mut pages);
        }
        let page = pages.first().ok_or(SourceError::NoPage)?;
        let list = page.field("VisualElemList").ok_or(SourceError::NoPage)?;
        let elements = list
            .field("VisualElementList")
            .map(|l| l.items().to_vec())
            .unwrap_or_default();
        let background = list.field("Background").cloned();
        let size = match (
            find_scalar_i64(&doc.root, "SizeX"),
            find_scalar_i64(&doc.root, "SizeY"),
        ) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as u32, h as u32)),
            _ => None,
        };
        Ok(PageSource {
            elements,
            size,
            background,
        })
    }

    /// Reads an XML file from disk.
    pub fn from_xml_file(path: &std::path::Path) -> Result<PageSource, SourceError> {
        Self::from_xml(&std::fs::read(path)?)
    }

    /// Elements of a visualization-editor clipboard payload (`System.Byte[]`).
    pub fn from_clipboard(bytes: &[u8]) -> Result<PageSource, SourceError> {
        let roots = visusys_archive::clipboard::decode_clipboard(bytes)?;
        let mut elements = Vec::new();
        for r in &roots {
            let el = visusys_archive::clipboard::element_of(r).unwrap_or(r);
            let xml = visusys_archive::convert::to_xml_form(el).unwrap_or_else(|_| el.clone());
            elements.push(xml);
        }
        Ok(PageSource {
            elements,
            size: None,
            background: None,
        })
    }
}

/// Typed read access to one visual element tree.
#[derive(Clone, Debug)]
pub struct ElementNode<'a> {
    node: &'a Node,
    members: HashMap<u32, &'a Node>,
}

impl<'a> ElementNode<'a> {
    /// Wraps an element object (`None` if it is not one).
    pub fn new(node: &'a Node) -> Option<Self> {
        let Node::Object(o) = node else { return None };
        if !o.ty.eq_ignore_ascii_case(ELEMENT_CLASS) {
            return None;
        }
        let mut members = HashMap::new();
        if let Some(list) = node
            .field("VisualElemMemberList")
            .and_then(|l| l.field("VisualElemMemberList"))
        {
            for m in list.items() {
                let id = m.field("Id").and_then(Node::as_i64);
                let v = m.field("Value");
                if let (Some(id), Some(v)) = (id, v) {
                    members.insert(id as u32, v);
                }
            }
        }
        Some(ElementNode { node, members })
    }

    /// The underlying tree.
    pub fn node(&self) -> &'a Node {
        self.node
    }

    /// `VisualElementTypeName` (`VisuFbElemSimple`, …).
    pub fn type_name(&self) -> &'a str {
        self.node
            .field("VisualElementTypeName")
            .and_then(Node::as_str)
            .unwrap_or("")
    }

    /// `VisualElementName` (toolbox name).
    pub fn element_name(&self) -> &'a str {
        self.node
            .field("VisualElementName")
            .and_then(Node::as_str)
            .unwrap_or("")
    }

    /// `VisualElementIdentifier` (`GenElemInst_7`).
    pub fn identifier(&self) -> &'a str {
        self.node
            .field("VisualElementIdentifier")
            .and_then(Node::as_str)
            .unwrap_or("")
    }

    /// Child elements (groups).
    pub fn children(&self) -> &'a [Node] {
        self.node.field("Elements").map(Node::items).unwrap_or(&[])
    }

    /// Raw member value.
    pub fn member(&self, id: u32) -> Option<&'a Node> {
        self.members.get(&id).copied()
    }

    /// All member ids (unordered).
    pub fn member_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.members.keys().copied()
    }

    /// Member as integer (any numeric scalar; numeric strings accepted).
    pub fn int(&self, id: u32) -> Option<i64> {
        let n = self.member(id)?;
        n.as_i64().or_else(|| {
            n.as_str()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map(|v| v as i64)
        })
    }

    /// Member as float.
    pub fn float(&self, id: u32) -> Option<f64> {
        let n = self.member(id)?;
        n.as_f64()
            .or_else(|| n.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
            .filter(|v| v.is_finite())
    }

    /// Member as string (scalars only).
    pub fn string(&self, id: u32) -> Option<&'a str> {
        match self.member(id)? {
            Node::Scalar(s) => s.value.as_text(),
            _ => None,
        }
    }

    /// Member as bool (`True`/`TRUE`/`1`).
    pub fn boolean(&self, id: u32) -> Option<bool> {
        let n = self.member(id)?;
        n.as_bool().or_else(|| {
            let s = n.as_str()?.trim();
            if s.eq_ignore_ascii_case("true") || s == "1" {
                Some(true)
            } else if s.eq_ignore_ascii_case("false") || s == "0" {
                Some(false)
            } else {
                None
            }
        })
    }

    /// Element-level field (outside the member list) as string.
    pub fn field_str(&self, name: &str) -> Option<&'a str> {
        self.node.field(name).and_then(Node::as_str)
    }
}

/// A colour member in one of its stored forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorValue {
    /// Literal `0xAARRGGBB`.
    Literal(u32),
    /// Named style colour with its cached value.
    Named {
        /// Canonical name (`BasicElement-Fill-Color`).
        name: String,
        /// Cached ARGB snapshot.
        cached: u32,
    },
}

/// Decodes a colour member value (uint, legacy list of uint, or list with a
/// `NamedStyleColor`).
pub fn color_value(n: &Node) -> Option<ColorValue> {
    match n {
        Node::Scalar(s) => match &s.value {
            Value::Text(t) => visusys_schema::styles::parse_color(t).map(ColorValue::Literal),
            v => v.as_i64().map(|v| ColorValue::Literal(v as u32)),
        },
        Node::List(_) => {
            let first = n.items().first()?;
            match first {
                Node::Object(o) if o.ty.eq_ignore_ascii_case(NAMED_COLOR_CLASS) => {
                    let cached = first.field("Color").and_then(Node::as_i64).unwrap_or(0) as u32;
                    let name = first
                        .field("CanonicalName")
                        .and_then(Node::as_str)
                        .unwrap_or("")
                        .to_string();
                    if name.is_empty() {
                        Some(ColorValue::Literal(cached))
                    } else {
                        Some(ColorValue::Named { name, cached })
                    }
                }
                other => color_value(other),
            }
        }
        _ => None,
    }
}

/// A font member decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct FontValue {
    /// Canonical name of a style font (`Font-Standard`), wins over the rest.
    pub canonical: Option<String>,
    /// Family.
    pub family: Option<String>,
    /// Size (pixels).
    pub size: Option<f64>,
    /// Style bits.
    pub style: Option<u32>,
    /// Explicit colour (FontDescription.ExplicitColor).
    pub explicit_color: Option<u32>,
    /// Named colour (FontDescription.NamedColor) — wins over the explicit one.
    pub named_color: Option<ColorValue>,
}

/// Decodes a font member (`List[FontDescription]`, `List[NamedStyleFont]`,
/// legacy `[name, size, flags, charset, colour]`).
pub fn font_value(n: &Node) -> Option<FontValue> {
    let items = n.items();
    let first = items.first()?;
    match first {
        Node::Object(o) => {
            let ty = o.ty.to_ascii_lowercase();
            let f = |name: &str| first.field(name);
            let canonical = f("CanonicalName")
                .and_then(Node::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let family = f("FontName")
                .and_then(Node::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let size = f("FontSize").and_then(Node::as_f64);
            let style = f("FontStyle")
                .and_then(|n| {
                    n.as_i64().or_else(|| {
                        n.as_str()
                            .map(|s| visusys_schema::styles::FontStyleFlags::parse(s).0 as i64)
                    })
                })
                .map(|v| v as u32);
            let explicit_color = f("ExplicitColor").and_then(Node::as_i64).map(|v| v as u32);
            let named_color = f("NamedColor").and_then(|nc| {
                if nc.is_null() {
                    None
                } else {
                    color_value(&Node::list(
                        None,
                        "System.Collections.ArrayList",
                        vec![nc.clone()],
                    ))
                    .or_else(|| color_value(nc))
                }
            });
            let _ = ty;
            Some(FontValue {
                canonical,
                family,
                size,
                style,
                explicit_color,
                named_color,
            })
        }
        Node::Scalar(_) => {
            // legacy positional list
            let family = items.first().and_then(Node::as_str).map(str::to_string);
            let size = items.get(1).and_then(Node::as_f64);
            let style = items.get(2).and_then(Node::as_i64).map(|v| v as u32);
            let explicit_color = items.get(4).and_then(Node::as_i64).map(|v| v as u32);
            Some(FontValue {
                canonical: None,
                family,
                size,
                style,
                explicit_color,
                named_color: None,
            })
        }
        _ => None,
    }
}
