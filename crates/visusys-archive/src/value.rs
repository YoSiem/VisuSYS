//! Scalar values and the primitive type table shared by the XML and binary
//! serializations.

use std::borrow::Cow;
use std::fmt;

use crate::Guid;

/// The payload of a [`Scalar`](crate::Scalar) node.
///
/// XML stores every scalar as text, so trees read from XML only contain
/// [`Value::Text`]. Binary archives store .NET primitive types as raw
/// little-endian bytes; the binary reader produces the typed variants for
/// those and [`Value::Text`] for string references (strings, GUIDs, enum
/// member names). The typed getters on [`Node`](crate::Node) accept both
/// representations, and [`crate::convert`] converts whole trees between the
/// two forms.
///
/// Equality compares floating point values bit-wise, so `NaN == NaN` and
/// `0.0 != -0.0`; this makes structural equality of trees reflexive.
#[derive(Clone)]
pub enum Value {
    /// Text (XML) or a string-table reference (binary tag `2D`).
    Text(String),
    /// Binary string reference with index 0 ("no string"). Has no XML form.
    NullRef,
    /// `bool` (binary: 1 byte, 0 or 1).
    Bool(bool),
    /// `sbyte`.
    I8(i8),
    /// `byte`.
    U8(u8),
    /// `short`.
    I16(i16),
    /// `ushort`.
    U16(u16),
    /// `char` (one UTF-16 code unit).
    Char(u16),
    /// `int`.
    I32(i32),
    /// `uint`.
    U32(u32),
    /// `long`.
    I64(i64),
    /// `ulong`.
    U64(u64),
    /// `float`.
    F32(f32),
    /// `double`.
    F64(f64),
    /// `System.Guid` stored as 16 raw bytes (binary only, .NET byte layout).
    Guid(Guid),
    /// `System.DateTime` stored as 8 raw bytes (binary only, .NET `ToBinary`).
    DateTime(u64),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Text(a), Text(b)) => a == b,
            (NullRef, NullRef) => true,
            (Bool(a), Bool(b)) => a == b,
            (I8(a), I8(b)) => a == b,
            (U8(a), U8(b)) => a == b,
            (I16(a), I16(b)) => a == b,
            (U16(a), U16(b)) => a == b,
            (Char(a), Char(b)) => a == b,
            (I32(a), I32(b)) => a == b,
            (U32(a), U32(b)) => a == b,
            (I64(a), I64(b)) => a == b,
            (U64(a), U64(b)) => a == b,
            (F32(a), F32(b)) => a.to_bits() == b.to_bits(),
            (F64(a), F64(b)) => a.to_bits() == b.to_bits(),
            (Guid(a), Guid(b)) => a == b,
            (DateTime(a), DateTime(b)) => a == b,
            _ => false,
        }
    }
}
impl Eq for Value {}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Text(s) => write!(f, "{s:?}"),
            Value::NullRef => f.write_str("<null-ref>"),
            Value::Guid(g) => write!(f, "guid {g}"),
            Value::DateTime(d) => write!(f, "datetime 0x{d:016x}"),
            other => write!(f, "{}:{}", other.kind_name(), other.to_text()),
        }
    }
}

impl Value {
    fn kind_name(&self) -> &'static str {
        match self {
            Value::Text(_) => "text",
            Value::NullRef => "nullref",
            Value::Bool(_) => "bool",
            Value::I8(_) => "sbyte",
            Value::U8(_) => "byte",
            Value::I16(_) => "short",
            Value::U16(_) => "ushort",
            Value::Char(_) => "char",
            Value::I32(_) => "int",
            Value::U32(_) => "uint",
            Value::I64(_) => "long",
            Value::U64(_) => "ulong",
            Value::F32(_) => "float",
            Value::F64(_) => "double",
            Value::Guid(_) => "guid",
            Value::DateTime(_) => "datetime",
        }
    }

    /// The text this value has in XML (`True`/`False`, decimal numbers,
    /// lower-case GUIDs). [`Value::NullRef`] renders as the empty string and
    /// [`Value::DateTime`] as its raw 64-bit value (no XML equivalent known).
    pub fn to_text(&self) -> Cow<'_, str> {
        match self {
            Value::Text(s) => Cow::Borrowed(s.as_str()),
            Value::NullRef => Cow::Borrowed(""),
            Value::Bool(b) => Cow::Borrowed(if *b { "True" } else { "False" }),
            Value::I8(v) => Cow::Owned(v.to_string()),
            Value::U8(v) => Cow::Owned(v.to_string()),
            Value::I16(v) => Cow::Owned(v.to_string()),
            Value::U16(v) => Cow::Owned(v.to_string()),
            Value::Char(v) => Cow::Owned(String::from_utf16_lossy(&[*v])),
            Value::I32(v) => Cow::Owned(v.to_string()),
            Value::U32(v) => Cow::Owned(v.to_string()),
            Value::I64(v) => Cow::Owned(v.to_string()),
            Value::U64(v) => Cow::Owned(v.to_string()),
            Value::F32(v) => Cow::Owned(fmt_float(f64::from(*v), v.to_string())),
            Value::F64(v) => Cow::Owned(fmt_float(*v, v.to_string())),
            Value::Guid(g) => Cow::Owned(g.to_string()),
            Value::DateTime(d) => Cow::Owned(d.to_string()),
        }
    }

    /// Returns the text if this is a [`Value::Text`].
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Interprets the value as a signed integer (typed integers or decimal
    /// text). Unsigned values above `i64::MAX` return `None`.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Text(s) => s.trim().parse().ok(),
            Value::I8(v) => Some(i64::from(*v)),
            Value::U8(v) => Some(i64::from(*v)),
            Value::I16(v) => Some(i64::from(*v)),
            Value::U16(v) | Value::Char(v) => Some(i64::from(*v)),
            Value::I32(v) => Some(i64::from(*v)),
            Value::U32(v) => Some(i64::from(*v)),
            Value::I64(v) => Some(*v),
            Value::U64(v) => i64::try_from(*v).ok(),
            _ => None,
        }
    }

    /// Interprets the value as an unsigned integer (negative values return
    /// `None`).
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Text(s) => s.trim().parse().ok(),
            Value::U64(v) => Some(*v),
            other => other.as_i64().and_then(|v| u64::try_from(v).ok()),
        }
    }

    /// Interprets the value as a floating point number (any numeric type or
    /// text).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Text(s) => parse_float(s.trim()),
            Value::F32(v) => Some(f64::from(*v)),
            Value::F64(v) => Some(*v),
            Value::U64(v) => Some(*v as f64),
            other => other.as_i64().map(|v| v as f64),
        }
    }

    /// Interprets the value as a boolean: [`Value::Bool`] or the texts
    /// `True`/`False` (case-insensitive, as .NET `bool.Parse`).
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Text(s) => parse_bool(s),
            _ => None,
        }
    }

    /// Interprets the value as a GUID ([`Value::Guid`] or GUID text).
    pub fn as_guid(&self) -> Option<Guid> {
        match self {
            Value::Guid(g) => Some(*g),
            Value::Text(s) => Guid::parse(s.trim()).ok(),
            _ => None,
        }
    }

    /// Returns `true` for the typed (binary primitive) variants.
    pub fn is_primitive(&self) -> bool {
        !matches!(self, Value::Text(_) | Value::NullRef)
    }
}

pub(crate) fn parse_bool(s: &str) -> Option<bool> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("true") {
        Some(true)
    } else if t.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_float(s: &str) -> Option<f64> {
    match s {
        "NaN" => Some(f64::NAN),
        "Infinity" | "∞" => Some(f64::INFINITY),
        "-Infinity" | "-∞" => Some(f64::NEG_INFINITY),
        _ => s.parse().ok(),
    }
}

fn fmt_float(v: f64, shortest: String) -> String {
    if v.is_nan() {
        "NaN".into()
    } else if v.is_infinite() {
        if v > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        }
    } else {
        shortest
    }
}

/// The .NET type names that have a fixed-width binary encoding.
///
/// In a binary archive a field whose type is one of these may be stored as
/// raw bytes (value tag `AD`), and a typed array (`45`) whose element type is
/// a [`PrimType::is_dotnet_primitive`] type stores its elements as raw bytes
/// back to back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrimType {
    /// `bool`, 1 byte.
    Bool,
    /// `sbyte`, 1 byte.
    SByte,
    /// `byte`, 1 byte.
    Byte,
    /// `short`, 2 bytes.
    Short,
    /// `ushort`, 2 bytes.
    UShort,
    /// `char`, 2 bytes.
    Char,
    /// `int`, 4 bytes.
    Int,
    /// `uint`, 4 bytes.
    UInt,
    /// `long`, 8 bytes.
    Long,
    /// `ulong`, 8 bytes.
    ULong,
    /// `float`, 4 bytes.
    Float,
    /// `double`, 8 bytes.
    Double,
    /// `System.Guid`, 16 bytes.
    Guid,
    /// `System.DateTime`, 8 bytes.
    DateTime,
}

impl PrimType {
    /// Maps a type name as it appears in archives (`int`, `System.Guid`, …).
    pub fn from_type_name(name: &str) -> Option<PrimType> {
        Some(match name {
            "bool" => PrimType::Bool,
            "sbyte" => PrimType::SByte,
            "byte" => PrimType::Byte,
            "short" => PrimType::Short,
            "ushort" => PrimType::UShort,
            "char" => PrimType::Char,
            "int" => PrimType::Int,
            "uint" => PrimType::UInt,
            "long" => PrimType::Long,
            "ulong" => PrimType::ULong,
            "float" => PrimType::Float,
            "double" => PrimType::Double,
            "System.Guid" => PrimType::Guid,
            "System.DateTime" => PrimType::DateTime,
            _ => return None,
        })
    }

    /// The type name used in archives.
    pub fn type_name(self) -> &'static str {
        match self {
            PrimType::Bool => "bool",
            PrimType::SByte => "sbyte",
            PrimType::Byte => "byte",
            PrimType::Short => "short",
            PrimType::UShort => "ushort",
            PrimType::Char => "char",
            PrimType::Int => "int",
            PrimType::UInt => "uint",
            PrimType::Long => "long",
            PrimType::ULong => "ulong",
            PrimType::Float => "float",
            PrimType::Double => "double",
            PrimType::Guid => "System.Guid",
            PrimType::DateTime => "System.DateTime",
        }
    }

    /// Encoded width in bytes.
    pub fn width(self) -> usize {
        match self {
            PrimType::Bool | PrimType::SByte | PrimType::Byte => 1,
            PrimType::Short | PrimType::UShort | PrimType::Char => 2,
            PrimType::Int | PrimType::UInt | PrimType::Float => 4,
            PrimType::Long | PrimType::ULong | PrimType::Double | PrimType::DateTime => 8,
            PrimType::Guid => 16,
        }
    }

    /// `true` for the .NET primitive types (`Type.IsPrimitive`): everything
    /// except `System.Guid` and `System.DateTime`. CODESYS writes scalar
    /// fields of these types as raw bytes and strings, GUIDs and enums as
    /// string references.
    pub fn is_dotnet_primitive(self) -> bool {
        !matches!(self, PrimType::Guid | PrimType::DateTime)
    }

    /// Decodes `bytes` (exactly [`width`](Self::width) long). Returns `None`
    /// for a wrong length or a `bool` byte other than 0/1.
    pub fn decode(self, bytes: &[u8]) -> Option<Value> {
        if bytes.len() != self.width() {
            return None;
        }
        let a2 = || [bytes[0], bytes[1]];
        let a4 = || [bytes[0], bytes[1], bytes[2], bytes[3]];
        let a8 = || {
            let mut a = [0u8; 8];
            a.copy_from_slice(bytes);
            a
        };
        Some(match self {
            PrimType::Bool => match bytes[0] {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                _ => return None,
            },
            PrimType::SByte => Value::I8(bytes[0] as i8),
            PrimType::Byte => Value::U8(bytes[0]),
            PrimType::Short => Value::I16(i16::from_le_bytes(a2())),
            PrimType::UShort => Value::U16(u16::from_le_bytes(a2())),
            PrimType::Char => Value::Char(u16::from_le_bytes(a2())),
            PrimType::Int => Value::I32(i32::from_le_bytes(a4())),
            PrimType::UInt => Value::U32(u32::from_le_bytes(a4())),
            PrimType::Float => Value::F32(f32::from_le_bytes(a4())),
            PrimType::Long => Value::I64(i64::from_le_bytes(a8())),
            PrimType::ULong => Value::U64(u64::from_le_bytes(a8())),
            PrimType::Double => Value::F64(f64::from_le_bytes(a8())),
            PrimType::DateTime => Value::DateTime(u64::from_le_bytes(a8())),
            PrimType::Guid => {
                let mut a = [0u8; 16];
                a.copy_from_slice(bytes);
                Value::Guid(Guid::from_dotnet_bytes(a))
            }
        })
    }

    /// Converts `value` to this type (typed values must be of exactly this
    /// type; text is parsed) and appends its encoding to `out`.
    pub fn encode(self, value: &Value, out: &mut Vec<u8>) -> Result<(), ValueError> {
        let v = self.coerce(value)?;
        match v {
            Value::Bool(b) => out.push(u8::from(b)),
            Value::I8(x) => out.push(x as u8),
            Value::U8(x) => out.push(x),
            Value::I16(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::U16(x) | Value::Char(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::I32(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::U32(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::F32(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::I64(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::U64(x) | Value::DateTime(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::F64(x) => out.extend_from_slice(&x.to_le_bytes()),
            Value::Guid(g) => out.extend_from_slice(&g.to_dotnet_bytes()),
            Value::Text(_) | Value::NullRef => unreachable!("coerce returns typed values"),
        }
        Ok(())
    }

    /// Returns `value` as the typed variant of this primitive type. Text is
    /// parsed (`True`/`False`, decimal numbers, GUIDs); typed values must
    /// already have exactly this type.
    pub fn coerce(self, value: &Value) -> Result<Value, ValueError> {
        let mismatch = || ValueError::TypeMismatch {
            expected: self.type_name(),
            found: format!("{value:?}"),
        };
        match value {
            Value::Text(s) => self.parse_text(s),
            Value::NullRef => Err(mismatch()),
            v => {
                let ok = matches!(
                    (self, v),
                    (PrimType::Bool, Value::Bool(_))
                        | (PrimType::SByte, Value::I8(_))
                        | (PrimType::Byte, Value::U8(_))
                        | (PrimType::Short, Value::I16(_))
                        | (PrimType::UShort, Value::U16(_))
                        | (PrimType::Char, Value::Char(_))
                        | (PrimType::Int, Value::I32(_))
                        | (PrimType::UInt, Value::U32(_))
                        | (PrimType::Long, Value::I64(_))
                        | (PrimType::ULong, Value::U64(_))
                        | (PrimType::Float, Value::F32(_))
                        | (PrimType::Double, Value::F64(_))
                        | (PrimType::Guid, Value::Guid(_))
                        | (PrimType::DateTime, Value::DateTime(_))
                );
                if ok { Ok(v.clone()) } else { Err(mismatch()) }
            }
        }
    }

    /// Parses XML text into the typed variant of this primitive type.
    pub fn parse_text(self, s: &str) -> Result<Value, ValueError> {
        let bad = || ValueError::Parse {
            ty: self.type_name(),
            text: s.to_string(),
        };
        let t = s.trim();
        Ok(match self {
            PrimType::Bool => Value::Bool(parse_bool(t).ok_or_else(bad)?),
            PrimType::SByte => Value::I8(t.parse().map_err(|_| bad())?),
            PrimType::Byte => Value::U8(t.parse().map_err(|_| bad())?),
            PrimType::Short => Value::I16(t.parse().map_err(|_| bad())?),
            PrimType::UShort => Value::U16(t.parse().map_err(|_| bad())?),
            PrimType::Char => {
                let mut it = s.encode_utf16();
                match (it.next(), it.next()) {
                    (Some(c), None) => Value::Char(c),
                    _ => return Err(bad()),
                }
            }
            PrimType::Int => Value::I32(t.parse().map_err(|_| bad())?),
            PrimType::UInt => Value::U32(t.parse().map_err(|_| bad())?),
            PrimType::Long => Value::I64(t.parse().map_err(|_| bad())?),
            PrimType::ULong => Value::U64(t.parse().map_err(|_| bad())?),
            PrimType::Float => Value::F32(parse_float(t).ok_or_else(bad)? as f32),
            PrimType::Double => Value::F64(parse_float(t).ok_or_else(bad)?),
            PrimType::Guid => Value::Guid(Guid::parse(t).map_err(|_| bad())?),
            PrimType::DateTime => Value::DateTime(t.parse().map_err(|_| bad())?),
        })
    }
}

/// Errors from typed value access and conversion.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValueError {
    /// The text cannot be parsed as the requested type.
    #[error("cannot parse {text:?} as {ty}")]
    Parse {
        /// Target type name.
        ty: &'static str,
        /// Offending text.
        text: String,
    },
    /// A typed value of a different type was supplied.
    #[error("expected a {expected} value, found {found}")]
    TypeMismatch {
        /// Expected type name.
        expected: &'static str,
        /// Debug rendering of the value found.
        found: String,
    },
    /// The number does not fit the node's declared type.
    #[error("value {value} out of range for {ty}")]
    OutOfRange {
        /// Declared type.
        ty: String,
        /// Offending value.
        value: String,
    },
    /// The node is not a scalar.
    #[error("node is not a scalar")]
    NotScalar,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_prims() {
        for (ty, text) in [
            ("bool", "True"),
            ("int", "-5"),
            ("uint", "4278190080"),
            ("short", "12"),
            ("long", "638566433364367448"),
            ("ulong", "8606777344"),
            ("double", "-20"),
            ("float", "12"),
            ("byte", "1"),
        ] {
            let p = PrimType::from_type_name(ty).unwrap();
            let v = p.parse_text(text).unwrap();
            assert_eq!(v.to_text(), text);
            let mut b = Vec::new();
            p.encode(&v, &mut b).unwrap();
            assert_eq!(b.len(), p.width());
            assert_eq!(p.decode(&b).unwrap(), v);
        }
    }

    #[test]
    fn nan_equal() {
        assert_eq!(Value::F64(f64::NAN), Value::F64(f64::NAN));
        assert_ne!(Value::F64(0.0), Value::F64(-0.0));
    }

    #[test]
    fn bad_bool_byte() {
        assert!(PrimType::Bool.decode(&[2]).is_none());
    }
}
