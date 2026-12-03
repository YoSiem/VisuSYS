//! Lossless reader and writer for the native CODESYS archive XML
//! (`.export` files written by the IDE and the per-object `project-view`
//! XML files written by cts).
//!
//! # Losslessness
//!
//! [`XmlDocument::parse`] followed by [`XmlDocument::to_bytes`] reproduces
//! the input byte for byte. The writer re-implements the formatting rules
//! CODESYS uses (two-space indentation, one element per line, `<a />` /
//! `<a></a>` for empty elements, `&lt; &gt; &amp;` escaping); wherever a file
//! deviates from those rules, the reader stores a small *layout hint* on the
//! node concerned (raw start tag, raw whitespace between children, raw text).
//! Hints are validated when writing: a hint that no longer matches the node
//! (because the node was edited, children were added, …) is ignored and the
//! canonical form is written instead, so edited and newly created nodes come
//! out in canonical CODESYS formatting. Hints never affect equality.
//!
//! # Flavors
//!
//! Two layouts occur in practice and are detected from the line endings:
//!
//! * [`XmlFlavor::Export`] — the IDE's `.export` format: CRLF line endings,
//!   no XML declaration, empty scalars written as `<Single …></Single>`,
//!   root `<ExportFile>`, one `<StructuredView>` per object whose archive
//!   `<Single xml:space="preserve" …>` restarts at column 0.
//! * [`XmlFlavor::ProjectView`] — cts `project-view` files: LF line endings,
//!   `<?xml version='1.0' encoding='utf-8'?>` declaration, every empty
//!   element self-closing (`<a />`), root children at column 6, root end tag
//!   at column 4, no final line break.
//!
//! ```
//! use visusys_archive::xml::XmlDocument;
//! let src = "<?xml version='1.0' encoding='utf-8'?>\n<Single Type=\"{x}\" Method=\"IArchivable\">\n      <Single Name=\"A\" Type=\"int\">5</Single>\n      <Null Name=\"B\" />\n    </Single>\n    ";
//! let doc = XmlDocument::parse(src.as_bytes()).unwrap();
//! assert_eq!(doc.root.field("A").unwrap().as_i32(), Some(5));
//! assert_eq!(doc.to_bytes(), src.as_bytes());
//! ```

mod escape;
mod reader;
mod writer;

use std::borrow::Cow;

use crate::Guid;
use crate::node::{ArrayContent, DictKind, EmptyForm, Entry, Layout, ListKind, Node};

pub use reader::ReadOptions;

/// The two XML layouts CODESYS tools produce. See the [module docs](self).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum XmlFlavor {
    /// IDE `.export` layout (CRLF, empty scalars as `<a></a>`).
    Export,
    /// cts `project-view` layout (LF, empty elements as `<a />`).
    ProjectView,
}

impl XmlFlavor {
    /// The line ending of this flavor.
    pub fn newline(self) -> &'static str {
        match self {
            XmlFlavor::Export => "\r\n",
            XmlFlavor::ProjectView => "\n",
        }
    }
}

/// A parsed XML file: the root node plus the raw text before and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlDocument {
    /// Everything before the root element (BOM, XML declaration, comments,
    /// line break), verbatim.
    pub prolog: String,
    /// The root element.
    pub root: Node,
    /// Everything after the root element, verbatim.
    pub epilog: String,
    /// Formatting rules used for nodes without layout hints.
    pub flavor: XmlFlavor,
}

/// An XML syntax or structure error with its position.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("XML error at line {line}, column {column} (byte {offset}): {message}")]
pub struct XmlError {
    /// Byte offset in the input.
    pub offset: usize,
    /// 1-based line.
    pub line: usize,
    /// 1-based column (in characters).
    pub column: usize,
    /// Description.
    pub message: String,
}

impl XmlDocument {
    /// Parses a complete XML file with default [`ReadOptions`].
    pub fn parse(bytes: &[u8]) -> Result<Self, XmlError> {
        Self::parse_with(bytes, &ReadOptions::default())
    }

    /// Parses a complete XML file.
    pub fn parse_with(bytes: &[u8], opts: &ReadOptions) -> Result<Self, XmlError> {
        reader::parse_document(bytes, opts)
    }

    /// Serializes the document. For an unmodified parsed document the result
    /// equals the parsed input byte for byte.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_xml_string().into_bytes()
    }

    /// Serializes the document to a `String`.
    pub fn to_xml_string(&self) -> String {
        let mut out = String::with_capacity(self.prolog.len() + 4096);
        out.push_str(&self.prolog);
        writer::write_view(&mut out, View::Node(&self.root), 0, self.flavor);
        out.push_str(&self.epilog);
        out
    }

    /// A new cts `project-view` document around an archive root object
    /// (declaration, LF, root children at column 6, end tag at column 4).
    pub fn new_project_view(mut root: Node) -> Self {
        root.set_child_indent(Some(6));
        root.set_end_indent(Some(4));
        XmlDocument {
            prolog: "<?xml version='1.0' encoding='utf-8'?>\n".to_string(),
            root,
            epilog: "\n    ".to_string(),
            flavor: XmlFlavor::ProjectView,
        }
    }

    /// A new `.export` document: `<ExportFile>` with one `<StructuredView>`
    /// per `(guid, archive root)`; each root receives `xml:space="preserve"`
    /// if it does not have it, and is laid out as the IDE does (root at
    /// column 0, `</StructuredView>` directly after the root's end tag).
    pub fn new_export(views: Vec<(Guid, Node)>) -> Self {
        let mut children = Vec::with_capacity(views.len());
        for (g, mut root) in views {
            if let Node::Object(o) = &mut root
                && !o.extra_attrs.iter().any(|a| a.name == "xml:space")
            {
                o.extra_attrs
                    .insert(0, crate::Attr::new("xml:space", "preserve"));
            }
            let mut sv = crate::Element::new("StructuredView");
            sv.attrs.push(crate::Attr::new("Guid", g.to_braced()));
            sv.children.push(root);
            let mut sv = Node::Element(sv);
            sv.set_gaps(Some(vec!["\r\n".to_string(), "  ".to_string()]));
            children.push(sv);
        }
        let mut ef = crate::Element::new("ExportFile");
        ef.children = children;
        XmlDocument {
            prolog: String::new(),
            root: Node::Element(ef),
            epilog: "\r\n".to_string(),
            flavor: XmlFlavor::Export,
        }
    }

    /// The archive roots of the document: the root itself for project-view
    /// files, the `<Single>` inside every `<StructuredView>` for `.export`
    /// files.
    pub fn archive_roots(&self) -> Vec<&Node> {
        match &self.root {
            Node::Element(e) if e.tag == "ExportFile" => e
                .child_elements()
                .filter(|sv| sv.tag == "StructuredView")
                .flat_map(|sv| sv.children.iter())
                .filter(|n| !matches!(n, Node::Element(_)))
                .collect(),
            other => vec![other],
        }
    }

    /// Mutable variant of [`archive_roots`](Self::archive_roots).
    pub fn archive_roots_mut(&mut self) -> Vec<&mut Node> {
        let is_export = matches!(&self.root, Node::Element(e) if e.tag == "ExportFile");
        if !is_export {
            return vec![&mut self.root];
        }
        match &mut self.root {
            Node::Element(e) => e
                .children
                .iter_mut()
                .filter_map(|sv| match sv {
                    Node::Element(sv) if sv.tag == "StructuredView" => Some(sv),
                    _ => None,
                })
                .flat_map(|sv| sv.children.iter_mut())
                .filter(|n| !matches!(n, Node::Element(_)))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Serializes a single node as an XML fragment starting at column `indent`
/// (no prolog, no trailing line break), using the rules of `flavor`.
///
/// ```
/// use visusys_archive::{Node, xml::{write_fragment, XmlFlavor}};
/// let n = Node::object(Some("P"), "{x}", vec![Node::string(Some("S"), "")]);
/// assert_eq!(
///     write_fragment(&n, 0, XmlFlavor::Export),
///     "<Single Name=\"P\" Type=\"{x}\" Method=\"IArchivable\">\r\n  <Single Name=\"S\" Type=\"string\"></Single>\r\n</Single>"
/// );
/// ```
pub fn write_fragment(node: &Node, indent: usize, flavor: XmlFlavor) -> String {
    let mut out = String::new();
    writer::write_view(&mut out, View::Node(node), indent, flavor);
    out
}

// --------------------------------------------------------------------------
// Element view shared by reader (hint computation) and writer.

/// An XML element as seen by the writer: a node, or one of the three
/// synthetic elements of a dictionary entry.
#[derive(Clone, Copy)]
pub(crate) enum View<'a> {
    Node(&'a Node),
    Entry(&'a Entry),
    Key(&'a Entry),
    Value(&'a Entry),
}

pub(crate) enum Content<'a> {
    Text(Cow<'a, str>),
    Children(Vec<View<'a>>),
}

impl<'a> View<'a> {
    pub(crate) fn tag(&self) -> &'a str {
        match self {
            View::Node(n) => node_tag(n),
            View::Entry(_) => "Entry",
            View::Key(_) => "Key",
            View::Value(_) => "Value",
        }
    }

    pub(crate) fn layout(&self) -> &'a Layout {
        match self {
            View::Node(n) => n.layout(),
            View::Entry(e) => &e.layout.entry,
            View::Key(e) => &e.layout.key,
            View::Value(e) => &e.layout.value,
        }
    }

    /// Attributes in canonical order.
    pub(crate) fn attrs(&self) -> Vec<(&'a str, &'a str)> {
        let View::Node(n) = self else {
            return Vec::new();
        };
        node_attrs(n)
    }

    pub(crate) fn content(&self) -> Content<'a> {
        match self {
            View::Node(n) => match n {
                Node::Scalar(s) => Content::Text(s.value.to_text()),
                Node::Null(_) => Content::Children(Vec::new()),
                Node::Object(o) => Content::Children(o.fields.iter().map(View::Node).collect()),
                Node::List(l) => Content::Children(l.items.iter().map(View::Node).collect()),
                Node::Array(a) => match &a.content {
                    ArrayContent::Items(v) => Content::Children(v.iter().map(View::Node).collect()),
                    ArrayContent::Base64(t) => Content::Text(Cow::Borrowed(t)),
                },
                Node::Dictionary(d) => {
                    Content::Children(d.entries.iter().map(View::Entry).collect())
                }
                Node::Element(e) => {
                    if e.children.is_empty() {
                        Content::Text(Cow::Borrowed(&e.text))
                    } else {
                        Content::Children(e.children.iter().map(View::Node).collect())
                    }
                }
            },
            View::Entry(e) => Content::Children(vec![View::Key(e), View::Value(e)]),
            View::Key(e) => Content::Children(vec![View::Node(&e.key)]),
            View::Value(e) => Content::Children(vec![View::Node(&e.value)]),
        }
    }

    /// The form CODESYS uses for this element when it has no content.
    pub(crate) fn canonical_empty(&self, flavor: XmlFlavor) -> EmptyForm {
        match (flavor, self) {
            (XmlFlavor::Export, View::Node(Node::Scalar(_))) => EmptyForm::Explicit,
            _ => EmptyForm::SelfClose,
        }
    }
}

fn node_tag(n: &Node) -> &str {
    match n {
        Node::Scalar(_) | Node::Object(_) => "Single",
        Node::Null(_) => "Null",
        Node::List(l) => match l.kind {
            ListKind::List => "List",
            ListKind::List2 => "List2",
        },
        Node::Array(_) => "Array",
        Node::Dictionary(d) => match d.kind {
            DictKind::Dictionary => "Dictionary",
            DictKind::Dictionary2 => "Dictionary2",
        },
        Node::Element(e) => &e.tag,
    }
}

fn node_attrs(n: &Node) -> Vec<(&str, &str)> {
    let mut v: Vec<(&str, &str)> = Vec::with_capacity(4);
    match n {
        Node::Scalar(s) => {
            push_extras(&mut v, &s.extra_attrs);
            if let Some(nm) = &s.name {
                v.push(("Name", nm));
            }
            v.push(("Type", &s.ty));
        }
        Node::Null(s) => {
            push_extras(&mut v, &s.extra_attrs);
            if let Some(nm) = &s.name {
                v.push(("Name", nm));
            }
        }
        Node::Object(o) => {
            push_extras(&mut v, &o.extra_attrs);
            if let Some(nm) = &o.name {
                v.push(("Name", nm));
            }
            v.push(("Type", &o.ty));
            v.push(("Method", &o.method));
        }
        Node::List(l) => {
            push_extras(&mut v, &l.extra_attrs);
            if let Some(nm) = &l.name {
                v.push(("Name", nm));
            }
            if let Some(t) = &l.ty {
                v.push(("Type", t));
            }
        }
        Node::Array(a) => {
            push_extras(&mut v, &a.extra_attrs);
            if let Some(nm) = &a.name {
                v.push(("Name", nm));
            }
            v.push(("Type", &a.ty));
        }
        Node::Dictionary(d) => {
            push_extras(&mut v, &d.extra_attrs);
            if let Some(t) = &d.ty {
                v.push(("Type", t));
            }
            if let Some(nm) = &d.name {
                v.push(("Name", nm));
            }
        }
        Node::Element(e) => {
            push_extras(&mut v, &e.attrs);
        }
    }
    v
}

fn push_extras<'a>(v: &mut Vec<(&'a str, &'a str)>, x: &'a [crate::Attr]) {
    for a in x {
        v.push((&a.name, &a.value));
    }
}

/// Renders a start tag in canonical form.
pub(crate) fn render_start(out: &mut String, tag: &str, attrs: &[(&str, &str)], self_close: bool) {
    out.push('<');
    out.push_str(tag);
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        escape::escape_attr(v, out);
        out.push('"');
    }
    out.push_str(if self_close { " />" } else { ">" });
}

/// Number of trailing spaces of a layout gap: the column of the element
/// that follows it.
pub(crate) fn indent_after(gap: &str) -> usize {
    gap.bytes().rev().take_while(|&c| c == b' ').count()
}

/// If `gap` is exactly `newline` followed by spaces only, the number of
/// spaces.
pub(crate) fn nl_spaces(gap: &str, nl: &str) -> Option<usize> {
    let rest = gap.strip_prefix(nl)?;
    if rest.bytes().all(|c| c == b' ') {
        Some(rest.len())
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
