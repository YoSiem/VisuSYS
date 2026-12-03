//! User settings and the per-user directories of the app.
//!
//! * `settings.toml` — [`Settings`] (typed, `#[serde(default)]`, unknown keys ignored)
//! * `layout.ron` — the dock layout (see `shell::dock`)
//! * `recovery\` — autosave / crash-recovery snapshots
//! * `logs\` — rolling log files
//!
//! Everything lives under `directories::ProjectDirs::from("org", "VisuSYS", "VisuSYS")`
//! (`%APPDATA%\VisuSYS\VisuSYS\config`, `%LOCALAPPDATA%\VisuSYS\VisuSYS\data`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::ThemePref;

/// Maximum number of recent projects kept.
pub const MAX_RECENT: usize = 8;

/// Persisted user settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Theme preference.
    pub theme: ThemePref,
    /// Language of property labels (`en`, `de`, … when the schema has them).
    pub property_language: String,
    /// Show the dot grid.
    pub grid: bool,
    /// Grid step in page pixels.
    pub grid_size: u32,
    /// Snap to grid / smart guides.
    pub snap: bool,
    /// Show rulers.
    pub rulers: bool,
    /// Recent projects (most recent first).
    pub recent: Vec<String>,
    /// Toolbox favourites (template keys).
    pub favorites: Vec<String>,
    /// Toolbox tile size: 0 list, 1 compact, 2 large tiles.
    pub toolbox_size: u8,
    /// Width of the property label column.
    pub property_label_width: f32,
    /// Properties: show the advanced (expert) properties.
    pub properties_advanced: bool,
    /// Renderer that worked last time (`glow` / `wgpu`).
    pub renderer: String,
    /// Nudge step with Shift+arrow.
    pub big_nudge: i32,
    /// Autosave interval in seconds (0 = off).
    pub autosave_secs: u64,
    /// Lint rule levels (`rule id` → `off` / `info` / `warning` / `error`);
    /// missing rules use the defaults of `visusys-edit`.
    pub lint_levels: std::collections::BTreeMap<String, String>,
    /// Run the checks automatically after edits.
    pub lint_auto: bool,
    /// Warn in the copy toast when the copied elements have check errors.
    pub check_before_copy: bool,
    /// Reload the variables automatically when the symbols file changes.
    pub auto_reload_symbols: bool,
    /// UI density: `compact` (CODESYS-like, default) or `comfortable`.
    pub ui_density: String,
    /// Also put a plain-text summary on the clipboard when copying for CODESYS.
    pub copy_text_summary: bool,
    /// Snap to other elements and the page (smart guides).
    pub snap_elements: bool,
    /// Last symbols source per CODESYS / VisuSYS project (project key → path).
    pub symbols_sources: std::collections::BTreeMap<String, String>,
    /// The welcome panel was dismissed.
    pub welcome_dismissed: bool,
    /// CODESYS project path → associated `.visusys` project.
    pub codesys_projects: std::collections::BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemePref::Light,
            property_language: "en".into(),
            grid: true,
            grid_size: 10,
            snap: true,
            rulers: false,
            recent: Vec::new(),
            favorites: Vec::new(),
            toolbox_size: 2,
            property_label_width: 150.0,
            properties_advanced: true,
            renderer: "glow".into(),
            big_nudge: 10,
            autosave_secs: 60,
            lint_levels: std::collections::BTreeMap::new(),
            lint_auto: true,
            check_before_copy: true,
            auto_reload_symbols: true,
            ui_density: "compact".into(),
            copy_text_summary: true,
            snap_elements: true,
            symbols_sources: std::collections::BTreeMap::new(),
            codesys_projects: std::collections::BTreeMap::new(),
            welcome_dismissed: false,
        }
    }
}

impl Settings {
    /// Adds a path to the recent list.
    pub fn push_recent(&mut self, p: &Path) {
        let s = p.to_string_lossy().to_string();
        self.recent.retain(|r| !r.eq_ignore_ascii_case(&s));
        self.recent.insert(0, s);
        self.recent.truncate(MAX_RECENT);
    }
}

/// Directories used by the app.
#[derive(Clone, Debug)]
pub struct AppPaths {
    /// Configuration directory (`settings.toml`, `layout.ron`).
    pub config: PathBuf,
    /// Data directory (`recovery`, `logs`).
    pub data: PathBuf,
    /// `false` for tests: nothing is read from or written to disk.
    pub persist: bool,
}

impl AppPaths {
    /// The per-user directories (falls back to the temp dir when Windows
    /// reports none).
    pub fn user() -> AppPaths {
        match directories::ProjectDirs::from("org", "VisuSYS", "VisuSYS") {
            Some(d) => AppPaths {
                config: d.config_dir().to_path_buf(),
                data: d.data_local_dir().to_path_buf(),
                persist: true,
            },
            None => {
                let t = std::env::temp_dir().join("VisuSYS");
                AppPaths {
                    config: t.join("config"),
                    data: t.join("data"),
                    persist: true,
                }
            }
        }
    }

    /// Directories under `root` (tests, portable mode).
    pub fn under(root: &Path, persist: bool) -> AppPaths {
        AppPaths {
            config: root.join("config"),
            data: root.join("data"),
            persist,
        }
    }

    /// `settings.toml`.
    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.toml")
    }
    /// `layout.ron`.
    pub fn layout_file(&self) -> PathBuf {
        self.config.join("layout.ron")
    }
    /// Recovery directory.
    pub fn recovery_dir(&self) -> PathBuf {
        self.data.join("recovery")
    }
    /// Log directory.
    pub fn log_dir(&self) -> PathBuf {
        self.data.join("logs")
    }

    /// Loads the settings (defaults when missing or unreadable).
    pub fn load_settings(&self) -> Settings {
        if !self.persist {
            return Settings::default();
        }
        std::fs::read_to_string(self.settings_file())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Saves the settings (errors are logged, never fatal).
    pub fn save_settings(&self, s: &Settings) {
        if !self.persist {
            return;
        }
        let r = std::fs::create_dir_all(&self.config).and_then(|()| {
            let text = toml::to_string_pretty(s).map_err(std::io::Error::other)?;
            write_atomic(&self.settings_file(), text.as_bytes())
        });
        if let Err(e) = r {
            tracing::warn!("saving settings failed: {e}");
        }
    }
}

/// Writes `bytes` to `path` through a temporary file and a rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!(
        "{}.part",
        path.extension().and_then(|e| e.to_str()).unwrap_or("tmp")
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
