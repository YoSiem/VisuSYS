//! File commands: inspect, convert, new, props, schema, templates, symbols,
//! selftest, render, lint, errors and exit codes.

mod common;

use common::*;
use predicates::prelude::*;

#[test]
fn version_and_help() {
    cli()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
    cli()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Exit codes"));
    // usage error
    cli().arg("frobnicate").assert().code(2);
}

#[test]
fn info_json() {
    let v = json(&["info"], 0);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["schema"]["source"], "builtin");
    assert!(v["codesys"]["installations"].is_array());
    assert!(v["templates"].as_u64().unwrap() >= 59);
}

#[test]
fn inspect_every_input_kind() {
    // native project-view XML with a group
    let v = json(&["inspect", s(&visu_main())], 0);
    assert_eq!(v["kind"], "native");
    let p = &v["pages"][0];
    assert_eq!(p["name"], "VisuMain");
    assert_eq!(p["element_count"], 13);
    let group = p["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "VisuFbGroup")
        .unwrap();
    assert_eq!(group["children"].as_array().unwrap().len(), 2);
    // .export
    let v = json(&["inspect", s(&visu_export())], 0);
    assert_eq!(v["pages"][0]["name"], "VisuTest");
    assert_eq!(
        v["pages"][0]["elements"][0]["bindings"][0]["expression"],
        "PLC_PRG.xToggle"
    );
    // every clipboard payload of the archive fixtures
    for e in std::fs::read_dir(archive_fixtures().join("clipboard")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "bin") {
            let v = json(&["inspect", s(&p)], 0);
            assert_eq!(v["kind"], "payload", "{}", p.display());
            assert!(v["pages"][0]["element_count"].as_u64().unwrap() >= 1);
        }
    }
    // nested group of the model fixtures
    let v = json(
        &["inspect", s(&model_fixtures().join("nested_group.bin"))],
        0,
    );
    assert!(v["pages"][0]["element_count"].as_u64().unwrap() >= 3);
}

#[test]
fn inspect_props_raw_and_selectors() {
    let v = json(
        &["inspect", s(&visu_main()), "--props", "-e", "GenElemInst_3"],
        0,
    );
    let e = &v["pages"][0]["elements"][0];
    assert_eq!(e["identifier"], "GenElemInst_3");
    let props = e["props"].as_array().unwrap();
    let fill = props
        .iter()
        .find(|r| r["label"] == "Colors > Normal state > Fill color")
        .expect("fill colour row");
    assert_eq!(fill["id"], 2812299069u32);
    assert_eq!(fill["path"], "m_StaticColors.NormalColors.dwFillColor");
    // selectors
    for (sel, n) in [
        ("type:Rectangle", 3),
        ("type:VisuFbElemSimple", 5),
        ("path:7.1", 1),
        ("text:hallo", 1),
        ("id:5", 1),
        ("*", 13),
    ] {
        let v = json(&["inspect", s(&visu_main()), "-e", sel], 0);
        assert_eq!(
            v["pages"][0]["elements"].as_array().unwrap().len(),
            n,
            "selector {sel}"
        );
    }
    // raw tree dump
    let (c, out, _) = run(cli().args(["inspect", s(&payload("a_rect")), "--raw"]));
    assert_eq!(c, 0);
    assert!(out.contains("VisualElementTypeName"), "{out}");
    // selector without match: exit 3 with a hint
    let (c, _, err) = run(cli().args(["inspect", s(&visu_main()), "-e", "nope"]));
    assert_eq!(c, 3);
    assert!(err.contains("hint:"), "{err}");
}

#[test]
fn inspect_human_tree() {
    let (c, out, _) = run(cli().args(["inspect", s(&payload("e_group"))]));
    assert_eq!(c, 0);
    assert!(
        out.contains("[0] GenElemInst_14  Group  VisuFbGroup"),
        "{out}"
    );
    assert!(out.contains("[0.0] GenElemInst_8  Label"), "{out}");
    assert!(out.contains("text \"Hallo Label\""), "{out}");
}

#[test]
fn unreadable_inputs_exit_3() {
    let tmp = tempfile::tempdir().unwrap();
    let junk = tmp.path().join("junk.bin");
    std::fs::write(&junk, b"\x01\x02\x03 not a payload").unwrap();
    let (c, _, err) = run(cli().args(["inspect", s(&junk)]));
    assert_eq!(c, 3, "{err}");
    assert!(err.contains("unrecognised file format"), "{err}");
    let (c, _, err) = run(cli().args(["inspect", s(&tmp.path().join("missing.export"))]));
    assert_eq!(c, 3, "{err}");
    // a truncated payload names the problem and suggests what to do
    let mut b = std::fs::read(payload("a_rect")).unwrap();
    b.truncate(b.len() / 2);
    let cut = tmp.path().join("cut.bin");
    std::fs::write(&cut, b).unwrap();
    let (c, _, err) = run(cli().args(["inspect", s(&cut)]));
    assert_eq!(c, 3, "{err}");
    assert!(
        err.contains("not a valid CODESYS clipboard payload"),
        "{err}"
    );
    // --json prints the error object
    let v = json(&["inspect", s(&junk)], 3);
    assert_eq!(v["error"]["exit_code"], 3);
}

#[test]
fn convert_roundtrips() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    // native -> native. The hand-written fixture `visu_page.export` has a
    // static text without its `_pstTextId` member, which CODESYS never
    // writes (and drops on paste); the model heals exactly that member on the
    // first write, after which the round trip is byte-identical.
    let healed = t.join("healed.export");
    json(&["convert", s(&visu_export()), "-o", s(&healed)], 0);
    let out = t.join("a.export");
    let v = json(
        &["convert", s(&healed), "-o", s(&out), "--check-roundtrip"],
        0,
    );
    assert_eq!(v["roundtrip"]["level"], "byte-identical");
    assert_eq!(
        std::fs::read(&out).unwrap(),
        std::fs::read(&healed).unwrap()
    );
    // native -> .visusys -> native: byte-identical
    let proj = t.join("main.visusys");
    let v = json(
        &[
            "convert",
            s(&visu_main()),
            "-o",
            s(&proj),
            "--check-roundtrip",
        ],
        0,
    );
    assert_eq!(v["roundtrip"]["level"], "byte-identical");
    let back = t.join("main.xml");
    json(&["convert", s(&proj), "-o", s(&back)], 0);
    assert_eq!(
        std::fs::read(&back).unwrap(),
        std::fs::read(visu_main()).unwrap()
    );
    // payload -> payload with identities kept: byte-identical
    for name in [
        "a_rect",
        "b_rect_text_vars",
        "d_multi3",
        "e_group",
        "f_sp21_group_copied_in_SP21",
    ] {
        let out = t.join(format!("{name}.bin"));
        let v = json(
            &[
                "convert",
                s(&payload(name)),
                "-o",
                s(&out),
                "--keep-identity",
                "--check-roundtrip",
            ],
            0,
        );
        assert_eq!(v["roundtrip"]["level"], "byte-identical", "{name}");
        assert_eq!(
            std::fs::read(&out).unwrap(),
            std::fs::read(payload(name)).unwrap(),
            "{name}"
        );
    }
    // payload -> .export / .visusys: equivalent (CODESYS-style fresh identities)
    for ext in ["export", "visusys"] {
        let out = t.join(format!("g.{ext}"));
        let v = json(
            &[
                "convert",
                s(&payload("e_group")),
                "-o",
                s(&out),
                "--check-roundtrip",
            ],
            0,
        );
        assert_eq!(v["roundtrip"]["ok"], true);
        let i = json(&["inspect", s(&out)], 0);
        assert_eq!(i["pages"][0]["element_count"], 3);
    }
    // native page -> payload
    let out = t.join("main.bin");
    let v = json(
        &[
            "convert",
            s(&visu_main()),
            "-o",
            s(&out),
            "--check-roundtrip",
        ],
        0,
    );
    assert_eq!(v["roundtrip"]["ok"], true);
    // --as-new export is a different file that still holds the page
    let out = t.join("new.export");
    json(
        &[
            "convert",
            s(&visu_main()),
            "-o",
            s(&out),
            "--as-new",
            "--seed",
            "1",
        ],
        0,
    );
    let i = json(&["inspect", s(&out)], 0);
    assert_eq!(i["pages"][0]["element_count"], 13);
    // the same file as input and output is refused
    let (c, _, _) = run(cli().args(["convert", s(&out), "-o", s(&out)]));
    assert_eq!(c, 3);
    // unknown output extension
    let (c, _, err) = run(cli().args(["convert", s(&visu_main()), "-o", s(&t.join("x.txt"))]));
    assert_eq!(c, 3, "{err}");
}

#[test]
fn convert_is_reproducible_with_seed() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a.export");
    let b = tmp.path().join("b.export");
    for p in [&a, &b] {
        json(
            &[
                "convert",
                s(&payload("d_multi3")),
                "-o",
                s(p),
                "--seed",
                "9",
            ],
            0,
        );
    }
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
}

#[test]
fn corpus_roundtrip() {
    let Ok(var) = std::env::var("VISUSYS_CORPUS") else {
        eprintln!("VISUSYS_CORPUS not set: corpus test skipped");
        return;
    };
    let mut files = Vec::new();
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml") || e.eq_ignore_ascii_case("export"))
                && std::fs::read(&p)
                    .map(|b| b.windows(8).any(|w| w == b"f18bec89"))
                    .unwrap_or(false)
            {
                out.push(p);
            }
        }
    }
    for d in var.split(';').filter(|s| !s.is_empty()) {
        walk(std::path::Path::new(d), &mut files);
    }
    files.truncate(12);
    if files.is_empty() {
        eprintln!("no visualization files below VISUSYS_CORPUS: skipped");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for (i, f) in files.iter().enumerate() {
        let out = tmp.path().join(format!("{i}.visusys"));
        let v = json(&["convert", s(f), "-o", s(&out), "--check-roundtrip"], 0);
        assert_eq!(v["roundtrip"]["level"], "byte-identical", "{}", f.display());
        json(&["inspect", s(f)], 0);
    }
    eprintln!("corpus: {} files round-tripped", files.len());
}

#[test]
fn new_then_inspect_and_props() {
    let tmp = tempfile::tempdir().unwrap();
    for ext in ["bin", "export", "visusys"] {
        let out = tmp.path().join(format!("r.{ext}"));
        let v = json(
            &[
                "new",
                "Rectangle",
                "--at",
                "100,40",
                "--size",
                "200x80",
                "--name",
                "rectHello",
                "--set",
                "Colors/Normal state/Fill color=#FF0000",
                "--set",
                "Texts/Text=Hello",
                "--set",
                "m_StaticElementLook.iLineWidth=3",
                "-o",
                s(&out),
                "--seed",
                "5",
            ],
            0,
        );
        assert_eq!(v["identifier"], "rectHello");
        let i = json(&["inspect", s(&out), "-e", "rectHello"], 0);
        let e = &i["pages"][0]["elements"][0];
        assert_eq!(
            e["frame"],
            serde_json::json!({ "x": 100, "y": 40, "w": 200, "h": 80 })
        );
        assert_eq!(e["text"], "Hello");
        assert_eq!(e["template"], "Basis/Rechteck");
        let g = json(
            &[
                "props",
                "get",
                s(&out),
                "-e",
                "rectHello",
                "Colors/Normal state/Fill color",
            ],
            0,
        );
        assert_eq!(g[0]["value"], "#FFFF0000", "{ext}");
        let g = json(
            &[
                "props",
                "get",
                s(&out),
                "-e",
                "rectHello",
                "Element look/Line width",
            ],
            0,
        );
        assert_eq!(g[0]["value"], 3, "{ext}");
    }
    // German name, template key and English name all work
    for entry in [
        "Schaltflaeche",
        "Allgemeine_Steuerelemente/Schaltflaeche",
        "button",
    ] {
        let out = tmp.path().join("b.bin");
        let v = json(&["new", entry, "-o", s(&out)], 0);
        assert_eq!(v["type"], "VisuFbElemButton", "{entry}");
    }
    let (c, _, err) = run(cli().args(["new", "Nonsense", "-o", "x.bin"]));
    assert_eq!(c, 3);
    assert!(err.contains("templates list"), "{err}");
    // ambiguous label paths are refused with the candidates listed
    let (c, _, err) = run(cli().args([
        "new",
        "Rectangle",
        "--set",
        "Fill color=#FF0000",
        "-o",
        s(&tmp.path().join("x.bin")),
    ]));
    assert_eq!(c, 3);
    assert!(
        err.contains("ambiguous") && err.contains("Colors > Normal state > Fill color"),
        "{err}"
    );
    // bad value
    let (c, _, err) = run(cli().args([
        "new",
        "Rectangle",
        "--set",
        "Position/X=abc",
        "-o",
        s(&tmp.path().join("x.bin")),
    ]));
    assert_eq!(c, 3, "{err}");
}

#[test]
fn props_set_then_get() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    // .export: colour by label path, text, X by member path, enum, font
    let out = t.join("edit.export");
    let v = json(
        &[
            "props",
            "set",
            s(&visu_export()),
            "-e",
            "GenElemInst_1",
            "Colors/Normal state/Fill color",
            "#80112233",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["changes"][0]["changed"], true);
    let g = json(
        &["props", "get", s(&out), "-e", "GenElemInst_1", "2812299069"],
        0,
    );
    assert_eq!(g[0]["value"], "#80112233");
    // chained in-place edits on a copy
    let work = t.join("work.export");
    std::fs::copy(&out, &work).unwrap();
    for (prop, val) in [
        ("m_StaticPosition.iX", "77"),
        ("Texts/Text", "Grüße"),
        ("Text properties/Horizontal alignment", "left"),
        ("Text properties/Font", "Tahoma, 20, bold"),
    ] {
        json(
            &[
                "props",
                "set",
                s(&work),
                "-e",
                "GenElemInst_1",
                prop,
                val,
                "--in-place",
            ],
            0,
        );
    }
    let i = json(&["inspect", s(&work), "-e", "GenElemInst_1"], 0);
    assert_eq!(i["pages"][0]["elements"][0]["frame"]["x"], 77);
    assert_eq!(i["pages"][0]["elements"][0]["text"], "Grüße");
    let g = json(
        &[
            "props",
            "get",
            s(&work),
            "-e",
            "GenElemInst_1",
            "Text properties/Horizontal alignment",
        ],
        0,
    );
    assert_eq!(g[0]["value"], "LEFT");
    let g = json(
        &[
            "props",
            "get",
            s(&work),
            "-e",
            "GenElemInst_1",
            "Text properties/Font",
        ],
        0,
    );
    assert_eq!(g[0]["value"]["family"], "Tahoma");
    assert_eq!(g[0]["value"]["size"], 20);
    assert_eq!(g[0]["value"]["style"], 1);
    // plain text output is just the value (for scripts)
    let (c, out_txt, _) = run(cli().args([
        "props",
        "get",
        s(&work),
        "-e",
        "GenElemInst_1",
        "m_StaticPosition.iX",
    ]));
    assert_eq!(c, 0);
    assert_eq!(out_txt.trim(), "77");
    // reset to the IDE default
    json(
        &[
            "props",
            "set",
            s(&work),
            "-e",
            "GenElemInst_1",
            "Text properties/Horizontal alignment",
            "--reset",
            "--in-place",
        ],
        0,
    );
    // payload: a child inside a group
    let out = t.join("g.bin");
    json(
        &[
            "props",
            "set",
            s(&payload("e_group")),
            "-e",
            "path:0.0",
            "Texts/Text",
            "Changed",
            "-o",
            s(&out),
        ],
        0,
    );
    let i = json(&["inspect", s(&out), "-e", "path:0.0"], 0);
    assert_eq!(i["pages"][0]["elements"][0]["text"], "Changed");
    // the untouched sibling and the group survive unchanged
    let a = json(
        &[
            "inspect",
            s(&payload("e_group")),
            "-e",
            "path:0.1",
            "--props",
        ],
        0,
    );
    let b = json(&["inspect", s(&out), "-e", "path:0.1", "--props"], 0);
    assert_eq!(a["pages"][0]["elements"], b["pages"][0]["elements"]);
    // unchanged payload with nothing to change stays byte-identical
    let same = t.join("same.bin");
    json(
        &[
            "props",
            "set",
            s(&payload("e_group")),
            "-e",
            "path:0.0",
            "Texts/Text",
            "Hallo Label",
            "-o",
            s(&same),
        ],
        0,
    );
    assert_eq!(
        std::fs::read(&same).unwrap(),
        std::fs::read(payload("e_group")).unwrap()
    );
    // errors: invalid enum value, missing -o, wrong output format
    let (c, _, err) = run(cli().args([
        "props",
        "set",
        s(&visu_export()),
        "-e",
        "GenElemInst_1",
        "Text properties/Horizontal alignment",
        "middle",
        "-o",
        s(&t.join("x.export")),
    ]));
    assert_eq!(c, 3);
    assert!(err.contains("LEFT"), "{err}");
    let (c, _, _) = run(cli().args([
        "props",
        "set",
        s(&visu_export()),
        "-e",
        "GenElemInst_1",
        "Texts/Text",
        "x",
    ]));
    assert_eq!(c, 2);
    let (c, _, _) = run(cli().args([
        "props",
        "set",
        s(&visu_export()),
        "-e",
        "GenElemInst_1",
        "Texts/Text",
        "x",
        "-o",
        s(&t.join("x.bin")),
    ]));
    assert_eq!(c, 3);
}

#[test]
fn props_get_all_rows() {
    let v = json(&["props", "get", s(&payload("c_button")), "-e", "*"], 0);
    let rows = v.as_array().unwrap();
    assert!(rows.len() > 20);
    assert!(rows.iter().any(|r| r["property"] == "Position > X"));
}

#[test]
fn schema_and_templates() {
    let v = json(&["schema", "list-types"], 0);
    assert_eq!(v["schema"], "builtin");
    assert!(v["types"].as_array().unwrap().len() >= 50);
    let v = json(&["schema", "show", "Button"], 0);
    assert_eq!(v["type"], "VisuFbElemButton");
    let text = v.to_string();
    assert!(text.contains("m_StaticPosition.iX"));
    let (c, out, _) = run(cli().args(["schema", "show", "VisuFbElemSimple"]));
    assert_eq!(c, 0);
    assert!(out.contains("VISU_ST_ROUNDRECT"), "{out}");
    let (c, _, _) = run(cli().args(["schema", "show", "NoSuchType"]));
    assert_eq!(c, 3);
    let v = json(&["templates", "list"], 0);
    let n: usize = v
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["entries"].as_array().unwrap().len())
        .sum();
    assert_eq!(n, 59);
}

#[test]
fn symbols_import_find_check() {
    let v = json(&["symbols", "import", s(&symbols()), "--summary"], 0);
    assert_eq!(v["project"], "ClipTest");
    assert!(v["leaf_symbols"].as_u64().unwrap() >= 6);
    assert!(v.get("entries").is_none());
    let tmp = tempfile::tempdir().unwrap();
    let norm = tmp.path().join("norm.json");
    let v = json(&["symbols", "import", s(&symbols()), "-o", s(&norm)], 0);
    assert!(
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["path"] == "GVL_Clip.rValue")
    );
    json(&["symbols", "import", s(&norm), "--summary"], 0);

    let v = json(
        &[
            "symbols",
            "find",
            "toggle",
            "--symbols",
            s(&symbols()),
            "--type",
            "BOOL",
        ],
        0,
    );
    assert_eq!(v[0]["insert"], "GVL_Clip.xToggle");
    // VISUSYS_SYMBOLS works instead of --symbols
    let (c, out, _) = run(cli()
        .env("VISUSYS_SYMBOLS", symbols())
        .args(["--json", "symbols", "find", "rval"]));
    assert_eq!(c, 0);
    assert!(out.contains("GVL_Clip.rValue"));

    // all bindings of VisuMain resolve (text variables accept any type)
    let v = json(
        &[
            "symbols",
            "check",
            s(&visu_main()),
            "--symbols",
            s(&symbols()),
        ],
        0,
    );
    assert_eq!(v["bindings_checked"], 4);
    assert_eq!(v["errors"], 0);
    // visu_page.export binds PLC_PRG.xToggle, which the fixture lacks: exit 4
    let v = json(
        &[
            "symbols",
            "check",
            s(&visu_export()),
            "--symbols",
            s(&symbols()),
        ],
        4,
    );
    assert_eq!(v["errors"], 1);
    #[cfg(feature = "edit")]
    assert_eq!(v["diagnostics"][0]["rule"], "binding-unknown-symbol");
    #[cfg(not(feature = "edit"))]
    assert_eq!(v["diagnostics"][0]["code"], "unknown-member");
    // missing symbols file
    let (c, _, _) = run(cli().args(["symbols", "find", "x", "--symbols", "nope.json"]));
    assert_eq!(c, 3);
}

#[test]
fn selftest_passes() {
    let v = json(&["selftest"], 0);
    assert_eq!(v["failed"], 0);
    assert!(v["passed"].as_u64().unwrap() >= 65);
    #[cfg(feature = "edit")]
    assert!(v.to_string().contains("generate: faceplate"));
    let (c, out, _) = run(cli().args(["selftest", "--filter", "Rechteck"]));
    assert_eq!(c, 0);
    assert!(out.contains("PASS"));
    assert!(out.contains("0 failed"));
}

#[cfg(not(feature = "edit"))]
#[test]
fn editing_tools_are_not_in_this_build() {
    let (c, _, err) = run(cli().args(["lint", s(&visu_main())]));
    assert_eq!(c, 5);
    assert!(err.contains("visusys-edit"), "{err}");
}

#[cfg(all(feature = "render", windows))]
#[test]
fn render_png() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("p.png");
    let v = json(
        &["render", s(&visu_main()), "-o", s(&out), "--zoom", "0.5"],
        0,
    );
    assert_eq!(v["width"], 400);
    let b = std::fs::read(&out).unwrap();
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n");
    let out = tmp.path().join("c.png");
    json(&["render", s(&payload("e_group")), "-o", s(&out)], 0);
    assert!(out.is_file());
}

#[test]
fn log_file_and_verbosity() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("logs").join("cli.log");
    cli()
        .args([
            "-vv",
            "--log-file",
            s(&log),
            "inspect",
            s(&payload("a_rect")),
        ])
        .assert()
        .success();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("loaded"), "{text}");
    // -q suppresses the stderr notes
    let (c, _, err) = run(cli().args(["-q", "inspect", s(&payload("a_rect"))]));
    assert_eq!(c, 0);
    assert!(err.is_empty(), "{err}");
}

#[test]
fn docs_reference_in_sync() {
    let (c, generated, _) = run(cli().arg("help-markdown"));
    assert_eq!(c, 0);
    let doc_path = crate_dir().join("../../docs/cli.md");
    let doc = std::fs::read_to_string(&doc_path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    const BEGIN: &str = "<!-- BEGIN GENERATED REFERENCE (visusys-cli help-markdown) -->\n";
    const END: &str = "<!-- END GENERATED REFERENCE -->";
    let start = doc.find(BEGIN).map(|i| i + BEGIN.len());
    let end = doc.find(END);
    if std::env::var_os("VISUSYS_BLESS").is_some()
        && let (Some(a), Some(b)) = (start, end)
    {
        let updated = format!("{}\n{}{}", &doc[..a], generated, &doc[b..]);
        std::fs::write(&doc_path, updated).unwrap();
        return;
    }
    let (Some(a), Some(b)) = (start, end) else {
        panic!("docs/cli.md lacks the generated reference markers");
    };
    assert_eq!(
        doc[a..b].trim(),
        generated.trim(),
        "docs/cli.md is out of date: run `VISUSYS_BLESS=1 cargo test -p visusys-cli --test files docs_reference_in_sync`"
    );
}

#[test]
fn new_points_follow_at_and_size() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("p.bin");
    // explicit points: their bounding box starts at --at
    for entry in ["Polygon", "Polyline"] {
        let v = json(
            &[
                "new",
                entry,
                "--at",
                "200,300",
                "--set",
                "Points=0,0 100,0 50,80",
                "-o",
                s(&out),
            ],
            0,
        );
        assert_eq!(
            v["frame"],
            serde_json::json!({"x": 200, "y": 300, "w": 100, "h": 80})
        );
    }
    // with --size the points are scaled into the box
    let v = json(
        &[
            "new",
            "Polygon",
            "--at",
            "20,30",
            "--size",
            "50x40",
            "--set",
            "Points=0,0 100,0 50,80",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(
        v["frame"],
        serde_json::json!({"x": 20, "y": 30, "w": 50, "h": 40})
    );
    // without --at absolute points stay where they are
    let v = json(
        &[
            "new",
            "Polygon",
            "--set",
            "Points=5,6 105,6 55,86",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(
        v["frame"],
        serde_json::json!({"x": 5, "y": 6, "w": 100, "h": 80})
    );
}

#[test]
fn property_label_paths_resolve_deterministically() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("p.bin");
    // a bare "Line width" matches the static look and the appearance
    // variable: refused, listing both with their member paths
    let (code, _, err) =
        run(cli().args(["new", "Polygon", "--set", "Line width=3", "-o", s(&out)]));
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("ambiguous"), "{err}");
    assert!(err.contains("m_StaticElementLook.iLineWidth"), "{err}");
    assert!(err.contains("Appearance variables > Line width"), "{err}");
    // an unknown category lists the properties with that last label
    let (code, _, err) = run(cli().args([
        "new",
        "Polygon",
        "--set",
        "Appearance/Line width=3",
        "-o",
        s(&out),
    ]));
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("Element look > Line width"), "{err}");
    // the full label path and the member path both pick the static look
    for key in ["Element look/Line width", "m_StaticElementLook.iLineWidth"] {
        let v = json(
            &[
                "new",
                "Polygon",
                "--set",
                &format!("{key}=3"),
                "-o",
                s(&out),
            ],
            0,
        );
        assert_eq!(
            v["set"][0]["property"], "Element look > Line width",
            "{key}"
        );
    }
    // the exact path wins over a longer path with the same suffix
    let v = json(
        &[
            "new",
            "Polygon",
            "--set",
            "Appearance variables/Line width=GVL.iW",
            "-o",
            s(&out),
        ],
        0,
    );
    assert_eq!(v["set"][0]["property"], "Appearance variables > Line width");
}

#[test]
fn new_set_main_variable_by_label_and_never_silently() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("m.bin");
    // the main variable of measurement elements resolves by its label
    for (entry, label) in [
        ("Meter", "Value"),
        ("Bar display", "Value"),
        ("Potentiometer", "Variable"),
        ("Slider", "Variable"),
    ] {
        let v = json(
            &[
                "new",
                entry,
                "--set",
                &format!("{label}=PLC_PRG.rTemp"),
                "-o",
                s(&out),
            ],
            0,
        );
        let id = v["set"][0]["id"].clone();
        assert!(id.is_u64(), "{v}");
        let i = json(&["inspect", s(&out)], 0);
        let b = i["pages"][0]["elements"][0]["bindings"].as_array().unwrap();
        assert!(
            b.iter()
                .any(|x| x["expression"] == "PLC_PRG.rTemp" && x["id"] == id),
            "{entry} {label}: {b:?}"
        );
    }
    // an id the type does not have is refused, not written
    let (code, _, err) = run(cli().args(["new", "Meter", "--set", "3702945584=1", "-o", s(&out)]));
    assert_eq!(code, 3, "{err}");
    let (code, _, err) = run(cli().args(["new", "Meter", "--set", "Nonsense=1", "-o", s(&out)]));
    assert_eq!(code, 3, "{err}");
}
