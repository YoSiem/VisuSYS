//! Token-level reader and writer for the data section of a binary archive.

use super::{BinaryError, BinaryErrorKind, StringTable, read_varint, tags, write_varint};
use crate::value::{PrimType, Value, ValueError};

/// One token of the data section. String fields (`name`, `ty`, string
/// values) are string-table indexes; 0 means "no string".
///
/// Container tokens only announce their element count: the elements follow
/// as further tokens (`ObjectStart`: `fields` tokens, `ListStart` and
/// `ArrayStart` without `raw_items`: `count` tokens, `DictionaryStart`:
/// `2 × count` tokens alternating key and value).
#[derive(Clone, Debug, PartialEq)]
pub enum Token<'a> {
    /// `D0 name type AD raw` — a primitive field.
    Primitive {
        /// Field name index.
        name: u32,
        /// Type name index.
        ty: u32,
        /// Decoded value.
        value: Value,
        /// The raw little-endian bytes.
        raw: &'a [u8],
    },
    /// `D0 name type 2D index` — a string-valued field (string, GUID text,
    /// enum member name).
    StringRef {
        /// Field name index.
        name: u32,
        /// Type name index.
        ty: u32,
        /// String index of the value.
        value: u32,
    },
    /// `D0 name type 1A n` — an object with `fields` field tokens following.
    ObjectStart {
        /// Field name index.
        name: u32,
        /// Class name index.
        ty: u32,
        /// Number of field tokens that follow.
        fields: u32,
    },
    /// `DA name` — a null field.
    Null {
        /// Field name index.
        name: u32,
    },
    /// `06 name type n` — a list with `count` item tokens following.
    ListStart {
        /// Field name index.
        name: u32,
        /// Collection type index.
        ty: u32,
        /// Number of items.
        count: u32,
    },
    /// `45 name elemtype n` — a typed array. For .NET primitive element
    /// types the elements are raw bytes and are returned in `raw_items`;
    /// otherwise `count` item tokens follow.
    ArrayStart {
        /// Field name index.
        name: u32,
        /// Element type index.
        ty: u32,
        /// Number of elements.
        count: u32,
        /// Raw elements of a primitive array.
        raw_items: Option<(PrimType, &'a [u8])>,
    },
    /// `9A name type n` — a dictionary with `n` key/value token pairs.
    DictionaryStart {
        /// Field name index.
        name: u32,
        /// Dictionary type index.
        ty: u32,
        /// Number of entries.
        count: u32,
    },
}

/// Pull parser over a data section.
///
/// ```
/// use visusys_archive::binary::{StringTable, Token, TokenReader};
/// let mut t = StringTable::new_codesys();
/// let n = t.intern("Id");
/// let ty = t.intern("long");
/// let mut data = vec![0xD0, n as u8, ty as u8, 0xAD];
/// data.extend_from_slice(&5i64.to_le_bytes());
/// let mut r = TokenReader::new(&data, &t);
/// assert!(matches!(r.next_token().unwrap(), Token::Primitive { .. }));
/// assert!(r.is_at_end());
/// ```
pub struct TokenReader<'a> {
    data: &'a [u8],
    pos: usize,
    table: &'a StringTable,
    base: usize,
}

impl<'a> TokenReader<'a> {
    /// A reader over `data` resolving type names through `table`.
    pub fn new(data: &'a [u8], table: &'a StringTable) -> Self {
        TokenReader {
            data,
            pos: 0,
            table,
            base: 0,
        }
    }

    /// Adds `base` to all reported offsets (e.g. the data section's offset
    /// within the archive).
    pub fn with_base_offset(mut self, base: usize) -> Self {
        self.base = base;
        self
    }

    /// Current offset (including the base offset).
    pub fn offset(&self) -> usize {
        self.base + self.pos
    }

    /// Bytes left.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// `true` when all bytes were consumed.
    pub fn is_at_end(&self) -> bool {
        self.pos == self.data.len()
    }

    /// Resolves a string index (`at` is used for the error offset).
    pub fn string(&self, idx: u32, at: usize) -> Result<Option<&'a str>, BinaryError> {
        self.table.get(u64::from(idx)).ok_or(BinaryError::new(
            at,
            BinaryErrorKind::BadStringIndex(u64::from(idx)),
        ))
    }

    fn err(&self, kind: BinaryErrorKind) -> BinaryError {
        BinaryError::new(self.offset(), kind)
    }

    fn byte(&mut self) -> Result<u8, BinaryError> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| self.err(BinaryErrorKind::Truncated))?;
        self.pos += 1;
        Ok(b)
    }

    fn varint(&mut self) -> Result<u64, BinaryError> {
        read_varint(self.data, &mut self.pos)
            .map_err(|e| BinaryError::new(self.base + e.offset, e.kind))
    }

    fn index(&mut self) -> Result<u32, BinaryError> {
        let at = self.offset();
        let v = self.varint()?;
        if v > self.table.len() as u64 {
            return Err(BinaryError::new(at, BinaryErrorKind::BadStringIndex(v)));
        }
        Ok(v as u32)
    }

    fn count(&mut self, per_item: usize) -> Result<u32, BinaryError> {
        let at = self.offset();
        let v = self.varint()?;
        if v.saturating_mul(per_item as u64) > self.remaining() as u64 {
            return Err(BinaryError::new(at, BinaryErrorKind::BadCount(v)));
        }
        Ok(v as u32)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], BinaryError> {
        if n > self.remaining() {
            return Err(self.err(BinaryErrorKind::Truncated));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn prim_type(&self, ty: u32, at: usize) -> Result<PrimType, BinaryError> {
        let name = self.string(ty, at)?.unwrap_or("");
        PrimType::from_type_name(name).ok_or_else(|| {
            BinaryError::new(at, BinaryErrorKind::UnknownPrimitiveType(name.to_string()))
        })
    }

    /// Reads the next token.
    pub fn next_token(&mut self) -> Result<Token<'a>, BinaryError> {
        let at = self.offset();
        let tag = self.byte()?;
        match tag {
            tags::FIELD => {
                let name = self.index()?;
                let ty = self.index()?;
                let vat = self.offset();
                match self.byte()? {
                    tags::PRIMITIVE => {
                        let p = self.prim_type(ty, at)?;
                        let raw = self.take(p.width())?;
                        let value = p
                            .decode(raw)
                            .ok_or(BinaryError::new(vat + 1, BinaryErrorKind::InvalidPrimitive))?;
                        Ok(Token::Primitive {
                            name,
                            ty,
                            value,
                            raw,
                        })
                    }
                    tags::STRING => Ok(Token::StringRef {
                        name,
                        ty,
                        value: self.index()?,
                    }),
                    tags::OBJECT => Ok(Token::ObjectStart {
                        name,
                        ty,
                        fields: self.count(2)?,
                    }),
                    other => Err(BinaryError::new(
                        vat,
                        BinaryErrorKind::UnknownValueTag(other),
                    )),
                }
            }
            tags::NULL => Ok(Token::Null {
                name: self.index()?,
            }),
            tags::LIST => {
                let name = self.index()?;
                let ty = self.index()?;
                Ok(Token::ListStart {
                    name,
                    ty,
                    count: self.count(2)?,
                })
            }
            tags::ARRAY => {
                let name = self.index()?;
                let ty = self.index()?;
                let prim = self
                    .string(ty, at)?
                    .and_then(PrimType::from_type_name)
                    .filter(|p| p.is_dotnet_primitive());
                match prim {
                    Some(p) => {
                        let count = self.count(p.width())?;
                        let raw = self.take(count as usize * p.width())?;
                        Ok(Token::ArrayStart {
                            name,
                            ty,
                            count,
                            raw_items: Some((p, raw)),
                        })
                    }
                    None => Ok(Token::ArrayStart {
                        name,
                        ty,
                        count: self.count(2)?,
                        raw_items: None,
                    }),
                }
            }
            tags::DICTIONARY => {
                let name = self.index()?;
                let ty = self.index()?;
                Ok(Token::DictionaryStart {
                    name,
                    ty,
                    count: self.count(4)?,
                })
            }
            other => Err(BinaryError::new(at, BinaryErrorKind::UnknownTag(other))),
        }
    }
}

/// Push writer for a data section; interns strings into a [`StringTable`]
/// in first-use order (name, type, value).
pub struct TokenWriter<'t> {
    out: Vec<u8>,
    table: &'t mut StringTable,
}

impl<'t> TokenWriter<'t> {
    /// A writer interning into `table`.
    pub fn new(table: &'t mut StringTable) -> Self {
        TokenWriter {
            out: Vec::new(),
            table,
        }
    }

    fn sref(&mut self, s: Option<&str>) {
        let idx = s.map_or(0, |s| self.table.intern(s));
        write_varint(u64::from(idx), &mut self.out);
    }

    fn head(&mut self, tag: u8, name: Option<&str>, ty: &str) {
        self.out.push(tag);
        self.sref(name);
        self.sref(Some(ty));
    }

    /// `D0 name type AD raw`.
    pub fn primitive(
        &mut self,
        name: Option<&str>,
        ty: &str,
        p: PrimType,
        v: &Value,
    ) -> Result<(), ValueError> {
        self.head(tags::FIELD, name, ty);
        self.out.push(tags::PRIMITIVE);
        p.encode(v, &mut self.out)
    }

    /// `D0 name type 2D value` (`None` writes index 0).
    pub fn string_ref(&mut self, name: Option<&str>, ty: &str, value: Option<&str>) {
        self.head(tags::FIELD, name, ty);
        self.out.push(tags::STRING);
        self.sref(value);
    }

    /// `D0 name type 1A n` — follow with `n` field tokens.
    pub fn object_start(&mut self, name: Option<&str>, ty: &str, n: u32) {
        self.head(tags::FIELD, name, ty);
        self.out.push(tags::OBJECT);
        write_varint(u64::from(n), &mut self.out);
    }

    /// `DA name`.
    pub fn null(&mut self, name: Option<&str>) {
        self.out.push(tags::NULL);
        self.sref(name);
    }

    /// `06 name type n` — follow with `n` item tokens.
    pub fn list_start(&mut self, name: Option<&str>, ty: &str, n: u32) {
        self.head(tags::LIST, name, ty);
        write_varint(u64::from(n), &mut self.out);
    }

    /// `45 name elemtype n` — follow with `n` raw primitives
    /// ([`raw_primitive`](Self::raw_primitive)) or `n` item tokens.
    pub fn array_start(&mut self, name: Option<&str>, elem_ty: &str, n: u32) {
        self.head(tags::ARRAY, name, elem_ty);
        write_varint(u64::from(n), &mut self.out);
    }

    /// `9A name type n` — follow with `n` key/value token pairs.
    pub fn dictionary_start(&mut self, name: Option<&str>, ty: &str, n: u32) {
        self.head(tags::DICTIONARY, name, ty);
        write_varint(u64::from(n), &mut self.out);
    }

    /// One raw element of a primitive array.
    pub fn raw_primitive(&mut self, p: PrimType, v: &Value) -> Result<(), ValueError> {
        p.encode(v, &mut self.out)
    }

    /// Raw bytes (elements of a `byte` array).
    pub fn raw_bytes(&mut self, b: &[u8]) {
        self.out.extend_from_slice(b);
    }

    /// Returns the data section.
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}
