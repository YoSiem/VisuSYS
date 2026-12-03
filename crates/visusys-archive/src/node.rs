//! The archive tree model shared by the XML and the binary serialization.

use std::fmt;

use crate::Guid;
use crate::value::{PrimType, Value, ValueError};

/// XML layout hints recorded by the reader where a file deviates from the
/// canonical CODESYS formatting. They never take part in equality and are
/// ignored by the writer as soon as they no longer fit the node.
#[derive(Clone, Default)]
pub(crate) struct Layout(pub(crate) Option<Box<LayoutHints>>);

#[derive(Clone, Default, Debug)]
pub(crate) struct LayoutHints {
    /// Raw start tag (`<Single Name="a" Type="b">` incl. `>` or `/>`).
    pub start_tag: Option<String>,
    /// Raw end tag (`</Single >`).
    pub end_tag: Option<String>,
    /// How an element without content is closed.
    pub empty: Option<EmptyForm>,
    /// Raw (escaped) text content.
    pub text_raw: Option<String>,
    /// Column of the children if not `indent + 2`.
    pub child_indent: Option<u32>,
    /// Column of the end tag if not `indent`.
    pub end_indent: Option<u32>,
    /// Raw text between the start tag, the children and the end tag
    /// (`children + 1` entries) when it is not plain newline + indentation.
    pub gaps: Option<Vec<String>>,
}

/// How an element without content is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmptyForm {
    /// `<a />` (any whitespace before `/>` is kept in the raw start tag).
    SelfClose,
    /// `<a></a>`.
    Explicit,
}

impl Layout {
    pub(crate) fn hints(&self) -> Option<&LayoutHints> {
        self.0.as_deref()
    }
    pub(crate) fn hints_mut(&mut self) -> &mut LayoutHints {
        self.0.get_or_insert_with(Default::default)
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

impl PartialEq for Layout {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Layout {}
impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_some() {
            f.write_str("Layout(hints)")
        } else {
            f.write_str("Layout")
        }
    }
}

/// An XML attribute that is not modelled by a typed field (for example
/// `xml:space="preserve"` on the archive root), kept in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    /// Qualified attribute name.
    pub name: String,
    /// Unescaped value.
    pub value: String,
}

impl Attr {
    /// Creates an attribute.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Attr {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// One node of an archive tree.
///
/// The variants correspond to the constructs of the CODESYS archive
/// serialization:
///
/// | variant | XML | binary tag |
/// |---|---|---|
/// | [`Node::Scalar`] | `<Single Name Type>text</Single>` | `D0 … AD` / `D0 … 2D` |
/// | [`Node::Null`] | `<Null Name />` | `DA` |
/// | [`Node::Object`] | `<Single Name Type Method="IArchivable">fields</Single>` | `D0 … 1A` |
/// | [`Node::List`] | `<List Name Type>` / `<List2 Name>` | `06` |
/// | [`Node::Array`] | `<Array Name Type>` (items or base64 text) | `45` |
/// | [`Node::Dictionary`] | `<Dictionary Type Name>` / `<Dictionary2>` with `<Entry><Key/><Value/></Entry>` | `9A` |
/// | [`Node::Element`] | any other XML element (lossless fallback) | — |
///
/// Equality is structural: names, types, values, attribute sets and child
/// order are compared, XML formatting details are not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A scalar value.
    Scalar(Scalar),
    /// An explicit null.
    Null(Null),
    /// A nested object (class id in `ty`) with named fields in order.
    Object(Object),
    /// An `ArrayList`-like list.
    List(List),
    /// A typed array.
    Array(Array),
    /// A dictionary / hashtable.
    Dictionary(Dictionary),
    /// An XML element that is not an archive construct (e.g. `ExportFile`,
    /// `StructuredView`, or any irregular construct).
    Element(Element),
}

/// The kind of a [`Node`] without its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// [`Node::Scalar`]
    Scalar,
    /// [`Node::Null`]
    Null,
    /// [`Node::Object`]
    Object,
    /// [`Node::List`]
    List,
    /// [`Node::Array`]
    Array,
    /// [`Node::Dictionary`]
    Dictionary,
    /// [`Node::Element`]
    Element,
}

/// A scalar: `<Single Name="X" Type="int">5</Single>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scalar {
    /// Field name (`None` for list items, dictionary keys/values).
    pub name: Option<String>,
    /// Type name as written (`string`, `int`, `System.Guid`, enum class id …).
    /// The binary form uses `System.String` where XML uses `string`.
    pub ty: String,
    /// The value.
    pub value: Value,
    /// Additional XML attributes.
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// An explicit null: `<Null Name="X" />`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Null {
    /// Field name.
    pub name: Option<String>,
    /// Additional XML attributes.
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// A nested object: `<Single Name="X" Type="{guid}" Method="IArchivable">`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    /// Field name.
    pub name: Option<String>,
    /// Class id (`{guid}`) or .NET type name.
    pub ty: String,
    /// Serialization method attribute (always `IArchivable` in practice).
    pub method: String,
    /// Fields in serialization order.
    pub fields: Vec<Node>,
    /// Additional XML attributes (e.g. `xml:space`).
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// The XML element name of a [`List`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListKind {
    /// `<List Name Type>` (binary tag `06`).
    List,
    /// `<List2 Name>` (no element type; no binary form observed).
    List2,
}

/// A list: `<List Name="X" Type="System.Collections.ArrayList">items</List>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// XML element name.
    pub kind: ListKind,
    /// Field name.
    pub name: Option<String>,
    /// Collection type (absent for `List2`).
    pub ty: Option<String>,
    /// Items; their names are usually `None`.
    pub items: Vec<Node>,
    /// Additional XML attributes.
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// Content of an [`Array`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArrayContent {
    /// One node per element.
    Items(Vec<Node>),
    /// XML only: byte arrays are written as base64 text.
    Base64(String),
}

/// A typed array: `<Array Name="X" Type="System.Guid">items</Array>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Array {
    /// Field name.
    pub name: Option<String>,
    /// Element type.
    pub ty: String,
    /// Elements.
    pub content: ArrayContent,
    /// Additional XML attributes.
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// The XML element name of a [`Dictionary`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DictKind {
    /// `<Dictionary Type Name>` (binary tag `9A`).
    Dictionary,
    /// `<Dictionary2 Name>` (no binary form observed).
    Dictionary2,
}

/// A dictionary: `<Dictionary Type="…" Name="X"><Entry><Key>…</Key><Value>…</Value></Entry></Dictionary>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionary {
    /// XML element name.
    pub kind: DictKind,
    /// Field name.
    pub name: Option<String>,
    /// Dictionary type (absent for `Dictionary2`).
    pub ty: Option<String>,
    /// Entries in order.
    pub entries: Vec<Entry>,
    /// Additional XML attributes.
    pub extra_attrs: Vec<Attr>,
    pub(crate) layout: Layout,
}

/// One dictionary entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The key node (unnamed).
    pub key: Node,
    /// The value node (unnamed).
    pub value: Node,
    pub(crate) layout: EntryLayout,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EntryLayout {
    pub entry: Layout,
    pub key: Layout,
    pub value: Layout,
}

impl Entry {
    /// Creates an entry.
    pub fn new(key: Node, value: Node) -> Self {
        Entry {
            key,
            value,
            layout: EntryLayout::default(),
        }
    }
}

/// A generic XML element that is not an archive construct.
///
/// Leaf elements carry `text`; elements with child elements carry
/// `children` (text between children is layout and preserved separately).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    /// Tag name.
    pub tag: String,
    /// Attributes in document order.
    pub attrs: Vec<Attr>,
    /// Text content of a leaf element.
    pub text: String,
    /// Child elements.
    pub children: Vec<Node>,
    pub(crate) layout: Layout,
}

impl Element {
    /// Creates an element.
    pub fn new(tag: impl Into<String>) -> Self {
        Element {
            tag: tag.into(),
            attrs: Vec::new(),
            text: String::new(),
            children: Vec::new(),
            layout: Layout::default(),
        }
    }

    /// Value of attribute `name`.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str())
    }

    /// First child element with tag `tag`.
    pub fn child(&self, tag: &str) -> Option<&Element> {
        self.child_elements().find(|e| e.tag == tag)
    }

    /// Child elements that are generic [`Element`]s.
    pub fn child_elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|c| match c {
            Node::Element(e) => Some(e),
            _ => None,
        })
    }
}

impl Scalar {
    /// Creates a scalar with a text value.
    pub fn new(name: Option<&str>, ty: &str, value: Value) -> Self {
        Scalar {
            name: name.map(str::to_string),
            ty: ty.to_string(),
            value,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }
    }

    fn set_number_text(&mut self, text: String) -> Result<(), ValueError> {
        if let Some(p) = PrimType::from_type_name(&self.ty) {
            let typed = p.parse_text(&text).map_err(|_| ValueError::OutOfRange {
                ty: self.ty.clone(),
                value: text.clone(),
            })?;
            self.value = if self.value.is_primitive() {
                typed
            } else {
                Value::Text(text)
            };
        } else {
            self.value = Value::Text(text);
        }
        Ok(())
    }
}

fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::to_string)
}

impl Node {
    // ------------------------------------------------------------ constructors

    /// A scalar with a text value and an explicit type name.
    ///
    /// ```
    /// use visusys_archive::Node;
    /// let n = Node::scalar(Some("Id"), "long", "1649127785");
    /// assert_eq!(n.as_i64(), Some(1649127785));
    /// ```
    pub fn scalar(name: Option<&str>, ty: &str, text: impl Into<String>) -> Node {
        Node::Scalar(Scalar::new(name, ty, Value::Text(text.into())))
    }

    /// A `string` scalar (XML form).
    pub fn string(name: Option<&str>, s: impl Into<String>) -> Node {
        Node::scalar(name, "string", s)
    }

    /// An `int` scalar.
    pub fn int(name: Option<&str>, v: i32) -> Node {
        Node::scalar(name, "int", v.to_string())
    }

    /// A `uint` scalar.
    pub fn uint(name: Option<&str>, v: u32) -> Node {
        Node::scalar(name, "uint", v.to_string())
    }

    /// A `short` scalar.
    pub fn short(name: Option<&str>, v: i16) -> Node {
        Node::scalar(name, "short", v.to_string())
    }

    /// A `long` scalar.
    pub fn long(name: Option<&str>, v: i64) -> Node {
        Node::scalar(name, "long", v.to_string())
    }

    /// A `bool` scalar (`True`/`False`).
    pub fn bool(name: Option<&str>, v: bool) -> Node {
        Node::scalar(name, "bool", if v { "True" } else { "False" })
    }

    /// A `byte` scalar.
    pub fn byte(name: Option<&str>, v: u8) -> Node {
        Node::scalar(name, "byte", v.to_string())
    }

    /// A `System.Guid` scalar.
    pub fn guid(name: Option<&str>, g: Guid) -> Node {
        Node::scalar(name, "System.Guid", g.to_string())
    }

    /// An explicit null.
    pub fn null(name: Option<&str>) -> Node {
        Node::Null(Null {
            name: opt(name),
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        })
    }

    /// An object (`Method="IArchivable"`).
    pub fn object(name: Option<&str>, ty: &str, fields: Vec<Node>) -> Node {
        Node::Object(Object {
            name: opt(name),
            ty: ty.to_string(),
            method: "IArchivable".to_string(),
            fields,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        })
    }

    /// A `<List>` with a collection type.
    pub fn list(name: Option<&str>, ty: &str, items: Vec<Node>) -> Node {
        Node::List(List {
            kind: ListKind::List,
            name: opt(name),
            ty: Some(ty.to_string()),
            items,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        })
    }

    /// An `<Array>` with element type `elem_ty`.
    pub fn array(name: Option<&str>, elem_ty: &str, items: Vec<Node>) -> Node {
        Node::Array(Array {
            name: opt(name),
            ty: elem_ty.to_string(),
            content: ArrayContent::Items(items),
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        })
    }

    /// A `<Dictionary>`.
    pub fn dictionary(name: Option<&str>, ty: &str, entries: Vec<Entry>) -> Node {
        Node::Dictionary(Dictionary {
            kind: DictKind::Dictionary,
            name: opt(name),
            ty: Some(ty.to_string()),
            entries,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        })
    }

    // ------------------------------------------------------------ identity

    /// The node kind.
    pub fn kind(&self) -> NodeKind {
        match self {
            Node::Scalar(_) => NodeKind::Scalar,
            Node::Null(_) => NodeKind::Null,
            Node::Object(_) => NodeKind::Object,
            Node::List(_) => NodeKind::List,
            Node::Array(_) => NodeKind::Array,
            Node::Dictionary(_) => NodeKind::Dictionary,
            Node::Element(_) => NodeKind::Element,
        }
    }

    /// The field name (`Name` attribute); for generic elements the value of
    /// a `Name` attribute, if any.
    pub fn name(&self) -> Option<&str> {
        match self {
            Node::Scalar(n) => n.name.as_deref(),
            Node::Null(n) => n.name.as_deref(),
            Node::Object(n) => n.name.as_deref(),
            Node::List(n) => n.name.as_deref(),
            Node::Array(n) => n.name.as_deref(),
            Node::Dictionary(n) => n.name.as_deref(),
            Node::Element(e) => e.attr("Name"),
        }
    }

    /// Sets the field name. Has no effect on generic elements.
    pub fn set_name(&mut self, name: Option<&str>) {
        let n = opt(name);
        match self {
            Node::Scalar(x) => x.name = n,
            Node::Null(x) => x.name = n,
            Node::Object(x) => x.name = n,
            Node::List(x) => x.name = n,
            Node::Array(x) => x.name = n,
            Node::Dictionary(x) => x.name = n,
            Node::Element(_) => {}
        }
    }

    /// The `Type` attribute (class id, .NET type, array element type).
    pub fn type_name(&self) -> Option<&str> {
        match self {
            Node::Scalar(n) => Some(&n.ty),
            Node::Null(_) => None,
            Node::Object(n) => Some(&n.ty),
            Node::List(n) => n.ty.as_deref(),
            Node::Array(n) => Some(&n.ty),
            Node::Dictionary(n) => n.ty.as_deref(),
            Node::Element(e) => e.attr("Type"),
        }
    }

    /// `true` for [`Node::Null`].
    pub fn is_null(&self) -> bool {
        matches!(self, Node::Null(_))
    }

    // ------------------------------------------------------------ navigation

    /// Child nodes: object fields, list/array items or element children.
    /// Empty for scalars, nulls, dictionaries and base64 arrays.
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Object(o) => &o.fields,
            Node::List(l) => &l.items,
            Node::Array(a) => match &a.content {
                ArrayContent::Items(v) => v,
                ArrayContent::Base64(_) => &[],
            },
            Node::Element(e) => &e.children,
            _ => &[],
        }
    }

    /// Mutable child vector (see [`children`](Self::children)); `None` for
    /// nodes without one.
    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Node::Object(o) => Some(&mut o.fields),
            Node::List(l) => Some(&mut l.items),
            Node::Array(a) => match &mut a.content {
                ArrayContent::Items(v) => Some(v),
                ArrayContent::Base64(_) => None,
            },
            Node::Element(e) => Some(&mut e.children),
            _ => None,
        }
    }

    /// Alias of [`children`](Self::children) for lists and arrays.
    pub fn items(&self) -> &[Node] {
        self.children()
    }

    /// The first field (child) named `name`.
    ///
    /// ```
    /// use visusys_archive::Node;
    /// let o = Node::object(None, "{x}", vec![Node::int(Some("A"), 1)]);
    /// assert_eq!(o.field("A").and_then(Node::as_i32), Some(1));
    /// assert!(o.field("B").is_none());
    /// ```
    pub fn field(&self, name: &str) -> Option<&Node> {
        self.children().iter().find(|c| c.name() == Some(name))
    }

    /// Mutable access to the first field named `name`.
    pub fn field_mut(&mut self, name: &str) -> Option<&mut Node> {
        self.children_mut()?
            .iter_mut()
            .find(|c| c.name() == Some(name))
    }

    /// Dictionary entries (empty for other nodes).
    pub fn entries(&self) -> &[Entry] {
        match self {
            Node::Dictionary(d) => &d.entries,
            _ => &[],
        }
    }

    /// Mutable dictionary entries.
    pub fn entries_mut(&mut self) -> Option<&mut Vec<Entry>> {
        match self {
            Node::Dictionary(d) => Some(&mut d.entries),
            _ => None,
        }
    }

    /// Looks up a dictionary value by the text of its (scalar) key.
    ///
    /// ```
    /// use visusys_archive::{Entry, Node};
    /// let d = Node::dictionary(Some("D"), "System.Collections.Hashtable",
    ///     vec![Entry::new(Node::string(None, "OnMouseClick"), Node::null(None))]);
    /// assert!(d.dict_get("OnMouseClick").unwrap().is_null());
    /// ```
    pub fn dict_get(&self, key: &str) -> Option<&Node> {
        self.entries()
            .iter()
            .find(|e| e.key.value().is_some_and(|v| v.to_text() == key))
            .map(|e| &e.value)
    }

    /// Mutable variant of [`dict_get`](Self::dict_get).
    pub fn dict_get_mut(&mut self, key: &str) -> Option<&mut Node> {
        self.entries_mut()?
            .iter_mut()
            .find(|e| e.key.value().is_some_and(|v| v.to_text() == key))
            .map(|e| &mut e.value)
    }

    /// Path lookup. Segments are separated by `/`; a segment is a field name,
    /// a field name followed by `[n]` (n-th child of that field), a bare
    /// `[n]` (n-th child), or `{key}` (dictionary value by key text).
    ///
    /// ```
    /// use visusys_archive::Node;
    /// let o = Node::object(None, "{x}", vec![
    ///     Node::list(Some("L"), "System.Collections.ArrayList", vec![Node::int(None, 7)]),
    /// ]);
    /// assert_eq!(o.at("L[0]").and_then(Node::as_i32), Some(7));
    /// assert_eq!(o.at("L/[0]").and_then(Node::as_i32), Some(7));
    /// ```
    pub fn at(&self, path: &str) -> Option<&Node> {
        let mut cur = self;
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            cur = step(cur, seg)?;
        }
        Some(cur)
    }

    /// Mutable variant of [`at`](Self::at).
    pub fn at_mut(&mut self, path: &str) -> Option<&mut Node> {
        let mut cur = self;
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            cur = step_mut(cur, seg)?;
        }
        Some(cur)
    }

    /// Calls `f` for this node and every descendant (pre-order; dictionary
    /// keys before values).
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node)) {
        f(self);
        match self {
            Node::Dictionary(d) => {
                for e in &d.entries {
                    e.key.walk(f);
                    e.value.walk(f);
                }
            }
            _ => {
                for c in self.children() {
                    c.walk(f);
                }
            }
        }
    }

    /// Number of nodes in this subtree (including dictionary keys/values).
    pub fn count_nodes(&self) -> usize {
        let mut n = 0;
        self.walk(&mut |_| n += 1);
        n
    }

    // ------------------------------------------------------------ values

    /// The scalar value.
    pub fn value(&self) -> Option<&Value> {
        match self {
            Node::Scalar(s) => Some(&s.value),
            _ => None,
        }
    }

    /// Text of a scalar (XML form, binary string references) or of a leaf
    /// generic element.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::Scalar(s) => s.value.as_text(),
            Node::Element(e) if e.children.is_empty() => Some(&e.text),
            _ => None,
        }
    }

    /// Boolean value (`True`/`False` or binary bool).
    pub fn as_bool(&self) -> Option<bool> {
        self.value()?.as_bool()
    }

    /// Value as `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        self.value()?.as_i64()
    }

    /// Value as `u64`.
    pub fn as_u64(&self) -> Option<u64> {
        self.value()?.as_u64()
    }

    /// Value as `i32` (range-checked).
    pub fn as_i32(&self) -> Option<i32> {
        self.as_i64().and_then(|v| i32::try_from(v).ok())
    }

    /// Value as `u32` (range-checked).
    pub fn as_u32(&self) -> Option<u32> {
        self.as_u64().and_then(|v| u32::try_from(v).ok())
    }

    /// Value as `i16` (range-checked).
    pub fn as_i16(&self) -> Option<i16> {
        self.as_i64().and_then(|v| i16::try_from(v).ok())
    }

    /// Value as `u8` (range-checked).
    pub fn as_u8(&self) -> Option<u8> {
        self.as_u64().and_then(|v| u8::try_from(v).ok())
    }

    /// Value as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        self.value()?.as_f64()
    }

    /// Value as [`Guid`].
    pub fn as_guid(&self) -> Option<Guid> {
        self.value()?.as_guid()
    }

    fn scalar_mut(&mut self) -> Result<&mut Scalar, ValueError> {
        match self {
            Node::Scalar(s) => Ok(s),
            _ => Err(ValueError::NotScalar),
        }
    }

    /// Replaces the scalar value as-is.
    pub fn set_value(&mut self, v: Value) -> Result<(), ValueError> {
        self.scalar_mut()?.value = v;
        Ok(())
    }

    /// Sets a text value (strings, enum member names, expressions).
    pub fn set_str(&mut self, s: impl Into<String>) -> Result<(), ValueError> {
        self.scalar_mut()?.value = Value::Text(s.into());
        Ok(())
    }

    /// Sets an integer, range-checked against the node's declared type
    /// (`short`, `int`, `uint`, …). The representation (text or typed) of
    /// the current value is kept.
    ///
    /// ```
    /// use visusys_archive::Node;
    /// let mut n = Node::short(Some("H"), 1);
    /// n.set_i64(300).unwrap();
    /// assert_eq!(n.as_i16(), Some(300));
    /// assert!(n.set_i64(70000).is_err());
    /// ```
    pub fn set_i64(&mut self, v: i64) -> Result<(), ValueError> {
        self.scalar_mut()?.set_number_text(v.to_string())
    }

    /// Sets an unsigned integer (see [`set_i64`](Self::set_i64)).
    pub fn set_u64(&mut self, v: u64) -> Result<(), ValueError> {
        self.scalar_mut()?.set_number_text(v.to_string())
    }

    /// Sets an `i32` (see [`set_i64`](Self::set_i64)).
    pub fn set_i32(&mut self, v: i32) -> Result<(), ValueError> {
        self.set_i64(i64::from(v))
    }

    /// Sets a `u32` (see [`set_i64`](Self::set_i64)).
    pub fn set_u32(&mut self, v: u32) -> Result<(), ValueError> {
        self.set_u64(u64::from(v))
    }

    /// Sets a floating point value.
    pub fn set_f64(&mut self, v: f64) -> Result<(), ValueError> {
        let text = Value::F64(v).to_text().into_owned();
        self.scalar_mut()?.set_number_text(text)
    }

    /// Sets a boolean (`True`/`False`).
    pub fn set_bool(&mut self, v: bool) -> Result<(), ValueError> {
        let s = self.scalar_mut()?;
        s.value = if s.value.is_primitive() {
            Value::Bool(v)
        } else {
            Value::Text(if v { "True" } else { "False" }.to_string())
        };
        Ok(())
    }

    /// Sets a GUID value (text form unless the value is a raw binary GUID).
    pub fn set_guid(&mut self, g: Guid) -> Result<(), ValueError> {
        let s = self.scalar_mut()?;
        s.value = if matches!(s.value, Value::Guid(_)) {
            Value::Guid(g)
        } else {
            Value::Text(g.to_string())
        };
        Ok(())
    }

    // ------------------------------------------------------------ dump

    /// A stable, indented, human readable dump of the tree (used by
    /// snapshot tests). Same as the [`fmt::Display`] output.
    pub fn dump(&self) -> String {
        self.to_string()
    }

    fn dump_into(&self, f: &mut fmt::Formatter<'_>, depth: usize) -> fmt::Result {
        let pad = "  ".repeat(depth);
        let name = self.name().unwrap_or("-");
        match self {
            Node::Scalar(s) => writeln!(f, "{pad}{name} : {} = {:?}", s.ty, s.value),
            Node::Null(_) => writeln!(f, "{pad}{name} = null"),
            Node::Object(o) => {
                writeln!(f, "{pad}{name} : {} {{{}}}", o.ty, o.fields.len())?;
                for c in &o.fields {
                    c.dump_into(f, depth + 1)?;
                }
                Ok(())
            }
            Node::List(l) => {
                let tag = match l.kind {
                    ListKind::List => "List",
                    ListKind::List2 => "List2",
                };
                writeln!(
                    f,
                    "{pad}{name} : {tag} {} [{}]",
                    l.ty.as_deref().unwrap_or("-"),
                    l.items.len()
                )?;
                for c in &l.items {
                    c.dump_into(f, depth + 1)?;
                }
                Ok(())
            }
            Node::Array(a) => match &a.content {
                ArrayContent::Items(items) => {
                    writeln!(f, "{pad}{name} : Array {} [{}]", a.ty, items.len())?;
                    for c in items {
                        c.dump_into(f, depth + 1)?;
                    }
                    Ok(())
                }
                ArrayContent::Base64(t) => {
                    writeln!(f, "{pad}{name} : Array {} base64 {:?}", a.ty, t)
                }
            },
            Node::Dictionary(d) => {
                let tag = match d.kind {
                    DictKind::Dictionary => "Dictionary",
                    DictKind::Dictionary2 => "Dictionary2",
                };
                writeln!(
                    f,
                    "{pad}{name} : {tag} {} [{}]",
                    d.ty.as_deref().unwrap_or("-"),
                    d.entries.len()
                )?;
                for e in &d.entries {
                    writeln!(f, "{pad}  key:")?;
                    e.key.dump_into(f, depth + 2)?;
                    writeln!(f, "{pad}  value:")?;
                    e.value.dump_into(f, depth + 2)?;
                }
                Ok(())
            }
            Node::Element(e) => {
                write!(f, "{pad}<{}", e.tag)?;
                for a in &e.attrs {
                    write!(f, " {}={:?}", a.name, a.value)?;
                }
                if e.children.is_empty() {
                    writeln!(f, "> {:?}", e.text)
                } else {
                    writeln!(f, ">")?;
                    for c in &e.children {
                        c.dump_into(f, depth + 1)?;
                    }
                    Ok(())
                }
            }
        }
    }

    pub(crate) fn layout(&self) -> &Layout {
        match self {
            Node::Scalar(n) => &n.layout,
            Node::Null(n) => &n.layout,
            Node::Object(n) => &n.layout,
            Node::List(n) => &n.layout,
            Node::Array(n) => &n.layout,
            Node::Dictionary(n) => &n.layout,
            Node::Element(n) => &n.layout,
        }
    }

    pub(crate) fn layout_mut(&mut self) -> &mut Layout {
        match self {
            Node::Scalar(n) => &mut n.layout,
            Node::Null(n) => &mut n.layout,
            Node::Object(n) => &mut n.layout,
            Node::List(n) => &mut n.layout,
            Node::Array(n) => &mut n.layout,
            Node::Dictionary(n) => &mut n.layout,
            Node::Element(n) => &mut n.layout,
        }
    }

    /// Number of elements in this subtree that carry XML layout hints, i.e.
    /// where the source deviated from canonical CODESYS formatting
    /// (diagnostic; dictionary `Entry`/`Key`/`Value` elements included).
    pub fn count_layout_hints(&self) -> usize {
        let mut n = 0;
        self.walk(&mut |x| {
            n += usize::from(!x.layout().is_empty());
            if let Node::Dictionary(d) = x {
                for e in &d.entries {
                    let l = &e.layout;
                    n += [&l.entry, &l.key, &l.value]
                        .iter()
                        .filter(|l| !l.is_empty())
                        .count();
                }
            }
        });
        n
    }

    /// Removes all recorded XML layout hints from this subtree, so that the
    /// XML writer produces canonical CODESYS formatting for it.
    pub fn clear_layout(&mut self) {
        *self.layout_mut() = Layout::default();
        if let Node::Dictionary(d) = self {
            for e in &mut d.entries {
                e.layout = EntryLayout::default();
                e.key.clear_layout();
                e.value.clear_layout();
            }
        } else if let Some(c) = self.children_mut() {
            for n in c {
                n.clear_layout();
            }
        }
    }

    /// Overrides the column at which this element's children are written
    /// (default: own column + 2). Used for the layouts of cts project-view
    /// files and `.export` files, see [`crate::xml::XmlDocument`].
    pub fn set_child_indent(&mut self, column: Option<u32>) {
        let l = self.layout_mut();
        l.hints_mut().child_indent = column;
    }

    /// Overrides the column of this element's end tag (default: own column).
    pub fn set_end_indent(&mut self, column: Option<u32>) {
        let l = self.layout_mut();
        l.hints_mut().end_indent = column;
    }

    pub(crate) fn set_gaps(&mut self, gaps: Option<Vec<String>>) {
        self.layout_mut().hints_mut().gaps = gaps;
    }
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.dump_into(f, 0)
    }
}

fn parse_seg(seg: &str) -> (&str, Option<usize>, Option<&str>) {
    if let Some(k) = seg.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        return ("", None, Some(k));
    }
    if let Some(open) = seg.rfind('[')
        && seg.ends_with(']')
        && let Ok(i) = seg[open + 1..seg.len() - 1].parse::<usize>()
    {
        return (&seg[..open], Some(i), None);
    }
    (seg, None, None)
}

fn step<'a>(cur: &'a Node, seg: &str) -> Option<&'a Node> {
    let (name, idx, key) = parse_seg(seg);
    if let Some(k) = key {
        return cur.dict_get(k);
    }
    let base = if name.is_empty() {
        cur
    } else {
        cur.field(name)?
    };
    match idx {
        Some(i) => base.children().get(i),
        None => Some(base),
    }
}

fn step_mut<'a>(cur: &'a mut Node, seg: &str) -> Option<&'a mut Node> {
    let (name, idx, key) = parse_seg(seg);
    if let Some(k) = key {
        return cur.dict_get_mut(k);
    }
    let base = if name.is_empty() {
        cur
    } else {
        cur.field_mut(name)?
    };
    match idx {
        Some(i) => base.children_mut()?.get_mut(i),
        None => Some(base),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Node {
        Node::object(
            Some("Elem"),
            "{f86c2928-8614-4cca-824b-e819ac4d58c4}",
            vec![
                Node::string(Some("VisualElementName"), "Rectangle"),
                Node::list(
                    Some("Items"),
                    "System.Collections.ArrayList",
                    vec![Node::int(None, 1), Node::int(None, 2)],
                ),
                Node::dictionary(
                    Some("D"),
                    "System.Collections.Hashtable",
                    vec![Entry::new(Node::string(None, "k"), Node::bool(None, true))],
                ),
                Node::null(Some("TabOrder")),
            ],
        )
    }

    #[test]
    fn navigation() {
        let n = sample();
        assert_eq!(
            n.at("VisualElementName").unwrap().as_str(),
            Some("Rectangle")
        );
        assert_eq!(n.at("Items[1]").unwrap().as_i32(), Some(2));
        assert_eq!(n.at("D/{k}").unwrap().as_bool(), Some(true));
        assert!(n.at("Items[5]").is_none());
        assert!(n.at("TabOrder").unwrap().is_null());
        assert_eq!(n.count_nodes(), 9);
    }

    #[test]
    fn editing_and_equality() {
        let mut n = sample();
        let c = n.clone();
        assert_eq!(n, c);
        n.at_mut("Items[0]").unwrap().set_i32(42).unwrap();
        assert_ne!(n, c);
        assert_eq!(n.at("Items[0]").unwrap().as_i32(), Some(42));
        assert!(n.at_mut("Items").unwrap().set_i32(1).is_err());
        let mut b = Node::byte(None, 1);
        assert!(b.set_i64(256).is_err());
        b.set_guid(Guid::NIL).unwrap();
        assert_eq!(b.as_guid(), Some(Guid::NIL));
    }

    #[test]
    fn dump_is_stable() {
        let d = sample().dump();
        assert_eq!(
            d,
            "Elem : {f86c2928-8614-4cca-824b-e819ac4d58c4} {4}\n  VisualElementName : string = \"Rectangle\"\n  Items : List System.Collections.ArrayList [2]\n    - : int = \"1\"\n    - : int = \"2\"\n  D : Dictionary System.Collections.Hashtable [1]\n    key:\n      - : string = \"k\"\n    value:\n      - : bool = \"True\"\n  TabOrder = null\n"
        );
    }
}
