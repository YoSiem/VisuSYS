//! Crash recovery: the latest project JSON is kept in memory (refreshed by
//! the autosave tick) so the panic hook can write it to disk without
//! touching the (possibly borrowed) application state.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

static LATEST: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Stores the latest snapshot `(project name, json)`.
pub fn update(name: &str, json: String) {
    if let Ok(mut g) = LATEST.lock() {
        *g = Some((name.to_string(), json));
    }
}

/// Forgets the snapshot (after save / close).
pub fn clear() {
    if let Ok(mut g) = LATEST.lock() {
        *g = None;
    }
}

/// Writes the snapshot to `dir` (called from the panic hook); returns the path.
pub fn write_crash_copy(dir: &Path) -> Option<PathBuf> {
    let g = LATEST.try_lock().ok()?;
    let (name, json) = g.as_ref()?;
    std::fs::create_dir_all(dir).ok()?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("crash-{ts}.visusys"));
    std::fs::write(&path, json).ok()?;
    let meta = serde_json::json!({ "name": name, "crash": true });
    let _ = std::fs::write(path.with_extension("json"), meta.to_string());
    Some(path)
}
