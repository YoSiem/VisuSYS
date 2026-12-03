//! Error type of the crate.

use visusys_archive::ValueError;
use visusys_archive::binary::{BinaryError, EncodeError};
use visusys_archive::clipboard::ClipboardError;
use visusys_archive::convert::ConvertError;
use visusys_archive::xml::XmlError;

/// Errors of the document model.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    /// A clipboard payload could not be decoded or encoded.
    #[error("clipboard: {0}")]
    Clipboard(#[from] ClipboardError),
    /// A binary archive could not be decoded.
    #[error("binary archive: {0}")]
    Binary(#[from] BinaryError),
    /// A tree could not be encoded as a binary archive.
    #[error("binary encode: {0}")]
    Encode(#[from] EncodeError),
    /// XML could not be parsed.
    #[error("xml: {0}")]
    Xml(#[from] XmlError),
    /// XML ⇄ binary form conversion failed.
    #[error("convert: {0}")]
    Convert(#[from] ConvertError),
    /// A scalar value does not fit its node.
    #[error("value: {0}")]
    Value(#[from] ValueError),
    /// JSON (project file) error.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// The input is not what was expected (with an explanation).
    #[error("invalid: {0}")]
    Invalid(String),
    /// An id, page, member or template does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The property value is not legal for the member (wrong kind, enum
    /// value not in the schema, out of range …).
    #[error("illegal value for {what}: {why}")]
    IllegalValue {
        /// Property or field.
        what: String,
        /// Reason.
        why: String,
    },
}

impl ModelError {
    pub(crate) fn invalid(s: impl Into<String>) -> Self {
        ModelError::Invalid(s.into())
    }
    pub(crate) fn not_found(s: impl Into<String>) -> Self {
        ModelError::NotFound(s.into())
    }
    pub(crate) fn illegal(what: impl Into<String>, why: impl Into<String>) -> Self {
        ModelError::IllegalValue {
            what: what.into(),
            why: why.into(),
        }
    }
}

/// Result alias.
pub type Result<T, E = ModelError> = std::result::Result<T, E>;
