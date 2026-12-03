//! Golden / behaviour tests of the CODESYS integration installer.
//!
//! Everything runs in temporary directories built from the hand-authored,
//! sanitised fixtures in `tests/fixtures/codesys/` (modelled on the structure
//! of real CODESYS 3.5.22 files: UTF-16 LE + BOM + CRLF toolbar files without
//! a trailing newline, 4-space config.json). Nothing touches the real
//! CODESYS folders. Set `VISUSYS_BLESS=1` to regenerate the `expected/` files.

use std::path::{Path, PathBuf};

use visusys_platform::codesys::report::Action;
use visusys_platform::codesys::toolbar::{self, ToolbarError};
use visusys_platform::codesys::{
    COMMAND_GUIDS, InstallOptions, IntegrationTarget, OPEN_COMMAND, Report, UninstallOptions,
    check, install, uninstall,
};
use visusys_platform::paths::CodesysUserDirs;

const TBAR_NAME: &str = "CODESYS (CODESYS V3.5 SP22 Patch 3).opt.tbar";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codesys")
}

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(rel)).unwrap()
}

fn golden(name: &str, actual: &[u8]) {
    let p = fixtures().join("expected").join(name);
    if std::env::var_os("VISUSYS_BLESS").is_some() {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, actual).unwrap();
        return;
    }
    let want = std::fs::read(&p)
        .unwrap_or_else(|_| panic!("missing golden {name}; run with VISUSYS_BLESS=1"));
    assert!(
        want == actual,
        "golden mismatch for {name}:\n--- expected\n{}\n--- actual\n{}",
        String::from_utf8_lossy(&want),
        String::from_utf8_lossy(actual)
    );
}

fn utf16_text(b: &[u8]) -> String {
    assert_eq!(&b[..2], &[0xFF, 0xFE]);
    let u: Vec<u16> = b[2..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&u).unwrap()
}

struct Env {
    _tmp: tempfile::TempDir,
    target: IntegrationTarget,
    exe: PathBuf,
    tbar: PathBuf,
}

impl Env {
    fn new(config: Option<&str>, with_toolbar: bool) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let codesys = CodesysUserDirs {
            local: root.join("Local").join("CODESYS"),
            roaming: root.join("Roaming").join("CODESYS"),
        };
        let sc = codesys.script_commands();
        std::fs::create_dir_all(&sc).unwrap();
        if let Some(c) = config {
            std::fs::write(sc.join("config.json"), fixture(c)).unwrap();
        }
        let opts = codesys.roaming.join("UserOptions-0000TEST");
        std::fs::create_dir_all(&opts).unwrap();
        let tbar = opts.join(TBAR_NAME);
        if with_toolbar {
            std::fs::write(&tbar, fixture("toolbar/standard_utf16.opt.tbar")).unwrap();
        }
        let exe = root.join("Programs").join("VisuSYS").join("visusys.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"MZ").unwrap();
        let target = IntegrationTarget {
            codesys,
            state_file: root
                .join("Local")
                .join("VisuSYS")
                .join("codesys-integration.json"),
        };
        Self {
            _tmp: tmp,
            target,
            exe,
            tbar,
        }
    }

    fn opts(&self) -> InstallOptions {
        InstallOptions {
            exe: self.exe.clone(),
            include_import: true,
            toolbar: true,
            dry_run: false,
            codesys_running: false,
        }
    }

    fn config(&self) -> Vec<u8> {
        std::fs::read(self.target.script_commands().join("config.json")).unwrap()
    }

    fn our_dir(&self) -> PathBuf {
        self.target.script_commands().join("VisuSYS")
    }

    fn placeholder_dir(&self) -> PathBuf {
        self.target.script_commands().join("VisuSYS.removed")
    }
}

fn no_problems(r: &Report) {
    assert!(!r.has_problems(), "unexpected problems:\n{r}");
}

fn uninstall_opts(running: bool) -> UninstallOptions {
    UninstallOptions {
        dry_run: false,
        codesys_running: running,
    }
}

fn snapshot_tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p.clone());
                out.push((p, Vec::new()));
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// toolbar text patching
// ---------------------------------------------------------------------------

#[test]
fn toolbar_patch_utf16_golden_and_exact_removal() {
    let orig = fixture("toolbar/standard_utf16.opt.tbar");
    let guid = COMMAND_GUIDS[1];
    let patched = toolbar::with_button(&orig, guid, OPEN_COMMAND.name, OPEN_COMMAND.desc)
        .unwrap()
        .expect("button added");
    golden("standard_utf16.with_slot1.opt.tbar", &patched);
    let text = utf16_text(&patched);
    assert!(!text.ends_with('\n'), "no trailing newline added");
    assert!(!text.replace("\r\n", "").contains('\n'), "CRLF only");
    // inserted as last item of the Standard toolbar, before its </List>
    let std_end = text.find("Visualization").unwrap();
    assert!(text[..std_end].contains(guid));
    // idempotent
    assert_eq!(
        toolbar::with_button(&patched, guid, "x", "y").unwrap(),
        None
    );
    assert!(toolbar::contains_button(&patched, guid).unwrap());
    // exact removal
    assert_eq!(
        toolbar::without_button(&patched, guid).unwrap().unwrap(),
        orig
    );
    assert_eq!(toolbar::without_button(&orig, guid).unwrap(), None);
}

#[test]
fn toolbar_patch_utf8_tabs_lf() {
    let orig = fixture("toolbar/utf8_tabs_lf.opt.tbar");
    let guid = COMMAND_GUIDS[3].to_ascii_uppercase(); // case-insensitive GUIDs
    let patched = toolbar::with_button(&orig, &guid, "VisuSYS", "tip")
        .unwrap()
        .unwrap();
    golden("utf8_tabs_lf.with_slot3.opt.tbar", &patched);
    let text = String::from_utf8(patched.clone()).unwrap();
    assert!(!text.contains('\r'));
    assert!(text.contains(&format!("\t\t\t<Single Type=\"{}\"", toolbar::ITEM_TYPE)));
    assert_eq!(
        toolbar::without_button(&patched, &guid).unwrap().unwrap(),
        orig
    );
}

#[test]
fn toolbar_without_standard_is_refused() {
    let orig = fixture("toolbar/no_standard.opt.tbar");
    assert_eq!(
        toolbar::with_button(&orig, COMMAND_GUIDS[1], "a", "b").unwrap_err(),
        ToolbarError::NoStandardToolbar
    );
    // odd byte count => not valid UTF-16
    let mut broken = fixture("toolbar/standard_utf16.opt.tbar");
    broken.push(0);
    assert_eq!(
        toolbar::with_button(&broken, COMMAND_GUIDS[1], "a", "b").unwrap_err(),
        ToolbarError::Encoding
    );
}

#[test]
fn toolbar_detects_foreign_slot0_button() {
    let orig = fixture("toolbar/standard_utf16.opt.tbar");
    assert!(toolbar::contains_button(&orig, COMMAND_GUIDS[0]).unwrap());
    assert!(!toolbar::contains_button(&orig, COMMAND_GUIDS[1]).unwrap());
}

// ---------------------------------------------------------------------------
// install / check / uninstall
// ---------------------------------------------------------------------------

#[test]
fn install_check_uninstall_roundtrip() {
    let env = Env::new(Some("config/one_foreign_entry.json"), true);
    let orig_config = env.config();
    let orig_tbar = std::fs::read(&env.tbar).unwrap();

    let r = install(&env.target, &env.opts());
    no_problems(&r);
    let slots: Vec<(String, usize)> = r
        .commands
        .iter()
        .map(|c| (c.key.clone(), c.index))
        .collect();
    assert_eq!(slots, vec![("open".into(), 1), ("import".into(), 2)]);
    assert_eq!(r.commands[0].command, "ExecuteScript11");
    assert_eq!(r.commands[0].guid, COMMAND_GUIDS[1]);

    let cfg = env.config();
    golden("config_after_install.json", &cfg);
    let foreign_entry_len = orig_config.len() - "\n]\n".len();
    assert_eq!(
        &cfg[..foreign_entry_len],
        &orig_config[..foreign_entry_len],
        "foreign entry untouched"
    );

    let patched = std::fs::read(&env.tbar).unwrap();
    golden("standard_utf16.with_slot1.opt.tbar", &patched);
    let backup = PathBuf::from(format!("{}.visusys-backup", env.tbar.display()));
    assert_eq!(std::fs::read(&backup).unwrap(), orig_tbar);

    let script = std::fs::read_to_string(env.our_dir().join("visusys_open.py")).unwrap();
    let lit = env.exe.to_string_lossy().replace('\\', "\\\\");
    assert!(
        script.contains(&format!("VISUSYS_EXE = u\"{lit}\"")),
        "exe baked in"
    );
    assert!(env.our_dir().join("visusys_import.py").is_file());
    assert!(env.our_dir().join("visusys.ico").is_file());
    assert!(env.target.state_file.is_file());
    assert!(!env.placeholder_dir().exists());

    // second run: nothing but the state file changes
    let r2 = install(&env.target, &env.opts());
    no_problems(&r2);
    let changed: Vec<_> = r2
        .items
        .iter()
        .filter(|i| matches!(i.action, Action::Write | Action::Patch | Action::Backup))
        .filter(|i| i.path.as_deref() != Some(env.target.state_file.as_path()))
        .collect();
    assert!(changed.is_empty(), "not idempotent:\n{r2}");

    let c = check(&env.target, None);
    no_problems(&c);

    let u = uninstall(&env.target, &uninstall_opts(false));
    no_problems(&u);
    assert_eq!(
        env.config(),
        orig_config,
        "config.json restored byte-exactly"
    );
    assert_eq!(
        std::fs::read(&env.tbar).unwrap(),
        orig_tbar,
        "toolbar restored byte-exactly"
    );
    assert!(!backup.exists(), "identical backup removed");
    assert!(!env.our_dir().exists());
    assert!(!env.placeholder_dir().exists());
    assert!(!env.target.state_file.exists());
    let c = check(&env.target, None);
    no_problems(&c);
}

#[test]
fn dry_run_writes_nothing() {
    let env = Env::new(Some("config/one_foreign_entry.json"), true);
    let root = env
        .target
        .codesys
        .local
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let before = snapshot_tree(&root);
    let r = install(
        &env.target,
        &InstallOptions {
            dry_run: true,
            ..env.opts()
        },
    );
    no_problems(&r);
    assert!(r.changes() > 0);
    assert!(r.to_string().contains("would write"));
    assert_eq!(snapshot_tree(&root), before);

    install(&env.target, &env.opts());
    let before = snapshot_tree(&root);
    let u = uninstall(
        &env.target,
        &UninstallOptions {
            dry_run: true,
            codesys_running: false,
        },
    );
    no_problems(&u);
    assert!(u.changes() > 0);
    assert_eq!(snapshot_tree(&root), before);
}

#[test]
fn uninstall_keeps_later_entries_in_place() {
    let env = Env::new(Some("config/one_foreign_entry.json"), true);
    no_problems(&install(&env.target, &env.opts()));
    // Another tool appends after us (slot 3).
    let cfg_path = env.target.script_commands().join("config.json");
    let mut text = String::from_utf8(env.config()).unwrap();
    let tail = text.rfind("\n]").unwrap();
    text.insert_str(
        tail,
        ",\n    {\n        \"Desc\": \"Later tool\",\n        \"Icon\": \"later\\\\l.ico\",\n        \"Name\": \"later\",\n        \"Path\": \"later\\\\l.py\"\n    }",
    );
    std::fs::write(&cfg_path, &text).unwrap();

    let u = uninstall(&env.target, &uninstall_opts(false));
    no_problems(&u);
    let cfg_lines = config_lines(&u, &env);
    assert_eq!(
        cfg_lines.len(),
        1,
        "config.json listed once:
{u}"
    );
    assert_eq!(
        cfg_lines[0].message.matches("placeholder").count(),
        2,
        "{u}"
    );
    let cfg = env.config();
    golden("config_after_uninstall_with_later_entry.json", &cfg);
    let s = String::from_utf8(cfg).unwrap();
    assert!(s.find("other-tool").unwrap() < s.find("VisuSYS.removed").unwrap());
    assert!(s.find("VisuSYS.removed").unwrap() < s.find("later").unwrap());
    assert!(env.placeholder_dir().join("removed.py").is_file());
    assert!(env.placeholder_dir().join("removed.ico").is_file());
    assert!(!env.our_dir().exists());

    // Re-install reuses our placeholder slots: same indices, same GUIDs.
    let r = install(&env.target, &env.opts());
    no_problems(&r);
    let idx: Vec<usize> = r.commands.iter().map(|c| c.index).collect();
    assert_eq!(idx, vec![1, 2]);
    assert!(
        !env.placeholder_dir().exists(),
        "placeholder files cleaned up"
    );
    assert!(
        String::from_utf8(env.config())
            .unwrap()
            .contains("later\\\\l.py")
    );
}

#[test]
fn full_config_is_refused_without_writing() {
    let env = Env::new(Some("config/sixteen_entries.json"), true);
    let orig = env.config();
    let orig_tbar = std::fs::read(&env.tbar).unwrap();
    let r = install(&env.target, &env.opts());
    assert!(r.has_problems());
    assert!(r.to_string().contains("16 entries"));
    assert_eq!(env.config(), orig);
    assert_eq!(std::fs::read(&env.tbar).unwrap(), orig_tbar);
    assert!(!env.our_dir().exists());
    assert!(!env.target.state_file.exists());
}

#[test]
fn non_array_config_is_left_alone() {
    let env = Env::new(Some("config/not_array.json"), false);
    let orig = env.config();
    let r = install(&env.target, &env.opts());
    assert!(r.has_problems());
    assert_eq!(env.config(), orig);
    let u = uninstall(&env.target, &uninstall_opts(false));
    assert!(u.has_problems());
    assert_eq!(env.config(), orig);
}

#[test]
fn missing_config_is_created_and_removed_again() {
    let env = Env::new(None, false);
    let r = install(
        &env.target,
        &InstallOptions {
            include_import: false,
            ..env.opts()
        },
    );
    no_problems(&r);
    assert!(
        r.items_with(Action::Note)
            .any(|i| i.message.contains("start CODESYS once")),
        "{r}"
    );
    golden("config_created.json", &env.config());
    let u = uninstall(&env.target, &uninstall_opts(false));
    no_problems(&u);
    assert!(!env.target.script_commands().join("config.json").exists());
}

#[test]
fn running_codesys_defers_toolbar_work() {
    let env = Env::new(Some("config/one_foreign_entry.json"), true);
    let orig_config = env.config();
    let orig_tbar = std::fs::read(&env.tbar).unwrap();

    // Install while CODESYS runs: everything but the toolbar.
    let r = install(
        &env.target,
        &InstallOptions {
            codesys_running: true,
            ..env.opts()
        },
    );
    no_problems(&r);
    assert!(r.items_with(Action::Skip).count() == 1, "{r}");
    assert_eq!(std::fs::read(&env.tbar).unwrap(), orig_tbar);
    // CODESYS closed: install again adds the button.
    no_problems(&install(&env.target, &env.opts()));
    assert_ne!(std::fs::read(&env.tbar).unwrap(), orig_tbar);

    // Uninstall while running: toolbar stays, slots stay reserved, state kept.
    let u = uninstall(&env.target, &uninstall_opts(true));
    no_problems(&u);
    assert_ne!(std::fs::read(&env.tbar).unwrap(), orig_tbar);
    assert!(env.target.state_file.is_file());
    assert!(
        String::from_utf8(env.config())
            .unwrap()
            .contains("VisuSYS.removed")
    );
    let c = check(&env.target, None);
    assert!(c.to_string().contains("unfinished"), "{c}");

    // Closed: the second uninstall finishes the job byte-exactly.
    let u = uninstall(&env.target, &uninstall_opts(false));
    no_problems(&u);
    assert_eq!(std::fs::read(&env.tbar).unwrap(), orig_tbar);
    assert_eq!(env.config(), orig_config);
    assert!(!env.target.state_file.exists());
    assert!(!env.placeholder_dir().exists());
}

#[test]
fn dropping_the_import_command_leaves_no_gap() {
    let env = Env::new(Some("config/one_foreign_entry.json"), false);
    no_problems(&install(&env.target, &env.opts()));
    let r = install(
        &env.target,
        &InstallOptions {
            include_import: false,
            ..env.opts()
        },
    );
    no_problems(&r);
    let s = String::from_utf8(env.config()).unwrap();
    assert!(!s.contains("visusys_import.py"));
    assert!(
        !s.contains("VisuSYS.removed"),
        "trailing placeholder trimmed"
    );
    assert!(!env.our_dir().join("visusys_import.py").exists());
}

#[test]
fn check_reports_drift() {
    let env = Env::new(Some("config/one_foreign_entry.json"), true);
    no_problems(&install(&env.target, &env.opts()));
    std::fs::write(env.our_dir().join("visusys_open.py"), "edited").unwrap();
    std::fs::remove_file(&env.exe).unwrap();
    let c = check(&env.target, None);
    let msgs: Vec<String> = c.problems().map(|p| p.message.clone()).collect();
    assert!(msgs.iter().any(|m| m.contains("differs")), "{c}");
    assert!(
        msgs.iter().any(|m| m.contains("visusys.exe missing")),
        "{c}"
    );
}

#[test]
fn relative_exe_is_refused() {
    let env = Env::new(None, false);
    let r = install(
        &env.target,
        &InstallOptions {
            exe: PathBuf::from("visusys.exe"),
            ..env.opts()
        },
    );
    assert!(r.has_problems());
    assert!(!env.target.script_commands().join("config.json").exists());
}

// ---------------------------------------------------------------------------
// mixed CODESYS versions: only supported profiles are touched
// ---------------------------------------------------------------------------

fn config_lines<'a>(r: &'a Report, env: &Env) -> Vec<&'a visusys_platform::codesys::ReportItem> {
    let cfg = env.target.script_commands().join("config.json");
    r.items
        .iter()
        .filter(|i| i.path.as_deref() == Some(cfg.as_path()))
        .collect()
}

/// UserOptions folders of five profiles plus one that cannot be attributed.
struct Mixed {
    env: Env,
    sp19: PathBuf,
    sp22p1: PathBuf,
    sp22p3: PathBuf,
    sp23: PathBuf,
    vendor: PathBuf,
}

fn mixed() -> Mixed {
    let env = Env::new(Some("config/one_foreign_entry.json"), false);
    let put = |folder: &str, profile: &str| {
        let d = env.target.codesys.roaming.join(folder);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join(format!("CODESYS ({profile}).opt.tbar"));
        std::fs::write(&f, fixture("toolbar/standard_utf16.opt.tbar")).unwrap();
        std::fs::write(d.join(format!("CODESYS ({profile}).opt.menu")), b"menu").unwrap();
        f
    };
    Mixed {
        sp19: put("UserOptions-E0000001", "CODESYS V3.5 SP19 Patch 7"),
        sp22p1: put("UserOptions-E0000002", "CODESYS V3.5 SP22 Patch 1"),
        sp22p3: put("UserOptions-E0000003", "CODESYS V3.5 SP22 Patch 3"),
        sp23: put("UserOptions-E0000004", "CODESYS V3.5 SP23"),
        vendor: put("UserOptions-E0000005", "Vendor Automation Studio 2.1"),
        env,
    }
}

fn skipped(r: &Report, f: &Path) -> Option<String> {
    r.items
        .iter()
        .find(|i| i.action == Action::Skip && i.path.as_deref() == Some(f))
        .map(|i| i.message.clone())
}

#[test]
fn mixed_versions_only_supported_toolbars_are_patched() {
    let m = mixed();
    let orig = fixture("toolbar/standard_utf16.opt.tbar");
    let root = m.env.target.codesys.roaming.clone();

    // dry run plans exactly what the real run does
    let before = snapshot_tree(&root);
    let plan = install(
        &m.env.target,
        &InstallOptions {
            dry_run: true,
            ..m.env.opts()
        },
    );
    no_problems(&plan);
    assert_eq!(snapshot_tree(&root), before);
    assert_eq!(
        config_lines(&plan, &m.env).len(),
        1,
        "config.json once:\n{plan}"
    );
    let patched: Vec<&Path> = plan
        .items_with(Action::Patch)
        .filter_map(|i| i.path.as_deref())
        .filter(|p| p.extension().is_some_and(|e| e == "tbar"))
        .collect();
    assert_eq!(
        patched,
        vec![m.sp22p3.as_path(), m.sp23.as_path()],
        "{plan}"
    );
    for f in [&m.sp19, &m.sp22p1] {
        assert!(
            skipped(&plan, f).unwrap().contains("unsupported version"),
            "{plan}"
        );
    }
    assert!(
        skipped(&plan, &m.vendor)
            .unwrap()
            .contains("cannot attribute"),
        "{plan}"
    );

    let r = install(&m.env.target, &m.env.opts());
    no_problems(&r);
    assert_eq!(config_lines(&r, &m.env).len(), 1);
    for f in [&m.sp19, &m.sp22p1, &m.vendor] {
        assert_eq!(std::fs::read(f).unwrap(), orig, "{} untouched", f.display());
        assert!(!PathBuf::from(format!("{}.visusys-backup", f.display())).exists());
    }
    for f in [&m.sp22p3, &m.sp23] {
        assert!(toolbar::contains_button(&std::fs::read(f).unwrap(), COMMAND_GUIDS[1]).unwrap());
    }
    // the .opt.menu siblings are never touched
    for f in [&m.sp19, &m.sp22p3] {
        assert_eq!(std::fs::read(f.with_extension("menu")).unwrap(), b"menu");
    }
    no_problems(&check(&m.env.target, None));

    let u = uninstall(&m.env.target, &uninstall_opts(false));
    no_problems(&u);
    assert!(config_lines(&u, &m.env).len() <= 1);
    for f in [&m.sp19, &m.sp22p1, &m.sp22p3, &m.sp23, &m.vendor] {
        assert_eq!(
            std::fs::read(f).unwrap(),
            orig,
            "{} restored/untouched",
            f.display()
        );
    }
    assert!(skipped(&u, &m.sp19).is_some(), "{u}");
}

#[test]
fn uninstall_cleans_unsupported_toolbars_patched_by_an_older_build() {
    let m = mixed();
    let orig = fixture("toolbar/standard_utf16.opt.tbar");
    no_problems(&install(&m.env.target, &m.env.opts()));
    let guid = COMMAND_GUIDS[1];
    let old_patch = toolbar::with_button(&orig, guid, "VisuSYS", "old build")
        .unwrap()
        .unwrap();

    // An older build patched SP19 and recorded it in the state file …
    std::fs::write(&m.sp19, &old_patch).unwrap();
    let mut state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&m.env.target.state_file).unwrap()).unwrap();
    state["toolbars"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "file": m.sp19, "guid": guid, "backup": null
        }));
    std::fs::write(
        &m.env.target.state_file,
        serde_json::to_vec(&state).unwrap(),
    )
    .unwrap();
    // … and SP22 P1 without a record, but with its one-time backup.
    std::fs::write(&m.sp22p1, &old_patch).unwrap();
    std::fs::write(format!("{}.visusys-backup", m.sp22p1.display()), &orig).unwrap();
    // A foreign button on our slot GUID in an unsupported profile without any
    // sign of VisuSYS: left alone.
    std::fs::write(&m.vendor, &old_patch).unwrap();

    let c = check(&m.env.target, None);
    assert!(c.to_string().contains("older VisuSYS"), "{c}");

    let u = uninstall(&m.env.target, &uninstall_opts(false));
    no_problems(&u);
    for f in [&m.sp19, &m.sp22p1, &m.sp22p3, &m.sp23] {
        assert_eq!(std::fs::read(f).unwrap(), orig, "{} cleaned", f.display());
    }
    assert!(!PathBuf::from(format!("{}.visusys-backup", m.sp22p1.display())).exists());
    assert_eq!(
        std::fs::read(&m.vendor).unwrap(),
        old_patch,
        "unattributable file untouched"
    );
    assert!(
        skipped(&u, &m.vendor).unwrap().contains("cannot attribute"),
        "{u}"
    );
}

#[test]
fn mixed_versions_running_codesys_still_blocks_toolbars() {
    let m = mixed();
    let orig = fixture("toolbar/standard_utf16.opt.tbar");
    let r = install(
        &m.env.target,
        &InstallOptions {
            codesys_running: true,
            ..m.env.opts()
        },
    );
    no_problems(&r);
    for f in [&m.sp22p3, &m.sp23] {
        assert_eq!(std::fs::read(f).unwrap(), orig);
    }
    assert!(
        r.items_with(Action::Skip)
            .any(|i| i.message.contains("running"))
    );
}
