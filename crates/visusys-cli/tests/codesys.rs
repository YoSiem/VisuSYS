//! `codesys …` against temporary directory overrides only. Nothing here
//! touches the real CODESYS folders: every install/uninstall passes
//! `--user-root <temp>`.

mod common;

use std::path::{Path, PathBuf};

use common::*;

const TBAR: &str = "CODESYS (CODESYS V3.5 SP22 Patch 3).opt.tbar";

struct Profile {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Profile {
    fn new(config: Option<&str>) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let sc = root.join("Local/CODESYS/Script Commands");
        std::fs::create_dir_all(&sc).unwrap();
        if let Some(c) = config {
            std::fs::copy(
                platform_fixtures().join("codesys/config").join(c),
                sc.join("config.json"),
            )
            .unwrap();
        }
        let opts = root.join("Roaming/CODESYS/UserOptions-0000TEST");
        std::fs::create_dir_all(&opts).unwrap();
        std::fs::copy(
            platform_fixtures().join("codesys/toolbar/standard_utf16.opt.tbar"),
            opts.join(TBAR),
        )
        .unwrap();
        Profile { _tmp: tmp, root }
    }
    fn config(&self) -> PathBuf {
        self.root.join("Local/CODESYS/Script Commands/config.json")
    }
    fn tbar(&self) -> PathBuf {
        self.root
            .join("Roaming/CODESYS/UserOptions-0000TEST")
            .join(TBAR)
    }
    fn state(&self) -> PathBuf {
        self.root.join("Local/VisuSYS/codesys-integration.json")
    }
    fn files(&self) -> Vec<PathBuf> {
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        let mut v = Vec::new();
        walk(&self.root, &mut v);
        v.sort();
        v
    }
}

fn exe() -> &'static str {
    r"C:\Program Files\VisuSYS\visusys.exe"
}

#[test]
fn dry_run_writes_nothing() {
    let p = Profile::new(Some("one_foreign_entry.json"));
    let before = p.files();
    let config_before = std::fs::read(p.config()).unwrap();
    let v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            exe(),
            "--toolbar",
            "--ignore-running-codesys",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(v["report"]["dry_run"], true);
    assert!(v["changes"].as_u64().unwrap() > 0);
    assert_eq!(v["problems"], 0);
    assert_eq!(p.files(), before);
    assert_eq!(std::fs::read(p.config()).unwrap(), config_before);
}

#[test]
fn install_check_uninstall_restores_config_byte_identically() {
    let p = Profile::new(Some("one_foreign_entry.json"));
    let config_before = std::fs::read(p.config()).unwrap();
    let tbar_before = std::fs::read(p.tbar()).unwrap();
    let fake_exe = p.root.join("VisuSYS").join("visusys.exe");
    std::fs::create_dir_all(fake_exe.parent().unwrap()).unwrap();
    std::fs::write(&fake_exe, b"MZ").unwrap();
    let v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            s(&fake_exe),
            "--toolbar",
            "--import",
            "--ignore-running-codesys",
        ],
        0,
    );
    let cmds = v["report"]["commands"].as_array().unwrap();
    assert_eq!(cmds.len(), 2, "{v}");
    assert_eq!(cmds[0]["command"], "ExecuteScript11");
    assert!(p.state().is_file());
    let script = p
        .root
        .join("Local/CODESYS/Script Commands/VisuSYS/visusys_open.py");
    let text = std::fs::read_to_string(&script).unwrap();
    let literal = s(&fake_exe).replace('\\', r"\\");
    assert!(
        text.contains(&format!("VISUSYS_EXE = u\"{literal}\"")),
        "exe not baked in"
    );
    assert_ne!(std::fs::read(p.tbar()).unwrap(), tbar_before);

    // check: everything in place
    let v = json(&["codesys", "check", "--user-root", s(&p.root)], 0);
    assert_eq!(v["problems"], 0, "{v}");
    // a vanished GUI exe is a problem (exit 4, report still printed as JSON)
    std::fs::remove_file(&fake_exe).unwrap();
    let v = json(&["codesys", "check", "--user-root", s(&p.root)], 4);
    assert!(v.to_string().contains("visusys.exe missing"), "{v}");
    std::fs::write(&fake_exe, b"MZ").unwrap();

    // re-install is idempotent
    let v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            s(&fake_exe),
            "--toolbar",
            "--import",
            "--ignore-running-codesys",
        ],
        0,
    );
    // only the state file (its time stamp) is rewritten
    for item in v["report"]["items"].as_array().unwrap() {
        assert!(
            item["action"] == "unchanged" || item["message"] == "installer state",
            "{item}"
        );
    }

    let v = json(
        &[
            "codesys",
            "uninstall",
            "--user-root",
            s(&p.root),
            "--ignore-running-codesys",
        ],
        0,
    );
    assert_eq!(v["problems"], 0);
    assert_eq!(std::fs::read(p.config()).unwrap(), config_before);
    assert_eq!(std::fs::read(p.tbar()).unwrap(), tbar_before);
    assert!(!p.state().exists());
    assert!(
        !p.root
            .join("Local/CODESYS/Script Commands/VisuSYS")
            .exists()
    );
}

#[test]
fn install_without_config_creates_and_uninstall_removes_it() {
    let p = Profile::new(None);
    json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            exe(),
            "--ignore-running-codesys",
        ],
        0,
    );
    assert!(p.config().is_file());
    json(
        &[
            "codesys",
            "uninstall",
            "--user-root",
            s(&p.root),
            "--ignore-running-codesys",
        ],
        0,
    );
    assert!(!p.config().exists());
}

#[test]
fn full_config_is_a_problem() {
    let p = Profile::new(Some("sixteen_entries.json"));
    let before = std::fs::read(p.config()).unwrap();
    let v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            exe(),
            "--ignore-running-codesys",
        ],
        4,
    );
    assert!(v["problems"].as_u64().unwrap() >= 1);
    assert_eq!(std::fs::read(p.config()).unwrap(), before);
}

#[test]
fn individual_overrides_work() {
    let p = Profile::new(Some("one_foreign_entry.json"));
    let state = p.root.join("elsewhere/state.json");
    json(
        &[
            "codesys",
            "install",
            "--codesys-local",
            s(&p.root.join("Local/CODESYS")),
            "--codesys-roaming",
            s(&p.root.join("Roaming/CODESYS")),
            "--state-file",
            s(&state),
            "--exe",
            exe(),
            "--ignore-running-codesys",
        ],
        0,
    );
    assert!(state.is_file());
}

#[test]
fn ignore_running_requires_overrides() {
    let (c, _, err) = run(cli().args([
        "codesys",
        "install",
        "--dry-run",
        "--ignore-running-codesys",
        "--exe",
        exe(),
    ]));
    assert_eq!(c, 3, "{err}");
    assert!(err.contains("directory overrides"), "{err}");
}

#[test]
fn relative_exe_is_made_absolute() {
    let p = Profile::new(Some("one_foreign_entry.json"));
    let v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            s(&p.root),
            "--exe",
            "visusys.exe",
            "--ignore-running-codesys",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(v["problems"], 0, "{v}");
}

#[test]
fn list_with_fake_program_files() {
    let tmp = tempfile::tempdir().unwrap();
    let common = tmp.path().join("CODESYS 3.5.22.30/CODESYS/Common");
    std::fs::create_dir_all(&common).unwrap();
    std::fs::write(common.join("CODESYS.exe"), b"MZ").unwrap();
    let old = tmp.path().join("CODESYS 3.5.19.70/CODESYS/Common");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("CODESYS.exe"), b"MZ").unwrap();
    let v = json(&["codesys", "list", "--program-files", s(tmp.path())], 0);
    let i = v["installations"].as_array().unwrap();
    assert_eq!(i.len(), 2);
    assert_eq!(i[0]["supported"], false);
    assert_eq!(i[1]["supported"], true);
}
