//! `ipc listen` + `ipc send` / `ipc ping` on unique pipe names (never the
//! real per-user VisuSYS pipe).
#![cfg(windows)]

mod common;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use common::*;
use serde_json::Value;

fn unique(tag: &str) -> String {
    format!("visusys-cli-test-{}-{tag}", std::process::id())
}

#[test]
fn listen_receives_ping_open_focus() {
    let pipe = unique("basic");
    let mut child = Command::new(env!("CARGO_BIN_EXE_visusys-cli"))
        .args([
            "--json",
            "ipc",
            "listen",
            "--pipe",
            &pipe,
            "--count",
            "3",
            "--idle-exit",
            "20",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                let _ = tx.send(v);
            }
        }
    });
    let first = rx
        .recv_timeout(Duration::from_secs(20))
        .expect("listening line");
    assert_eq!(first["event"], "listening");
    assert_eq!(first["pipe"], format!(r"\\.\pipe\{pipe}"));

    let v = json(&["ipc", "ping", "--pipe", &pipe], 0);
    assert_eq!(v["response"]["ok"], true);
    assert_eq!(v["response"]["app"], "visusys");
    assert_eq!(v["server_pid"], child.id());

    let v = json(
        &[
            "ipc",
            "send",
            "open",
            "--project",
            r"C:\Projects\Demo.project",
            "--symbols",
            r"C:\Temp\symbols.json",
            "--ide-pid",
            "4242",
            "--pipe",
            &pipe,
        ],
        0,
    );
    assert_eq!(v["request"]["cmd"], "open");

    let v = json(
        &[
            "ipc",
            "send",
            "raw",
            r#"{"v":1,"cmd":"focus","id":7}"#,
            "--pipe",
            &pipe,
        ],
        0,
    );
    assert_eq!(v["reply"]["id"], 7);

    let mut events = Vec::new();
    while let Ok(v) = rx.recv_timeout(Duration::from_secs(20)) {
        let stop = v["event"] == "stopped";
        events.push(v);
        if stop {
            break;
        }
    }
    let status = child.wait().unwrap();
    assert!(status.success());
    let reqs: Vec<&Value> = events.iter().filter(|e| e["event"] == "request").collect();
    assert_eq!(reqs.len(), 3, "{events:?}");
    assert_eq!(reqs[0]["request"]["cmd"], "ping");
    assert_eq!(reqs[1]["request"]["cmd"], "open");
    assert_eq!(reqs[1]["request"]["project"], r"C:\Projects\Demo.project");
    assert_eq!(reqs[1]["request"]["symbols"], r"C:\Temp\symbols.json");
    assert_eq!(reqs[1]["request"]["ide_pid"], 4242);
    assert_eq!(reqs[2]["request"]["cmd"], "focus");
    assert_eq!(events.last().unwrap()["requests"], 3);
}

#[test]
fn bad_request_is_rejected_but_answered() {
    let pipe = unique("bad");
    let mut child = Command::new(env!("CARGO_BIN_EXE_visusys-cli"))
        .args([
            "--json",
            "ipc",
            "listen",
            "--pipe",
            &pipe,
            "--idle-exit",
            "3",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    assert!(first.contains("listening"));
    let v = json(
        &[
            "ipc",
            "send",
            "raw",
            r#"{"v":1,"cmd":"reboot"}"#,
            "--pipe",
            &pipe,
        ],
        0,
    );
    assert_eq!(v["reply"]["ok"], false);
    assert_eq!(v["reply"]["error"]["code"], "unknown_command");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn nobody_listening_is_exit_5() {
    let pipe = unique("nobody");
    let (c, _, err) = run(cli().args(["ipc", "ping", "--pipe", &pipe, "--timeout", "0.2"]));
    assert_eq!(c, 5, "{err}");
    assert!(err.contains("ipc listen"), "{err}");
}
