//! Semantic types: elementary types, resolved type references, type classes and filters.

use serde::{Deserialize, Serialize};
use std::fmt;

/// IEC 61131-3 / CODESYS elementary types (strings are separate, see [`Ty::String`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Elementary {
    Bool,
    Bit,
    Byte,
    Word,
    Dword,
    Lword,
    Sint,
    Usint,
    Int,
    Uint,
    Dint,
    Udint,
    Lint,
    Ulint,
    Real,
    Lreal,
    Time,
    Ltime,
    Date,
    Ldate,
    Tod,
    Ltod,
    Dt,
    Ldt,
    /// `__XWORD` (DWORD or LWORD depending on platform)
    XWord,
    /// `__UXINT`
    UXInt,
    /// `__XINT`
    XInt,
}

impl Elementary {
    /// Parses an elementary type name (case-insensitive, accepts long aliases like `TIME_OF_DAY`).
    pub fn from_name(s: &str) -> Option<Elementary> {
        use Elementary::*;
        Some(match s.to_ascii_uppercase().as_str() {
            "BOOL" => Bool,
            "BIT" => Bit,
            "BYTE" => Byte,
            "WORD" => Word,
            "DWORD" => Dword,
            "LWORD" => Lword,
            "SINT" => Sint,
            "USINT" => Usint,
            "INT" => Int,
            "UINT" => Uint,
            "DINT" => Dint,
            "UDINT" => Udint,
            "LINT" => Lint,
            "ULINT" => Ulint,
            "REAL" => Real,
            "LREAL" => Lreal,
            "TIME" => Time,
            "LTIME" => Ltime,
            "DATE" => Date,
            "LDATE" => Ldate,
            "TOD" | "TIME_OF_DAY" => Tod,
            "LTOD" | "LTIME_OF_DAY" => Ltod,
            "DT" | "DATE_AND_TIME" => Dt,
            "LDT" | "LDATE_AND_TIME" => Ldt,
            "__XWORD" => XWord,
            "__UXINT" => UXInt,
            "__XINT" => XInt,
            _ => return None,
        })
    }

    /// Canonical upper-case name.
    pub fn name(self) -> &'static str {
        use Elementary::*;
        match self {
            Bool => "BOOL",
            Bit => "BIT",
            Byte => "BYTE",
            Word => "WORD",
            Dword => "DWORD",
            Lword => "LWORD",
            Sint => "SINT",
            Usint => "USINT",
            Int => "INT",
            Uint => "UINT",
            Dint => "DINT",
            Udint => "UDINT",
            Lint => "LINT",
            Ulint => "ULINT",
            Real => "REAL",
            Lreal => "LREAL",
            Time => "TIME",
            Ltime => "LTIME",
            Date => "DATE",
            Ldate => "LDATE",
            Tod => "TOD",
            Ltod => "LTOD",
            Dt => "DT",
            Ldt => "LDT",
            XWord => "__XWORD",
            UXInt => "__UXINT",
            XInt => "__XINT",
        }
    }

    /// Size in bits (for bit-access range checks and widening).
    pub fn bits(self) -> u32 {
        use Elementary::*;
        match self {
            Bool | Bit => 1,
            Byte | Sint | Usint => 8,
            Word | Int | Uint => 16,
            Dword | Dint | Udint | Real | Time | Date | Tod | Dt => 32,
            Lword | Lint | Ulint | Lreal | Ltime | Ldate | Ltod | Ldt | XWord | UXInt | XInt => 64,
        }
    }

    /// Coarse class.
    pub fn class(self) -> TypeClass {
        use Elementary::*;
        match self {
            Bool | Bit => TypeClass::Bool,
            Byte | Word | Dword | Lword | XWord => TypeClass::BitString,
            Sint | Usint | Int | Uint | Dint | Udint | Lint | Ulint | UXInt | XInt => {
                TypeClass::Integer
            }
            Real | Lreal => TypeClass::Real,
            Time | Ltime => TypeClass::Duration,
            Date | Ldate | Tod | Ltod | Dt | Ldt => TypeClass::DateTime,
        }
    }

    /// True for signed integers.
    pub fn is_signed(self) -> bool {
        use Elementary::*;
        matches!(self, Sint | Int | Dint | Lint | XInt)
    }

    /// Integer-like (ANY_INT or ANY_BIT except BOOL).
    pub fn is_integer_like(self) -> bool {
        matches!(self.class(), TypeClass::Integer | TypeClass::BitString)
    }

    /// Numeric rank for implicit widening in arithmetic (higher = wider).
    pub fn rank(self) -> u32 {
        use Elementary::*;
        match self {
            Bool | Bit => 0,
            Byte | Sint | Usint => 1,
            Word | Int | Uint => 2,
            Dword | Dint | Udint | XWord | UXInt | XInt => 3,
            Lword | Lint | Ulint => 4,
            Real => 5,
            Lreal => 6,
            _ => 0,
        }
    }
}

impl fmt::Display for Elementary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Index of a type definition in a [`crate::model::TypeRegistry`].
pub type TypeId = usize;

/// One array dimension with folded bounds (`None` = `*` or not constant-foldable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dim {
    /// Lower bound.
    pub lo: Option<i64>,
    /// Upper bound.
    pub hi: Option<i64>,
}

impl Dim {
    /// Number of elements if both bounds are known.
    pub fn len(&self) -> Option<i64> {
        match (self.lo, self.hi) {
            (Some(l), Some(h)) if h >= l => Some(h - l + 1),
            _ => None,
        }
    }

    /// True if the dimension is known to be empty.
    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }
}

/// A resolved type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    /// Elementary type.
    Elem(Elementary),
    /// `STRING(n)` / `WSTRING(n)`; `len` `None` = default (80) or unfoldable.
    String {
        /// Wide string.
        wide: bool,
        /// Length.
        len: Option<u32>,
    },
    /// Array.
    Array {
        /// Dimensions.
        dims: Vec<Dim>,
        /// Element type.
        elem: Box<Ty>,
    },
    /// `POINTER TO T`.
    Pointer(Box<Ty>),
    /// `REFERENCE TO T`.
    Reference(Box<Ty>),
    /// Subrange of an integer type.
    Subrange {
        /// Base type.
        base: Elementary,
        /// Lower bound.
        lo: Option<i64>,
        /// Upper bound.
        hi: Option<i64>,
    },
    /// User or catalogue type (struct, union, enum, alias, FB, program, interface).
    Def(TypeId),
    /// Unknown type (library without catalogue entry, or unresolved name). Any member is
    /// accepted along an opaque type, but the result is flagged *unverified*.
    Opaque {
        /// Name as written.
        name: String,
        /// Library namespace when the name was qualified with a known library.
        library: Option<String>,
    },
}

impl Ty {
    /// `Ty::Elem(Elementary::Bool)`.
    pub const BOOL: Ty = Ty::Elem(Elementary::Bool);

    /// True for opaque types.
    pub fn is_opaque(&self) -> bool {
        matches!(self, Ty::Opaque { .. })
    }
}

/// Coarse type classes used for filtering and compatibility checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeClass {
    /// BOOL / BIT.
    Bool,
    /// BYTE, WORD, DWORD, LWORD.
    BitString,
    /// Signed/unsigned integers (incl. subranges).
    Integer,
    /// REAL / LREAL.
    Real,
    /// STRING / WSTRING.
    String,
    /// TIME / LTIME.
    Duration,
    /// DATE, TOD, DT and long variants.
    DateTime,
    /// Enumeration.
    Enum,
    /// STRUCT / UNION.
    Struct,
    /// Function block instance.
    FunctionBlock,
    /// Program instance.
    Program,
    /// Interface reference.
    Interface,
    /// Array.
    Array,
    /// Pointer.
    Pointer,
    /// Opaque/unknown.
    Unknown,
}

impl TypeClass {
    /// True for scalar value classes (can be shown in a text field).
    pub fn is_scalar(self) -> bool {
        matches!(
            self,
            TypeClass::Bool
                | TypeClass::BitString
                | TypeClass::Integer
                | TypeClass::Real
                | TypeClass::String
                | TypeClass::Duration
                | TypeClass::DateTime
                | TypeClass::Enum
        )
    }

    /// True for numeric classes (integer, bit string, real, enum).
    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            TypeClass::BitString | TypeClass::Integer | TypeClass::Real | TypeClass::Enum
        )
    }
}

/// What a visualization property expects; used by completion filters and checks.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "name")]
pub enum TypeFilter {
    /// Anything.
    #[default]
    Any,
    /// BOOL (bit access and `<toggle/tap variable>` qualify).
    Bool,
    /// Any number: integer, bit string, real, enum.
    Numeric,
    /// Integer or bit string or enum.
    Integer,
    /// REAL / LREAL (integers are accepted with a lower rank).
    Real,
    /// STRING / WSTRING.
    String,
    /// TIME / LTIME / DATE / TOD / DT.
    TimeOrDate,
    /// A specific type name (e.g. `E_Mode`, `ST_Pump`), matched case-insensitively
    /// against the declared type name (aliases are followed).
    Named(String),
}

/// Result of checking a value class against a [`TypeFilter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compat {
    /// Fits exactly.
    Exact,
    /// Accepted with an implicit conversion (e.g. INT into a REAL property).
    Convertible,
    /// Not compatible.
    No,
    /// Unknown type: cannot say.
    Unknown,
}

impl TypeFilter {
    /// Checks a type class (and its declared type name, if any) against the filter.
    pub fn check(&self, class: TypeClass, type_names: &[&str]) -> Compat {
        use TypeClass as C;
        if class == C::Unknown {
            return if *self == TypeFilter::Any {
                Compat::Exact
            } else {
                Compat::Unknown
            };
        }
        match self {
            TypeFilter::Any => Compat::Exact,
            TypeFilter::Bool => match class {
                C::Bool => Compat::Exact,
                _ => Compat::No,
            },
            TypeFilter::Numeric => match class {
                C::Integer | C::BitString | C::Real => Compat::Exact,
                C::Enum => Compat::Convertible,
                _ => Compat::No,
            },
            TypeFilter::Integer => match class {
                C::Integer | C::BitString => Compat::Exact,
                C::Enum => Compat::Convertible,
                _ => Compat::No,
            },
            TypeFilter::Real => match class {
                C::Real => Compat::Exact,
                C::Integer | C::BitString => Compat::Convertible,
                _ => Compat::No,
            },
            TypeFilter::String => match class {
                C::String => Compat::Exact,
                _ => Compat::No,
            },
            TypeFilter::TimeOrDate => match class {
                C::Duration | C::DateTime => Compat::Exact,
                _ => Compat::No,
            },
            TypeFilter::Named(n) => {
                if type_names.iter().any(|t| t.eq_ignore_ascii_case(n)) {
                    Compat::Exact
                } else {
                    Compat::No
                }
            }
        }
    }

    /// Short human-readable description.
    pub fn describe(&self) -> String {
        match self {
            TypeFilter::Any => "any type".into(),
            TypeFilter::Bool => "BOOL".into(),
            TypeFilter::Numeric => "a number".into(),
            TypeFilter::Integer => "an integer".into(),
            TypeFilter::Real => "REAL/LREAL".into(),
            TypeFilter::String => "STRING/WSTRING".into(),
            TypeFilter::TimeOrDate => "TIME/DATE".into(),
            TypeFilter::Named(n) => n.clone(),
        }
    }
}
