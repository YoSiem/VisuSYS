//! CODESYS IDE integration: discovery, install / uninstall / check.
//!
//! What gets installed (per user, no admin, no registry):
//!
//! ```text
//! %LOCALAPPDATA%\CODESYS\Script Commands\
//!     config.json                     (merged: our entries appended, nothing reordered)
//!     VisuSYS\visusys_open.py         ("Open in VisuSYS", exe path baked in)
//!     VisuSYS\visusys_import.py       ("Import page from VisuSYS", experimental)
//!     VisuSYS\visusys.ico
//!     VisuSYS.removed\removed.py|.ico (only after an uninstall that had to keep a slot)
//! %APPDATA%\CODESYS\UserOptions-*\*.opt.tbar   (optional: button on the Standard toolbar)
//! %LOCALAPPDATA%\VisuSYS\codesys-integration.json   (what was done, for exact uninstall)
//! ```
//!
//! The Script Commands / toolbar mechanism, the 16-GUID table and the
//! toolbar item format were re-implemented from cds-text-sync
//! (`InstallCommand.cs`, `ToolbarFile.cs`; MIT, © 2026 Arthur).

pub mod config;
pub mod discovery;
pub mod install;
pub mod process;
pub mod report;
pub mod scripts;
pub mod toolbar;

pub use discovery::{
    IdeInstallation, IdeVersion, ProfileToolbar, default_program_files_roots,
    discover_installations, profile_toolbar, toolbar_files,
};
pub use install::{
    InstallOptions, IntegrationState, IntegrationTarget, UninstallOptions, check, install,
    uninstall,
};
pub use process::{RunningIde, is_codesys_running, running_codesys};
pub use report::{Action, CommandSlot, Operation, Report, ReportItem};

/// CODESYS supports at most this many Script Commands (`ExecuteScript10…1F`).
pub const MAX_SCRIPT_COMMANDS: usize = 16;

/// Command GUID of Script Command *n* (`ExecuteScript1n`, hex), which a
/// toolbar item names. Fixed by the ScriptEngine plug-in.
pub const COMMAND_GUIDS: [&str; MAX_SCRIPT_COMMANDS] = [
    "ea88ff69-1e93-446d-a4db-58718b3f507c",
    "ac633e0f-4b35-4ba7-9397-c17dae2fab17",
    "b0b9ca45-b3a2-43be-aaba-ffe94dbcb67f",
    "0e6ddc68-3c42-41b6-9d09-74bd95b46912",
    "a49611f9-5849-4207-8b30-42edb411fc8c",
    "cf8f02cd-5116-4d79-be09-f3421e2a7157",
    "0a0efe72-fbc8-4100-9355-aab9e39275cf",
    "e59343ce-24ea-4fe9-b6b2-d4ac4afbe2f3",
    "ebbf03a2-9997-4cc1-93a5-3601cf2995e0",
    "e27ecef9-c8c6-47a5-85ed-00ea1d10a2cf",
    "0d29f393-3fa0-4bb2-9742-1144a3f12ad8",
    "222e3ddc-2e90-413b-93ff-eb154a91b26d",
    "50ebb99c-6df0-4ae6-8006-5415f0a1b5fc",
    "06e8d918-19cb-471a-9e61-5e852e108cb7",
    "0cbc7dbe-6956-482a-ad0f-663aa78bad74",
    "24baca81-1add-4779-855c-140a89b4c679",
];

/// IDE command name of Script Command `index` (`ExecuteScript10` …).
pub fn command_name(index: usize) -> String {
    format!("ExecuteScript{:X}", 0x10 + index)
}

/// Our folder inside `Script Commands`.
pub const FOLDER: &str = "VisuSYS";
/// Folder of the placeholder that keeps a slot after uninstall.
pub const PLACEHOLDER_FOLDER: &str = "VisuSYS.removed";
/// Icon file name inside [`FOLDER`].
pub const ICON_FILE: &str = "visusys.ico";

/// One Script Command VisuSYS installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable key used in the state file.
    pub key: &'static str,
    /// Shown in Tools > Customize and as toolbar tooltip title.
    pub name: &'static str,
    pub desc: &'static str,
    /// Script file name inside [`FOLDER`].
    pub script: &'static str,
    /// Put on the Standard toolbar by `--toolbar`.
    pub toolbar: bool,
}

impl CommandSpec {
    /// `Path` value in config.json.
    pub fn rel_path(&self) -> String {
        format!("{FOLDER}\\{}", self.script)
    }
    pub fn entry(&self) -> config::ScriptCommandEntry {
        config::ScriptCommandEntry {
            name: self.name.into(),
            desc: self.desc.into(),
            icon: format!("{FOLDER}\\{ICON_FILE}"),
            path: self.rel_path(),
        }
    }
}

/// "Open in VisuSYS".
pub const OPEN_COMMAND: CommandSpec = CommandSpec {
    key: "open",
    name: "VisuSYS",
    desc: "Open the current project in VisuSYS and import all project variables",
    script: "visusys_open.py",
    toolbar: true,
};

/// "Import page from VisuSYS" (experimental).
pub const IMPORT_COMMAND: CommandSpec = CommandSpec {
    key: "import",
    name: "VisuSYS Import",
    desc: "Import or update visualization pages from the VisuSYS outbox (experimental)",
    script: "visusys_import.py",
    toolbar: false,
};

/// All commands VisuSYS may install.
pub const ALL_COMMANDS: [CommandSpec; 2] = [OPEN_COMMAND, IMPORT_COMMAND];

/// Entry left in config.json after uninstall so later entries keep their
/// `ExecuteScript1n` index (and other tools their toolbar buttons).
pub fn placeholder_entry() -> config::ScriptCommandEntry {
    config::ScriptCommandEntry {
        name: "VisuSYS (removed)".into(),
        desc: "Placeholder that keeps other Script Commands in place; VisuSYS was uninstalled"
            .into(),
        icon: format!("{PLACEHOLDER_FOLDER}\\removed.ico"),
        path: placeholder_rel_path(),
    }
}

/// `Path` of the placeholder entry.
pub fn placeholder_rel_path() -> String {
    format!("{PLACEHOLDER_FOLDER}\\removed.py")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_names() {
        assert_eq!(command_name(0), "ExecuteScript10");
        assert_eq!(command_name(15), "ExecuteScript1F");
        let mut g = COMMAND_GUIDS.to_vec();
        g.sort();
        g.dedup();
        assert_eq!(g.len(), 16);
    }
}
