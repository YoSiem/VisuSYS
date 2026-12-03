//! XML reader: a small, strict-enough, lossless recursive-descent parser.

use std::borrow::Cow;

use super::escape::{decode_attr, decode_text, text_is_canonical};
use super::{
    Content, View, XmlDocument, XmlError, XmlFlavor, indent_after, nl_spaces, render_start,
};
use crate::Value;
use crate::node::{
    Array, ArrayContent, Attr, DictKind, Dictionary, Element, EmptyForm, Entry, EntryLayout,
    Layout, LayoutHints, List, ListKind, Node, Null, Object, Scalar,
};

/// Limits applied while reading XML.
#[derive(Clone, Debug)]
pub struct ReadOptions {
    /// Maximum element nesting depth (default 256; real files stay below 60).
    pub max_depth: usize,
    /// Maximum input size in bytes (default 1 GiB).
    pub max_size: usize,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions {
            max_depth: 256,
            max_size: 1 << 30,
        }
    }
}

pub(crate) fn make_error(bytes: &[u8], offset: usize, message: impl Into<String>) -> XmlError {
    let offset = offset.min(bytes.len());
    let before = &bytes[..offset];
    let line = before.iter().filter(|&&c| c == b'\n').count() + 1;
    let line_start = before
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1);
    let column = before[line_start..]
        .iter()
        .filter(|&&c| (c & 0xC0) != 0x80)
        .count()
        + 1;
    XmlError {
        offset,
        line,
        column,
        message: message.into(),
    }
}

/// A parsed start tag.
pub(crate) struct StartTag<'a> {
    pub tag: &'a str,
    pub attrs: Vec<(&'a str, Cow<'a, str>)>,
    pub self_closed: bool,
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_name_char(c: char, first: bool) -> bool {
    if c.is_alphabetic() || c == '_' || c == ':' {
        return true;
    }
    !first && (c.is_alphanumeric() || c == '.' || c == '-' || c == '\u{B7}')
}

/// Reads an XML name at `pos`; returns the end position.
fn scan_name(src: &str, pos: usize) -> Result<usize, (usize, &'static str)> {
    let mut end = pos;
    for (i, c) in src[pos..].char_indices() {
        if is_name_char(c, i == 0) {
            end = pos + i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == pos {
        Err((pos, "expected a name"))
    } else {
        Ok(end)
    }
}

/// Parses a start tag beginning at `pos` (which must hold `<`).
/// Returns the tag and the position after `>`.
pub(crate) fn scan_start_tag(
    src: &str,
    pos: usize,
) -> Result<(StartTag<'_>, usize), (usize, &'static str)> {
    let b = src.as_bytes();
    if b.get(pos) != Some(&b'<') {
        return Err((pos, "expected '<'"));
    }
    let name_end = scan_name(src, pos + 1)?;
    let tag = &src[pos + 1..name_end];
    let mut p = name_end;
    let mut attrs: Vec<(&str, Cow<'_, str>)> = Vec::new();
    loop {
        let ws_start = p;
        while p < b.len() && is_ws(b[p]) {
            p += 1;
        }
        match b.get(p) {
            None => return Err((pos, "unterminated start tag")),
            Some(b'>') => {
                return Ok((
                    StartTag {
                        tag,
                        attrs,
                        self_closed: false,
                    },
                    p + 1,
                ));
            }
            Some(b'/') => {
                if b.get(p + 1) == Some(&b'>') {
                    return Ok((
                        StartTag {
                            tag,
                            attrs,
                            self_closed: true,
                        },
                        p + 2,
                    ));
                }
                return Err((p, "expected '/>'"));
            }
            Some(_) => {}
        }
        if p == ws_start {
            return Err((p, "expected whitespace before attribute"));
        }
        let an_end = scan_name(src, p)?;
        let aname = &src[p..an_end];
        p = an_end;
        while p < b.len() && is_ws(b[p]) {
            p += 1;
        }
        if b.get(p) != Some(&b'=') {
            return Err((p, "expected '=' after attribute name"));
        }
        p += 1;
        while p < b.len() && is_ws(b[p]) {
            p += 1;
        }
        let q = match b.get(p) {
            Some(&c @ (b'"' | b'\'')) => c,
            _ => return Err((p, "expected quoted attribute value")),
        };
        let vstart = p + 1;
        let vlen = b[vstart..]
            .iter()
            .position(|&c| c == q)
            .ok_or((p, "unterminated attribute value"))?;
        let raw = &src[vstart..vstart + vlen];
        let val = decode_attr(raw).map_err(|(o, m)| (vstart + o, m))?;
        if attrs.iter().any(|(n, _)| *n == aname) {
            return Err((p, "duplicate attribute"));
        }
        attrs.push((aname, val));
        p = vstart + vlen + 1;
    }
}

/// Parses a raw start tag stored as a layout hint.
pub(crate) fn parse_tag_hint(raw: &str) -> Option<StartTag<'_>> {
    match scan_start_tag(raw, 0) {
        Ok((t, end)) if end == raw.len() => Some(t),
        _ => None,
    }
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    opts: &'a ReadOptions,
    flavor: XmlFlavor,
}

type PResult<T> = Result<T, XmlError>;

/// How the content of an element was laid out in the source.
enum LayoutIn<'a> {
    /// `<a ... />`
    SelfClosed,
    /// Text content (value of a text-kind node); "" means `<a></a>`.
    Text(&'a str),
    /// Element content: `children + 1` gaps, or for no children `[]`
    /// (`<a></a>`) / `[whitespace]`.
    Kids(Vec<&'a str>),
}

enum Body<'a> {
    SelfClosed,
    Leaf(&'a str, usize),
    Kids(Vec<Node>, Vec<&'a str>),
}

impl<'a> Parser<'a> {
    fn err(&self, offset: usize, msg: impl Into<String>) -> XmlError {
        make_error(self.src.as_bytes(), offset, msg)
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_until(&mut self, close: &str, what: &str) -> PResult<()> {
        let start = self.pos;
        match self.rest().find(close) {
            Some(i) => {
                self.pos += i + close.len();
                Ok(())
            }
            None => Err(self.err(start, format!("unterminated {what}"))),
        }
    }

    /// Skips whitespace, comments, processing instructions and (in the
    /// prolog) a DOCTYPE without internal subset.
    fn skip_misc(&mut self, allow_doctype: bool) -> PResult<()> {
        loop {
            let b = self.src.as_bytes();
            while self.pos < b.len() && is_ws(b[self.pos]) {
                self.pos += 1;
            }
            let r = self.rest();
            if r.starts_with("<?") {
                self.skip_until("?>", "processing instruction")?;
            } else if r.starts_with("<!--") {
                self.skip_until("-->", "comment")?;
            } else if allow_doctype && r.starts_with("<!DOCTYPE") {
                let start = self.pos;
                let end = r
                    .find('>')
                    .ok_or_else(|| self.err(start, "unterminated DOCTYPE"))?;
                if r[..end].contains('[') {
                    return Err(self.err(start, "DOCTYPE internal subsets are not supported"));
                }
                self.pos += end + 1;
            } else {
                return Ok(());
            }
        }
    }

    fn parse_element(&mut self, indent: usize, depth: usize) -> PResult<Node> {
        if depth >= self.opts.max_depth {
            return Err(self.err(self.pos, "maximum nesting depth exceeded"));
        }
        let start = self.pos;
        let (st, after) = scan_start_tag(self.src, self.pos).map_err(|(o, m)| self.err(o, m))?;
        self.pos = after;
        let start_raw = &self.src[start..after];
        let mut end_raw = "";
        let body = if st.self_closed {
            Body::SelfClosed
        } else {
            let content_start = self.pos;
            let mut gap_start = self.pos;
            let mut children: Vec<Node> = Vec::new();
            let mut gaps: Vec<&str> = Vec::new();
            loop {
                let Some(rel) = self.rest().find('<') else {
                    return Err(self.err(start, format!("element <{}> is not closed", st.tag)));
                };
                self.pos += rel;
                let r = self.rest();
                if r.starts_with("</") {
                    let gap = &self.src[gap_start..self.pos];
                    let end_start = self.pos;
                    let name_end =
                        scan_name(self.src, self.pos + 2).map_err(|(o, m)| self.err(o, m))?;
                    let name = &self.src[self.pos + 2..name_end];
                    let mut p = name_end;
                    let b = self.src.as_bytes();
                    while p < b.len() && is_ws(b[p]) {
                        p += 1;
                    }
                    if b.get(p) != Some(&b'>') {
                        return Err(self.err(p, "expected '>' in end tag"));
                    }
                    if name != st.tag {
                        return Err(self.err(
                            end_start,
                            format!("end tag </{name}> does not match <{}>", st.tag),
                        ));
                    }
                    self.pos = p + 1;
                    end_raw = &self.src[end_start..self.pos];
                    if children.is_empty() {
                        break Body::Leaf(gap, content_start);
                    }
                    gaps.push(gap);
                    break Body::Kids(children, gaps);
                } else if r.starts_with("<!--") {
                    self.skip_until("-->", "comment")?;
                } else if r.starts_with("<![CDATA[") {
                    self.skip_until("]]>", "CDATA section")?;
                } else if r.starts_with("<?") {
                    self.skip_until("?>", "processing instruction")?;
                } else if r.starts_with("<!") {
                    return Err(self.err(self.pos, "unexpected markup declaration"));
                } else {
                    let gap = &self.src[gap_start..self.pos];
                    let child = self.parse_element(indent_after(gap), depth + 1)?;
                    gaps.push(gap);
                    children.push(child);
                    gap_start = self.pos;
                }
            }
        };
        let (mut node, lin) = self.classify(st.tag, st.attrs, body)?;
        compute_hints(&mut node, lin, start_raw, end_raw, indent, self.flavor);
        Ok(node)
    }

    fn decode_leaf(&self, raw: &'a str, offset: usize) -> PResult<String> {
        decode_text(raw)
            .map(Cow::into_owned)
            .map_err(|(o, m)| self.err(offset + o, m))
    }

    fn classify(
        &self,
        tag: &'a str,
        attrs: Vec<(&'a str, Cow<'a, str>)>,
        body: Body<'a>,
    ) -> PResult<(Node, LayoutIn<'a>)> {
        let has = |n: &str| attrs.iter().any(|(k, _)| *k == n);
        let blank = |s: &str| s.bytes().all(is_ws);
        // Container body → (children, layout) or None if it has real text.
        let container = |body: Body<'a>| -> Result<(Vec<Node>, LayoutIn<'a>), Body<'a>> {
            match body {
                Body::SelfClosed => Ok((Vec::new(), LayoutIn::SelfClosed)),
                Body::Leaf(raw, _) if blank(raw) => Ok((
                    Vec::new(),
                    LayoutIn::Kids(if raw.is_empty() { vec![] } else { vec![raw] }),
                )),
                Body::Kids(c, g) => Ok((c, LayoutIn::Kids(g))),
                other => Err(other),
            }
        };
        match tag {
            "Single" if has("Type") => {
                if has("Method") {
                    match container(body) {
                        Ok((fields, lin)) => {
                            let (named, extra) = split(attrs, &["Name", "Type", "Method"]);
                            let [name, ty, method] = named;
                            Ok((
                                Node::Object(Object {
                                    name,
                                    ty: ty.unwrap_or_default(),
                                    method: method.unwrap_or_default(),
                                    fields,
                                    extra_attrs: extra,
                                    layout: Layout::default(),
                                }),
                                lin,
                            ))
                        }
                        Err(body) => self.generic(tag, attrs, body),
                    }
                } else {
                    let (value, lin) = match body {
                        Body::SelfClosed => (String::new(), LayoutIn::SelfClosed),
                        Body::Leaf(raw, off) => (self.decode_leaf(raw, off)?, LayoutIn::Text(raw)),
                        body @ Body::Kids(..) => return self.generic(tag, attrs, body),
                    };
                    let (named, extra) = split(attrs, &["Name", "Type"]);
                    let [name, ty] = named;
                    Ok((
                        Node::Scalar(Scalar {
                            name,
                            ty: ty.unwrap_or_default(),
                            value: Value::Text(value),
                            extra_attrs: extra,
                            layout: Layout::default(),
                        }),
                        lin,
                    ))
                }
            }
            "Null" => match container(body) {
                Ok((c, lin)) if c.is_empty() => {
                    let (named, extra) = split(attrs, &["Name"]);
                    let [name] = named;
                    Ok((
                        Node::Null(Null {
                            name,
                            extra_attrs: extra,
                            layout: Layout::default(),
                        }),
                        lin,
                    ))
                }
                Ok((c, LayoutIn::Kids(g))) => self.generic(tag, attrs, Body::Kids(c, g)),
                Ok((_, _)) => unreachable!("only Kids layouts carry children"),
                Err(body) => self.generic(tag, attrs, body),
            },
            "List" | "List2" => match container(body) {
                Ok((items, lin)) => {
                    let (named, extra) = split(attrs, &["Name", "Type"]);
                    let [name, ty] = named;
                    Ok((
                        Node::List(List {
                            kind: if tag == "List" {
                                ListKind::List
                            } else {
                                ListKind::List2
                            },
                            name,
                            ty,
                            items,
                            extra_attrs: extra,
                            layout: Layout::default(),
                        }),
                        lin,
                    ))
                }
                Err(body) => self.generic(tag, attrs, body),
            },
            "Array" if has("Type") => {
                let (content, lin) = match container(body) {
                    Ok((items, lin)) => (ArrayContent::Items(items), lin),
                    Err(Body::Leaf(raw, off)) => (
                        ArrayContent::Base64(self.decode_leaf(raw, off)?),
                        LayoutIn::Text(raw),
                    ),
                    Err(_) => unreachable!("container only rejects non-blank leaves"),
                };
                let (named, extra) = split(attrs, &["Name", "Type"]);
                let [name, ty] = named;
                Ok((
                    Node::Array(Array {
                        name,
                        ty: ty.unwrap_or_default(),
                        content,
                        extra_attrs: extra,
                        layout: Layout::default(),
                    }),
                    lin,
                ))
            }
            "Dictionary" | "Dictionary2" => match container(body) {
                Ok((children, lin)) if children.iter().all(is_entry) => {
                    let entries = children.into_iter().map(into_entry).collect();
                    let (named, extra) = split(attrs, &["Type", "Name"]);
                    let [ty, name] = named;
                    Ok((
                        Node::Dictionary(Dictionary {
                            kind: if tag == "Dictionary" {
                                DictKind::Dictionary
                            } else {
                                DictKind::Dictionary2
                            },
                            name,
                            ty,
                            entries,
                            extra_attrs: extra,
                            layout: Layout::default(),
                        }),
                        lin,
                    ))
                }
                Ok((c, LayoutIn::Kids(g))) => self.generic(tag, attrs, Body::Kids(c, g)),
                Ok((_, _)) => unreachable!("empty child lists always form a dictionary"),
                Err(body) => self.generic(tag, attrs, body),
            },
            _ => self.generic(tag, attrs, body),
        }
    }

    fn generic(
        &self,
        tag: &str,
        attrs: Vec<(&str, Cow<'_, str>)>,
        body: Body<'a>,
    ) -> PResult<(Node, LayoutIn<'a>)> {
        let mut e = Element {
            tag: tag.to_string(),
            attrs: to_attrs(attrs),
            text: String::new(),
            children: Vec::new(),
            layout: Layout::default(),
        };
        let lin = match body {
            Body::SelfClosed => LayoutIn::SelfClosed,
            Body::Leaf(raw, off) => {
                e.text = self.decode_leaf(raw, off)?;
                LayoutIn::Text(raw)
            }
            Body::Kids(c, g) => {
                e.children = c;
                LayoutIn::Kids(g)
            }
        };
        Ok((Node::Element(e), lin))
    }
}

fn to_attrs(attrs: Vec<(&str, Cow<'_, str>)>) -> Vec<Attr> {
    attrs
        .into_iter()
        .map(|(k, v)| Attr {
            name: k.to_string(),
            value: v.into_owned(),
        })
        .collect()
}

/// Splits attributes into the named typed ones (in the order of `names`)
/// and the remaining extras (document order).
fn split<const N: usize>(
    attrs: Vec<(&str, Cow<'_, str>)>,
    names: &[&str; N],
) -> ([Option<String>; N], Vec<Attr>) {
    let mut named: [Option<String>; N] = std::array::from_fn(|_| None);
    let mut extra = Vec::new();
    for (k, v) in attrs {
        if let Some(i) = names.iter().position(|n| *n == k) {
            named[i] = Some(v.into_owned());
        } else {
            extra.push(Attr {
                name: k.to_string(),
                value: v.into_owned(),
            });
        }
    }
    (named, extra)
}

fn single_child(n: &Node, tag: &str) -> bool {
    matches!(n, Node::Element(e) if e.tag == tag && e.attrs.is_empty() && e.children.len() == 1)
}

fn is_entry(n: &Node) -> bool {
    match n {
        Node::Element(e) if e.tag == "Entry" && e.attrs.is_empty() && e.children.len() == 2 => {
            single_child(&e.children[0], "Key") && single_child(&e.children[1], "Value")
        }
        _ => false,
    }
}

fn into_entry(n: Node) -> Entry {
    let Node::Element(mut e) = n else {
        unreachable!("checked by is_entry")
    };
    let value = e.children.pop();
    let key = e.children.pop();
    let (Some(Node::Element(mut k)), Some(Node::Element(mut v))) = (key, value) else {
        unreachable!("checked by is_entry")
    };
    let (Some(key), Some(value)) = (k.children.pop(), v.children.pop()) else {
        unreachable!("checked by is_entry")
    };
    Entry {
        key,
        value,
        layout: EntryLayout {
            entry: e.layout,
            key: k.layout,
            value: v.layout,
        },
    }
}

/// Records layout hints where the source deviates from what the writer
/// would produce.
fn compute_hints(
    node: &mut Node,
    lin: LayoutIn<'_>,
    start_raw: &str,
    end_raw: &str,
    indent: usize,
    flavor: XmlFlavor,
) {
    let mut h = LayoutHints::default();
    let mut any = false;
    let view = View::Node(node);
    let canonical_empty = view.canonical_empty(flavor);
    let self_closed = matches!(lin, LayoutIn::SelfClosed);
    match lin {
        LayoutIn::SelfClosed => {
            if canonical_empty != EmptyForm::SelfClose {
                h.empty = Some(EmptyForm::SelfClose);
                any = true;
            }
        }
        LayoutIn::Text(raw) => {
            if raw.is_empty() {
                if canonical_empty != EmptyForm::Explicit {
                    h.empty = Some(EmptyForm::Explicit);
                    any = true;
                }
            } else {
                let text = match view.content() {
                    Content::Text(t) => t,
                    Content::Children(_) => Cow::Borrowed(""),
                };
                if !text_is_canonical(raw, &text) {
                    h.text_raw = Some(raw.to_string());
                    any = true;
                }
            }
        }
        LayoutIn::Kids(gaps) => {
            if gaps.is_empty() {
                if canonical_empty != EmptyForm::Explicit {
                    h.empty = Some(EmptyForm::Explicit);
                    any = true;
                }
            } else if gaps.len() == 1 {
                h.gaps = Some(vec![gaps[0].to_string()]);
                any = true;
            } else {
                let nl = flavor.newline();
                let n = gaps.len() - 1;
                let c = nl_spaces(gaps[0], nl);
                let uniform = c.is_some() && gaps[1..n].iter().all(|g| nl_spaces(g, nl) == c);
                match (uniform, c, nl_spaces(gaps[n], nl)) {
                    (true, Some(c), Some(e)) => {
                        if c != indent + 2 {
                            h.child_indent = Some(c as u32);
                            any = true;
                        }
                        if e != indent {
                            h.end_indent = Some(e as u32);
                            any = true;
                        }
                    }
                    _ => {
                        h.gaps = Some(gaps.iter().map(|g| g.to_string()).collect());
                        any = true;
                    }
                }
            }
        }
    }
    let mut canon = String::with_capacity(start_raw.len() + 8);
    render_start(&mut canon, view.tag(), &view.attrs(), self_closed);
    if canon != start_raw {
        h.start_tag = Some(start_raw.to_string());
        any = true;
    }
    if !self_closed {
        let tag = view.tag();
        let canonical_end = end_raw.len() == tag.len() + 3
            && end_raw.starts_with("</")
            && end_raw[2..].starts_with(tag);
        if !canonical_end {
            h.end_tag = Some(end_raw.to_string());
            any = true;
        }
    }
    if any {
        node.layout_mut().0 = Some(Box::new(h));
    }
}

pub(crate) fn parse_document(bytes: &[u8], opts: &ReadOptions) -> Result<XmlDocument, XmlError> {
    if bytes.len() > opts.max_size {
        return Err(make_error(bytes, 0, "input exceeds the maximum size"));
    }
    let src = std::str::from_utf8(bytes)
        .map_err(|e| make_error(bytes, e.valid_up_to(), "input is not valid UTF-8"))?;
    let flavor = match src.find('\n') {
        Some(i) if i > 0 && src.as_bytes()[i - 1] == b'\r' => XmlFlavor::Export,
        _ => XmlFlavor::ProjectView,
    };
    let mut p = Parser {
        src,
        pos: 0,
        opts,
        flavor,
    };
    if src.starts_with('\u{FEFF}') {
        p.pos = 3;
    }
    p.skip_misc(true)?;
    if !p.rest().starts_with('<') {
        return Err(p.err(p.pos, "expected the root element"));
    }
    let prolog = src[..p.pos].to_string();
    let root = p.parse_element(0, 0)?;
    let epilog_start = p.pos;
    p.skip_misc(false)?;
    if p.pos != src.len() {
        return Err(p.err(p.pos, "unexpected content after the root element"));
    }
    Ok(XmlDocument {
        prolog,
        root,
        epilog: src[epilog_start..].to_string(),
        flavor,
    })
}
