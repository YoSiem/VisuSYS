//! # visusys-archive
//!
//! Lossless model and codecs for the CODESYS 3.5 *archive* object graph — the
//! serialization CODESYS uses for project objects (`.export` files, cts
//! `project-view` XML), for the visual element repository (`description`,
//! `translatedtexts`, … under `%ProgramData%\CODESYS\Visual Elements`) and for
//! the visualization editor's clipboard.
//!
//! Everything in this crate was learned from data files written by CODESYS;
//! nothing was decompiled.
//!
//! ## Layers
//!
//! * [`Node`] — the tree: scalars, nulls, objects (`{class-guid}` with named
//!   fields in order), lists, typed arrays, dictionaries, plus a generic
//!   [`Element`] for anything that is not an archive construct. One model
//!   serves both serializations.
//! * [`xml`] — native XML reader/writer. `write(parse(bytes)) == bytes`
//!   byte for byte; edited and new nodes are written in canonical CODESYS
//!   formatting.
//! * [`binary`] — the binary archive format: header with CRC-32 checksums,
//!   UTF-16 string table, LEB128 varints and a tagged token stream. The
//!   token layer ([`binary::TokenReader`], [`binary::TokenWriter`]) is public
//!   for tools that need it; [`binary::BinaryArchive`] maps archives to
//!   [`Node`] trees and back, byte-identically.
//! * [`clipboard`] — the `System.Byte[]` clipboard payload of the
//!   visualization editor (.NET wrapper around one binary archive per
//!   top-level element).
//! * [`convert`] — converts trees between the XML form (all scalars as text,
//!   type `string`) and the binary form (typed primitives, `System.String`).
//!
//! ## Example
//!
//! ```
//! use visusys_archive::{xml::XmlDocument, Node};
//!
//! let src = "<?xml version='1.0' encoding='utf-8'?>\n\
//! <Single Type=\"{f86c2928-8614-4cca-824b-e819ac4d58c4}\" Method=\"IArchivable\">\n\
//! \x20     <Single Name=\"VisualElementName\" Type=\"string\">Rectangle</Single>\n\
//! \x20     <Single Name=\"VisualElementId\" Type=\"int\">7</Single>\n\
//! \x20   </Single>\n    ";
//! let mut doc = XmlDocument::parse(src.as_bytes())?;
//! assert_eq!(doc.to_bytes(), src.as_bytes()); // lossless
//!
//! let id = doc.root.field_mut("VisualElementId").unwrap();
//! id.set_i32(8)?;
//! assert!(doc.to_xml_string().contains("<Single Name=\"VisualElementId\" Type=\"int\">8</Single>"));
//!
//! // the same tree as a clipboard payload and back
//! let bin = visusys_archive::convert::to_binary_form(&doc.root)?;
//! let bytes = visusys_archive::binary::encode_archive(&bin)?;
//! let back = visusys_archive::binary::BinaryArchive::parse(&bytes)?;
//! assert_eq!(visusys_archive::convert::to_xml_form(&back.root)?, {
//!     let mut r = doc.root.clone(); r.clear_layout(); r
//! });
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod binary;
pub mod clipboard;
pub mod convert;
mod guid;
mod node;
mod value;
pub mod xml;

pub use guid::{Guid, GuidParseError};
pub use node::{
    Array, ArrayContent, Attr, DictKind, Dictionary, Element, Entry, List, ListKind, Node,
    NodeKind, Null, Object, Scalar,
};
pub use value::{PrimType, Value, ValueError};
