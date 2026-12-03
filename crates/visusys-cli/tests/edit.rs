//! Editing tools (feature `edit`): lint, generate, replace, arrange, and
//! the agreement of `symbols check` with the lint binding rules.
#![cfg(feature = "edit")]

mod common;

use common::*;
use serde_json::Value;

fn rules_of(v: &Value) -> Vec<String> {
    v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn lint_list_rules() {
    let v = json(&["lint", "--list-rules"], 0);
    let ids: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    for id in [
        "binding-unknown-symbol",
        "element-covered",
        "text-overflow",
        "duplicate-element-name",
    ] {
        assert!(ids.contains(&id), "{id} missing from {ids:?}");
    }
}

#[test]
fn lint_without_and_with_symbols() {
    // without symbols the binding rules still run, but only against the
    // page's own interface: references to project globals are not reported
    let v = json(&["lint", s(&visu_main()), "--no-measure"], 0);
    let skipped: Vec<&str> = v["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["rule"].as_str().unwrap())
        .collect();
    assert!(!skipped.contains(&"binding-unknown-symbol"), "{skipped:?}");
    assert!(
        !rules_of(&v).iter().any(|r| r.starts_with("binding-")),
        "{v}"
    );
    // frame references are still unchecked without symbols
    assert!(skipped.contains(&"frame-missing-visu"), "{skipped:?}");
    // with symbols: the frame references a visualization the project lacks
    let v = json(
        &[
            "lint",
            s(&visu_main()),
            "--symbols",
            s(&symbols()),
            "--no-measure",
        ],
        4,
    );
    assert!(
        rules_of(&v).contains(&"frame-missing-visu".to_string()),
        "{v}"
    );
    assert_eq!(v["counts"]["error"], 1);
    let f = &v["findings"][0];
    assert_eq!(f["element"], "GenElemInst_11");
    assert_eq!(f["path"], "8");
    // the rule can be switched off: exit 0
    let v = json(
        &[
            "lint",
            s(&visu_main()),
            "--symbols",
            s(&symbols()),
            "--no-measure",
            "--rule",
            "frame-missing-visu=off",
        ],
        0,
    );
    assert!(!rules_of(&v).contains(&"frame-missing-visu".to_string()));
    // or downgraded to info: still exit 0
    json(
        &[
            "lint",
            s(&visu_main()),
            "--symbols",
            s(&symbols()),
            "--no-measure",
            "--rule",
            "frame-missing-visu=info",
        ],
        0,
    );
    // unknown rule / bad level: exit 3
    let (c, _, err) = run(cli().args(["lint", s(&visu_main()), "--rule", "nope=off"]));
    assert_eq!(c, 3, "{err}");
    let (c, _, _) = run(cli().args(["lint", s(&visu_main()), "--rule", "element-covered=loud"]));
    assert_eq!(c, 3);
    // -o without --fix is a usage error
    let (c, _, _) = run(cli().args(["lint", s(&visu_main()), "-o", "x.export"]));
    assert_eq!(c, 2);
}

#[test]
fn symbols_check_agrees_with_lint_binding_rules() {
    for file in [visu_main(), visu_export()] {
        let lint = {
            let (_, out, _) = run(cli().args([
                "--json",
                "lint",
                s(&file),
                "--symbols",
                s(&symbols()),
                "--no-measure",
            ]));
            serde_json::from_str::<Value>(&out).unwrap()
        };
        let lint_binding: Vec<(String, String, String)> = lint["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["rule"].as_str().unwrap().starts_with("binding-"))
            .map(|f| {
                (
                    f["rule"].as_str().unwrap().to_string(),
                    f["element"].as_str().unwrap().to_string(),
                    f["location"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let (_, out, _) = run(cli().args([
            "--json",
            "symbols",
            "check",
            s(&file),
            "--symbols",
            s(&symbols()),
        ]));
        let chk: Value = serde_json::from_str(&out).unwrap();
        let chk_rows: Vec<(String, String, String)> = chk["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["rule"].as_str().unwrap().to_string(),
                    f["element"].as_str().unwrap().to_string(),
                    f["location"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(lint_binding, chk_rows, "{}", file.display());
    }
}

#[test]
fn lint_fix_writes_a_fixed_file() {
    // %d for a REAL text variable: format-type-mismatch, fixable
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("bad.xml");
    json(
        &[
            "props",
            "set",
            s(&visu_main()),
            "-e",
            "GenElemInst_9",
            "Texts/Text",
            "%d C",
            "-o",
            s(&bad),
        ],
        0,
    );
    let sym = symbols();
    let base = [
        "lint",
        s(&bad),
        "--symbols",
        s(&sym),
        "--no-measure",
        "--rule",
        "frame-missing-visu=off",
    ];
    let v = json(&base, 4);
    assert_eq!(rules_of(&v), ["format-type-mismatch"], "{v}");
    assert!(v["findings"][0]["fix"].is_string());
    let fixed = tmp.path().join("fixed.xml");
    let mut args = base.to_vec();
    args.extend(["--fix", "-o", s(&fixed)]);
    let v = json(&args, 0);
    assert!(rules_of(&v).is_empty(), "{v}");
    assert_eq!(v["fixed"][0]["applied"], true);
    let g = json(
        &[
            "props",
            "get",
            s(&fixed),
            "-e",
            "GenElemInst_9",
            "Texts/Text",
        ],
        0,
    );
    assert_eq!(g[0]["value"], "%.1f C");
    // --fix needs a target
    let (c, _, _) = run(cli().args(["lint", s(&bad), "--fix"]));
    assert_eq!(c, 3);
}

#[test]
fn generate_faceplate_variants() {
    let tmp = tempfile::tempdir().unwrap();
    // instance faceplate as payload: lint-clean against the symbols
    let bin = tmp.path().join("fp.bin");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--symbols",
            s(&symbols()),
            "--title",
            "Pump",
            "--look",
            "clean",
            "--at",
            "20,20",
            "-o",
            s(&bin),
            "--seed",
            "1",
        ],
        0,
    );
    let fields = v["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[1]["binding"], "PLC_PRG.fbPump.rSetpoint");
    assert_eq!(fields[1]["unit"], "%");
    let i = json(&["inspect", s(&bin)], 0);
    assert_eq!(i["pages"][0]["element_count"], v["elements"]);
    json(
        &["lint", s(&bin), "--symbols", s(&symbols()), "--no-measure"],
        0,
    );
    // selected members, two columns, .export
    let ex = tmp.path().join("fp.export");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "GVL_Clip.aMotors[1]",
            "--symbols",
            s(&symbols()),
            "--members",
            "rSpeed,xRun",
            "--columns",
            "2",
            "-o",
            s(&ex),
        ],
        0,
    );
    assert_eq!(v["fields"][0]["member"], "rSpeed");
    assert_eq!(v["fields"][1]["member"], "xRun");
    let i = json(&["inspect", s(&ex)], 0);
    assert_eq!(i["pages"][0]["name"], "VisuSYS_Page");
    // frame faceplate: a new visualization with a VAR_IN_OUT interface
    let fr = tmp.path().join("frame.export");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--type",
            "ST_Motor",
            "--as-frame",
            "--parameter",
            "stMotor",
            "--symbols",
            s(&symbols()),
            "-o",
            s(&fr),
        ],
        0,
    );
    assert_eq!(v["frame_visu"], "FP_ST_Motor");
    assert!(
        v["interface"]
            .as_str()
            .unwrap()
            .contains("stMotor : ST_Motor")
    );
    let i = json(&["inspect", s(&fr)], 0);
    assert_eq!(i["pages"][0]["name"], "FP_ST_Motor");
    assert!(i.to_string().contains("stMotor.rSpeed"));
    // errors: unknown type, missing --instance
    let (c, _, err) = run(cli().args([
        "generate",
        "faceplate",
        "--type",
        "NoSuchType",
        "--as-frame",
        "--symbols",
        s(&symbols()),
        "-o",
        s(&tmp.path().join("x.bin")),
    ]));
    assert_eq!(c, 3, "{err}");
    let (c, _, _) = run(cli().args([
        "generate",
        "faceplate",
        "--type",
        "FB_Pump",
        "--symbols",
        s(&symbols()),
        "-o",
        s(&tmp.path().join("x.bin")),
    ]));
    assert_eq!(c, 3);
    // neither --copy nor -o
    let (c, _, _) = run(cli().args([
        "generate",
        "faceplate",
        "--instance",
        "PLC_PRG.fbPump",
        "--symbols",
        s(&symbols()),
    ]));
    assert_eq!(c, 2);
}

#[test]
fn generate_button_navbar_grid() {
    let tmp = tempfile::tempdir().unwrap();
    for (action, needle) in [
        ("toggle:GVL_Clip.xToggle", "GVL_Clip.xToggle"),
        ("tap:PLC_PRG.xRun", "PLC_PRG.xRun"),
        ("write:GVL_Clip.rValue", "GVL_Clip.rValue"),
        ("visu:Settings", ""),
        ("none", ""),
    ] {
        let out = tmp.path().join("b.bin");
        let v = json(
            &[
                "generate",
                "button",
                "--preset",
                "danger",
                "--text",
                "Stop",
                "--action",
                action,
                "--at",
                "100,50",
                "--size",
                "140x44",
                "-o",
                s(&out),
            ],
            0,
        );
        assert!(v["parts"].as_u64().unwrap() >= 2, "{action}");
        let i = json(&["inspect", s(&out)], 0);
        let g = &i["pages"][0]["elements"][0];
        assert_eq!(g["type"], "VisuFbGroup");
        assert_eq!(g["frame"]["x"], 100);
        assert_eq!(g["frame"]["w"], 140);
        assert!(i.to_string().contains(needle), "{action}");
        json(
            &["lint", s(&out), "--symbols", s(&symbols()), "--no-measure"],
            0,
        );
    }
    let (c, _, err) = run(cli().args([
        "generate", "button", "--text", "x", "--action", "jump:x", "-o", "x.bin",
    ]));
    assert_eq!(c, 3, "{err}");

    // navigation bar from a page list and from a file
    let nav = tmp.path().join("nav.bin");
    let v = json(
        &[
            "generate",
            "nav-bar",
            "--pages",
            "Main,Settings,Alarms",
            "--current",
            "Settings",
            "--vertical",
            "-o",
            s(&nav),
        ],
        0,
    );
    assert_eq!(
        v["buttons"],
        serde_json::json!(["Main", "Settings", "Alarms"])
    );
    let i = json(&["inspect", s(&nav)], 0);
    assert_eq!(i["pages"][0]["elements"].as_array().unwrap().len(), 3);
    let nav2 = tmp.path().join("nav.xml");
    json(
        &[
            "generate",
            "nav-bar",
            "--from",
            s(&visu_main()),
            "-o",
            s(&nav2),
        ],
        0,
    );
    let i = json(&["inspect", s(&nav2)], 0);
    assert_eq!(i["pages"][0]["name"], "VisuMain");
    assert!(i["pages"][0]["element_count"].as_u64().unwrap() > 13);

    // array grid
    let grid = tmp.path().join("grid.export");
    let v = json(
        &[
            "generate",
            "array-grid",
            "--array",
            "GVL_Clip.aMotors",
            "--first",
            "1",
            "--last",
            "4",
            "--column",
            "Run=xRun;%d;50",
            "--column",
            "Speed=rSpeed;%.0f;80;numpad",
            "-o",
            s(&grid),
        ],
        0,
    );
    assert_eq!(v["rows"], 4);
    let text = json(&["inspect", s(&grid)], 0).to_string();
    assert!(text.contains("GVL_Clip.aMotors[4].rSpeed"));
    json(
        &["lint", s(&grid), "--symbols", s(&symbols()), "--no-measure"],
        0,
    );
    let (c, _, _) = run(cli().args([
        "generate",
        "array-grid",
        "--array",
        "A",
        "--first",
        "1",
        "--last",
        "2",
        "--column",
        "bad",
        "-o",
        "x.bin",
    ]));
    assert_eq!(c, 3);
}

#[test]
fn replace_hits_and_writes() {
    let tmp = tempfile::tempdir().unwrap();
    // symbol mode: renames the GVL prefix in every binding
    let v = json(
        &[
            "replace",
            s(&visu_main()),
            "--find",
            "GVL_Clip",
            "--with",
            "GVL_New",
            "--mode",
            "symbol",
            "--dry-run",
        ],
        0,
    );
    let hits = v["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 4);
    assert!(
        hits.iter()
            .all(|h| h["after"].as_str().unwrap().starts_with("GVL_New."))
    );
    let out = tmp.path().join("r.xml");
    json(
        &[
            "replace",
            s(&visu_main()),
            "--find",
            "GVL_Clip",
            "--with",
            "GVL_New",
            "--mode",
            "symbol",
            "-o",
            s(&out),
        ],
        0,
    );
    let i = json(&["inspect", s(&out)], 0).to_string();
    assert!(i.contains("GVL_New.rValue") && !i.contains("GVL_Clip."));
    // the dry run wrote nothing; text mode on texts; regex
    let v = json(
        &[
            "replace",
            s(&visu_main()),
            "--find",
            "hallo",
            "--with",
            "Hello",
            "--in",
            "texts",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(v["hits"][0]["after"], "Hello Label");
    let v = json(
        &[
            "replace",
            s(&visu_main()),
            "--find",
            r"GVL_(\w+)\.x(\w+)",
            "--with",
            "GVL_$1.b$2",
            "--mode",
            "regex",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(v["hits"][0]["after"], "GVL_Clip.bToggle");
    // no hits is fine
    let v = json(
        &[
            "replace",
            s(&visu_main()),
            "--find",
            "zzz",
            "--with",
            "y",
            "--dry-run",
        ],
        0,
    );
    assert_eq!(v["hits"].as_array().unwrap().len(), 0);
    // one of --dry-run / -o / --in-place is required
    let (c, _, _) = run(cli().args(["replace", s(&visu_main()), "--find", "a", "--with", "b"]));
    assert_eq!(c, 2);
}

#[test]
fn arrange_ops() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("a.xml");
    let v = json(
        &[
            "arrange",
            s(&visu_main()),
            "-e",
            "type:Rectangle",
            "-o",
            s(&out),
            "align",
            "top",
        ],
        0,
    );
    assert!(!v["changes"].as_array().unwrap().is_empty());
    let i = json(&["inspect", s(&out), "-e", "type:Rectangle"], 0);
    let ys: Vec<i64> = i["pages"][0]["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["frame"]["y"].as_i64().unwrap())
        .collect();
    assert!(ys.windows(2).all(|w| w[0] == w[1]), "{ys:?}");
    // aligning again changes nothing
    let v = json(
        &[
            "arrange",
            s(&out),
            "-e",
            "type:Rectangle",
            "--dry-run",
            "align",
            "top",
        ],
        0,
    );
    assert!(v["nothing_to_do"].is_string(), "{v}");
    // pack grid, spacing, same size, centre, distribute
    let main = visu_main();
    for op in [
        vec!["pack-grid", "--rows", "2", "--cols", "3", "--gap-x", "10"],
        vec!["spacing", "horizontal", "12"],
        vec!["same-size", "both", "--ref", "smallest"],
        vec!["center", "both"],
        vec!["distribute", "vertical"],
    ] {
        let mut args = vec![
            "arrange",
            s(&main),
            "-e",
            "type:VisuFbElemSimple",
            "--dry-run",
        ];
        args.extend(op.iter().copied());
        json(&args, 0);
    }
    // key element alignment
    let v = json(
        &[
            "arrange",
            s(&visu_main()),
            "-e",
            "type:Rectangle",
            "--dry-run",
            "align",
            "left",
            "--to",
            "GenElemInst_3",
        ],
        0,
    );
    assert!(
        v["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["after"]["x"] == 140),
        "{v}"
    );
    // a payload stays a payload
    let bin = tmp.path().join("g.bin");
    json(
        &[
            "arrange",
            s(&payload("d_multi3")),
            "-e",
            "*",
            "-o",
            s(&bin),
            "align",
            "left",
        ],
        0,
    );
    let i = json(&["inspect", s(&bin)], 0);
    let xs: Vec<i64> = i["pages"][0]["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["frame"]["x"].as_i64().unwrap())
        .collect();
    assert!(xs.windows(2).all(|w| w[0] == w[1]), "{xs:?}");
}

#[test]
fn frame_faceplate_frames_and_parameter_fix() {
    let tmp = tempfile::tempdir().unwrap();
    let fp = tmp.path().join("fp.export");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--type",
            "ST_Motor",
            "--as-frame",
            "--frame-instances",
            "GVL_Clip.aMotors[1],GVL_Clip.aMotors[2]",
            "--frame-columns",
            "2",
            "--symbols",
            s(&symbols()),
            "-o",
            s(&fp),
        ],
        0,
    );
    assert_eq!(v["frames"], 2);
    assert_eq!(v["frame_visu"], "FP_ST_Motor");
    // the export holds the frame visualization and the page with the Frames
    let i = json(&["inspect", s(&fp)], 0);
    assert_eq!(i["pages"][0]["name"], "FP_ST_Motor");
    assert_eq!(i["pages"][1]["name"], "VisuSYS_Page");
    let frames = i["pages"][1]["elements"].as_array().unwrap();
    assert_eq!(frames.len(), 2);
    assert!(frames.iter().all(|f| f["type"] == "VisuFbFrame"));
    // the faceplate's own interface parameter is not reported, with or
    // without project symbols
    for with_symbols in [false, true] {
        let mut args = vec!["lint", s(&fp), "--no-measure"];
        let sym = symbols();
        if with_symbols {
            args.extend(["--symbols", s(&sym)]);
        }
        let v = json(&args, 0);
        assert!(
            !rules_of(&v).iter().any(|r| r.starts_with("binding-")),
            "{v}"
        );
    }
    // more Frames for an existing frame visualization
    let more = tmp.path().join("more.bin");
    let v = json(
        &[
            "generate",
            "frames",
            "--from",
            s(&fp),
            "--visu",
            "FP_ST_Motor",
            "--instances",
            "GVL_Clip.aMotors[3],GVL_Clip.aMotors[4]",
            "--columns",
            "1",
            "-o",
            s(&more),
        ],
        0,
    );
    assert_eq!(v["elements"], 2);
    let i = json(&["inspect", s(&more)], 0);
    let e = i["pages"][0]["elements"].as_array().unwrap();
    assert_eq!(e.len(), 2);
    assert!(e[1]["frame"]["y"].as_i64() > e[0]["frame"]["y"].as_i64());
    let (c, _, err) = run(cli().args([
        "generate",
        "frames",
        "--from",
        s(&fp),
        "--visu",
        "NoSuchVisu",
        "--instances",
        "x",
        "-o",
        s(&more),
    ]));
    assert_eq!(c, 3, "{err}");
    // the interface of the frame visualization gains a parameter: the
    // Frames no longer match, and `lint --fix` updates them
    let text = std::fs::read_to_string(&fp).unwrap();
    let old = ">VAR_IN_OUT\n\tinst : ST_Motor;\nEND_VAR\n<";
    assert_eq!(text.matches(old).count(), 1);
    let new = ">VAR_INPUT\n\txExtra : BOOL;\nEND_VAR\nVAR_IN_OUT\n\tinst : ST_Motor;\nEND_VAR\n<";
    let changed = tmp.path().join("changed.export");
    std::fs::write(&changed, text.replacen(old, new, 1)).unwrap();
    let v = json(&["lint", s(&changed), "--no-measure"], 4);
    let mismatches: Vec<&Value> = v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["rule"] == "frame-parameter-mismatch")
        .collect();
    assert_eq!(mismatches.len(), 2, "{v}");
    assert_eq!(mismatches[0]["fix"], "Update frame parameters");
    let fixed = tmp.path().join("fixed.export");
    let v = json(
        &[
            "lint",
            s(&changed),
            "--no-measure",
            "--fix",
            "-o",
            s(&fixed),
        ],
        0,
    );
    assert_eq!(v["fixed"].as_array().unwrap().len(), 2);
    assert!(!rules_of(&v).contains(&"frame-parameter-mismatch".to_string()));
    json(&["lint", s(&fixed), "--no-measure"], 0);
}

#[test]
fn faceplate_as_frame_with_instance_stamps_its_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let fp = tmp.path().join("fp.export");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--as-frame",
            "--symbols",
            s(&symbols()),
            "-o",
            s(&fp),
        ],
        0,
    );
    // named after the resolved type, with one Frame for the instance
    assert_eq!(v["frame_visu"], "FP_FB_Pump");
    assert_eq!(v["frames"], 1);
    let i = json(&["inspect", s(&fp)], 0);
    assert_eq!(i["pages"][0]["name"], "FP_FB_Pump");
    let frame = &i["pages"][1]["elements"][0];
    assert_eq!(frame["type"], "VisuFbFrame");
    assert_eq!(frame["references"][0]["visu"], "FP_FB_Pump");
    assert_eq!(frame["references"][0]["parameters"][0]["name"], "inst");
    assert_eq!(
        frame["references"][0]["parameters"][0]["value"],
        "PLC_PRG.fbPump"
    );
    // payload output carries the Frame (what --copy puts on the clipboard)
    let bin = tmp.path().join("fp.bin");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--as-frame",
            "--symbols",
            s(&symbols()),
            "-o",
            s(&bin),
        ],
        0,
    );
    assert_eq!(v["elements"], 1);
    let i = json(&["inspect", s(&bin)], 0);
    assert_eq!(i["pages"][0]["elements"][0]["type"], "VisuFbFrame");
}

#[test]
fn generate_frames_from_an_interface() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("frames.export");
    let v = json(
        &[
            "generate",
            "frames",
            "--visu",
            "FP_ST_Motor",
            "--interface",
            "inst : ST_Motor;",
            "--size",
            "300x200",
            "--instances",
            "GVL_Clip.aMotors[1],GVL_Clip.aMotors[2]",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["elements"], 2);
    // only the page with the Frames is written, not the stand-in visu
    let i = json(&["inspect", s(&out)], 0);
    assert_eq!(i["pages"].as_array().unwrap().len(), 1);
    let els = i["pages"][0]["elements"].as_array().unwrap();
    for (k, e) in els.iter().enumerate() {
        let p = &e["references"][0]["parameters"][0];
        assert_eq!(e["references"][0]["visu"], "FP_ST_Motor");
        assert_eq!(p["scope"], "VarInOut", "{e}");
        assert_eq!(p["value"], format!("GVL_Clip.aMotors[{}]", k + 1));
        assert_eq!(e["frame"]["w"], 300);
    }
    // --interface needs --size; --from and --interface exclude each other
    let (code, _, _) = run(cli().args([
        "generate",
        "frames",
        "--visu",
        "FP_ST_Motor",
        "--interface",
        "inst : ST_Motor;",
        "--instances",
        "a",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 2);
    let (code, _, _) = run(cli().args([
        "generate",
        "frames",
        "--visu",
        "FP_ST_Motor",
        "--instances",
        "a",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 2);
}

#[test]
fn new_with_input_configuration() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("b.export");
    let v = json(
        &[
            "new",
            "Button",
            "--input",
            "toggle:GVL_Clip.xToggle",
            "--input",
            "write:GVL_Clip.rValue",
            "--input",
            "st:GVL_Clip.iCount := GVL_Clip.iCount + 1;",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["input"].as_array().unwrap().len(), 3);
    let i = json(&["inspect", s(&out)], 0);
    let b = i["pages"][0]["elements"][0]["bindings"].as_array().unwrap();
    let has = |prop: &str, expr: &str| {
        b.iter()
            .any(|x| x["property"] == prop && x["expression"] == expr)
    };
    assert!(
        has("Input configuration > Toggle", "GVL_Clip.xToggle"),
        "{b:?}"
    );
    assert!(
        has(
            "Input configuration > OnMouseClick > action 1",
            "GVL_Clip.rValue"
        ),
        "{b:?}"
    );
    assert!(
        has(
            "Input configuration > OnMouseClick > action 2",
            "GVL_Clip.iCount := GVL_Clip.iCount + 1;"
        ),
        "{b:?}"
    );
    // the symbols check sees the input variables
    let v = json(
        &["symbols", "check", s(&out), "--symbols", s(&symbols())],
        0,
    );
    assert!(v.is_object() || v.is_array());
    // an unknown action kind is bad input
    let (code, _, err) = run(cli().args(["new", "Button", "--input", "push:x", "-o", s(&out)]));
    assert_eq!(code, 3, "{err}");
}

// ------------------------------------------------- every generate flag counts

/// `base` with `flag value` set: replaces the value when `flag` is in
/// `base`, else appends (`value` "" = a switch).
fn with(base: &[String], flag: &str, value: &str) -> Vec<String> {
    let mut v = base.to_vec();
    match v.iter().position(|a| a == flag) {
        Some(i) if !value.is_empty() => v[i + 1] = value.to_string(),
        Some(_) => {}
        None => {
            v.push(flag.to_string());
            if !value.is_empty() {
                v.push(value.to_string());
            }
        }
    }
    v
}

/// Runs `generate …` into a fresh `.export` (seed 7 unless given) and
/// returns its bytes.
fn generated(args: &[String]) -> Vec<u8> {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("g.export");
    let mut a: Vec<String> = vec!["generate".into()];
    a.extend(args.iter().cloned());
    if !a.iter().any(|x| x == "--seed") {
        a.extend(["--seed".into(), "7".into()]);
    }
    a.extend(["-o".into(), s(&out).to_string()]);
    let (code, o, e) = run(cli().args(&a));
    assert_eq!(code, 0, "{a:?}\n{o}\n{e}");
    std::fs::read(&out).unwrap()
}

/// Each `(flag, value)` must change the output of `base`.
fn each_flag_matters(base: &[&str], flags: &[(&str, &str)]) {
    let base: Vec<String> = base.iter().map(|x| x.to_string()).collect();
    let b = generated(&base);
    assert_eq!(b, generated(&base), "{base:?} is not reproducible");
    for (f, v) in flags {
        let args = with(&base, f, v);
        assert_ne!(b, generated(&args), "{f} {v} has no effect on {base:?}");
    }
}

#[test]
fn generate_faceplate_every_flag_counts() {
    let sym = symbols();
    let sym = s(&sym);
    each_flag_matters(
        &[
            "faceplate",
            "--instance",
            "PLC_PRG.fbPump",
            "--symbols",
            sym,
        ],
        &[
            ("--instance", "GVL_Clip.aMotors[1]"),
            ("--members", "xEnable,rActual"),
            ("--columns", "2"),
            ("--title", "Pump"),
            ("--look", "clean"),
            ("--as-frame", ""),
            ("--at", "50,60"),
            ("--seed", "8"),
            ("--page-name", "Pumps"),
        ],
    );
    // frame mode
    each_flag_matters(
        &[
            "faceplate",
            "--type",
            "ST_Motor",
            "--as-frame",
            "--frame-instances",
            "GVL_Clip.aMotors[1],GVL_Clip.aMotors[2]",
            "--symbols",
            sym,
        ],
        &[
            ("--type", "FB_Pump"),
            ("--visu-name", "FP_Motor"),
            ("--parameter", "m"),
            ("--frame-instances", "GVL_Clip.aMotors[3]"),
            ("--frame-columns", "1"),
            ("--instance", "GVL_Clip.aMotors[4]"),
            ("--page-name", "Motors"),
        ],
    );
    // --instance plus --frame-instances: the union, --instance first,
    // duplicates dropped
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("u.export");
    let v = json(
        &[
            "generate",
            "faceplate",
            "--instance",
            "GVL_Clip.aMotors[1]",
            "--as-frame",
            "--frame-instances",
            "GVL_Clip.aMotors[2],gvl_clip.aMotors[1],GVL_Clip.aMotors[3]",
            "--symbols",
            sym,
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["frames"], 3);
    let i = json(&["inspect", s(&out)], 0);
    let vals: Vec<&str> = i["pages"][1]["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            e["references"][0]["parameters"][0]["value"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(
        vals,
        [
            "GVL_Clip.aMotors[1]",
            "GVL_Clip.aMotors[2]",
            "GVL_Clip.aMotors[3]"
        ]
    );
    // flags that would be ignored are refused
    let (code, _, err) = run(cli().args([
        "generate",
        "faceplate",
        "--type",
        "ST_Motor",
        "--as-frame",
        "--page-name",
        "X",
        "--symbols",
        sym,
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("--visu-name"), "{err}");
    let (code, _, err) = run(cli().args([
        "generate",
        "faceplate",
        "--instance",
        "PLC_PRG.fbPump",
        "--frame-columns",
        "2",
        "--symbols",
        sym,
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = run(cli().args([
        "generate",
        "faceplate",
        "--instance",
        "PLC_PRG.fbPump",
        "--as-frame",
        "--page-name",
        "FP_FB_Pump",
        "--symbols",
        sym,
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("--page-name"), "{err}");
}

#[test]
fn generate_button_every_flag_counts() {
    each_flag_matters(
        &["button", "--text", "Go"],
        &[
            ("--preset", "danger"),
            ("--text", "Stop"),
            ("--action", "toggle:GVL_Clip.xToggle"),
            ("--size", "80x30"),
            ("--disabled", "GVL_Clip.xToggle"),
            ("--pressed", "GVL_Clip.xToggle"),
            ("--icon", "Pool.Img"),
            ("--font-size", "22"),
            ("--at", "50,60"),
            ("--seed", "8"),
            ("--page-name", "Buttons"),
        ],
    );
}

#[test]
fn generate_nav_bar_every_flag_counts() {
    each_flag_matters(
        &["nav-bar", "--pages", "Overview,Pumps,Alarms"],
        &[
            ("--pages", "Overview,Pumps"),
            ("--current", "Pumps"),
            ("--vertical", ""),
            ("--size", "90x30"),
            ("--gap", "2"),
            ("--at", "50,60"),
            ("--seed", "8"),
            ("--page-name", "NavPage"),
        ],
    );
    // the bar is written on --page-name; the alias navigation-bar works
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("nav.export");
    let v = json(
        &[
            "generate",
            "navigation-bar",
            "--pages",
            "Overview,Pumps",
            "--page-name",
            "NavPage",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["page"], "NavPage");
    assert_eq!(v["current"], "Overview");
    let i = json(&["inspect", s(&out)], 0);
    assert_eq!(i["pages"].as_array().unwrap().len(), 1);
    assert_eq!(i["pages"][0]["name"], "NavPage");
    assert_eq!(i["pages"][0]["elements"].as_array().unwrap().len(), 2);
    // --page-name among the pages is highlighted; an unknown --current is refused
    let v = json(
        &[
            "generate",
            "nav-bar",
            "--pages",
            "A,B",
            "--page-name",
            "b",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["current"], "B");
    let (code, _, err) = run(cli().args([
        "generate",
        "nav-bar",
        "--pages",
        "A,B",
        "--current",
        "C",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 3, "{err}");
    // --from: the bar goes on --page-name of the file
    let from = tmp.path().join("from.export");
    json(
        &[
            "generate",
            "nav-bar",
            "--pages",
            "A",
            "--page-name",
            "A",
            "-o",
            s(&from),
        ],
        0,
    );
    let two = tmp.path().join("two.export");
    json(&["convert", s(&from), "-o", s(&two)], 0);
    let v = json(
        &[
            "generate",
            "nav-bar",
            "--from",
            s(&two),
            "--page-name",
            "A",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["page"], "A");
    let (code, _, err) = run(cli().args([
        "generate",
        "nav-bar",
        "--from",
        s(&two),
        "--page-name",
        "Missing",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 3, "{err}");
}

#[test]
fn generate_array_grid_every_flag_counts() {
    each_flag_matters(
        &[
            "array-grid",
            "--array",
            "GVL_Clip.aMotors",
            "--first",
            "1",
            "--last",
            "2",
            "--column",
            "Speed=rSpeed",
        ],
        &[
            ("--array", "GVL_Clip.aOther"),
            ("--first", "0"),
            ("--last", "3"),
            ("--column", "Speed=rSpeed;%.0f;80;numpad"),
            ("--no-header", ""),
            ("--index-width", "0"),
            ("--row-height", "40"),
            ("--gap", "9"),
            ("--at", "50,60"),
            ("--seed", "8"),
            ("--page-name", "Grid"),
        ],
    );
}

#[test]
fn generate_frames_every_flag_counts() {
    each_flag_matters(
        &[
            "frames",
            "--visu",
            "FP_ST_Motor",
            "--interface",
            "inst : ST_Motor;",
            "--size",
            "300x200",
            "--instances",
            "GVL_Clip.aMotors[1],GVL_Clip.aMotors[2]",
        ],
        &[
            ("--visu", "FP_Motor"),
            ("--interface", "m : ST_Motor;"),
            ("--size", "200x100"),
            ("--instances", "GVL_Clip.aMotors[3]"),
            ("--columns", "1"),
            ("--gap", "30"),
            ("--at", "50,60"),
            ("--seed", "8"),
            ("--page-name", "Frames"),
        ],
    );
    // --page and --page-name exclude each other
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("f.export");
    let (code, _, err) = run(cli().args([
        "generate",
        "frames",
        "--from",
        s(&out),
        "--page",
        "P",
        "--page-name",
        "Q",
        "--visu",
        "V",
        "--instances",
        "a",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 2, "{err}");
}

#[test]
fn nav_bar_warns_about_parameterized_targets_and_lint_agrees() {
    let tmp = tempfile::tempdir().unwrap();
    let fp = tmp.path().join("fp.export");
    json(
        &[
            "generate",
            "faceplate",
            "--type",
            "ST_Motor",
            "--as-frame",
            "--frame-instances",
            "GVL_Clip.aMotors[1]",
            "--symbols",
            s(&symbols()),
            "-o",
            s(&fp),
        ],
        0,
    );
    // --from: the pages' interfaces are known
    let nav = tmp.path().join("nav.export");
    let (code, out, err) = run(cli().args([
        "--json",
        "generate",
        "nav-bar",
        "--from",
        s(&fp),
        "--page-name",
        "VisuSYS_Page",
        "-o",
        s(&nav),
    ]));
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("\"FP_ST_Motor\" has interface parameters (inst)"),
        "{err}"
    );
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["parameterized"], serde_json::json!(["FP_ST_Motor"]));
    // the lint rule reports the same button
    let v = json(&["lint", s(&nav), "--no-measure"], 4);
    assert!(
        rules_of(&v).contains(&"action-target-has-parameters".to_string()),
        "{v}"
    );
    // --pages: known through the project symbols
    let sym = tmp.path().join("symbols.json");
    let mut j: Value = serde_json::from_str(&std::fs::read_to_string(symbols()).unwrap()).unwrap();
    j["applications"][0]["visus"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "guid": "v3", "name": "FP_Motor",
            "interface": "VAR_IN_OUT\n  inst : ST_Motor;\nEND_VAR"
        }));
    std::fs::write(&sym, j.to_string()).unwrap();
    let (code, _, err) = run(cli().args([
        "generate",
        "nav-bar",
        "--pages",
        "VisuMain,FP_Motor",
        "--symbols",
        s(&sym),
        "-o",
        s(&nav),
    ]));
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("\"FP_Motor\" has interface parameters (inst)"),
        "{err}"
    );
    let (code, _, err) = run(cli().args([
        "generate",
        "nav-bar",
        "--pages",
        "VisuMain,Settings",
        "--symbols",
        s(&sym),
        "-o",
        s(&nav),
    ]));
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("interface parameters"), "{err}");
}

#[test]
fn seed_is_hidden_and_warns() {
    let (_, out, _) = run(cli().args(["generate", "button", "--help"]));
    assert!(!out.contains("--seed"), "{out}");
    let tmp = tempfile::tempdir().unwrap();
    let o = tmp.path().join("b.bin");
    let (code, _, err) = run(cli().args([
        "generate",
        "button",
        "--text",
        "A",
        "--seed",
        "3",
        "-o",
        s(&o),
    ]));
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("deterministic identities: for tests only, do not import into a real project"),
        "{err}"
    );
    let (_, _, err) = run(cli().args(["generate", "button", "--text", "A", "-o", s(&o)]));
    assert!(!err.contains("deterministic"), "{err}");
}
