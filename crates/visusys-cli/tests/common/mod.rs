//! Shared helpers of the integration tests: they drive the real
//! `visusys-cli` binary.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

/// The binary, with the built-in schema (deterministic on machines with and
/// without CODESYS) and colours off.
pub fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_visusys-cli"));
    c.env("NO_COLOR", "1")
        .env_remove("VISUSYS_SYMBOLS")
        .env_remove("RUST_LOG")
        .args(["--schema", "builtin"]);
    c
}

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn archive_fixtures() -> PathBuf {
    crate_dir().join("../visusys-archive/tests/fixtures")
}

pub fn model_fixtures() -> PathBuf {
    crate_dir().join("../visusys-model/tests/fixtures")
}

pub fn platform_fixtures() -> PathBuf {
    crate_dir().join("../visusys-platform/tests/fixtures")
}

pub fn own_fixtures() -> PathBuf {
    crate_dir().join("tests/fixtures")
}

/// `VisuMain_v2_with_group.xml`: a cts project-view file, one page with 13
/// elements including a group.
pub fn visu_main() -> PathBuf {
    archive_fixtures().join("clipboard/VisuMain_v2_with_group.xml")
}

/// A one-page `.export`.
pub fn visu_export() -> PathBuf {
    archive_fixtures().join("xml/visu_page.export")
}

pub fn payload(name: &str) -> PathBuf {
    archive_fixtures()
        .join("clipboard")
        .join(format!("{name}.bin"))
}

pub fn symbols() -> PathBuf {
    own_fixtures().join("symbols.json")
}

/// Runs and returns (exit code, stdout, stderr).
pub fn run(c: &mut Command) -> (i32, String, String) {
    let o = c.output().expect("run visusys-cli");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// Runs with `--json`, asserts the exit code and parses stdout.
pub fn json(args: &[&str], code: i32) -> Value {
    let (c, out, err) = run(cli().arg("--json").args(args));
    assert_eq!(
        c, code,
        "exit code of {args:?}\nstdout:\n{out}\nstderr:\n{err}"
    );
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: not JSON ({e}):\n{out}"))
}

pub fn s(p: &Path) -> &str {
    p.to_str().expect("UTF-8 path")
}

/// Replaces volatile parts (temp paths, versions) for snapshots.
pub fn normalize(v: &mut Value, tmp: &Path) {
    let tmp_s = tmp.to_string_lossy().to_string();
    let tmp_fwd = tmp_s.replace('\\', "/");
    let root = crate_dir()
        .join("..")
        .join("..")
        .canonicalize()
        .map(|p| p.to_string_lossy().trim_start_matches(r"\\?\").to_string())
        .unwrap_or_default();
    fn walk(v: &mut Value, f: &dyn Fn(&str) -> String) {
        match v {
            Value::String(s) => *s = f(s),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, f)),
            Value::Object(o) => o.values_mut().for_each(|x| walk(x, f)),
            _ => {}
        }
    }
    let f = |s: &str| {
        let mut r = s.replace(&tmp_s, "<TMP>").replace(&tmp_fwd, "<TMP>");
        if !root.is_empty() {
            r = r.replace(&root, "<REPO>");
        }
        r.replace('\\', "/")
    };
    walk(v, &f);
}

/// Lock + snapshot of the real clipboard; `None` when clipboard tests are
/// switched off with `VISUSYS_SKIP_CLIPBOARD_TESTS`.
#[cfg(windows)]
pub mod clip {
    use std::sync::{Mutex, MutexGuard};

    use visusys_platform::clipboard::{self, RestoreOptions, Snapshot};

    static LOCK: Mutex<()> = Mutex::new(());

    pub struct Guard {
        _lock: MutexGuard<'static, ()>,
        snap: Option<Snapshot>,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            if let Some(s) = self.snap.take() {
                let _ = clipboard::restore_snapshot(&s, &RestoreOptions::default());
            }
        }
    }

    pub fn guard() -> Option<Guard> {
        if std::env::var_os("VISUSYS_SKIP_CLIPBOARD_TESTS").is_some() {
            eprintln!("clipboard test skipped (VISUSYS_SKIP_CLIPBOARD_TESTS)");
            return None;
        }
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let snap = clipboard::snapshot().expect("snapshot the clipboard");
        Some(Guard {
            _lock: lock,
            snap: Some(snap),
        })
    }
}
