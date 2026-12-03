//! Clipboard commands against the REAL Windows clipboard.
//!
//! Every test holds one lock, snapshots the clipboard first and restores it
//! afterwards (also on panic; HGLOBAL formats only). Set
//! `VISUSYS_SKIP_CLIPBOARD_TESTS=1` to skip them.
#![cfg(windows)]

mod common;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use common::*;
use serde_json::Value;

#[test]
fn copy_show_paste_roundtrip() {
    let Some(_g) = clip::guard() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let v = json(
        &[
            "clipboard",
            "copy",
            s(&visu_main()),
            "--elements",
            "type:Rectangle",
            "GenElemInst_14",
            "--at",
            "10,10",
            "--seed",
            "3",
        ],
        0,
    );
    let elems = v["elements"].as_array().unwrap();
    assert_eq!(elems.len(), 4, "{v}");
    assert_eq!(elems[0]["frame"]["x"], 10);
    assert_eq!(elems[0]["frame"]["y"], 10);

    let show = json(&["clipboard", "show"], 0);
    assert_eq!(show["kind"], "payload");
    assert_eq!(show["pages"][0]["element_count"], 6); // group with 2 children

    let bin = tmp.path().join("p.bin");
    let v = json(&["clipboard", "paste", "-o", s(&bin)], 0);
    assert_eq!(v["elements"], 4);
    let i = json(&["inspect", s(&bin)], 0);
    assert_eq!(i["pages"][0]["element_count"], 6);

    for ext in ["export", "visusys"] {
        let out = tmp.path().join(format!("p.{ext}"));
        json(
            &["clipboard", "paste", "-o", s(&out), "--page-name", "Pasted"],
            0,
        );
        let i = json(&["inspect", s(&out)], 0);
        assert_eq!(i["pages"][0]["name"], "Pasted");
        assert_eq!(i["pages"][0]["element_count"], 6);
    }

    // copying the pasted payload again gives the same elements
    json(&["clipboard", "copy", s(&bin)], 0);
    let again = tmp.path().join("again.bin");
    json(&["clipboard", "paste", "-o", s(&again)], 0);
    let a = json(&["inspect", s(&bin)], 0);
    let b = json(&["inspect", s(&again)], 0);
    let strip = |v: &Value| {
        v["pages"][0]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["type"].clone(), e["frame"].clone(), e["text"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&a), strip(&b));
}

#[test]
fn new_copy_puts_one_element() {
    let Some(_g) = clip::guard() else { return };
    json(
        &[
            "new",
            "Button",
            "--at",
            "50,60",
            "--set",
            "Texts/Text=Start",
            "--copy",
        ],
        0,
    );
    let show = json(&["clipboard", "show"], 0);
    let e = &show["pages"][0]["elements"][0];
    assert_eq!(e["type"], "VisuFbElemButton");
    assert_eq!(e["text"], "Start");
    assert_eq!(e["frame"]["x"], 50);
}

#[test]
fn dump_restore_and_inspect_dump() {
    let Some(_g) = clip::guard() else { return };
    let tmp = tempfile::tempdir().unwrap();
    json(&["clipboard", "copy", s(&payload("e_group"))], 0);
    let dir = tmp.path().join("dump");
    let v = json(&["clipboard", "dump", s(&dir)], 0);
    assert_eq!(v["codesys_payload"]["elements"], 1);
    assert!(dir.join("manifest.json").is_file());
    // a dump folder is a valid input everywhere
    let i = json(&["inspect", s(&dir)], 0);
    assert_eq!(i["kind"], "dump");
    assert_eq!(i["pages"][0]["element_count"], 3);
    let out = tmp.path().join("from_dump.export");
    json(&["convert", s(&dir), "-o", s(&out)], 0);

    // replace the clipboard, then restore the dump
    json(&["clipboard", "copy", s(&payload("a_rect"))], 0);
    let v = json(&["clipboard", "restore", s(&dir)], 0);
    assert!(
        v["restored"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "System.Byte[]"),
        "{v}"
    );
    let show = json(&["clipboard", "show"], 0);
    assert_eq!(show["pages"][0]["elements"][0]["type"], "VisuFbGroup");
}

#[test]
fn show_without_payload_is_exit_5() {
    let Some(_g) = clip::guard() else { return };
    visusys_platform::clipboard::write_items(
        &[visusys_platform::clipboard::ClipData::UnicodeText(
            "plain text".into(),
        )],
        Duration::from_secs(2),
    )
    .unwrap();
    let (c, _, err) = run(cli().args(["clipboard", "show"]));
    assert_eq!(c, 5, "{err}");
    assert!(err.contains("Ctrl+C"), "{err}");
    let (c, _, _) = run(cli().args(["clipboard", "paste", "-o", "never.bin"]));
    assert_eq!(c, 5);
}

#[test]
fn watch_reports_a_copy() {
    let Some(_g) = clip::guard() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_visusys-cli"))
        .args([
            "--json",
            "clipboard",
            "watch",
            "--count",
            "1",
            "--save-dir",
            s(tmp.path()),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(first["event"], "watching");
    json(&["clipboard", "copy", s(&payload("c_button"))], 0);
    let ev: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(ev["event"], "payload");
    assert_eq!(ev["elements"], 1);
    let saved = ev["saved"].as_str().unwrap();
    assert!(std::path::Path::new(saved).is_file());
    assert!(child.wait().unwrap().success());
}

#[cfg(feature = "edit")]
#[test]
fn generated_faceplate_and_button_copy() {
    let Some(_g) = clip::guard() else { return };
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--symbols",
            s(&symbols()),
            "--copy",
        ],
        0,
    );
    let n = v["elements"].as_u64().unwrap();
    let show = json(&["clipboard", "show"], 0);
    assert_eq!(
        show["pages"][0]["elements"].as_array().unwrap().len() as u64,
        n
    );
    assert!(show.to_string().contains("PLC_PRG.fbPump.rSetpoint"));
    json(
        &[
            "generate",
            "button",
            "--text",
            "Start",
            "--action",
            "tap:PLC_PRG.xRun",
            "--copy",
        ],
        0,
    );
    let show = json(&["clipboard", "show"], 0);
    let g = &show["pages"][0]["elements"][0];
    assert_eq!(g["type"], "VisuFbGroup");
    assert!(show.to_string().contains("Start"));
}
