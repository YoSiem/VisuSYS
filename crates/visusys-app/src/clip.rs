//! Clipboard transport behind a trait, so the UI tests can run with an
//! in-memory clipboard and the real Win32 one is exercised only when wanted.

use std::sync::{Arc, Mutex};

/// Clipboard failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClipError {
    /// Another process kept the clipboard open (retried for 2 s).
    #[error("the clipboard is in use by another program")]
    Busy,
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

/// The clipboard as the app sees it.
pub trait ClipboardService: Send {
    /// Writes the CODESYS payload (`System.Byte[]`) plus a text summary.
    fn write_codesys(&mut self, payload: &[u8], summary: &str) -> Result<(), ClipError>;
    /// Reads the CODESYS payload, if present.
    fn read_codesys(&mut self) -> Result<Option<Vec<u8>>, ClipError>;
    /// `true` if a CODESYS payload is available (cheap, no open).
    fn has_codesys(&self) -> bool;
    /// Clipboard sequence number (changes with every write by anyone).
    fn sequence(&self) -> u32;
    /// Plain text (for text fields when the app handles Ctrl+V itself).
    fn read_text(&mut self) -> Option<String>;
    /// Writes plain text.
    fn write_text(&mut self, text: &str) -> Result<(), ClipError>;
}

/// The Windows clipboard through `visusys-platform`.
#[derive(Debug, Default)]
pub struct WinClipboard;

#[cfg(windows)]
fn map_err(e: visusys_platform::Error) -> ClipError {
    match e {
        visusys_platform::Error::ClipboardBusy | visusys_platform::Error::Timeout(_) => {
            ClipError::Busy
        }
        other => ClipError::Other(other.to_string()),
    }
}

#[cfg(windows)]
impl ClipboardService for WinClipboard {
    fn write_codesys(&mut self, payload: &[u8], summary: &str) -> Result<(), ClipError> {
        visusys_platform::clipboard::write_codesys_payload(payload, Some(summary)).map_err(map_err)
    }
    fn read_codesys(&mut self) -> Result<Option<Vec<u8>>, ClipError> {
        visusys_platform::clipboard::read_codesys_payload().map_err(map_err)
    }
    fn has_codesys(&self) -> bool {
        visusys_platform::clipboard::has_codesys_payload()
    }
    fn sequence(&self) -> u32 {
        visusys_platform::clipboard::sequence_number()
    }
    fn read_text(&mut self) -> Option<String> {
        use visusys_platform::clipboard::{ClipboardSession, DEFAULT_OPEN_TIMEOUT, cf};
        let s = ClipboardSession::open(DEFAULT_OPEN_TIMEOUT).ok()?;
        let bytes = s.read(cf::UNICODETEXT).ok()??;
        let words: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        Some(String::from_utf16_lossy(&words))
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipError> {
        use visusys_platform::clipboard::{ClipData, DEFAULT_OPEN_TIMEOUT, write_items};
        write_items(&[ClipData::UnicodeText(text.into())], DEFAULT_OPEN_TIMEOUT).map_err(map_err)
    }
}

/// Shared state of [`MemoryClipboard`].
#[derive(Debug, Default)]
pub struct MemoryState {
    /// CODESYS payload.
    pub codesys: Option<Vec<u8>>,
    /// Text.
    pub text: Option<String>,
    /// Sequence number.
    pub seq: u32,
    /// Fail the next `n` writes with [`ClipError::Busy`].
    pub busy_writes: u32,
}

/// In-memory clipboard for tests (cloneable handle to shared state).
#[derive(Clone, Debug, Default)]
pub struct MemoryClipboard(pub Arc<Mutex<MemoryState>>);

impl ClipboardService for MemoryClipboard {
    fn write_codesys(&mut self, payload: &[u8], summary: &str) -> Result<(), ClipError> {
        let mut s = self
            .0
            .lock()
            .map_err(|_| ClipError::Other("poisoned".into()))?;
        if s.busy_writes > 0 {
            s.busy_writes -= 1;
            return Err(ClipError::Busy);
        }
        s.codesys = Some(payload.to_vec());
        s.text = Some(summary.to_string());
        s.seq += 1;
        Ok(())
    }
    fn read_codesys(&mut self) -> Result<Option<Vec<u8>>, ClipError> {
        Ok(self.0.lock().ok().and_then(|s| s.codesys.clone()))
    }
    fn has_codesys(&self) -> bool {
        self.0.lock().is_ok_and(|s| s.codesys.is_some())
    }
    fn sequence(&self) -> u32 {
        self.0.lock().map(|s| s.seq).unwrap_or(0)
    }
    fn read_text(&mut self) -> Option<String> {
        self.0.lock().ok().and_then(|s| s.text.clone())
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipError> {
        let mut s = self
            .0
            .lock()
            .map_err(|_| ClipError::Other("poisoned".into()))?;
        s.text = Some(text.to_string());
        s.codesys = None;
        s.seq += 1;
        Ok(())
    }
}
