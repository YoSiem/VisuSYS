//! [`PropValue`]: the typed view of a member value, and the codecs between
//! it and the archive shapes CODESYS uses (colours in three forms, fonts in
//! three forms, the positional gradient list).
//!
//! Reading accepts every historic shape; writing produces the current
//! (ElementVersion 1 / 3.5.22.30) shape, editing existing structures in
//! place where possible so that unknown fields survive.

use serde::{Deserialize, Serialize};
use visusys_archive::{Node, Value};

use crate::ids::class;
use crate::tree::{self, Form};

/// Stored width of an integer member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IntWidth {
    /// `sbyte`
    I8,
    /// `byte`
    U8,
    /// `short`
    I16,
    /// `ushort`
    U16,
    /// `int`
    I32,
    /// `uint`
    U32,
    /// `long`
    I64,
    /// `ulong`
    U64,
}

impl IntWidth {
    /// Maps an archive type name.
    pub fn from_type_name(ty: &str) -> Option<IntWidth> {
        Some(match ty {
            "sbyte" => IntWidth::I8,
            "byte" => IntWidth::U8,
            "short" => IntWidth::I16,
            "ushort" => IntWidth::U16,
            "int" => IntWidth::I32,
            "uint" => IntWidth::U32,
            "long" => IntWidth::I64,
            "ulong" => IntWidth::U64,
            _ => return None,
        })
    }

    /// The archive type name.
    pub fn type_name(self) -> &'static str {
        match self {
            IntWidth::I8 => "sbyte",
            IntWidth::U8 => "byte",
            IntWidth::I16 => "short",
            IntWidth::U16 => "ushort",
            IntWidth::I32 => "int",
            IntWidth::U32 => "uint",
            IntWidth::I64 => "long",
            IntWidth::U64 => "ulong",
        }
    }

    /// Inclusive value range.
    pub fn range(self) -> (i64, i64) {
        match self {
            IntWidth::I8 => (i64::from(i8::MIN), i64::from(i8::MAX)),
            IntWidth::U8 => (0, i64::from(u8::MAX)),
            IntWidth::I16 => (i64::from(i16::MIN), i64::from(i16::MAX)),
            IntWidth::U16 => (0, i64::from(u16::MAX)),
            IntWidth::I32 => (i64::from(i32::MIN), i64::from(i32::MAX)),
            IntWidth::U32 => (0, i64::from(u32::MAX)),
            IntWidth::I64 => (i64::MIN, i64::MAX),
            IntWidth::U64 => (0, i64::MAX),
        }
    }
}

/// A colour value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorValue {
    /// A literal `0xAARRGGBB` (stored as `uint`).
    Argb(u32),
    /// A named style colour (`BasicElement-Fill-Color`) with the cached
    /// value CODESYS stored next to it (used when the style lacks the name).
    Named {
        /// Canonical style colour name.
        name: String,
        /// Cached ARGB value.
        cached: u32,
    },
    /// The legacy single-item list form (`List[uint]`), read only; written
    /// back as [`ColorValue::Argb`].
    Legacy(u32),
}

impl ColorValue {
    /// The effective ARGB value: named colours are resolved through `lookup`
    /// (a style), falling back to the cached value.
    pub fn resolve(&self, lookup: &dyn Fn(&str) -> Option<u32>) -> u32 {
        match self {
            ColorValue::Argb(v) | ColorValue::Legacy(v) => *v,
            ColorValue::Named { name, cached } => lookup(name).unwrap_or(*cached),
        }
    }

    /// The literal or cached value without a style.
    pub fn argb(&self) -> u32 {
        self.resolve(&|_| None)
    }
}

/// A font value.
///
/// Sizes are **pixels** (verified: the IDE font dialog shows points, 12 pt
/// is stored as 16). `style` holds the `System.Drawing.FontStyle` bits:
/// 1 bold, 2 italic, 4 underline, 8 strikeout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontValue {
    /// Named style font (`Font-Standard`) — `Some` writes a NamedStyleFont
    /// (the style wins in CODESYS), `None` an explicit FontDescription.
    pub style_name: Option<String>,
    /// Font family.
    pub family: String,
    /// Size in pixels.
    pub size: i32,
    /// Style bits.
    pub style: u32,
    /// `AdditionalFontStyle`.
    pub additional_style: u16,
    /// Font colour: explicit ARGB or named style colour. Writing an explicit
    /// colour clears the named colour (CODESYS ignores an explicit colour
    /// while a named one is set).
    pub color: ColorValue,
    /// `DisplayName`.
    pub display_name: String,
    /// `ScriptIdentification`.
    pub script: i32,
    /// `DoubleFontSize`.
    pub double_size: f64,
    /// `true` if read from the legacy list form.
    pub legacy: bool,
}

impl FontValue {
    /// `true` if bold.
    pub fn bold(&self) -> bool {
        self.style & 1 != 0
    }
    /// `true` if italic.
    pub fn italic(&self) -> bool {
        self.style & 2 != 0
    }
    /// `true` if underlined.
    pub fn underline(&self) -> bool {
        self.style & 4 != 0
    }
    /// `true` if struck out.
    pub fn strikeout(&self) -> bool {
        self.style & 8 != 0
    }
}

/// The gradient (`m_GradientData`, positional list of 9 items).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    /// First colour.
    pub color1: ColorValue,
    /// Second colour.
    pub color2: ColorValue,
    /// Angle in degrees (0 = left→right, 90 = top→bottom).
    pub angle: i32,
    /// Centre X in percent of the box (radial).
    pub center_x: i32,
    /// Centre Y in percent of the box (radial).
    pub center_y: i32,
    /// 0 linear, 1 radial, 2 axial.
    pub kind: i32,
    /// `true` = one-colour mode (stored 1), `false` = two colours (0).
    pub one_color: bool,
    /// Brightness (one-colour mode).
    pub brightness: i32,
    /// Brightness colour.
    pub color_bright: ColorValue,
}

impl Default for Gradient {
    fn default() -> Self {
        Gradient {
            color1: ColorValue::Argb(0xFFFF_FFFF),
            color2: ColorValue::Argb(0xFF00_0000),
            angle: 0,
            center_x: 0,
            center_y: 0,
            kind: 0,
            one_color: false,
            brightness: 0,
            color_bright: ColorValue::Argb(0xFF00_0000),
        }
    }
}

/// An integer point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    /// X.
    pub x: i32,
    /// Y.
    pub y: i32,
}

impl Point {
    /// Creates a point.
    pub fn new(x: i32, y: i32) -> Self {
        Point { x, y }
    }
}

/// The typed view of a member value.
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    /// The member is not present.
    Unset,
    /// An integer with its stored width.
    Int {
        /// Value.
        value: i64,
        /// Stored width.
        width: IntWidth,
    },
    /// A floating point literal.
    Float(f64),
    /// A boolean literal.
    Bool(bool),
    /// A literal string (texts, image ids, …).
    Text(String),
    /// An IEC expression (variable, ST expression); empty = unset.
    Expression(String),
    /// An enumeration member name (validated against the schema).
    Enum(String),
    /// A colour.
    Color(ColorValue),
    /// A font.
    Font(FontValue),
    /// A gradient.
    Gradient(Gradient),
    /// The points of a polygon / polyline / Bézier / line.
    Points(Vec<Point>),
    /// Anything else: the raw `Value` node.
    Raw(Node),
}

impl PropValue {
    /// An `int` value.
    pub fn int(v: i64) -> Self {
        PropValue::Int {
            value: v,
            width: IntWidth::I32,
        }
    }

    /// Integer content of numeric variants.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            PropValue::Int { value, .. } => Some(*value),
            PropValue::Float(f) => Some(f.round() as i64),
            PropValue::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    /// Text content of string variants.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            PropValue::Text(s) | PropValue::Expression(s) | PropValue::Enum(s) => Some(s),
            _ => None,
        }
    }

    /// `true` for [`PropValue::Raw`].
    pub fn is_raw(&self) -> bool {
        matches!(self, PropValue::Raw(_))
    }
}

// ---------------------------------------------------------------- colours

fn argb_of_scalar(n: &Node) -> Option<u32> {
    let v = n.as_i64()?;
    Some((v & 0xFFFF_FFFF) as u32)
}

/// Decodes a NamedStyleColor object.
fn named_color(obj: &Node) -> Option<ColorValue> {
    if obj.type_name() != Some(class::NAMED_COLOR) {
        return None;
    }
    let name = tree::field_str(obj, "CanonicalName")?.to_string();
    let cached = obj.field("Color").and_then(argb_of_scalar).unwrap_or(0);
    Some(ColorValue::Named { name, cached })
}

/// Decodes a colour from any of its shapes: scalar ARGB, `List[uint]`,
/// `List[NamedStyleColor]` or a bare NamedStyleColor object.
pub fn decode_color(n: &Node) -> Option<ColorValue> {
    match n {
        Node::Scalar(_) => argb_of_scalar(n).map(ColorValue::Argb),
        Node::Object(_) => named_color(n),
        Node::List(l) if l.items.len() == 1 => {
            let item = &l.items[0];
            match item {
                Node::Scalar(_) => argb_of_scalar(item).map(ColorValue::Legacy),
                Node::Object(_) => named_color(item),
                _ => None,
            }
        }
        _ => None,
    }
}

fn named_color_object(form: Form, name: Option<&str>, cname: &str, cached: u32) -> Node {
    form.adapt(Node::object(
        name,
        class::NAMED_COLOR,
        vec![
            Node::int(Some("Color"), cached as i32),
            Node::string(Some("CanonicalName"), cname),
        ],
    ))
}

/// Encodes a colour as a member value (current shape: `uint` scalar or
/// `List[NamedStyleColor]`).
pub fn encode_color(c: &ColorValue, form: Form) -> Node {
    match c {
        ColorValue::Argb(v) | ColorValue::Legacy(v) => {
            tree::scalar(form, Some("Value"), "uint", v.to_string())
        }
        ColorValue::Named { name, cached } => form.adapt(Node::list(
            Some("Value"),
            "System.Collections.ArrayList",
            vec![named_color_object(form, None, name, *cached)],
        )),
    }
}

/// Encodes a colour for an object slot (gradient item, font `NamedColor`):
/// `uint` scalar or bare NamedStyleColor object.
fn encode_color_item(c: &ColorValue, form: Form, name: Option<&str>) -> Node {
    match c {
        ColorValue::Argb(v) | ColorValue::Legacy(v) => {
            tree::scalar(form, name, "uint", v.to_string())
        }
        ColorValue::Named { name: n, cached } => named_color_object(form, name, n, *cached),
    }
}

// ---------------------------------------------------------------- fonts

/// Decodes a font from the FontDescription / NamedStyleFont list or the
/// legacy positional list.
pub fn decode_font(n: &Node) -> Option<FontValue> {
    let items = match n {
        Node::List(l) => &l.items,
        _ => return None,
    };
    if let Some(obj) = items.first().filter(|o| {
        matches!(
            o.type_name(),
            Some(class::FONT_DESCRIPTION) | Some(class::NAMED_FONT)
        )
    }) {
        let i = |f: &str| obj.field(f).and_then(Node::as_i64);
        let s = |f: &str| tree::field_str(obj, f).unwrap_or("").to_string();
        let named = obj.field("NamedColor").and_then(named_color);
        let explicit = obj.field("ExplicitColor").and_then(argb_of_scalar);
        let color = named.unwrap_or(ColorValue::Argb(explicit.unwrap_or(0xFF00_0000)));
        let style_name = if obj.type_name() == Some(class::NAMED_FONT) {
            tree::field_str(obj, "CanonicalName")
                .filter(|c| !c.is_empty())
                .map(str::to_string)
        } else {
            None
        };
        return Some(FontValue {
            style_name,
            family: s("FontName"),
            size: i("FontSize").unwrap_or(12) as i32,
            style: i("FontStyle").unwrap_or(0) as u32,
            additional_style: i("AdditionalFontStyle").unwrap_or(0) as u16,
            color,
            display_name: s("DisplayName"),
            script: i("ScriptIdentification").unwrap_or(0) as i32,
            double_size: obj
                .field("DoubleFontSize")
                .and_then(Node::as_f64)
                .unwrap_or(0.0),
            legacy: false,
        });
    }
    // legacy: [string name, float size, uint flags, byte charset, uint colour]
    if items.len() >= 3 && items[0].as_str().is_some() {
        return Some(FontValue {
            style_name: None,
            family: items[0].as_str().unwrap_or("").to_string(),
            size: items[1].as_f64().map(|f| f.round() as i32).unwrap_or(12),
            style: items[2].as_u64().unwrap_or(0) as u32,
            additional_style: 0,
            color: items
                .get(4)
                .and_then(argb_of_scalar)
                .map(ColorValue::Argb)
                .unwrap_or(ColorValue::Argb(0xFF00_0000)),
            display_name: String::new(),
            script: 0,
            double_size: 0.0,
            legacy: true,
        });
    }
    None
}

fn font_class(f: &FontValue) -> &'static str {
    if f.style_name.is_some() {
        class::NAMED_FONT
    } else {
        class::FONT_DESCRIPTION
    }
}

fn fresh_font_object(f: &FontValue, form: Form) -> Node {
    let explicit = f.color.argb() as i32;
    let named = match &f.color {
        ColorValue::Named { name, cached } => {
            named_color_object(form, Some("NamedColor"), name, *cached)
        }
        _ => Node::null(Some("NamedColor")),
    };
    let mut fields = vec![
        Node::int(Some("FontStyle"), f.style as i32),
        Node::scalar(
            Some("AdditionalFontStyle"),
            "ushort",
            f.additional_style.to_string(),
        ),
        Node::int(Some("ExplicitColor"), explicit),
    ];
    if let Some(c) = &f.style_name {
        fields.push(Node::string(Some("CanonicalName"), c.as_str()));
    }
    fields.extend([
        Node::string(Some("FontName"), f.family.as_str()),
        Node::string(Some("DisplayName"), f.display_name.as_str()),
        Node::int(Some("FontSize"), f.size),
        Node::int(Some("ScriptIdentification"), f.script),
        Node::scalar(
            Some("DoubleFontSize"),
            "double",
            Value::F64(f.double_size).to_text().into_owned(),
        ),
    ]);
    let mut obj = form.adapt(Node::object(None, font_class(f), fields));
    if let Some(c) = obj.children_mut() {
        c.push(named);
    }
    obj
}

/// Encodes a font as a member value. If `old` holds a font object of the
/// same class, it is edited in place (unknown fields survive); otherwise a
/// fresh `List[FontDescription|NamedStyleFont]` is written.
pub fn encode_font(f: &FontValue, form: Form, old: Option<&Node>) -> Node {
    let cls = font_class(f);
    if let Some(Node::List(l)) = old
        && l.items.len() == 1
        && l.items[0].type_name() == Some(cls)
    {
        let mut list = Node::List(l.clone());
        if let Some(obj) = list.children_mut().and_then(|c| c.first_mut()) {
            tree::set_field_i64(obj, "FontStyle", i64::from(f.style), form);
            tree::set_field_i64(
                obj,
                "AdditionalFontStyle",
                i64::from(f.additional_style),
                form,
            );
            if !matches!(f.color, ColorValue::Named { .. }) {
                tree::set_field_i64(obj, "ExplicitColor", i64::from(f.color.argb() as i32), form);
            }
            if let Some(c) = &f.style_name {
                tree::set_field_str(obj, "CanonicalName", c, form);
            }
            tree::set_field_str(obj, "FontName", &f.family, form);
            tree::set_field_str(obj, "DisplayName", &f.display_name, form);
            tree::set_field_i64(obj, "FontSize", i64::from(f.size), form);
            tree::set_field_i64(obj, "ScriptIdentification", i64::from(f.script), form);
            if let Some(d) = obj.field_mut("DoubleFontSize")
                && d.as_f64() != Some(f.double_size)
            {
                let _ = d.set_f64(f.double_size);
            }
            let named = match &f.color {
                ColorValue::Named { name, cached } => {
                    named_color_object(form, Some("NamedColor"), name, *cached)
                }
                _ => Node::null(Some("NamedColor")),
            };
            if let Some(nc) = obj.field_mut("NamedColor") {
                if *nc != named {
                    *nc = named;
                }
            } else if let Some(c) = obj.children_mut() {
                c.push(named);
            }
        }
        list.set_name(Some("Value"));
        return list;
    }
    form.adapt(Node::list(
        Some("Value"),
        "System.Collections.ArrayList",
        vec![fresh_font_object(f, form)],
    ))
}

// ---------------------------------------------------------------- gradient

/// Decodes the positional gradient list.
pub fn decode_gradient(n: &Node) -> Option<Gradient> {
    let items = match n {
        Node::List(l) if l.items.len() >= 8 => &l.items,
        _ => return None,
    };
    let c = |i: usize| items.get(i).and_then(decode_color);
    let i = |k: usize| items.get(k).and_then(Node::as_i64).unwrap_or(0) as i32;
    Some(Gradient {
        color1: c(0)?,
        color2: c(1)?,
        angle: i(2),
        center_x: i(3),
        center_y: i(4),
        kind: i(5),
        one_color: i(6) != 0,
        brightness: i(7),
        color_bright: c(8).unwrap_or(ColorValue::Argb(0xFF00_0000)),
    })
}

/// Encodes a gradient, editing an existing 9-item list in place.
pub fn encode_gradient(g: &Gradient, form: Form, old: Option<&Node>) -> Node {
    let ints = [
        g.angle,
        g.center_x,
        g.center_y,
        g.kind,
        i32::from(g.one_color),
        g.brightness,
    ];
    if let Some(Node::List(l)) = old
        && l.items.len() == 9
    {
        let mut list = Node::List(l.clone());
        if let Some(items) = list.children_mut() {
            for (k, c) in [(0usize, &g.color1), (1, &g.color2), (8, &g.color_bright)] {
                if decode_color(&items[k]).as_ref() != Some(c) {
                    items[k] = encode_color_item(c, form, None);
                }
            }
            for (k, v) in ints.iter().enumerate() {
                let it = &mut items[k + 2];
                if it.as_i64() != Some(i64::from(*v)) && it.set_i64(i64::from(*v)).is_err() {
                    *it = tree::scalar(form, None, "int", v.to_string());
                }
            }
        }
        list.set_name(Some("Value"));
        return list;
    }
    let mut items = vec![
        encode_color_item(&g.color1, form, None),
        encode_color_item(&g.color2, form, None),
    ];
    for v in ints {
        items.push(tree::scalar(form, None, "int", v.to_string()));
    }
    items.push(encode_color_item(&g.color_bright, form, None));
    form.adapt(Node::list(
        Some("Value"),
        "System.Collections.ArrayList",
        items,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_shapes() {
        for form in [Form::Xml, Form::Binary] {
            for c in [
                ColorValue::Argb(0xFF12_3456),
                ColorValue::Named {
                    name: "BasicElement-Fill-Color".into(),
                    cached: 0xFFFF_FFFF,
                },
            ] {
                let n = encode_color(&c, form);
                assert_eq!(decode_color(&n), Some(c.clone()));
            }
        }
        let legacy = Node::list(
            Some("Value"),
            "System.Collections.ArrayList",
            vec![Node::uint(None, 5)],
        );
        assert_eq!(decode_color(&legacy), Some(ColorValue::Legacy(5)));
        assert_eq!(
            decode_color(&Node::int(None, -1)),
            Some(ColorValue::Argb(0xFFFF_FFFF))
        );
    }

    #[test]
    fn font_shapes() {
        let f = FontValue {
            style_name: None,
            family: "Arial".into(),
            size: 16,
            style: 1,
            additional_style: 0,
            color: ColorValue::Argb(0xFFFF_FFFF),
            display_name: String::new(),
            script: 0,
            double_size: 0.0,
            legacy: false,
        };
        for form in [Form::Xml, Form::Binary] {
            let n = encode_font(&f, form, None);
            assert_eq!(decode_font(&n), Some(f.clone()));
            let mut g = f.clone();
            g.size = 24;
            g.color = ColorValue::Named {
                name: "Font-Default-Color".into(),
                cached: 0xFF00_0000,
            };
            let m = encode_font(&g, form, Some(&n));
            assert_eq!(decode_font(&m), Some(g.clone()));
            g.style_name = Some("Font-Standard".into());
            let k = encode_font(&g, form, Some(&m));
            assert_eq!(decode_font(&k), Some(g));
        }
    }

    #[test]
    fn gradient_shapes() {
        let g = Gradient {
            kind: 2,
            angle: 90,
            color1: ColorValue::Named {
                name: "Element-Background-Color".into(),
                cached: 0xFFEA_EAE8,
            },
            ..Gradient::default()
        };
        for form in [Form::Xml, Form::Binary] {
            let n = encode_gradient(&g, form, None);
            assert_eq!(decode_gradient(&n), Some(g.clone()));
            let mut h = g.clone();
            h.kind = 1;
            h.color2 = ColorValue::Argb(1);
            let m = encode_gradient(&h, form, Some(&n));
            assert_eq!(decode_gradient(&m), Some(h));
        }
    }
}
