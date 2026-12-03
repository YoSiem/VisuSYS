//! Tests against the REAL Windows clipboard.
//!
//! * serialised behind one mutex (the clipboard is global);
//! * every test snapshots the clipboard first and restores it afterwards,
//!   also when it panics (HGLOBAL formats only; GDI-only content such as a
//!   bare CF_BITMAP cannot be restored);
//! * set `VISUSYS_SKIP_CLIPBOARD_TESTS=1` to skip them (CI, headless
//!   sessions, or while you are using the clipboard).
#![cfg(windows)]

use std::sync::Mutex;
use std::time::Duration;

use visusys_platform::clipboard::{
    self, CODESYS_VISU_FORMAT_NAME, ClipData, ClipboardSession, ClipboardWatcher, RestoreOptions,
};

static LOCK: Mutex<()> = Mutex::new(());

struct Restore(Option<clipboard::Snapshot>);
impl Drop for Restore {
    fn drop(&mut self) {
        if let Some(s) = self.0.take() {
            let _ = clipboard::restore_snapshot(&s, &RestoreOptions::default());
        }
    }
}

/// Lock + snapshot; `None` when the tests are switched off.
fn guard() -> Option<(std::sync::MutexGuard<'static, ()>, Restore)> {
    if std::env::var_os("VISUSYS_SKIP_CLIPBOARD_TESTS").is_some() {
        eprintln!("clipboard test skipped (VISUSYS_SKIP_CLIPBOARD_TESTS)");
        return None;
    }
    let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let snap = clipboard::snapshot().expect("snapshot clipboard");
    Some((lock, Restore(Some(snap))))
}

fn test_format() -> String {
    format!("VisuSYS.Test.{}", std::process::id())
}

fn arbitrary_bytes() -> Vec<u8> {
    let mut v: Vec<u8> = (0..=255u8).cycle().take(3 * 256 + 17).collect();
    v.extend_from_slice(&[0, 0, 0xFF, 0xFE]);
    v
}

#[test]
fn custom_format_and_text_written_atomically() {
    let Some(_g) = guard() else { return };
    let data = arbitrary_bytes();
    let before = clipboard::sequence_number();
    clipboard::write_items(
        &[
            ClipData::Registered {
                name: test_format(),
                bytes: data.clone(),
            },
            ClipData::UnicodeText("VisuSYS ✓ test".into()),
        ],
        Duration::from_secs(2),
    )
    .unwrap();
    assert_ne!(clipboard::sequence_number(), before);

    let s = ClipboardSession::open(Duration::from_secs(2)).unwrap();
    let names: Vec<String> = s.formats().into_iter().map(|f| f.name).collect();
    assert!(names.contains(&test_format()), "{names:?}");
    assert!(names.contains(&"CF_UNICODETEXT".to_string()), "{names:?}");
    let got = s.read_named(&test_format()).unwrap().unwrap();
    // GlobalSize may round up; the payload is a prefix.
    assert!(got.len() >= data.len());
    assert_eq!(&got[..data.len()], &data[..]);
    let text = s.read(clipboard::cf::UNICODETEXT).unwrap().unwrap();
    let units: Vec<u16> = text
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = units.iter().position(|&u| u == 0).unwrap();
    assert_eq!(String::from_utf16(&units[..end]).unwrap(), "VisuSYS ✓ test");
}

#[test]
fn codesys_payload_helpers() {
    let Some(_g) = guard() else { return };
    let payload = arbitrary_bytes();
    clipboard::write_codesys_payload(&payload, Some("2 visu elements")).unwrap();
    assert!(clipboard::has_codesys_payload());
    let got = clipboard::read_codesys_payload().unwrap().unwrap();
    assert_eq!(&got[..payload.len()], &payload[..]);

    clipboard::write_items(
        &[ClipData::UnicodeText("plain".into())],
        Duration::from_secs(2),
    )
    .unwrap();
    assert!(!clipboard::has_codesys_payload());
    assert_eq!(clipboard::read_codesys_payload().unwrap(), None);
    assert_eq!(
        clipboard::register_format(CODESYS_VISU_FORMAT_NAME).unwrap(),
        clipboard::register_format(CODESYS_VISU_FORMAT_NAME).unwrap()
    );
}

#[test]
fn watcher_reports_changes() {
    let Some(_g) = guard() else { return };
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w2 = woke.clone();
    let (watcher, rx) = ClipboardWatcher::start(move || {
        w2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    })
    .unwrap();
    clipboard::write_codesys_payload(&[1, 2, 3], None).unwrap();
    let change = loop {
        let c = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("WM_CLIPBOARDUPDATE");
        if c.has_codesys_payload {
            break c;
        }
    };
    assert_eq!(change.sequence, clipboard::sequence_number());
    assert!(woke.load(std::sync::atomic::Ordering::SeqCst) >= 1);
    drop(watcher); // must join promptly
}

#[test]
fn dump_and_restore_roundtrip() {
    let Some(_g) = guard() else { return };
    let data = arbitrary_bytes();
    clipboard::write_items(
        &[
            ClipData::Registered {
                name: test_format(),
                bytes: data.clone(),
            },
            ClipData::Registered {
                name: CODESYS_VISU_FORMAT_NAME.into(),
                bytes: vec![9; 100],
            },
        ],
        Duration::from_secs(2),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let m = clipboard::dump(dir.path()).unwrap();
    let e = m.formats.iter().find(|e| e.name == test_format()).unwrap();
    assert!(e.sha1.as_ref().is_some_and(|s| s.len() == 40));
    assert!(e.head_hex.as_ref().unwrap().starts_with("00 01 02"));
    assert!(dir.path().join("manifest.json").is_file());

    clipboard::write_items(&[], Duration::from_secs(2)).unwrap();
    assert!(!clipboard::has_codesys_payload());

    let rep = clipboard::restore(
        dir.path(),
        &RestoreOptions {
            only: Some(vec![test_format(), CODESYS_VISU_FORMAT_NAME.into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rep.restored.len(), 2);
    let s = ClipboardSession::open(Duration::from_secs(2)).unwrap();
    assert_eq!(
        &s.read_named(&test_format()).unwrap().unwrap()[..data.len()],
        &data[..]
    );
    assert!(clipboard::has_codesys_payload());
}
