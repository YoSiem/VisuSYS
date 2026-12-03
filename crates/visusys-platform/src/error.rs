//! Crate-wide error type.

use std::path::Path;

/// Errors of the platform layer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A Win32 call failed.
    #[error("{context}: {message} (0x{code:08X})")]
    Os {
        context: String,
        code: u32,
        message: String,
    },
    /// File-system or stream I/O failed.
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    /// JSON (de)serialisation failed.
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// An operation did not finish in time.
    #[error("timed out: {0}")]
    Timeout(String),
    /// Nobody listens on the VisuSYS pipe.
    #[error("no VisuSYS instance is listening on {0}")]
    NotRunning(String),
    /// The peer sent something that is not protocol v1.
    #[error("protocol: {0}")]
    Protocol(String),
    /// Another process kept the clipboard open for the whole retry window.
    #[error("the clipboard is held by another process")]
    ClipboardBusy,
    /// Invalid input (bad manifest, unusable file, …).
    #[error("{0}")]
    Invalid(String),
}

/// Result alias of this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Error::Io {
            context: context.into(),
            source,
        }
    }

    pub(crate) fn io_path(what: &str, path: &Path, source: std::io::Error) -> Self {
        Error::io(format!("{what} {}", path.display()), source)
    }

    #[cfg(windows)]
    pub(crate) fn os(context: impl Into<String>, e: windows::core::Error) -> Self {
        Error::Os {
            context: context.into(),
            code: e.code().0 as u32,
            message: e.message().trim().to_string(),
        }
    }
}
