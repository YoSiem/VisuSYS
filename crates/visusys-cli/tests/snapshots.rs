//! Snapshot tests of `--json` outputs (insta). Temp paths and the repository
//! path are replaced by `<TMP>` / `<REPO>`. Review changes with
//! `cargo insta review` or accept them with `INSTA_UPDATE=always`.

mod common;

use common::*;
use serde_json::Value;

fn snap(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap()
}

fn rel(args: &[&str], code: i32) -> Value {
    // run from the repository root so file paths in the output are relative
    let (c, out, err) = run(cli()
        .current_dir(crate_dir().join("../.."))
        .arg("--json")
        .args(args));
    assert_eq!(c, code, "{args:?}\n{out}\n{err}");
    serde_json::from_str(&out).unwrap()
}

#[test]
fn inspect_group_payload() {
    let v = rel(
        &[
            "inspect",
            "crates/visusys-archive/tests/fixtures/clipboard/e_group.bin",
        ],
        0,
    );
    insta::assert_snapshot!(snap(&v));
}

#[test]
fn inspect_export() {
    let v = rel(
        &[
            "inspect",
            "crates/visusys-archive/tests/fixtures/xml/visu_page.export",
        ],
        0,
    );
    insta::assert_snapshot!(snap(&v));
}

#[test]
fn templates_list() {
    let v = rel(&["templates", "list"], 0);
    insta::assert_snapshot!(snap(&v));
}

#[test]
fn symbols_check() {
    let v = rel(
        &[
            "symbols",
            "check",
            "crates/visusys-archive/tests/fixtures/xml/visu_page.export",
            "--symbols",
            "crates/visusys-cli/tests/fixtures/symbols.json",
        ],
        4,
    );
    insta::assert_snapshot!(snap(&v));
}

#[test]
fn selftest() {
    let mut v = rel(&["selftest"], 0);
    v.as_object_mut().unwrap().remove("ms");
    insta::assert_snapshot!(snap(&v));
}

#[test]
fn codesys_install_dry_run() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let root_s = root
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    let root = std::path::PathBuf::from(&root_s);
    let sc = root.join("Local/CODESYS/Script Commands");
    std::fs::create_dir_all(&sc).unwrap();
    std::fs::copy(
        platform_fixtures().join("codesys/config/one_foreign_entry.json"),
        sc.join("config.json"),
    )
    .unwrap();
    let opts = root.join("Roaming/CODESYS/UserOptions-0000TEST");
    std::fs::create_dir_all(&opts).unwrap();
    std::fs::copy(
        platform_fixtures().join("codesys/toolbar/standard_utf16.opt.tbar"),
        opts.join("CODESYS (CODESYS V3.5 SP22 Patch 3).opt.tbar"),
    )
    .unwrap();
    let mut v = json(
        &[
            "codesys",
            "install",
            "--user-root",
            &root_s,
            "--exe",
            r"C:\Program Files\VisuSYS\visusys.exe",
            "--toolbar",
            "--ignore-running-codesys",
            "--dry-run",
        ],
        0,
    );
    normalize(&mut v, &root);
    insta::assert_snapshot!(snap(&v));
}

#[cfg(feature = "edit")]
#[test]
fn lint_with_symbols() {
    let v = rel(
        &[
            "lint",
            "crates/visusys-archive/tests/fixtures/clipboard/VisuMain_v2_with_group.xml",
            "--symbols",
            "crates/visusys-cli/tests/fixtures/symbols.json",
            "--no-measure",
        ],
        4,
    );
    insta::assert_snapshot!(snap(&v));
}

#[cfg(feature = "edit")]
#[test]
fn generate_faceplate() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("fp.bin");
    let mut v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--symbols",
            s(&symbols()),
            "--title",
            "Pump",
            "-o",
            s(&out),
            "--seed",
            "1",
        ],
        0,
    );
    normalize(&mut v, tmp.path());
    // the payload size depends on generated GUID strings
    v.as_object_mut().unwrap().remove("bytes");
    insta::assert_snapshot!(snap(&v));
}
