//! Per-user directories of VisuSYS and of CODESYS.
//!
//! The layout is shared with the IronPython scripts in `integration/codesys`
//! (`visusys_open.py` / `visusys_import.py`); keep both in sync.
//!
//! ```text
//! %LOCALAPPDATA%\VisuSYS\
//!     exports\<project key>\symbols.json, visus.export   (written by "Open in VisuSYS")
//!     outbox\*.export                                    (read by "Import page from VisuSYS")
//!     logs\
//!     codesys-integration.json                           (installer state)
//! ```

use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::error::{Error, Result};

/// Name of the folder under `%LOCALAPPDATA%`.
pub const APP_DIR_NAME: &str = "VisuSYS";
/// File name of the installer state inside [`VisusysDirs::root`].
pub const INTEGRATION_STATE_FILE: &str = "codesys-integration.json";
/// File name of the symbol export inside an export directory.
pub const SYMBOLS_FILE: &str = "symbols.json";
/// File name of the native visualization export inside an export directory.
pub const VISUS_EXPORT_FILE: &str = "visus.export";

/// `%LOCALAPPDATA%\VisuSYS` and its sub-directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisusysDirs {
    root: PathBuf,
}

impl VisusysDirs {
    /// Layout under an explicit root (tests, portable mode).
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Layout under `%LOCALAPPDATA%\VisuSYS`.
    pub fn from_env() -> Result<Self> {
        Ok(Self::with_root(local_app_data()?.join(APP_DIR_NAME)))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }
    pub fn outbox(&self) -> PathBuf {
        self.root.join("outbox")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn integration_state(&self) -> PathBuf {
        self.root.join(INTEGRATION_STATE_FILE)
    }

    /// `exports\<project key>` for a CODESYS project path.
    pub fn export_dir_for_project(&self, project_path: &str) -> PathBuf {
        self.exports().join(project_export_key(project_path))
    }

    /// Creates `exports`, `outbox` and `logs`.
    pub fn ensure(&self) -> Result<()> {
        for d in [self.exports(), self.outbox(), self.logs()] {
            std::fs::create_dir_all(&d).map_err(|e| Error::io_path("create", &d, e))?;
        }
        Ok(())
    }
}

/// The per-user CODESYS folders the integration touches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodesysUserDirs {
    /// `%LOCALAPPDATA%\CODESYS` (holds `ScriptDir` and `Script Commands`).
    pub local: PathBuf,
    /// `%APPDATA%\CODESYS` (holds `UserOptions-*\*.opt.tbar`).
    pub roaming: PathBuf,
}

impl CodesysUserDirs {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            local: local_app_data()?.join("CODESYS"),
            roaming: env_dir("APPDATA")?.join("CODESYS"),
        })
    }

    /// `%LOCALAPPDATA%\CODESYS\Script Commands`.
    pub fn script_commands(&self) -> PathBuf {
        self.local.join("Script Commands")
    }
}

/// Directory name for a project's exports: lower-case hex SHA-1 of the UTF-8
/// project path after `/` → `\` and lower-casing (Windows paths are
/// case-insensitive). Identical to `project_key()` in `visusys_open.py`.
pub fn project_export_key(project_path: &str) -> String {
    let normalized = project_path.replace('/', "\\").to_lowercase();
    hex(&Sha1::digest(normalized.as_bytes()))
}

/// Lower-case hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn local_app_data() -> Result<PathBuf> {
    env_dir("LOCALAPPDATA")
}

fn env_dir(var: &str) -> Result<PathBuf> {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => Ok(PathBuf::from(v)),
        _ => Err(Error::Invalid(format!(
            "environment variable {var} is not set"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_key_matches_python_vector() {
        // Same vector as integration/codesys/tests/test_visusys_open.py.
        assert_eq!(
            project_export_key("C:/Projects/Demo.project"),
            project_export_key("c:\\projects\\demo.PROJECT")
        );
        assert_eq!(
            project_export_key("C:\\Projects\\Demo.project"),
            "8f6867086f71ff613ac5888252f7f73d8feb7c34"
        );
    }

    #[test]
    fn layout() {
        let d = VisusysDirs::with_root("X:\\v");
        assert_eq!(d.outbox(), PathBuf::from("X:\\v").join("outbox"));
        assert!(d.export_dir_for_project("a").starts_with(d.exports()));
    }
}
