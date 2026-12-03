//! Raw Win32 clipboard transport.
//!
//! CODESYS 3.5.22 copies visualization elements as one registered format,
//! [`CODESYS_VISU_FORMAT_NAME`] (`System.Byte[]`, a .NET `DataObject`
//! envelope around the CODESYS binary archive). Plain `EmptyClipboard` +
//! `SetClipboardData` from any process is enough for CODESYS' native Ctrl+V
//! (research 01, §4), so this module uses the plain Win32 clipboard only.
//!
//! **OLE seam.** All writes go through [`write_items`]. Should a future
//! CODESYS need a live OLE `IDataObject` (`OleSetClipboard`), implement it
//! behind that one function; readers are unaffected because OLE renders
//! HGLOBALs for Win32 readers anyway.
//!
//! Call sequences follow the research tool `cliptool.py` (dump/restore):
//! `OpenClipboard` with retry → `EnumClipboardFormats` → `GetClipboardFormatNameW`
//! → `GetClipboardData` + `GlobalSize`/`GlobalLock` for HGLOBAL formats only;
//! writing from a message-only owner window → `EmptyClipboard` →
//! `RegisterClipboardFormatW` → `GlobalAlloc(GMEM_MOVEABLE)` → `SetClipboardData`.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use windows::Win32::Foundation::{
    GlobalFree, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats,
    GetClipboardData, GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowThreadProcessId, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use crate::error::{Error, Result};
use crate::paths::hex;
use crate::win::{MessageWindow, wide};

/// Registered clipboard format CODESYS uses for visualization elements.
pub const CODESYS_VISU_FORMAT_NAME: &str = "System.Byte[]";
/// Registered format name of PNG images (understood by Office, browsers, …).
pub const PNG_FORMAT_NAME: &str = "PNG";
/// Default time to wait for another process to release the clipboard.
pub const DEFAULT_OPEN_TIMEOUT: Duration = Duration::from_secs(2);

/// Predefined formats (`CF_*`).
pub mod cf {
    pub const TEXT: u32 = 1;
    pub const BITMAP: u32 = 2;
    pub const METAFILEPICT: u32 = 3;
    pub const OEMTEXT: u32 = 7;
    pub const DIB: u32 = 8;
    pub const PALETTE: u32 = 9;
    pub const UNICODETEXT: u32 = 13;
    pub const ENHMETAFILE: u32 = 14;
    pub const HDROP: u32 = 15;
    pub const LOCALE: u32 = 16;
    pub const DIBV5: u32 = 17;
}

/// OLE bookkeeping formats that point into the (possibly dead) source
/// process; never restored by default.
pub const OLE_BOOKKEEPING_FORMATS: [&str; 2] = ["DataObject", "Ole Private Data"];

const PREDEFINED: &[(u32, &str)] = &[
    (1, "CF_TEXT"),
    (2, "CF_BITMAP"),
    (3, "CF_METAFILEPICT"),
    (4, "CF_SYLK"),
    (5, "CF_DIF"),
    (6, "CF_TIFF"),
    (7, "CF_OEMTEXT"),
    (8, "CF_DIB"),
    (9, "CF_PALETTE"),
    (10, "CF_PENDATA"),
    (11, "CF_RIFF"),
    (12, "CF_WAVE"),
    (13, "CF_UNICODETEXT"),
    (14, "CF_ENHMETAFILE"),
    (15, "CF_HDROP"),
    (16, "CF_LOCALE"),
    (17, "CF_DIBV5"),
    (0x80, "CF_OWNERDISPLAY"),
    (0x81, "CF_DSPTEXT"),
    (0x82, "CF_DSPBITMAP"),
    (0x83, "CF_DSPMETAFILEPICT"),
    (0x8E, "CF_DSPENHMETAFILE"),
];

/// Whether format `id` is backed by an HGLOBAL (and thus readable as bytes).
/// GDI-handle formats and private ranges are not.
pub fn is_hglobal_format(id: u32) -> bool {
    !matches!(
        id,
        2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E | 0x200..=0x3FF
    )
}

/// Name of a format: `CF_*` for predefined ones, the registered name
/// otherwise, `#<id>` when unknown.
pub fn format_name(id: u32) -> String {
    if let Some((_, n)) = PREDEFINED.iter().find(|(i, _)| *i == id) {
        return (*n).to_string();
    }
    let mut buf = [0u16; 256];
    // SAFETY: the buffer is valid for its length.
    let n = unsafe { GetClipboardFormatNameW(id, &mut buf) };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        format!("#{id}")
    }
}

/// Registers (or looks up) a named format. Ids are per session: never
/// persist them, persist the name.
pub fn register_format(name: &str) -> Result<u32> {
    if let Some((id, _)) = PREDEFINED.iter().find(|(_, n)| *n == name) {
        return Ok(*id);
    }
    let w = wide(name);
    // SAFETY: `w` is NUL-terminated and outlives the call.
    let id = unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) };
    if id == 0 {
        return Err(Error::Invalid(format!(
            "RegisterClipboardFormatW({name:?}) failed"
        )));
    }
    Ok(id)
}

/// `GetClipboardSequenceNumber()`: changes on every clipboard write. Cheap;
/// suitable for polling from a GUI frame.
pub fn sequence_number() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetClipboardSequenceNumber() }
}

/// Whether the clipboard currently offers format `id` (no open needed).
pub fn is_format_available(id: u32) -> bool {
    // SAFETY: no pointers involved.
    unsafe { IsClipboardFormatAvailable(id) }.is_ok()
}

/// Whether the clipboard currently holds a CODESYS visu payload (cheap: no
/// open, no copy).
pub fn has_codesys_payload() -> bool {
    register_format(CODESYS_VISU_FORMAT_NAME)
        .map(is_format_available)
        .unwrap_or(false)
}

/// One format on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatInfo {
    pub id: u32,
    pub name: String,
    pub registered: bool,
    pub hglobal: bool,
}

/// Data to put on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipData {
    /// Raw bytes under a registered format name (e.g. `System.Byte[]`).
    Registered { name: String, bytes: Vec<u8> },
    /// Raw bytes under a predefined format id (`CF_*`, HGLOBAL formats only).
    Predefined { id: u32, bytes: Vec<u8> },
    /// `CF_UNICODETEXT` (NUL terminator added).
    UnicodeText(String),
    /// PNG file bytes under the registered `PNG` format.
    Png(Vec<u8>),
    /// `CF_DIB`: BITMAPINFOHEADER + pixels, see [`dib_from_rgba`].
    Dib(Vec<u8>),
}

impl ClipData {
    fn resolve(&self) -> Result<(u32, std::borrow::Cow<'_, [u8]>)> {
        use std::borrow::Cow;
        Ok(match self {
            ClipData::Registered { name, bytes } => (register_format(name)?, Cow::Borrowed(bytes)),
            ClipData::Predefined { id, bytes } => {
                if !is_hglobal_format(*id) {
                    return Err(Error::Invalid(format!("format {id} is not HGLOBAL-backed")));
                }
                (*id, Cow::Borrowed(bytes))
            }
            ClipData::UnicodeText(s) => {
                let mut v = Vec::with_capacity(s.len() * 2 + 2);
                for u in s.encode_utf16().chain(std::iter::once(0)) {
                    v.extend_from_slice(&u.to_le_bytes());
                }
                (cf::UNICODETEXT, Cow::Owned(v))
            }
            ClipData::Png(b) => (register_format(PNG_FORMAT_NAME)?, Cow::Borrowed(b)),
            ClipData::Dib(b) => (cf::DIB, Cow::Borrowed(b)),
        })
    }
}

/// A 32-bpp bottom-up `CF_DIB` from top-down RGBA pixels.
pub fn dib_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let n = (width as usize) * (height as usize) * 4;
    if rgba.len() != n {
        return Err(Error::Invalid(format!(
            "expected {n} RGBA bytes, got {}",
            rgba.len()
        )));
    }
    let mut v = Vec::with_capacity(40 + n);
    v.extend_from_slice(&40u32.to_le_bytes()); // biSize
    v.extend_from_slice(&(width as i32).to_le_bytes());
    v.extend_from_slice(&(height as i32).to_le_bytes()); // positive = bottom-up
    v.extend_from_slice(&1u16.to_le_bytes()); // planes
    v.extend_from_slice(&32u16.to_le_bytes()); // bpp
    v.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    v.extend_from_slice(&(n as u32).to_le_bytes());
    v.extend_from_slice(&[0u8; 16]); // ppm x/y, clr used/important
    let row = width as usize * 4;
    for y in (0..height as usize).rev() {
        for px in rgba[y * row..(y + 1) * row].chunks_exact(4) {
            v.extend_from_slice(&[px[2], px[1], px[0], px[3]]); // BGRA
        }
    }
    Ok(v)
}

/// RAII clipboard session (`OpenClipboard` … `CloseClipboard`).
///
/// Keep sessions short: while open, no other process can use the clipboard.
pub struct ClipboardSession {
    // Declared before `_owner` so the clipboard is closed before the owner
    // window is destroyed.
    _open: OpenGuard,
    _owner: Option<MessageWindow>,
}

struct OpenGuard;
impl Drop for OpenGuard {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful OpenClipboard on this thread.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn open_with_retry(owner: Option<HWND>, timeout: Duration) -> Result<OpenGuard> {
    let deadline = Instant::now() + timeout;
    loop {
        // SAFETY: `owner` is a window of this thread or None.
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return Ok(OpenGuard);
        }
        if Instant::now() >= deadline {
            return Err(Error::ClipboardBusy);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl ClipboardSession {
    /// Opens the clipboard for reading (no owner window).
    pub fn open(timeout: Duration) -> Result<Self> {
        Ok(Self {
            _open: open_with_retry(None, timeout)?,
            _owner: None,
        })
    }

    /// Opens the clipboard for writing, owned by a fresh message-only window
    /// (with a NULL owner `EmptyClipboard` would make `SetClipboardData`
    /// unreliable).
    pub fn open_for_write(timeout: Duration) -> Result<Self> {
        let owner = MessageWindow::new()?;
        let open = open_with_retry(Some(owner.0), timeout)?;
        Ok(Self {
            _open: open,
            _owner: Some(owner),
        })
    }

    /// Formats in enumeration order.
    pub fn formats(&self) -> Vec<FormatInfo> {
        let mut out = Vec::new();
        let mut id = 0u32;
        loop {
            // SAFETY: the clipboard is open on this thread.
            id = unsafe { EnumClipboardFormats(id) };
            if id == 0 {
                break;
            }
            out.push(FormatInfo {
                id,
                name: format_name(id),
                registered: id >= 0xC000,
                hglobal: is_hglobal_format(id),
            });
        }
        out
    }

    /// Process id of the clipboard owner window, if any.
    pub fn owner_pid(&self) -> Option<u32> {
        // SAFETY: no pointers except the out parameter below.
        let hwnd = unsafe { GetClipboardOwner() }.ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        // SAFETY: valid out pointer; an invalid hwnd just yields 0.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        (pid != 0).then_some(pid)
    }

    /// Bytes of an HGLOBAL format; `None` when absent. Note: `GlobalSize`
    /// may round up, so payload parsers must trust their own length fields.
    pub fn read(&self, id: u32) -> Result<Option<Vec<u8>>> {
        if !is_hglobal_format(id) {
            return Err(Error::Invalid(format!(
                "format {id} ({}) is not HGLOBAL-backed",
                format_name(id)
            )));
        }
        if !is_format_available(id) {
            return Ok(None);
        }
        // SAFETY: the clipboard is open; the returned handle belongs to the
        // clipboard and stays valid until we close it.
        let h = match unsafe { GetClipboardData(id) } {
            Ok(h) => h,
            Err(e) => return Err(Error::os(format!("GetClipboardData({id})"), e)),
        };
        let hg = HGLOBAL(h.0);
        // SAFETY: `hg` is a valid HGLOBAL owned by the clipboard.
        let size = unsafe { GlobalSize(hg) };
        // SAFETY: as above; lock returns a pointer to `size` readable bytes.
        let p = unsafe { GlobalLock(hg) };
        if p.is_null() {
            return Err(Error::Invalid(format!("GlobalLock failed for format {id}")));
        }
        // SAFETY: `p` points to `size` bytes while locked.
        let data = unsafe { std::slice::from_raw_parts(p.cast::<u8>(), size) }.to_vec();
        // SAFETY: balanced with the lock above; "error" here only means the
        // lock count reached zero.
        unsafe {
            let _ = GlobalUnlock(hg);
        }
        Ok(Some(data))
    }

    /// [`read`](Self::read) by registered name.
    pub fn read_named(&self, name: &str) -> Result<Option<Vec<u8>>> {
        self.read(register_format(name)?)
    }

    /// Replaces the clipboard content with `items`, atomically (one
    /// `EmptyClipboard`, then every format). Requires
    /// [`open_for_write`](Self::open_for_write).
    pub fn write(&mut self, items: &[ClipData]) -> Result<()> {
        if self._owner.is_none() {
            return Err(Error::Invalid("session was not opened for writing".into()));
        }
        // SAFETY: the clipboard is open on this thread with an owner window.
        unsafe { EmptyClipboard() }.map_err(|e| Error::os("EmptyClipboard", e))?;
        for item in items {
            let (id, bytes) = item.resolve()?;
            set_hglobal(id, &bytes)?;
        }
        Ok(())
    }
}

fn set_hglobal(id: u32, bytes: &[u8]) -> Result<()> {
    // SAFETY: allocation of at least one byte; checked for failure.
    let h = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }
        .map_err(|e| Error::os("GlobalAlloc", e))?;
    // SAFETY: `h` is a fresh movable block of >= len bytes; we copy exactly
    // `len` bytes into it while locked.
    unsafe {
        let p = GlobalLock(h);
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err(Error::Invalid("GlobalLock failed".into()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(h);
    }
    // SAFETY: on success the system owns `h`; on failure we still own it and free it.
    match unsafe { SetClipboardData(id, Some(HANDLE(h.0))) } {
        Ok(_) => Ok(()),
        Err(e) => {
            // SAFETY: ownership was not transferred.
            unsafe {
                let _ = GlobalFree(Some(h));
            }
            Err(Error::os(
                format!("SetClipboardData({})", format_name(id)),
                e,
            ))
        }
    }
}

/// Writes several formats atomically. **The** write seam of the crate (see
/// module docs for the OLE alternative).
pub fn write_items(items: &[ClipData], timeout: Duration) -> Result<()> {
    ClipboardSession::open_for_write(timeout)?.write(items)
}

/// Puts a CODESYS visu payload (the complete `System.Byte[]` HGLOBAL content,
/// i.e. .NET envelope + archives, as produced by `visusys-archive`) on the
/// clipboard, optionally with a human-readable `CF_UNICODETEXT` alongside.
pub fn write_codesys_payload(bytes: &[u8], also_text: Option<&str>) -> Result<()> {
    let mut items = vec![ClipData::Registered {
        name: CODESYS_VISU_FORMAT_NAME.into(),
        bytes: bytes.to_vec(),
    }];
    if let Some(t) = also_text {
        items.push(ClipData::UnicodeText(t.into()));
    }
    write_items(&items, DEFAULT_OPEN_TIMEOUT)
}

/// The `System.Byte[]` HGLOBAL bytes, if present. `System.Byte[]` is a
/// generic .NET format: validate the envelope before trusting it.
pub fn read_codesys_payload() -> Result<Option<Vec<u8>>> {
    if !has_codesys_payload() {
        return Ok(None);
    }
    ClipboardSession::open(DEFAULT_OPEN_TIMEOUT)?.read_named(CODESYS_VISU_FORMAT_NAME)
}

// ---------------------------------------------------------------------------
// Snapshot, dump and restore
// ---------------------------------------------------------------------------

/// All formats of the clipboard with the bytes of the HGLOBAL ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub sequence: u32,
    pub owner_pid: Option<u32>,
    pub formats: Vec<(FormatInfo, Option<Vec<u8>>)>,
}

/// Captures the whole clipboard.
pub fn snapshot() -> Result<Snapshot> {
    let s = ClipboardSession::open(DEFAULT_OPEN_TIMEOUT)?;
    let mut formats = Vec::new();
    for f in s.formats() {
        let data = if f.hglobal {
            s.read(f.id).ok().flatten()
        } else {
            None
        };
        formats.push((f, data));
    }
    Ok(Snapshot {
        sequence: sequence_number(),
        owner_pid: s.owner_pid(),
        formats,
    })
}

/// Options for [`restore_snapshot`] / [`restore`].
#[derive(Debug, Clone, Default)]
pub struct RestoreOptions {
    /// Also restore `DataObject` / `Ole Private Data` (normally pointless).
    pub with_ole: bool,
    /// Restrict to these format names.
    pub only: Option<Vec<String>>,
}

/// What [`restore_snapshot`] / [`restore`] put back or skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    pub restored: Vec<String>,
    pub skipped: Vec<(String, String)>,
}

fn select_items(
    entries: &[(FormatInfo, Option<Vec<u8>>)],
    opts: &RestoreOptions,
) -> (Vec<ClipData>, RestoreReport) {
    let names: Vec<&str> = entries.iter().map(|(f, _)| f.name.as_str()).collect();
    let has_unicode = names.contains(&"CF_UNICODETEXT");
    let mut items = Vec::new();
    let mut rep = RestoreReport::default();
    for (f, data) in entries {
        let skip = |why: &str, rep: &mut RestoreReport| {
            rep.skipped.push((f.name.clone(), why.to_string()));
        };
        let Some(bytes) = data else {
            skip("no HGLOBAL data", &mut rep);
            continue;
        };
        if let Some(only) = &opts.only
            && !only.iter().any(|n| n == &f.name)
        {
            skip("not selected", &mut rep);
            continue;
        }
        if !opts.with_ole && OLE_BOOKKEEPING_FORMATS.contains(&f.name.as_str()) {
            skip("OLE bookkeeping", &mut rep);
            continue;
        }
        if has_unicode && matches!(f.name.as_str(), "CF_TEXT" | "CF_OEMTEXT" | "CF_LOCALE") {
            skip("synthesized from CF_UNICODETEXT", &mut rep);
            continue;
        }
        items.push(if f.registered {
            ClipData::Registered {
                name: f.name.clone(),
                bytes: bytes.clone(),
            }
        } else {
            ClipData::Predefined {
                id: f.id,
                bytes: bytes.clone(),
            }
        });
        rep.restored.push(f.name.clone());
    }
    (items, rep)
}

/// Puts a [`Snapshot`] back (HGLOBAL formats only; GDI handles are lost).
/// An empty snapshot empties the clipboard.
pub fn restore_snapshot(snap: &Snapshot, opts: &RestoreOptions) -> Result<RestoreReport> {
    let (items, rep) = select_items(&snap.formats, opts);
    write_items(&items, DEFAULT_OPEN_TIMEOUT)?;
    Ok(rep)
}

/// `manifest.json` of a clipboard dump. Field names match the research tool
/// `cliptool.py`, so dumps of either tool can be restored by both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub captured: String,
    #[serde(default)]
    pub clipboard_seq: u32,
    #[serde(default)]
    pub owner_pid: u32,
    pub formats: Vec<ManifestEntry>,
}

/// One format in a [`Manifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    #[serde(default)]
    pub order: u32,
    pub id: u32,
    pub name: String,
    pub registered: bool,
    #[serde(default)]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_hex: Option<String>,
}

fn safe_file_name(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.+".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Writes every HGLOBAL format to `dir\<id>_<name>.bin` plus `manifest.json`.
pub fn dump(dir: &Path) -> Result<Manifest> {
    std::fs::create_dir_all(dir).map_err(|e| Error::io_path("create", dir, e))?;
    let snap = snapshot()?;
    let mut formats = Vec::new();
    for (order, (f, data)) in snap.formats.iter().enumerate() {
        let mut e = ManifestEntry {
            order: order as u32,
            id: f.id,
            name: f.name.clone(),
            registered: f.registered,
            kind: String::new(),
            file: None,
            size: None,
            sha1: None,
            head_hex: None,
        };
        match data {
            None if !f.hglobal => e.kind = "gdi-handle (listed only)".into(),
            None => e.kind = "unreadable".into(),
            Some(bytes) => {
                let file = format!("{}_{}.bin", f.id, safe_file_name(&f.name));
                let p = dir.join(&file);
                std::fs::write(&p, bytes).map_err(|err| Error::io_path("write", &p, err))?;
                e.kind = "hglobal".into();
                e.file = Some(file);
                e.size = Some(bytes.len() as u64);
                e.sha1 = Some(hex(&Sha1::digest(bytes)));
                e.head_hex = Some(
                    bytes
                        .iter()
                        .take(64)
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
        }
        formats.push(e);
    }
    let m = Manifest {
        captured: unix_timestamp_string(),
        clipboard_seq: snap.sequence,
        owner_pid: snap.owner_pid.unwrap_or(0),
        formats,
    };
    let p = dir.join("manifest.json");
    std::fs::write(&p, serde_json::to_vec_pretty(&m)?)
        .map_err(|e| Error::io_path("write", &p, e))?;
    Ok(m)
}

/// Restores a [`dump`] (or a `cliptool.py dump`) directory.
pub fn restore(dir: &Path, opts: &RestoreOptions) -> Result<RestoreReport> {
    let p = dir.join("manifest.json");
    let text = std::fs::read(&p).map_err(|e| Error::io_path("read", &p, e))?;
    let m: Manifest = serde_json::from_slice(&text)?;
    let mut entries = Vec::new();
    for e in &m.formats {
        let data = match &e.file {
            Some(f) => {
                let fp = dir.join(f);
                Some(std::fs::read(&fp).map_err(|err| Error::io_path("read", &fp, err))?)
            }
            None => None,
        };
        entries.push((
            FormatInfo {
                id: e.id,
                name: e.name.clone(),
                registered: e.registered,
                hglobal: is_hglobal_format(e.id) || e.registered,
            },
            data,
        ));
    }
    let (items, rep) = select_items(&entries, opts);
    write_items(&items, DEFAULT_OPEN_TIMEOUT)?;
    Ok(rep)
}

fn unix_timestamp_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    crate::utc_timestamp(secs)
}

// ---------------------------------------------------------------------------
// Change notification
// ---------------------------------------------------------------------------

/// A clipboard change seen by [`ClipboardWatcher`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardChange {
    pub sequence: u32,
    /// The clipboard now offers [`CODESYS_VISU_FORMAT_NAME`].
    pub has_codesys_payload: bool,
}

struct WatchState {
    tx: Sender<ClipboardChange>,
    wake: Arc<dyn Fn() + Send + Sync>,
    codesys_format: u32,
}

thread_local! {
    static WATCH: RefCell<Option<WatchState>> = const { RefCell::new(None) };
}

/// Background thread with a message-only window registered via
/// `AddClipboardFormatListener`. Every `WM_CLIPBOARDUPDATE` becomes a
/// [`ClipboardChange`] on the channel followed by the wake callback. Stops on
/// drop. (Alternative without a thread: poll [`sequence_number`] and
/// [`has_codesys_payload`] once per frame.)
pub struct ClipboardWatcher {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

const WATCH_CLASS: PCWSTR = w!("VisuSYSClipboardWatcher");

extern "system" fn watch_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            WATCH.with(|w| {
                if let Some(s) = w.borrow().as_ref() {
                    let change = ClipboardChange {
                        sequence: sequence_number(),
                        has_codesys_payload: is_format_available(s.codesys_format),
                    };
                    if s.tx.send(change).is_ok() {
                        (s.wake)();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: `hwnd` is our window, destroyed on its own thread.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: `hwnd` is our window; the listener was added for it.
            unsafe {
                let _ = RemoveClipboardFormatListener(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // SAFETY: default processing with the original arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

impl ClipboardWatcher {
    /// Starts watching. `wake` runs on the watcher thread after each change.
    pub fn start(
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<(Self, Receiver<ClipboardChange>)> {
        let codesys_format = register_format(CODESYS_VISU_FORMAT_NAME)?;
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel::<Result<isize>>();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let thread = std::thread::Builder::new()
            .name("visusys-clipboard-watch".into())
            .spawn(move || {
                WATCH.with(|w| {
                    *w.borrow_mut() = Some(WatchState {
                        tx,
                        wake,
                        codesys_format,
                    })
                });
                let hwnd = match create_watch_window() {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(hwnd.0 as isize));
                let mut msg = MSG::default();
                // SAFETY: standard message loop on the thread owning the window.
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        DispatchMessageW(&msg);
                    }
                }
                WATCH.with(|w| *w.borrow_mut() = None);
            })
            .map_err(|e| Error::io("spawn clipboard watcher", e))?;
        let hwnd = ready_rx
            .recv()
            .map_err(|_| Error::Invalid("clipboard watcher thread died".into()))??;
        Ok((
            Self {
                hwnd,
                thread: Some(thread),
            },
            rx,
        ))
    }
}

fn create_watch_window() -> Result<HWND> {
    // SAFETY: module handle of this executable; no pointers kept.
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(PCWSTR::null()) }
        .map_err(|e| Error::os("GetModuleHandleW", e))?
        .into();
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(watch_wndproc),
        hInstance: hinst,
        lpszClassName: WATCH_CLASS,
        ..Default::default()
    };
    // SAFETY: `class` is fully initialised; re-registration simply fails
    // (class already exists), which is fine.
    unsafe { RegisterClassExW(&class) };
    // SAFETY: class registered above; static strings; message-only parent.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            WATCH_CLASS,
            w!("VisuSYS clipboard watcher"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinst),
            None,
        )
    }
    .map_err(|e| Error::os("CreateWindowExW(watcher)", e))?;
    // SAFETY: `hwnd` is our freshly created window.
    if let Err(e) = unsafe { AddClipboardFormatListener(hwnd) } {
        // SAFETY: destroy the window we just created.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Err(Error::os("AddClipboardFormatListener", e));
    }
    Ok(hwnd)
}

impl Drop for ClipboardWatcher {
    fn drop(&mut self) {
        // SAFETY: posting to our watcher window; harmless if it is already gone.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hglobal_classification() {
        assert!(is_hglobal_format(cf::UNICODETEXT));
        assert!(is_hglobal_format(0xC270));
        assert!(!is_hglobal_format(cf::BITMAP));
        assert!(!is_hglobal_format(0x250));
    }

    #[test]
    fn dib_layout() {
        let d = dib_from_rgba(1, 2, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        assert_eq!(d.len(), 48);
        // bottom-up: first stored row is the last RGBA row, as BGRA
        assert_eq!(&d[40..44], &[7, 6, 5, 8]);
        assert!(dib_from_rgba(2, 2, &[0; 4]).is_err());
    }

    #[test]
    fn selection_skips_ole_and_synth() {
        let fi = |id: u32, name: &str| FormatInfo {
            id,
            name: name.into(),
            registered: id >= 0xC000,
            hglobal: true,
        };
        let entries = vec![
            (fi(0xC009, "DataObject"), Some(vec![1])),
            (fi(0xC270, "System.Byte[]"), Some(vec![2])),
            (fi(13, "CF_UNICODETEXT"), Some(vec![0, 0])),
            (fi(1, "CF_TEXT"), Some(vec![0])),
        ];
        let (items, rep) = select_items(&entries, &RestoreOptions::default());
        assert_eq!(items.len(), 2);
        assert_eq!(rep.restored, vec!["System.Byte[]", "CF_UNICODETEXT"]);
        assert_eq!(rep.skipped.len(), 2);
    }
}
