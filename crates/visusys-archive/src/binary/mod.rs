//! The CODESYS binary archive format.
//!
//! Used for the visual element repository (`description`, `inputs`,
//! `translatedtexts`, `repositoryinfo`, `profileinfo` under
//! `%ProgramData%\CODESYS\Visual Elements\…`) and, wrapped in a .NET
//! envelope, for the visualization editor clipboard ([`crate::clipboard`]).
//!
//! # Layout
//!
//! ```text
//! offset  size  field
//! 0x00    8     magic 21 1D 30 85 6A FC 6F 07
//! 0x08    u32   S = byte length of the string table
//! 0x0C    u32   CRC-32 (IEEE, as zlib) of the string table
//! 0x10    u32   0 (reserved)
//! 0x14    u32   D = byte length of the data section
//! 0x18    u32   CRC-32 of the data section
//! 0x1C    u32   0 (reserved)
//! 0x20    u64   1 (format version)
//! 0x28    S     string table: (varint index, varint byte length, UTF-16LE)*
//! 0x28+S  D     data: exactly one root token
//! ```
//!
//! All integers are little-endian; varints are unsigned LEB128. String index
//! 0 means "no string" (unnamed list items, dictionary keys, the root).
//! Index 1 is always `System.String`; further strings are numbered in the
//! order of first use while writing the tree depth-first (for every token:
//! name, then type, then string value, then children).
//!
//! # Tokens
//!
//! | tag | layout | XML equivalent |
//! |---|---|---|
//! | `D0` | `name type AD raw-bytes` | `<Single Type="int">` (primitive; width from the type name) |
//! | `D0` | `name type 2D string-index` | `<Single Type="string">` (strings, GUIDs, enum member names) |
//! | `D0` | `name type 1A n token×n` | `<Single Type="{class}" Method="IArchivable">` |
//! | `DA` | `name` | `<Null Name />` |
//! | `06` | `name type n token×n` | `<List Name Type>` |
//! | `45` | `name elem-type n (raw×n \| token×n)` | `<Array Name Type>`; raw elements for .NET primitive element types |
//! | `9A` | `name type n (key value)×n` | `<Dictionary Type Name>` |
//!
//! The pieces are public: [`Header`], [`StringTable`], [`read_varint`] /
//! [`write_varint`], the pull parser [`TokenReader`] and the push writer
//! [`TokenWriter`]. [`BinaryArchive`] maps an archive to a [`Node`] tree and
//! back.
//!
//! ```
//! use visusys_archive::{binary, Node};
//! let tree = Node::object(None, "{x}", vec![Node::int(Some("A"), -1), Node::string(Some("S"), "hi")]);
//! let bytes = binary::encode_archive(&visusys_archive::convert::to_binary_form(&tree)?)?;
//! let back = binary::BinaryArchive::parse(&bytes)?;
//! assert_eq!(back.root.field("A").unwrap().as_i32(), Some(-1));
//! assert_eq!(back.to_bytes()?, bytes);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod tokens;

use std::collections::HashMap;

use crate::node::{
    Array, ArrayContent, DictKind, Dictionary, Entry, Layout, List, ListKind, Node, Null, Object,
    Scalar,
};
use crate::value::{PrimType, Value, ValueError};

pub use tokens::{Token, TokenReader, TokenWriter};

/// The 8 magic bytes at the start of every archive.
pub const MAGIC: [u8; 8] = [0x21, 0x1D, 0x30, 0x85, 0x6A, 0xFC, 0x6F, 0x07];
/// Size of the fixed header.
pub const HEADER_LEN: usize = 40;

/// Token tags (first byte of a token) and value tags (after `D0 name type`).
pub mod tags {
    /// Field with a value: `D0 name type <value>`.
    pub const FIELD: u8 = 0xD0;
    /// Null field: `DA name`.
    pub const NULL: u8 = 0xDA;
    /// List: `06 name type count token*`.
    pub const LIST: u8 = 0x06;
    /// Typed array: `45 name elemtype count (raw*|token*)`.
    pub const ARRAY: u8 = 0x45;
    /// Dictionary: `9A name type count (key value)*`.
    pub const DICTIONARY: u8 = 0x9A;
    /// Value tag: raw primitive bytes follow.
    pub const PRIMITIVE: u8 = 0xAD;
    /// Value tag: a string-table index follows.
    pub const STRING: u8 = 0x2D;
    /// Value tag: a field count and that many tokens follow.
    pub const OBJECT: u8 = 0x1A;
}

/// What went wrong while reading a binary archive.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BinaryErrorKind {
    /// The input ends prematurely.
    #[error("unexpected end of data")]
    Truncated,
    /// The magic bytes do not match.
    #[error("bad magic bytes")]
    BadMagic,
    /// The header lengths do not match the input.
    #[error("header lengths do not match the input")]
    BadLength,
    /// A CRC-32 does not match.
    #[error("{0} checksum mismatch")]
    ChecksumMismatch(&'static str),
    /// A varint is longer than 10 bytes or overflows 64 bits.
    #[error("varint overflow")]
    VarintOverflow,
    /// The string table indexes are not 1, 2, 3, …
    #[error("string table index out of sequence")]
    StringTableOrder,
    /// A string is not valid UTF-16 or has an odd byte length.
    #[error("invalid UTF-16 string")]
    InvalidUtf16,
    /// A string index refers past the table.
    #[error("string index {0} out of range")]
    BadStringIndex(u64),
    /// Unknown token tag.
    #[error("unknown token tag 0x{0:02X}")]
    UnknownTag(u8),
    /// Unknown value tag after `D0 name type`.
    #[error("unknown value tag 0x{0:02X}")]
    UnknownValueTag(u8),
    /// A primitive value with a type name that has no known width.
    #[error("no binary width known for type {0:?}")]
    UnknownPrimitiveType(String),
    /// A primitive value with invalid bytes (e.g. bool other than 0/1).
    #[error("invalid primitive value")]
    InvalidPrimitive,
    /// Maximum nesting depth exceeded.
    #[error("maximum nesting depth exceeded")]
    DepthExceeded,
    /// Data after the root token.
    #[error("trailing data after the root token")]
    TrailingData,
    /// A count larger than the remaining input.
    #[error("element count {0} exceeds the remaining input")]
    BadCount(u64),
}

/// A binary archive read error with the byte offset where it occurred.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("binary archive error at byte {offset}: {kind}")]
pub struct BinaryError {
    /// Byte offset (relative to the start of the archive or payload given to
    /// the reader).
    pub offset: usize,
    /// What went wrong.
    pub kind: BinaryErrorKind,
}

impl BinaryError {
    pub(crate) fn new(offset: usize, kind: BinaryErrorKind) -> Self {
        BinaryError { offset, kind }
    }
}

/// Errors while encoding a tree as a binary archive.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    /// The node has no binary representation (generic XML element, `List2`,
    /// `Dictionary2`, list without type, base64 array of non-bytes …).
    #[error("{0} has no binary representation")]
    Unsupported(String),
    /// A scalar value does not match its declared primitive type.
    #[error(transparent)]
    Value(#[from] ValueError),
    /// A section exceeds 4 GiB.
    #[error("archive section too large")]
    TooLarge,
}

/// Limits and checks applied while reading.
#[derive(Clone, Debug)]
pub struct BinaryReadOptions {
    /// Maximum token nesting depth (default 256).
    pub max_depth: usize,
    /// Verify both CRC-32 checksums (default `true`).
    pub verify_checksums: bool,
}

impl Default for BinaryReadOptions {
    fn default() -> Self {
        BinaryReadOptions {
            max_depth: 256,
            verify_checksums: true,
        }
    }
}

/// Reads an unsigned LEB128 varint at `*pos` and advances `pos`.
///
/// ```
/// let mut p = 0;
/// assert_eq!(visusys_archive::binary::read_varint(&[0xE5, 0x8E, 0x26], &mut p), Ok(624485));
/// assert_eq!(p, 3);
/// ```
pub fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, BinaryError> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    let start = *pos;
    loop {
        let Some(&b) = buf.get(*pos) else {
            return Err(BinaryError::new(*pos, BinaryErrorKind::Truncated));
        };
        *pos += 1;
        let low = u64::from(b & 0x7F);
        if shift >= 64 || (shift == 63 && low > 1) {
            return Err(BinaryError::new(start, BinaryErrorKind::VarintOverflow));
        }
        result |= low << shift;
        if b & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
    }
}

/// Appends `v` as an unsigned LEB128 varint.
pub fn write_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// The 40-byte archive header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Byte length of the string table.
    pub string_table_len: u32,
    /// CRC-32 of the string table.
    pub string_table_crc: u32,
    /// Word at 0x10 (always 0 in observed files).
    pub reserved1: u32,
    /// Byte length of the data section.
    pub data_len: u32,
    /// CRC-32 of the data section.
    pub data_crc: u32,
    /// Word at 0x1C (always 0 in observed files).
    pub reserved2: u32,
    /// Quad word at 0x20 (always 1 in observed files; format version).
    pub version: u64,
}

impl Default for Header {
    fn default() -> Self {
        Header {
            string_table_len: 0,
            string_table_crc: 0,
            reserved1: 0,
            data_len: 0,
            data_crc: 0,
            reserved2: 0,
            version: 1,
        }
    }
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl Header {
    /// Parses the header at the start of `bytes` (checks the magic only).
    pub fn parse(bytes: &[u8]) -> Result<Header, BinaryError> {
        if bytes.len() < HEADER_LEN {
            return Err(BinaryError::new(bytes.len(), BinaryErrorKind::Truncated));
        }
        if bytes[..8] != MAGIC {
            return Err(BinaryError::new(0, BinaryErrorKind::BadMagic));
        }
        let mut v = [0u8; 8];
        v.copy_from_slice(&bytes[32..40]);
        Ok(Header {
            string_table_len: u32_at(bytes, 8),
            string_table_crc: u32_at(bytes, 12),
            reserved1: u32_at(bytes, 16),
            data_len: u32_at(bytes, 20),
            data_crc: u32_at(bytes, 24),
            reserved2: u32_at(bytes, 28),
            version: u64::from_le_bytes(v),
        })
    }

    /// Serializes the header.
    pub fn to_bytes(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[..8].copy_from_slice(&MAGIC);
        b[8..12].copy_from_slice(&self.string_table_len.to_le_bytes());
        b[12..16].copy_from_slice(&self.string_table_crc.to_le_bytes());
        b[16..20].copy_from_slice(&self.reserved1.to_le_bytes());
        b[20..24].copy_from_slice(&self.data_len.to_le_bytes());
        b[24..28].copy_from_slice(&self.data_crc.to_le_bytes());
        b[28..32].copy_from_slice(&self.reserved2.to_le_bytes());
        b[32..40].copy_from_slice(&self.version.to_le_bytes());
        b
    }

    /// Total archive length: header + string table + data.
    pub fn total_len(&self) -> u64 {
        HEADER_LEN as u64 + u64::from(self.string_table_len) + u64::from(self.data_len)
    }
}

/// CRC-32 (IEEE 802.3, identical to zlib's `crc32`).
pub fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

/// The string table: index → string, plus a reverse map for interning.
/// Index 0 is "no string" and never stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringTable {
    strings: Vec<String>,
    map: HashMap<String, u32>,
}

impl StringTable {
    /// An empty table.
    pub fn new() -> Self {
        StringTable::default()
    }

    /// The table CODESYS starts every archive with: `System.String` at
    /// index 1.
    pub fn new_codesys() -> Self {
        let mut t = StringTable::new();
        t.intern("System.String");
        t
    }

    /// Parses a string-table section.
    pub fn parse(bytes: &[u8]) -> Result<StringTable, BinaryError> {
        Self::parse_at(bytes, 0)
    }

    fn parse_at(bytes: &[u8], base: usize) -> Result<StringTable, BinaryError> {
        let mut t = StringTable::new();
        let mut p = 0usize;
        let err = |p: usize, k| BinaryError::new(base + p, k);
        while p < bytes.len() {
            let at = p;
            let idx = read_varint(bytes, &mut p).map_err(|e| err(e.offset, e.kind))?;
            if idx != t.strings.len() as u64 + 1 {
                return Err(err(at, BinaryErrorKind::StringTableOrder));
            }
            let len = read_varint(bytes, &mut p).map_err(|e| err(e.offset, e.kind))?;
            let len = usize::try_from(len).map_err(|_| err(at, BinaryErrorKind::Truncated))?;
            if len % 2 != 0 {
                return Err(err(at, BinaryErrorKind::InvalidUtf16));
            }
            let end = p.checked_add(len).filter(|&e| e <= bytes.len());
            let Some(end) = end else {
                return Err(err(p, BinaryErrorKind::Truncated));
            };
            let units: Vec<u16> = bytes[p..end]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let s =
                String::from_utf16(&units).map_err(|_| err(p, BinaryErrorKind::InvalidUtf16))?;
            t.push(s);
            p = end;
        }
        Ok(t)
    }

    fn push(&mut self, s: String) {
        let idx = self.strings.len() as u32 + 1;
        self.map.entry(s.clone()).or_insert(idx);
        self.strings.push(s);
    }

    /// Serializes the table section.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, s) in self.strings.iter().enumerate() {
            write_varint(i as u64 + 1, &mut out);
            let units: Vec<u16> = s.encode_utf16().collect();
            write_varint(units.len() as u64 * 2, &mut out);
            for u in units {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        out
    }

    /// Number of strings (the highest index).
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// `true` if the table holds no strings.
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// Resolves an index: `Some(None)` for 0, `Some(Some(s))` for a valid
    /// index, `None` if out of range.
    pub fn get(&self, idx: u64) -> Option<Option<&str>> {
        if idx == 0 {
            return Some(None);
        }
        let i = usize::try_from(idx - 1).ok()?;
        self.strings.get(i).map(|s| Some(s.as_str()))
    }

    /// Index of `s` if present.
    pub fn index_of(&self, s: &str) -> Option<u32> {
        self.map.get(s).copied()
    }

    /// Returns the index of `s`, appending it if necessary.
    pub fn intern(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.map.get(s) {
            return i;
        }
        self.push(s.to_string());
        self.strings.len() as u32
    }

    /// Iterates `(index, string)`.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &str)> {
        self.strings
            .iter()
            .enumerate()
            .map(|(i, s)| (i as u32 + 1, s.as_str()))
    }
}

/// A decoded binary archive: header, string table and tree.
///
/// [`BinaryArchive::to_bytes`] re-encodes the tree with the archive's own
/// string table as the starting point, so an unmodified archive is
/// reproduced byte for byte (including strings that are not referenced, such
/// as the cumulative tables of multi-element clipboard payloads). New strings
/// are appended to the table.
#[derive(Clone, Debug, PartialEq)]
pub struct BinaryArchive {
    /// The header as read (lengths and checksums are recomputed on write;
    /// `reserved1`, `reserved2` and `version` are kept).
    pub header: Header,
    /// The string table as read.
    pub strings: StringTable,
    /// The root node (normally an unnamed [`Node::Object`]).
    pub root: Node,
}

impl BinaryArchive {
    /// A new archive with a fresh CODESYS string table.
    pub fn new(root: Node) -> Self {
        BinaryArchive {
            header: Header::default(),
            strings: StringTable::new_codesys(),
            root,
        }
    }

    /// Parses exactly one archive occupying all of `bytes`.
    pub fn parse(bytes: &[u8]) -> Result<Self, BinaryError> {
        let (a, used) = Self::parse_prefix(bytes, &BinaryReadOptions::default())?;
        if used != bytes.len() {
            return Err(BinaryError::new(used, BinaryErrorKind::TrailingData));
        }
        Ok(a)
    }

    /// Parses one archive at the start of `bytes`; returns it and its length.
    pub fn parse_prefix(
        bytes: &[u8],
        opts: &BinaryReadOptions,
    ) -> Result<(Self, usize), BinaryError> {
        let header = Header::parse(bytes)?;
        let total = header.total_len();
        if total > bytes.len() as u64 {
            return Err(BinaryError::new(8, BinaryErrorKind::BadLength));
        }
        let st_end = HEADER_LEN + header.string_table_len as usize;
        let total = total as usize;
        let st = &bytes[HEADER_LEN..st_end];
        let data = &bytes[st_end..total];
        if opts.verify_checksums {
            if crc32(st) != header.string_table_crc {
                return Err(BinaryError::new(
                    12,
                    BinaryErrorKind::ChecksumMismatch("string table"),
                ));
            }
            if crc32(data) != header.data_crc {
                return Err(BinaryError::new(
                    24,
                    BinaryErrorKind::ChecksumMismatch("data"),
                ));
            }
        }
        let strings = StringTable::parse_at(st, HEADER_LEN)?;
        let mut r = TokenReader::new(data, &strings).with_base_offset(st_end);
        let root = read_node(&mut r, 0, opts.max_depth)?;
        if !r.is_at_end() {
            return Err(BinaryError::new(r.offset(), BinaryErrorKind::TrailingData));
        }
        Ok((
            BinaryArchive {
                header,
                strings,
                root,
            },
            total,
        ))
    }

    /// Re-encodes the archive (see the type documentation).
    pub fn to_bytes(&self) -> Result<Vec<u8>, EncodeError> {
        let mut table = self.strings.clone();
        encode_with_table(&self.root, &mut table, &self.header)
    }
}

/// Decodes a single archive and returns its root.
pub fn decode_archive(bytes: &[u8]) -> Result<Node, BinaryError> {
    BinaryArchive::parse(bytes).map(|a| a.root)
}

/// Encodes `root` as a new archive with a fresh CODESYS string table
/// (`System.String` at index 1, then first-use order).
pub fn encode_archive(root: &Node) -> Result<Vec<u8>, EncodeError> {
    let mut table = StringTable::new_codesys();
    encode_with_table(root, &mut table, &Header::default())
}

/// Encodes `root` using (and extending) `table`; the complete table is
/// written into the archive. Passing the same table for several archives
/// produces the cumulative tables CODESYS writes for multi-element
/// clipboard payloads. `template` supplies the reserved words and version.
pub fn encode_with_table(
    root: &Node,
    table: &mut StringTable,
    template: &Header,
) -> Result<Vec<u8>, EncodeError> {
    let mut w = TokenWriter::new(table);
    write_node(&mut w, root)?;
    let data = w.finish();
    let st = table.to_bytes();
    let header = Header {
        string_table_len: u32::try_from(st.len()).map_err(|_| EncodeError::TooLarge)?,
        string_table_crc: crc32(&st),
        reserved1: template.reserved1,
        data_len: u32::try_from(data.len()).map_err(|_| EncodeError::TooLarge)?,
        data_crc: crc32(&data),
        reserved2: template.reserved2,
        version: template.version,
    };
    let mut out = Vec::with_capacity(HEADER_LEN + st.len() + data.len());
    out.extend_from_slice(&header.to_bytes());
    out.extend_from_slice(&st);
    out.extend_from_slice(&data);
    Ok(out)
}

fn name_of(r: &TokenReader<'_>, idx: u32, at: usize) -> Result<Option<String>, BinaryError> {
    r.string(idx, at).map(|s| s.map(str::to_string))
}

fn type_of(r: &TokenReader<'_>, idx: u32, at: usize) -> Result<String, BinaryError> {
    Ok(r.string(idx, at)?.unwrap_or_default().to_string())
}

fn read_node(r: &mut TokenReader<'_>, depth: usize, max_depth: usize) -> Result<Node, BinaryError> {
    if depth >= max_depth {
        return Err(BinaryError::new(r.offset(), BinaryErrorKind::DepthExceeded));
    }
    let at = r.offset();
    let tok = r.next_token()?;
    let children = |r: &mut TokenReader<'_>, n: u32| -> Result<Vec<Node>, BinaryError> {
        let mut v = Vec::with_capacity((n as usize).min(r.remaining()));
        for _ in 0..n {
            v.push(read_node(r, depth + 1, max_depth)?);
        }
        Ok(v)
    };
    Ok(match tok {
        Token::Primitive {
            name, ty, value, ..
        } => Node::Scalar(Scalar {
            name: name_of(r, name, at)?,
            ty: type_of(r, ty, at)?,
            value,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Token::StringRef { name, ty, value } => Node::Scalar(Scalar {
            name: name_of(r, name, at)?,
            ty: type_of(r, ty, at)?,
            value: match r.string(value, at)? {
                Some(s) => Value::Text(s.to_string()),
                None => Value::NullRef,
            },
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Token::ObjectStart { name, ty, fields } => Node::Object(Object {
            name: name_of(r, name, at)?,
            ty: type_of(r, ty, at)?,
            method: "IArchivable".to_string(),
            fields: children(r, fields)?,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Token::Null { name } => Node::Null(Null {
            name: name_of(r, name, at)?,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Token::ListStart { name, ty, count } => Node::List(List {
            kind: ListKind::List,
            name: name_of(r, name, at)?,
            ty: Some(type_of(r, ty, at)?),
            items: children(r, count)?,
            extra_attrs: Vec::new(),
            layout: Layout::default(),
        }),
        Token::ArrayStart {
            name,
            ty,
            count,
            raw_items,
        } => {
            let elem_ty = type_of(r, ty, at)?;
            let items = match raw_items {
                Some((prim, raw)) => raw
                    .chunks_exact(prim.width())
                    .map(|c| {
                        prim.decode(c)
                            .map(|v| Node::Scalar(Scalar::new(None, &elem_ty, v)))
                            .ok_or(BinaryError::new(at, BinaryErrorKind::InvalidPrimitive))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                None => children(r, count)?,
            };
            Node::Array(Array {
                name: name_of(r, name, at)?,
                ty: elem_ty,
                content: ArrayContent::Items(items),
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
        Token::DictionaryStart { name, ty, count } => {
            let mut entries = Vec::with_capacity((count as usize).min(r.remaining()));
            for _ in 0..count {
                let key = read_node(r, depth + 1, max_depth)?;
                let value = read_node(r, depth + 1, max_depth)?;
                entries.push(Entry::new(key, value));
            }
            Node::Dictionary(Dictionary {
                kind: DictKind::Dictionary,
                name: name_of(r, name, at)?,
                ty: Some(type_of(r, ty, at)?),
                entries,
                extra_attrs: Vec::new(),
                layout: Layout::default(),
            })
        }
    })
}

fn count(n: usize) -> Result<u32, EncodeError> {
    u32::try_from(n).map_err(|_| EncodeError::TooLarge)
}

fn write_node(w: &mut TokenWriter<'_>, node: &Node) -> Result<(), EncodeError> {
    match node {
        Node::Scalar(s) => {
            let prim = PrimType::from_type_name(&s.ty);
            match (&s.value, prim) {
                (Value::NullRef, _) => w.string_ref(s.name.as_deref(), &s.ty, None),
                (Value::Text(t), Some(p)) if p.is_dotnet_primitive() => {
                    let v = p.parse_text(t)?;
                    w.primitive(s.name.as_deref(), &s.ty, p, &v)?;
                }
                (Value::Text(t), _) => w.string_ref(s.name.as_deref(), &s.ty, Some(t)),
                (v, Some(p)) => w.primitive(s.name.as_deref(), &s.ty, p, v)?,
                (v, None) => {
                    return Err(EncodeError::Unsupported(format!(
                        "typed value {v:?} with non-primitive type {:?}",
                        s.ty
                    )));
                }
            }
        }
        Node::Null(n) => w.null(n.name.as_deref()),
        Node::Object(o) => {
            w.object_start(o.name.as_deref(), &o.ty, count(o.fields.len())?);
            for f in &o.fields {
                write_node(w, f)?;
            }
        }
        Node::List(l) => {
            let (ListKind::List, Some(ty)) = (l.kind, &l.ty) else {
                return Err(EncodeError::Unsupported(format!(
                    "list {:?} without type or of kind List2",
                    l.name
                )));
            };
            w.list_start(l.name.as_deref(), ty, count(l.items.len())?);
            for i in &l.items {
                write_node(w, i)?;
            }
        }
        Node::Array(a) => {
            let prim = PrimType::from_type_name(&a.ty).filter(|p| p.is_dotnet_primitive());
            match (&a.content, prim) {
                (ArrayContent::Items(items), Some(p)) => {
                    w.array_start(a.name.as_deref(), &a.ty, count(items.len())?);
                    for it in items {
                        let Node::Scalar(s) = it else {
                            return Err(EncodeError::Unsupported(format!(
                                "non-scalar item in primitive array {:?}",
                                a.name
                            )));
                        };
                        w.raw_primitive(p, &s.value)?;
                    }
                }
                (ArrayContent::Items(items), None) => {
                    w.array_start(a.name.as_deref(), &a.ty, count(items.len())?);
                    for it in items {
                        write_node(w, it)?;
                    }
                }
                (ArrayContent::Base64(text), Some(PrimType::Byte)) => {
                    let bytes = crate::convert::base64_decode(text).ok_or_else(|| {
                        EncodeError::Unsupported(format!("invalid base64 in array {:?}", a.name))
                    })?;
                    w.array_start(a.name.as_deref(), &a.ty, count(bytes.len())?);
                    w.raw_bytes(&bytes);
                }
                (ArrayContent::Base64(_), _) => {
                    return Err(EncodeError::Unsupported(format!(
                        "base64 array {:?} of type {:?}",
                        a.name, a.ty
                    )));
                }
            }
        }
        Node::Dictionary(d) => {
            let (DictKind::Dictionary, Some(ty)) = (d.kind, &d.ty) else {
                return Err(EncodeError::Unsupported(format!(
                    "dictionary {:?} without type or of kind Dictionary2",
                    d.name
                )));
            };
            w.dictionary_start(d.name.as_deref(), ty, count(d.entries.len())?);
            for e in &d.entries {
                write_node(w, &e.key)?;
                write_node(w, &e.value)?;
            }
        }
        Node::Element(e) => {
            return Err(EncodeError::Unsupported(format!("XML element <{}>", e.tag)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
