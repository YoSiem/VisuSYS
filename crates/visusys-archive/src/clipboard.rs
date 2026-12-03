//! The CODESYS visualization-editor clipboard payload.
//!
//! CODESYS 3.5.22 puts copied visual elements on the Windows clipboard as a
//! single registered format named [`FORMAT_NAME`] (`System.Byte[]`): a .NET
//! `DataObject` wrapper around a byte array, which holds one
//! [binary archive](crate::binary) per top-level selected element, back to
//! back, without count or separator.
//!
//! ```text
//! 0      16  GUID FD9EA796-3B13-4370-A679-56106BB288FB (.NET layout)
//! 16     17  00 01000000 FFFFFFFF 01000000 00000000   NRBF header
//! 33     10  0F 01000000 <i32 len> 02                  byte[] record
//! 43     len payload = archive*
//! 43+len 1   0B                                        end of message
//! ```
//!
//! Each archive's root is an object of class [`ROOT_TYPE`] with the fields
//! `Hotkeys` (null), `Elem` (the visual element, class [`ELEMENT_TYPE`],
//! identical to the element object in the native XML) and `EditorGuid`.
//! CODESYS keeps one string table for the whole copy operation and writes
//! the cumulative table into every archive; [`encode_clipboard`] does the
//! same. Accessing the Windows clipboard itself is not part of this crate.
//!
//! ```
//! use visusys_archive::{clipboard, convert, Guid, Node};
//! let elem = Node::object(None, clipboard::ELEMENT_TYPE, vec![Node::string(Some("VisualElementName"), "Rectangle")]);
//! let root = clipboard::element_root(convert::to_binary_form(&elem)?, Guid::NIL);
//! let blob = clipboard::encode_clipboard(&[root.clone()])?;
//! let roots = clipboard::decode_clipboard(&blob)?;
//! assert_eq!(roots, vec![root]);
//! assert_eq!(clipboard::element_of(&roots[0]).unwrap().field("VisualElementName").unwrap().as_str(), Some("Rectangle"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use crate::binary::{
    self, BinaryArchive, BinaryError, BinaryReadOptions, EncodeError, Header, StringTable,
};
use crate::{Guid, Node, convert};

/// Name of the registered clipboard format.
pub const FORMAT_NAME: &str = "System.Byte[]";
/// Class id of the clipboard root object.
pub const ROOT_TYPE: &str = "{11e21b55-ad96-4a26-93ee-d77f4590ff42}";
/// Class id of a visual element.
pub const ELEMENT_TYPE: &str = "{f86c2928-8614-4cca-824b-e819ac4d58c4}";
/// The .NET serialized-object marker GUID in its on-wire byte order.
pub const DOTNET_MARKER: [u8; 16] = [
    0x96, 0xA7, 0x9E, 0xFD, 0x13, 0x3B, 0x70, 0x43, 0xA6, 0x79, 0x56, 0x10, 0x6B, 0xB2, 0x88, 0xFB,
];
const NRBF_HEADER: [u8; 17] = [
    0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00,
];
const WRAP_PREFIX: usize = 16 + 17 + 10;

/// Clipboard decoding errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClipboardError {
    /// The blob is not a .NET byte-array wrapper (and not a bare archive).
    #[error("not a CODESYS clipboard payload: {0}")]
    BadWrapper(&'static str),
    /// An archive inside the payload is malformed.
    #[error("archive {index}: {source}")]
    Archive {
        /// Index of the archive in the payload.
        index: usize,
        /// Byte offset of the archive in the payload.
        offset: usize,
        /// The archive error (offset relative to the archive).
        source: BinaryError,
    },
    /// Encoding failed.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// A root could not be converted to the binary form.
    #[error(transparent)]
    Convert(#[from] convert::ConvertError),
}

/// Strips the .NET wrapper and returns the payload. A blob that already
/// starts with the archive magic is returned unchanged.
pub fn unwrap_dotnet(blob: &[u8]) -> Result<&[u8], ClipboardError> {
    if blob.starts_with(&binary::MAGIC) {
        return Ok(blob);
    }
    if blob.len() < WRAP_PREFIX + 1 || blob[..16] != DOTNET_MARKER {
        return Err(ClipboardError::BadWrapper("missing .NET marker"));
    }
    if blob[16..33] != NRBF_HEADER {
        return Err(ClipboardError::BadWrapper("unexpected NRBF header"));
    }
    if blob[33] != 0x0F || blob[34..38] != [1, 0, 0, 0] || blob[42] != 0x02 {
        return Err(ClipboardError::BadWrapper("not a byte[] record"));
    }
    let len = i32::from_le_bytes([blob[38], blob[39], blob[40], blob[41]]);
    let len = usize::try_from(len).map_err(|_| ClipboardError::BadWrapper("negative length"))?;
    let end = WRAP_PREFIX
        .checked_add(len)
        .filter(|&e| e < blob.len())
        .ok_or(ClipboardError::BadWrapper("length exceeds blob"))?;
    if blob[end] != 0x0B {
        return Err(ClipboardError::BadWrapper("missing end-of-message record"));
    }
    Ok(&blob[WRAP_PREFIX..end])
}

/// Wraps a payload in the .NET byte-array envelope.
pub fn wrap_dotnet(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + WRAP_PREFIX + 1);
    out.extend_from_slice(&DOTNET_MARKER);
    out.extend_from_slice(&NRBF_HEADER);
    out.push(0x0F);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(payload.len() as i32).to_le_bytes());
    out.push(0x02);
    out.extend_from_slice(payload);
    out.push(0x0B);
    out
}

/// A decoded clipboard payload, kept losslessly.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardPayload {
    /// One archive per top-level element.
    pub archives: Vec<BinaryArchive>,
    /// Whether the input had the .NET wrapper.
    pub wrapped: bool,
}

impl ClipboardPayload {
    /// Parses a clipboard blob (with or without the .NET wrapper).
    pub fn parse(blob: &[u8]) -> Result<Self, ClipboardError> {
        let wrapped = !blob.starts_with(&binary::MAGIC);
        let payload = unwrap_dotnet(blob)?;
        let mut archives = Vec::new();
        let mut off = 0;
        while off < payload.len() {
            let (a, used) =
                BinaryArchive::parse_prefix(&payload[off..], &BinaryReadOptions::default())
                    .map_err(|source| ClipboardError::Archive {
                        index: archives.len(),
                        offset: off,
                        source,
                    })?;
            archives.push(a);
            off += used;
        }
        if archives.is_empty() {
            return Err(ClipboardError::BadWrapper("empty payload"));
        }
        Ok(ClipboardPayload { archives, wrapped })
    }

    /// Re-encodes every archive with its own string table; an unmodified
    /// payload is reproduced byte for byte.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ClipboardError> {
        let mut payload = Vec::new();
        for a in &self.archives {
            payload.extend_from_slice(&a.to_bytes()?);
        }
        Ok(if self.wrapped {
            wrap_dotnet(&payload)
        } else {
            payload
        })
    }

    /// The archive roots.
    pub fn roots(&self) -> Vec<&Node> {
        self.archives.iter().map(|a| &a.root).collect()
    }
}

/// Decodes a clipboard blob into one root per archive.
pub fn decode_clipboard(blob: &[u8]) -> Result<Vec<Node>, ClipboardError> {
    Ok(ClipboardPayload::parse(blob)?
        .archives
        .into_iter()
        .map(|a| a.root)
        .collect())
}

/// Encodes roots the way CODESYS does: one string table shared by the whole
/// payload, written cumulatively into every archive, wrapped for the
/// `System.Byte[]` format.
///
/// The roots may be in XML form or binary form; they are passed through
/// [`convert::to_binary_form`] first (a no-op for binary-form trees), so a
/// `string`-typed scalar read from XML is written as `System.String`.
pub fn encode_clipboard(roots: &[Node]) -> Result<Vec<u8>, ClipboardError> {
    let mut table = StringTable::new_codesys();
    let mut payload = Vec::new();
    for r in roots {
        let bin = convert::to_binary_form(r)?;
        payload.extend_from_slice(&binary::encode_with_table(
            &bin,
            &mut table,
            &Header::default(),
        )?);
    }
    Ok(wrap_dotnet(&payload))
}

/// Builds the clipboard root object around a visual element (binary form):
/// `Hotkeys` = null, `Elem` = `element` (renamed), `EditorGuid` = `editor`.
/// CODESYS ignores the editor GUID and regenerates all element identities on
/// paste.
pub fn element_root(mut element: Node, editor: Guid) -> Node {
    element.set_name(Some("Elem"));
    Node::object(
        None,
        ROOT_TYPE,
        vec![
            Node::null(Some("Hotkeys")),
            element,
            Node::guid(Some("EditorGuid"), editor),
        ],
    )
}

/// The `Elem` field of a clipboard root.
pub fn element_of(root: &Node) -> Option<&Node> {
    root.field("Elem")
}
