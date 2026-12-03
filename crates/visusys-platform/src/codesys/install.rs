//! Install / uninstall / check of the CODESYS integration.
//!
//! Every function takes its root directories as parameters
//! ([`IntegrationTarget`]) so tests run against temporary folders only.
//! Nothing here starts, stops or inspects CODESYS itself; whether CODESYS
//! runs is an input ([`InstallOptions::codesys_running`], use
//! [`super::is_codesys_running`]).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::config::{CommandsConfig, Placement};
use super::report::{Action, CommandSlot, Operation, Report};
use super::scripts::{COMMAND_ICON, IMPORT_SCRIPT, REMOVED_SCRIPT, bake_open_script};
use super::{
    ALL_COMMANDS, COMMAND_GUIDS, CommandSpec, FOLDER, ICON_FILE, IMPORT_COMMAND, OPEN_COMMAND,
    PLACEHOLDER_FOLDER, command_name, placeholder_entry, placeholder_rel_path, toolbar,
    toolbar_files,
};
use crate::paths::{CodesysUserDirs, VisusysDirs};

/// Schema id of the state file.
pub const STATE_SCHEMA: &str = "visusys.codesys-integration/1";
/// Suffix of the one-time toolbar backup.
pub const BACKUP_SUFFIX: &str = ".visusys-backup";

/// Where to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationTarget {
    pub codesys: CodesysUserDirs,
    /// Usually `%LOCALAPPDATA%\VisuSYS\codesys-integration.json`.
    pub state_file: PathBuf,
}

impl IntegrationTarget {
    /// The real per-user locations.
    pub fn for_current_user() -> crate::Result<Self> {
        Ok(Self {
            codesys: CodesysUserDirs::from_env()?,
            state_file: VisusysDirs::from_env()?.integration_state(),
        })
    }

    pub fn script_commands(&self) -> PathBuf {
        self.codesys.script_commands()
    }
    fn config_json(&self) -> PathBuf {
        self.script_commands().join("config.json")
    }
    fn our_dir(&self) -> PathBuf {
        self.script_commands().join(FOLDER)
    }
    fn placeholder_dir(&self) -> PathBuf {
        self.script_commands().join(PLACEHOLDER_FOLDER)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    /// Absolute path of `visusys.exe`, baked into the open script.
    pub exe: PathBuf,
    /// Also install the experimental "Import page from VisuSYS" command.
    pub include_import: bool,
    /// Put the open command on every profile's Standard toolbar.
    pub toolbar: bool,
    /// Report only; write nothing.
    pub dry_run: bool,
    /// Whether a CODESYS process runs (toolbar files are then left alone).
    pub codesys_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallOptions {
    pub dry_run: bool,
    pub codesys_running: bool,
}

/// One command recorded in the state file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateCommand {
    pub key: String,
    pub name: String,
    pub path: String,
    pub index: usize,
    pub guid: String,
}

/// One patched toolbar file recorded in the state file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StateToolbar {
    pub file: PathBuf,
    pub guid: String,
    pub backup: Option<PathBuf>,
}

/// `%LOCALAPPDATA%\VisuSYS\codesys-integration.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationState {
    pub schema: String,
    pub installer_version: String,
    pub updated_utc: String,
    pub exe: PathBuf,
    pub script_commands_dir: PathBuf,
    /// config.json did not exist before our first install.
    pub config_created: bool,
    pub commands: Vec<StateCommand>,
    pub files: Vec<PathBuf>,
    pub toolbars: Vec<StateToolbar>,
    /// Uninstall could not clean the toolbars (CODESYS was running); run
    /// uninstall again with CODESYS closed.
    #[serde(default)]
    pub pending_uninstall: bool,
}

fn load_state(path: &Path) -> Result<Option<IntegrationState>, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| format!("unreadable state file: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// File operations that respect dry-run and log into the report.
struct Ops<'a> {
    dry: bool,
    report: &'a mut Report,
}

impl Ops<'_> {
    fn write_if_changed(&mut self, path: &Path, bytes: &[u8], what: &str) -> bool {
        if std::fs::read(path).is_ok_and(|old| old == bytes) {
            self.report
                .push(Action::Unchanged, Some(path.to_path_buf()), what);
            return true;
        }
        self.write(path, bytes, Action::Write, what)
    }

    fn write(&mut self, path: &Path, bytes: &[u8], action: Action, what: &str) -> bool {
        if !self.dry {
            let res = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| write_atomic(path, bytes));
            if let Err(e) = res {
                self.report.push(
                    Action::Problem,
                    Some(path.to_path_buf()),
                    format!("cannot write {what}: {e}"),
                );
                return false;
            }
        }
        self.report.push(action, Some(path.to_path_buf()), what);
        true
    }

    fn remove_file(&mut self, path: &Path, what: &str) {
        if !path.exists() {
            return;
        }
        if !self.dry
            && let Err(e) = std::fs::remove_file(path)
        {
            self.report.push(
                Action::Problem,
                Some(path.to_path_buf()),
                format!("cannot remove {what}: {e}"),
            );
            return;
        }
        self.report
            .push(Action::Remove, Some(path.to_path_buf()), what);
    }

    /// Removes `dir` when it is empty (or would be, in a dry run, once
    /// `pending` files are gone); notes leftovers otherwise.
    fn remove_dir_if_empty(&mut self, dir: &Path, pending: &[PathBuf]) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let left: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| !(self.dry && pending.contains(p)))
            .collect();
        if left.is_empty() {
            if !self.dry
                && let Err(e) = std::fs::remove_dir(dir)
            {
                self.report.push(
                    Action::Problem,
                    Some(dir.to_path_buf()),
                    format!("cannot remove folder: {e}"),
                );
                return;
            }
            self.report
                .push(Action::Remove, Some(dir.to_path_buf()), "folder");
        } else {
            for p in left {
                self.report
                    .push(Action::Note, Some(p), "not ours; left in place");
            }
        }
    }
}

/// Write via a sibling temp file and rename (no half-written config.json).
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!(
        "{}.visusys-tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

enum ConfigRead {
    Ok {
        cfg: CommandsConfig,
        bytes: Option<Vec<u8>>,
    },
    Unusable,
}

fn read_config(path: &Path, report: &mut Report) -> ConfigRead {
    match std::fs::read(path) {
        Ok(b) => match CommandsConfig::parse(&b) {
            Ok(cfg) => ConfigRead::Ok {
                cfg,
                bytes: Some(b),
            },
            Err(e) => {
                report.push(Action::Problem, Some(path.to_path_buf()), e.to_string());
                ConfigRead::Unusable
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ConfigRead::Ok {
            cfg: CommandsConfig::empty(),
            bytes: None,
        },
        Err(e) => {
            report.push(
                Action::Problem,
                Some(path.to_path_buf()),
                format!("cannot read: {e}"),
            );
            ConfigRead::Unusable
        }
    }
}

fn slot(spec: &CommandSpec, index: usize) -> CommandSlot {
    CommandSlot {
        key: spec.key.into(),
        name: spec.name.into(),
        index,
        command: command_name(index),
        guid: COMMAND_GUIDS[index].into(),
    }
}

/// `<toolbar file>.visusys-backup`.
fn backup_path(file: &Path) -> PathBuf {
    PathBuf::from(format!("{}{BACKUP_SUFFIX}", file.display()))
}

/// The single report line of config.json.
fn config_message(notes: &[String]) -> String {
    if notes.is_empty() {
        "Script Commands config.json".into()
    } else {
        format!("Script Commands config.json: {}", notes.join("; "))
    }
}

/// (path, expected bytes, description) of each of our files.
type ExpectedFiles = Vec<(PathBuf, Vec<u8>, &'static str)>;

fn expected_files(
    target: &IntegrationTarget,
    exe: &Path,
    include_import: bool,
) -> Result<ExpectedFiles, String> {
    let dir = target.our_dir();
    let mut v = vec![
        (dir.join(ICON_FILE), COMMAND_ICON.to_vec(), "command icon"),
        (
            dir.join(OPEN_COMMAND.script),
            bake_open_script(exe)?.into_bytes(),
            "\"Open in VisuSYS\" script",
        ),
    ];
    if include_import {
        v.push((
            dir.join(IMPORT_COMMAND.script),
            IMPORT_SCRIPT.as_bytes().to_vec(),
            "\"Import page from VisuSYS\" script",
        ));
    }
    Ok(v)
}

/// Writes or removes the placeholder files depending on whether `cfg` still
/// holds placeholder entries.
fn sync_placeholder(target: &IntegrationTarget, cfg: &CommandsConfig, ops: &mut Ops<'_>) {
    let dir = target.placeholder_dir();
    let script = dir.join("removed.py");
    let icon = dir.join("removed.ico");
    if cfg.find_by_path(&placeholder_rel_path()).is_some() {
        ops.write_if_changed(&script, REMOVED_SCRIPT.as_bytes(), "placeholder script");
        ops.write_if_changed(&icon, COMMAND_ICON, "placeholder icon");
    } else if dir.exists() {
        ops.remove_file(&script, "placeholder script");
        ops.remove_file(&icon, "placeholder icon");
        ops.remove_dir_if_empty(&dir, &[script.clone(), icon.clone()]);
    }
}

/// Installs (or repairs/updates) the integration. Idempotent: a second run
/// reports everything as up to date.
pub fn install(target: &IntegrationTarget, opts: &InstallOptions) -> Report {
    let mut report = Report::new(Operation::Install, opts.dry_run);
    let prev = match load_state(&target.state_file) {
        Ok(s) => s,
        Err(e) => {
            report.push(Action::Note, Some(target.state_file.clone()), e);
            None
        }
    };
    if !opts.exe.is_absolute() {
        report.push(
            Action::Problem,
            Some(opts.exe.clone()),
            "the VisuSYS executable path must be absolute",
        );
        return report;
    }
    if !opts.exe.is_file() {
        report.push(
            Action::Note,
            Some(opts.exe.clone()),
            "visusys.exe not found there (yet); the script will report it when run",
        );
    }
    let config_path = target.config_json();
    let ConfigRead::Ok {
        mut cfg,
        bytes: old_bytes,
    } = read_config(&config_path, &mut report)
    else {
        return report;
    };
    let files = match expected_files(target, &opts.exe, opts.include_import) {
        Ok(f) => f,
        Err(e) => {
            report.push(Action::Problem, None, e);
            return report;
        }
    };

    // 1. Config entries first (decides whether there is room at all).
    let specs: Vec<CommandSpec> = ALL_COMMANDS
        .iter()
        .copied()
        .filter(|s| s.key != IMPORT_COMMAND.key || opts.include_import)
        .collect();
    let mut slots: Vec<(CommandSpec, usize)> = Vec::new();
    // config.json is listed exactly once (step 3); these notes go into that line.
    let mut cfg_notes: Vec<String> = Vec::new();
    for spec in &specs {
        match cfg.upsert(&spec.entry(), &placeholder_rel_path()) {
            Ok((i, placement)) => {
                let how = match placement {
                    Placement::Unchanged => "entry up to date",
                    Placement::Updated => "entry updated in place",
                    Placement::ReusedPlaceholder => "entry put into our earlier placeholder slot",
                    Placement::Appended => "entry appended",
                };
                cfg_notes.push(format!(
                    "{}: {how} (slot {i}, {})",
                    spec.name,
                    command_name(i)
                ));
                report.commands.push(slot(spec, i));
                slots.push((*spec, i));
            }
            Err(e) => report.push(Action::Problem, None, format!("{}: {e}", spec.name)),
        }
    }
    // A previously installed import command that is no longer wanted.
    let mut dropped_import = false;
    if !opts.include_import {
        for i in cfg.find_all_by_path(&IMPORT_COMMAND.rel_path()) {
            cfg.replace(i, &placeholder_entry());
            dropped_import = true;
            cfg_notes.push(format!(
                "{}: slot {i} now holds the placeholder",
                IMPORT_COMMAND.name
            ));
        }
    }
    cfg.trim_trailing(&placeholder_rel_path());

    let mut ops = Ops {
        dry: opts.dry_run,
        report: &mut report,
    };
    // 2. Files (only for commands that got a slot).
    let has_slot = |key: &str| slots.iter().any(|(s, _)| s.key == key);
    let mut written_files = Vec::new();
    for (path, bytes, what) in &files {
        let wanted = if path.ends_with(IMPORT_COMMAND.script) {
            has_slot(IMPORT_COMMAND.key)
        } else if path.ends_with(OPEN_COMMAND.script) {
            has_slot(OPEN_COMMAND.key)
        } else {
            !slots.is_empty() // the icon serves every command
        };
        if wanted && ops.write_if_changed(path, bytes, what) {
            written_files.push(path.clone());
        }
    }
    if dropped_import {
        let p = target.our_dir().join(IMPORT_COMMAND.script);
        ops.remove_file(&p, "\"Import page from VisuSYS\" script");
    }
    sync_placeholder(target, &cfg, &mut ops);

    // 3. config.json itself: one line, whatever happened to its entries.
    let new_bytes = cfg.to_bytes();
    let cfg_msg = config_message(&cfg_notes);
    if old_bytes.as_deref() != Some(new_bytes.as_slice()) {
        let action = if old_bytes.is_some() {
            Action::Patch
        } else {
            Action::Write
        };
        ops.write(&config_path, &new_bytes, action, &cfg_msg);
    } else if !cfg_notes.is_empty() {
        ops.report
            .push(Action::Unchanged, Some(config_path.clone()), cfg_msg);
    }
    let config_created = prev
        .as_ref()
        .map_or(old_bytes.is_none(), |p| p.config_created);

    // 4. Toolbar.
    let mut toolbars: BTreeSet<StateToolbar> = prev
        .as_ref()
        .map(|p| p.toolbars.iter().cloned().collect())
        .unwrap_or_default();
    let open_slot = slots.iter().find(|(s, _)| s.toolbar).map(|(s, i)| (*s, *i));
    match (opts.toolbar, open_slot) {
        (false, Some((spec, i))) => ops.report.push(
            Action::Note,
            None,
            format!(
                "toolbar not patched: in CODESYS use Tools > Customize > Toolbars > Add Command > \
                 ScriptEngine Commands > {} ({}), or install again with the toolbar option",
                spec.name,
                command_name(i)
            ),
        ),
        (true, Some((spec, i))) => {
            patch_toolbars(target, opts, spec, i, &mut ops, &mut toolbars);
        }
        (_, None) => {}
    }

    // 5. State.
    if !opts.dry_run && !report.commands.is_empty() {
        let state = IntegrationState {
            schema: STATE_SCHEMA.into(),
            installer_version: env!("CARGO_PKG_VERSION").into(),
            updated_utc: crate::utc_now(),
            exe: opts.exe.clone(),
            script_commands_dir: target.script_commands(),
            config_created,
            commands: report
                .commands
                .iter()
                .map(|c| StateCommand {
                    key: c.key.clone(),
                    name: c.name.clone(),
                    path: ALL_COMMANDS
                        .iter()
                        .find(|s| s.key == c.key)
                        .map(|s| s.rel_path())
                        .unwrap_or_default(),
                    index: c.index,
                    guid: c.guid.clone(),
                })
                .collect(),
            files: written_files,
            toolbars: toolbars.into_iter().collect(),
            pending_uninstall: false,
        };
        save_state(&target.state_file, &state, &mut report);
    }
    report
}

fn save_state(path: &Path, state: &IntegrationState, report: &mut Report) {
    let res = serde_json::to_vec_pretty(state)
        .map_err(std::io::Error::other)
        .and_then(|b| {
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| write_atomic(path, &b))
        });
    match res {
        Ok(()) => report.push(Action::Write, Some(path.to_path_buf()), "installer state"),
        Err(e) => report.push(
            Action::Problem,
            Some(path.to_path_buf()),
            format!("cannot write installer state: {e}"),
        ),
    }
}

fn patch_toolbars(
    target: &IntegrationTarget,
    opts: &InstallOptions,
    spec: CommandSpec,
    index: usize,
    ops: &mut Ops<'_>,
    recorded: &mut BTreeSet<StateToolbar>,
) {
    let guid = COMMAND_GUIDS[index];
    let files = toolbar_files(&target.codesys.roaming);
    if files.is_empty() {
        ops.report.push(
            Action::Note,
            Some(target.codesys.roaming.clone()),
            "no CODESYS toolbar settings yet: start CODESYS once, close it, then install again \
             (or add the button via Tools > Customize)",
        );
        return;
    }
    if opts.codesys_running {
        ops.report.push(
            Action::Skip,
            None,
            "CODESYS is running and rewrites its toolbar files on exit: close it and install \
             again for the toolbar button",
        );
        return;
    }
    if !files.iter().any(|t| t.supported()) {
        ops.report.push(
            Action::Note,
            Some(target.codesys.roaming.clone()),
            format!(
                "no toolbar settings of a supported CODESYS ({} or newer) yet: start it once, \
                 close it, then install again (or add the button via Tools > Customize)",
                super::IdeVersion::MIN_SUPPORTED
            ),
        );
    }
    for tb in files {
        if let Some(why) = tb.unsupported_reason() {
            ops.report
                .push(Action::Skip, Some(tb.file), format!("{why}; not modified"));
            continue;
        }
        let file = tb.file;
        let bytes = match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) => {
                ops.report
                    .push(Action::Problem, Some(file), format!("cannot read: {e}"));
                continue;
            }
        };
        match toolbar::with_button(&bytes, guid, spec.name, spec.desc) {
            Ok(None) => {
                ops.report.push(
                    Action::Unchanged,
                    Some(file.clone()),
                    "toolbar button present",
                );
            }
            Ok(Some(new_bytes)) => {
                let backup = backup_path(&file);
                let mut backup_rec = None;
                if !backup.exists() {
                    if ops.write(&backup, &bytes, Action::Backup, "toolbar backup (once)") {
                        backup_rec = Some(backup);
                    }
                } else {
                    backup_rec = Some(backup);
                }
                if ops.write(&file, &new_bytes, Action::Patch, "toolbar button added") {
                    recorded.insert(StateToolbar {
                        file,
                        guid: guid.into(),
                        backup: backup_rec,
                    });
                }
            }
            Err(e) => ops.report.push(
                Action::Skip,
                Some(file),
                format!("toolbar left alone: {e}; add the button via Tools > Customize"),
            ),
        }
    }
}

/// Removes the integration. Our config entries become placeholders unless
/// they are at the end of the array; toolbar buttons are removed by GUID
/// (only with CODESYS closed); backups are deleted only when identical to the
/// cleaned file.
pub fn uninstall(target: &IntegrationTarget, opts: &UninstallOptions) -> Report {
    let mut report = Report::new(Operation::Uninstall, opts.dry_run);
    let state = match load_state(&target.state_file) {
        Ok(s) => s,
        Err(e) => {
            report.push(Action::Note, Some(target.state_file.clone()), e);
            None
        }
    };
    let config_path = target.config_json();
    let ConfigRead::Ok {
        mut cfg,
        bytes: old_bytes,
    } = read_config(&config_path, &mut report)
    else {
        report.push(
            Action::Problem,
            None,
            "nothing removed: fix or remove config.json first, then uninstall again",
        );
        return report;
    };

    // Our slots: by path in config.json, plus whatever the state remembers.
    let mut ours: Vec<(CommandSpec, usize)> = Vec::new();
    for spec in ALL_COMMANDS {
        for i in cfg.find_all_by_path(&spec.rel_path()) {
            ours.push((spec, i));
        }
    }
    let mut guids: BTreeSet<String> = ours.iter().map(|(_, i)| COMMAND_GUIDS[*i].into()).collect();
    if let Some(s) = &state {
        guids.extend(s.commands.iter().map(|c| c.guid.clone()));
        guids.extend(s.toolbars.iter().map(|t| t.guid.clone()));
    }

    let mut ops = Ops {
        dry: opts.dry_run,
        report: &mut report,
    };
    // 1. Toolbars.
    let mut toolbar_pending = false;
    if !guids.is_empty() {
        // Supported profiles, plus any file VisuSYS itself patched earlier
        // (recorded in the state, or carrying our one-time backup) - also of
        // unsupported versions patched by an older build.
        let recorded: BTreeSet<PathBuf> = state
            .as_ref()
            .map(|s| s.toolbars.iter().map(|t| t.file.clone()).collect())
            .unwrap_or_default();
        let mut files: BTreeSet<PathBuf> = BTreeSet::new();
        for tb in toolbar_files(&target.codesys.roaming) {
            let ours_before = recorded.contains(&tb.file) || backup_path(&tb.file).exists();
            match tb.unsupported_reason() {
                Some(why) if !ours_before => {
                    ops.report
                        .push(Action::Skip, Some(tb.file), format!("{why}; not modified"))
                }
                _ => {
                    files.insert(tb.file);
                }
            }
        }
        files.extend(recorded.iter().filter(|f| f.exists()).cloned());
        let with_ours: Vec<(PathBuf, Vec<u8>)> = files
            .into_iter()
            .filter_map(|f| std::fs::read(&f).ok().map(|b| (f, b)))
            .filter(|(_, b)| {
                guids
                    .iter()
                    .any(|g| toolbar::contains_button(b, g).unwrap_or(false))
            })
            .collect();
        if !with_ours.is_empty() && opts.codesys_running {
            toolbar_pending = true;
            ops.report.push(
                Action::Skip,
                None,
                "CODESYS is running: toolbar buttons stay until you close CODESYS and run \
                 uninstall again (meanwhile they run a harmless placeholder)",
            );
        } else {
            for (file, bytes) in with_ours {
                let mut cur = bytes.clone();
                for g in &guids {
                    if let Ok(Some(b)) = toolbar::without_button(&cur, g) {
                        cur = b;
                    }
                }
                if cur == bytes {
                    continue;
                }
                ops.write(&file, &cur, Action::Patch, "toolbar button removed");
                let backup = backup_path(&file);
                if let Ok(b) = std::fs::read(&backup) {
                    if b == cur {
                        ops.remove_file(&backup, "toolbar backup (identical to cleaned file)");
                    } else {
                        ops.report.push(
                            Action::Note,
                            Some(backup),
                            "backup kept: the toolbar changed since it was made",
                        );
                    }
                }
            }
        }
    }

    // 2. config.json.
    let had_entries = !ours.is_empty();
    let mut cfg_notes: Vec<String> = Vec::new();
    for (spec, i) in &ours {
        cfg.replace(*i, &placeholder_entry());
        cfg_notes.push(format!(
            "{}: slot {i} ({}) now holds the placeholder",
            spec.name,
            command_name(*i)
        ));
    }
    if !toolbar_pending {
        let n = cfg.trim_trailing(&placeholder_rel_path());
        if n > 0 {
            cfg_notes.push(format!(
                "{n} trailing slot(s) released (no later entries depend on them)"
            ));
        }
    }
    sync_placeholder(target, &cfg, &mut ops);
    let created = state.as_ref().is_some_and(|s| s.config_created);
    if let Some(old) = &old_bytes {
        if cfg.is_empty() && created {
            cfg_notes.push("created by VisuSYS and now empty".into());
            ops.remove_file(&config_path, &config_message(&cfg_notes));
        } else {
            let new_bytes = cfg.to_bytes();
            if &new_bytes != old {
                ops.write(
                    &config_path,
                    &new_bytes,
                    Action::Patch,
                    &config_message(&cfg_notes),
                );
            }
        }
    }
    if !had_entries && state.is_none() {
        ops.report.push(
            Action::Note,
            None,
            "VisuSYS is not installed (nothing found)",
        );
    }

    // 3. Our files.
    let dir = target.our_dir();
    let ours_files: Vec<PathBuf> = [OPEN_COMMAND.script, IMPORT_COMMAND.script, ICON_FILE]
        .iter()
        .map(|f| dir.join(f))
        .collect();
    for f in &ours_files {
        ops.remove_file(f, "VisuSYS file");
    }
    ops.remove_dir_if_empty(&dir, &ours_files);

    // 4. State.
    if toolbar_pending {
        if !opts.dry_run
            && let Some(mut s) = state
        {
            s.pending_uninstall = true;
            s.files.clear();
            s.updated_utc = crate::utc_now();
            save_state(&target.state_file, &s, ops.report);
        }
    } else {
        ops.remove_file(&target.state_file, "installer state");
    }
    report
}

/// Reports drift between the recorded installation and the disk. Writes
/// nothing. `exe` overrides the path recorded in the state.
pub fn check(target: &IntegrationTarget, exe: Option<&Path>) -> Report {
    let mut report = Report::new(Operation::Check, true);
    let state = match load_state(&target.state_file) {
        Ok(s) => s,
        Err(e) => {
            report.push(Action::Problem, Some(target.state_file.clone()), e);
            None
        }
    };
    let config_path = target.config_json();
    let ConfigRead::Ok { cfg, .. } = read_config(&config_path, &mut report) else {
        return report;
    };
    let any_ours = ALL_COMMANDS
        .iter()
        .any(|s| cfg.find_by_path(&s.rel_path()).is_some());
    if !any_ours && state.is_none() {
        report.push(Action::Note, None, "VisuSYS is not installed");
        return report;
    }
    let include_import = cfg.find_by_path(&IMPORT_COMMAND.rel_path()).is_some()
        || state
            .as_ref()
            .is_some_and(|s| s.commands.iter().any(|c| c.key == IMPORT_COMMAND.key));
    for spec in ALL_COMMANDS {
        if spec.key == IMPORT_COMMAND.key && !include_import {
            continue;
        }
        let recorded = state
            .as_ref()
            .and_then(|s| s.commands.iter().find(|c| c.key == spec.key));
        match (cfg.find_by_path(&spec.rel_path()), recorded) {
            (Some(i), rec) => {
                report.commands.push(slot(&spec, i));
                if let Some(r) = rec
                    && r.index != i
                {
                    report.push(
                        Action::Problem,
                        Some(config_path.clone()),
                        format!(
                            "{}: moved from slot {} to {i}; toolbar buttons point to the old slot",
                            spec.name, r.index
                        ),
                    );
                } else {
                    report.push(
                        Action::Unchanged,
                        Some(config_path.clone()),
                        format!("{}: slot {i} ({})", spec.name, command_name(i)),
                    );
                }
            }
            (None, _) => report.push(
                Action::Problem,
                Some(config_path.clone()),
                format!("{}: entry missing", spec.name),
            ),
        }
    }
    let exe = exe
        .map(Path::to_path_buf)
        .or_else(|| state.as_ref().map(|s| s.exe.clone()));
    match &exe {
        None => report.push(
            Action::Problem,
            None,
            "unknown VisuSYS executable (no state file); install again",
        ),
        Some(exe) => {
            if !exe.is_file() {
                report.push(
                    Action::Problem,
                    Some(exe.clone()),
                    "visusys.exe missing; the toolbar button will fail",
                );
            }
            match expected_files(target, exe, include_import) {
                Err(e) => report.push(Action::Problem, None, e),
                Ok(files) => {
                    for (p, want, what) in files {
                        match std::fs::read(&p) {
                            Ok(have) if have == want => {
                                report.push(Action::Unchanged, Some(p), what)
                            }
                            Ok(_) => report.push(
                                Action::Problem,
                                Some(p),
                                format!("{what} differs (outdated or edited); install again"),
                            ),
                            Err(_) => report.push(
                                Action::Problem,
                                Some(p),
                                format!("{what} missing; install again"),
                            ),
                        }
                    }
                }
            }
        }
    }
    if let Some(s) = &state {
        if s.pending_uninstall {
            report.push(
                Action::Problem,
                None,
                "an uninstall is unfinished: close CODESYS and run uninstall again",
            );
        }
        for t in &s.toolbars {
            if let Some(why) = super::profile_toolbar(&t.file).unsupported_reason() {
                report.push(
                    Action::Note,
                    Some(t.file.clone()),
                    format!(
                        "patched by an older VisuSYS although {why}; uninstall removes that \
                         button, install no longer touches this file"
                    ),
                );
                continue;
            }
            match std::fs::read(&t.file) {
                Ok(b) if toolbar::contains_button(&b, &t.guid).unwrap_or(false) => report.push(
                    Action::Unchanged,
                    Some(t.file.clone()),
                    "toolbar button present",
                ),
                Ok(_) => report.push(
                    Action::Note,
                    Some(t.file.clone()),
                    "toolbar button gone (removed in CODESYS?)",
                ),
                Err(_) => report.push(Action::Note, Some(t.file.clone()), "toolbar file gone"),
            }
        }
    }
    report
}
