//! `symbols.json` and CTS-folder loaders (fixtures written for these tests).

use std::path::Path;
use std::sync::Arc;
use visusys_symbols::source::ObjectKind;
use visusys_symbols::*;

const EXAMPLE: &str = r#"{
  "schema": "visusys.symbols/1",
  "generator": { "name": "visusys-codesys", "version": "0.1.0" },
  "generated_utc": "2026-12-02T10:15:00Z",
  "ide": { "exe": "C:\\Program Files\\CODESYS 3.5.22.30\\CODESYS\\Common\\CODESYS.exe",
           "version": "3.5.22.30", "pid": 12345, "ui_language": "de-DE" },
  "project": { "path": "C:\\V4\\Neubau.project", "name": "Neubau", "dirty": true },
  "applications": [{
    "guid": "a1", "name": "Application", "tree_path": ["PFC200", "Plc Logic", "Application"],
    "active": true,
    "libraries": [{
      "display": "Standard, * (System)", "placeholder": "Standard",
      "resolved": "Standard, 3.5.17.0 (System)", "namespace": "Standard",
      "qualified_only": false, "system": true }],
    "objects": [{
      "guid": "o1", "parent_guid": "a1", "type_guid": "ffbfa93a-b94d-45fc-a329-229860183b1d",
      "kind": "gvl",
      "name": "GVL_Visu", "tree_path": ["PFC200","Plc Logic","Application","HMI","GVL_Visu"],
      "owner": null, "language": "ST", "excluded_from_build": false,
      "declaration": "{attribute 'qualified_only'}\nVAR_GLOBAL\n  visu_rSoll : REAL;\nEND_VAR",
      "decl_sha1": "0123456789abcdef0123456789abcdef01234567",
      "some_future_field": [1, 2, 3]
    }, {
      "guid": "o2", "type_guid": "6f9dac99-8de1-4efc-8465-68ac443b7d08",
      "name": "PLC_PRG", "declaration": "PROGRAM PLC_PRG\nVAR\n  fbT : TON;\nEND_VAR"
    }, {
      "guid": "o3", "kind": "brand_new_kind", "name": "X", "declaration": null
    }],
    "visus": [{ "guid": "v1", "name": "Start", "size": [1024, 600], "is_start": true,
                "interface": "VAR_IN_OUT\n  refX : REAL;\nEND_VAR", "native_export": "visus.export" }],
    "io": [{ "device_path": ["PFC200","Kbus","_8A2"], "parameter": "_IN@1",
             "variable": "xUeberspannungsschutz", "creates_variable": true,
             "iec_address": "%IX2.0", "iec_type": "BOOL", "description": "surge protection" }],
    "tasks": [{ "name": "MainTask", "interval": "t#10ms", "pous": ["PLC_PRG"] }]
  }],
  "project_pool": { "objects": [] },
  "diagnostics": [{ "guid": "o9", "message": "textual_declaration raised: ..." }]
}"#;

#[test]
fn research_example_loads_and_builds() {
    let src = parse_symbols_json(EXAMPLE).unwrap();
    let app = &src.applications[0];
    assert_eq!(app.objects.len(), 3);
    assert_eq!(app.objects[0].kind, ObjectKind::Gvl);
    assert_eq!(app.objects[1].kind, ObjectKind::Other); // derived from type_guid by the model
    assert_eq!(app.objects[2].kind, ObjectKind::Other);
    assert_eq!(app.visus[0].size, Some([1024.0, 600.0]));
    let model = Arc::new(SymbolModel::build(&src, &Catalog::builtin()));
    let idx = SymbolIndex::build(model.clone(), 0, &IndexOptions::default());
    assert!(idx.find("GVL_Visu.visu_rSoll").is_some());
    assert!(idx.find("PLC_PRG.fbT.Q").is_some());
    assert!(idx.find("xUeberspannungsschutz").is_some());
    let ctx = CompletionContext {
        visu: Some("Start".into()),
        ..Default::default()
    };
    assert_eq!(idx.complete(&ctx, "refx", 1)[0].insert_text, "refX");
}

#[test]
fn json_round_trip() {
    let src = parse_symbols_json(EXAMPLE).unwrap();
    let text = to_symbols_json(&src);
    let again = parse_symbols_json(&text).unwrap();
    assert_eq!(src, again);
}

#[test]
fn json_errors_are_clear() {
    let e =
        parse_symbols_json(&EXAMPLE.replace("visusys.symbols/1", "visusys.symbols/7")).unwrap_err();
    assert!(e.to_string().contains("version 7"), "{e}");
    let e = parse_symbols_json("[]").unwrap_err();
    assert!(matches!(e, LoadError::MissingSchema));
    let e =
        parse_symbols_json(r#"{"schema":"visusys.symbols/1","applications":"oops"}"#).unwrap_err();
    assert!(matches!(e, LoadError::Json(_)));
    let e = load_symbols_json(Path::new("Z:/does/not/exist.json")).unwrap_err();
    assert!(matches!(e, LoadError::Io { .. }));
}

// ---------------------------------------------------------------------------
// CTS folder fixture

fn meta(guid: &str, parent: &str, type_guid: &str, name: &str) -> String {
    format!(
        r#"  <Single Name="MetaObject" Type="{{81297157-7ec9-45ce-845e-84cab2b88ade}}" Method="IArchivable">
    <Single Name="Guid" Type="System.Guid">{guid}</Single>
    <Single Name="ParentGuid" Type="System.Guid">{parent}</Single>
    <Single Name="Name" Type="string">{name}</Single>
    <Single Name="TypeGuid" Type="System.Guid">{type_guid}</Single>
  </Single>
"#
    )
}

fn xml_object(
    guid: &str,
    parent: &str,
    type_guid: &str,
    name: &str,
    body: &str,
    path: &[&str],
) -> String {
    let p: String = path
        .iter()
        .map(|s| format!("    <Single Type=\"string\">{s}</Single>\n"))
        .collect();
    format!(
        "<?xml version='1.0' encoding='utf-8'?>\n<Single Type=\"{{6198ad31-4b98-445c-927f-3258a0e82fe3}}\" Method=\"IArchivable\">\n{}  <Single Name=\"Object\" Type=\"{{x}}\" Method=\"IArchivable\">\n{body}  </Single>\n  <Array Name=\"Path\" Type=\"string\">\n{p}  </Array>\n</Single>\n",
        meta(guid, parent, type_guid, name)
    )
}

fn interface_blob(text: &str) -> String {
    let esc = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "    <Single Name=\"Interface\" Type=\"{{a9ed5b7e-75c5-4651-af16-d2c27e98cb94}}\" Method=\"IArchivable\">\n      <Single Name=\"TextDocument\" Type=\"{{f3878285-8e4f-490b-bb1b-9acbb7eb04db}}\" Method=\"IArchivable\">\n        <Single Name=\"TextBlobForSerialisation\" Type=\"string\">{esc}</Single>\n      </Single>\n    </Single>\n"
    )
}

fn write(dir: &Path, rel: &str, content: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn cts_fixture() -> tempfile::TempDir {
    let td = tempfile::tempdir().unwrap();
    let root = td.path().join("MyProject");
    let pv = "MyProject/project-view";
    let app = "PLC/Plc Logic/Application";
    let app_path = ["PLC", "Plc Logic"];
    let inner = ["PLC", "Plc Logic", "Application"];
    // device with an IO channel creating a variable
    write(
        td.path(),
        &format!("{pv}/PLC/.cds-object.xml"),
        &xml_object(
            "dev",
            "00000000-0000-0000-0000-000000000000",
            "225bfe47-7336-4dbc-9419-4105a7c831fa",
            "PLC",
            "",
            &[],
        ),
    );
    write(
        td.path(),
        &format!("{pv}/PLC/Kbus/DI.xml"),
        &xml_object(
            "di",
            "dev",
            "225bfe47-7336-4dbc-9419-4105a7c831fa",
            "DI",
            r#"    <Single Name="Channel" Type="{c}" Method="IArchivable">
      <Single Name="IoMapping" Type="{d6d934cf-5ec0-42c3-b628-2a7aea7d364c}" Method="IArchivable">
        <Single Name="Mappings" Type="{8a62c05c}" Method="IArchivable">
          <List2 Name="Mappings">
            <Single Type="{47edf8ea}" Method="IArchivable">
              <Single Name="CreateVariable" Type="bool">True</Single>
              <Single Name="Variable" Type="string">xDoorOpen</Single>
            </Single>
          </List2>
        </Single>
      </Single>
      <Single Name="Description" Type="{d}" Method="IArchivable">
        <Single Name="Default" Type="string">Digital input</Single>
      </Single>
      <Single Name="VisibleName" Type="{d}" Method="IArchivable">
        <Single Name="Default" Type="string">_IN</Single>
      </Single>
      <Single Name="Type" Type="string">BOOL</Single>
    </Single>
    <Single Name="Channel2" Type="{c}" Method="IArchivable">
      <Single Name="IoMapping" Type="{d6d934cf-5ec0-42c3-b628-2a7aea7d364c}" Method="IArchivable">
        <Single Name="Mappings" Type="{8a62c05c}" Method="IArchivable">
          <List2 Name="Mappings">
            <Single Type="{47edf8ea}" Method="IArchivable">
              <Single Name="CreateVariable" Type="bool">False</Single>
              <Single Name="Variable" Type="string">GVL.xExisting</Single>
            </Single>
          </List2>
        </Single>
      </Single>
      <Single Name="Type" Type="string">BOOL</Single>
    </Single>
"#,
            &["PLC", "Kbus"],
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/.cds-object.xml"),
        &xml_object(
            "app",
            "dev",
            "639b491f-5557-464c-af91-1471bac9f549",
            "Application",
            "",
            &app_path,
        ),
    );
    // library manager
    write(
        td.path(),
        &format!("{pv}/{app}/Library Manager.xml"),
        &xml_object(
            "lm",
            "app",
            "adb5cb65-8e1d-4a00-b70a-375ea27582f3",
            "Library Manager",
            r#"    <List Name="Items" Type="System.Collections.ArrayList">
      <Single Type="{4723ebe7-5bfc-43c6-be6b-5097002ef6b4}" Method="IArchivable">
        <Single Name="DefaultResolution" Type="string">Standard, * (System)</Single>
        <Single Name="PlaceholderName" Type="string">Standard</Single>
        <Single Name="Namespace" Type="string">Standard</Single>
        <Single Name="SystemLibrary" Type="bool">False</Single>
        <Single Name="QualifiedOnly" Type="bool">False</Single>
      </Single>
      <Single Type="{51a11660-6c0d-4598-8c08-419c5845ea1f}" Method="IArchivable">
        <Single Name="Name" Type="string">WagoAppDemo, 1.2.3.4 (WAGO)</Single>
        <Single Name="Namespace" Type="string">WagoAppDemo</Single>
        <Single Name="QualifiedOnly" Type="bool">True</Single>
      </Single>
    </List>
"#,
            &inner,
        ),
    );
    // ST objects: .st + .xml pair (XML blob empty)
    write(
        td.path(),
        &format!("{pv}/{app}/GVL.xml"),
        &xml_object(
            "gvl",
            "app",
            "ffbfa93a-b94d-45fc-a329-229860183b1d",
            "GVL",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/GVL.st"),
        "(* cds-text-sync: TypeGuid=\"{ffbfa93a-b94d-45fc-a329-229860183b1d}\" *)\nVAR_GLOBAL\n  xExisting : BOOL;\n  visu_rSetpoint : REAL; // setpoint\nEND_VAR\n",
    );
    write(
        td.path(),
        &format!("{pv}/{app}/Old.xml"),
        &xml_object(
            "old",
            "app",
            "ffbfa93a-b94d-45fc-a329-229860183b1d",
            "Old",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/Old.st"),
        "(* cds-text-sync: TypeGuid=\"{ffbfa93a-b94d-45fc-a329-229860183b1d}\" ExcludeFromBuild *)\nVAR_GLOBAL\n  xOld : BOOL;\nEND_VAR\n",
    );
    // FB in ST with method in a separate file (CTS 3.x layout)
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.xml"),
        &xml_object(
            "fb",
            "app",
            "6f9dac99-8de1-4efc-8465-68ac443b7d08",
            "FB_Motor",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.st"),
        "FUNCTION_BLOCK FB_Motor\nVAR_INPUT\n  xOn : BOOL;\nEND_VAR\nVAR_OUTPUT\n  rSpeed : REAL;\nEND_VAR\n\n// --- implementation ---\n\nrSpeed := SEL(xOn, 0.0, 1450.0);\n",
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Start.xml"),
        &xml_object(
            "m1",
            "fb",
            "f8a58466-d7f6-439f-bbb8-d4600e41d099",
            "Start",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Start.st"),
        "METHOD Start : BOOL\nVAR_INPUT\n  x : BOOL;\nEND_VAR\n\n// --- implementation ---\n\nStart := TRUE;\n",
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Speed.xml"),
        &xml_object(
            "p1",
            "fb",
            "5a3b8626-d3e9-4f37-98b5-66420063d91e",
            "Speed",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Speed.st"),
        "{attribute 'monitoring' := 'variable'}\nPROPERTY Speed : REAL",
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Speed.Get.xml"),
        &xml_object(
            "p1g",
            "p1",
            "792f2eb6-721e-4e64-ba20-bc98351056db",
            "Get",
            &interface_blob(""),
            &inner,
        ),
    );
    write(
        td.path(),
        &format!("{pv}/{app}/FB_Motor.Speed.Get.st"),
        "VAR\nEND_VAR\n\n// --- implementation ---\n\nSpeed := rSpeed;\n",
    );
    // graphical POU: declaration only inside the XML; implementation blob must be ignored
    write(
        td.path(),
        &format!("{pv}/{app}/PLC_PRG.xml"),
        &xml_object(
            "prg",
            "app",
            "6f9dac99-8de1-4efc-8465-68ac443b7d08",
            "PLC_PRG",
            &format!(
                "    <Single Name=\"Implementation\" Type=\"{{i}}\" Method=\"IArchivable\">\n      <Single Name=\"TextDocument\" Type=\"{{t}}\"><Single Name=\"TextBlobForSerialisation\" Type=\"string\">NOT A DECLARATION</Single></Single>\n    </Single>\n{}",
                interface_blob(
                    "PROGRAM PLC_PRG\nVAR\n  fbMotor : FB_Motor;\n  fbDemo : WagoAppDemo.FbDemo;\n  aVals : ARRAY[1..3] OF INT; // values < 100 & > 0\nEND_VAR\n"
                )
            ),
            &inner,
        ),
    );
    // visualization with interface
    write(
        td.path(),
        &format!("{pv}/{app}/Visus/vMotor.xml"),
        &xml_object(
            "visu",
            "app",
            "f18bec89-9fef-401d-9953-2f11739a6808",
            "vMotor",
            "    <Single Name=\"VisualElemList\" Type=\"{e}\" />\n    <Single Name=\"TextDocument\" Type=\"{t}\" Method=\"IArchivable\">\n      <Single Name=\"TextBlobForSerialisation\" Type=\"string\">VAR_IN_OUT\n  motor : FB_Motor;\nEND_VAR</Single>\n    </Single>\n",
            &inner,
        ),
    );
    // project pool: a DUT and the project-level library manager
    write(
        td.path(),
        &format!("{pv}/POUs/ST_Pool.xml"),
        &xml_object(
            "dut",
            "00000000-0000-0000-0000-000000000000",
            "2db5746d-d284-4425-9f7f-2663a34b0ebc",
            "ST_Pool",
            &interface_blob(""),
            &[],
        ),
    );
    write(
        td.path(),
        &format!("{pv}/POUs/ST_Pool.st"),
        "TYPE ST_Pool :\nSTRUCT\n  a : INT;\nEND_STRUCT\nEND_TYPE\n",
    );
    // unreadable XML must not abort the load
    write(
        td.path(),
        &format!("{pv}/{app}/Broken.xml"),
        "<Single><Single Name=\"MetaObject\"",
    );
    // embedded file (skipped after the header)
    write(
        td.path(),
        &format!("{pv}/Resources/logo.png__1.xml"),
        &xml_object(
            "img",
            "00000000-0000-0000-0000-000000000000",
            "9001d745-b9c5-4d77-90b7-b29c3f77a23b",
            "logo",
            "    <Single Name=\"Data\" Type=\"string\">AAAA</Single>\n",
            &[],
        ),
    );
    let _ = root;
    td
}

#[test]
fn cts_folder_loads_everything() {
    let td = cts_fixture();
    let src = load_cts_folder(&td.path().join("MyProject")).unwrap();
    assert_eq!(src.project.name, "MyProject");
    assert_eq!(src.applications.len(), 1);
    let app = &src.applications[0];
    assert_eq!(app.tree_path, vec!["PLC", "Plc Logic", "Application"]);
    let titles: Vec<String> = app.libraries.iter().map(|l| l.title()).collect();
    assert_eq!(titles, vec!["Standard", "WagoAppDemo"]);
    assert!(app.libraries[1].qualified_only);
    let names: Vec<(&str, ObjectKind)> = app
        .objects
        .iter()
        .map(|o| (o.name.as_str(), o.kind))
        .collect();
    assert!(names.contains(&("FB_Motor", ObjectKind::PouFb)));
    assert!(names.contains(&("PLC_PRG", ObjectKind::PouProgram)));
    assert!(names.contains(&("Start", ObjectKind::Method)));
    assert!(names.contains(&("Speed", ObjectKind::Property)));
    assert!(names.contains(&("Get", ObjectKind::Accessor)));
    let old = app.objects.iter().find(|o| o.name == "Old").unwrap();
    assert!(old.excluded_from_build);
    let prg = app.objects.iter().find(|o| o.name == "PLC_PRG").unwrap();
    assert!(
        prg.declaration
            .as_deref()
            .unwrap()
            .starts_with("PROGRAM PLC_PRG")
    );
    assert!(prg.declaration.as_deref().unwrap().contains("< 100 & > 0"));
    assert_eq!(prg.decl_sha1.as_deref().map(str::len), Some(40));
    assert_eq!(app.visus.len(), 1);
    assert!(
        app.visus[0]
            .interface
            .as_deref()
            .unwrap()
            .contains("motor : FB_Motor")
    );
    assert_eq!(app.io.len(), 2);
    let created = app.io.iter().find(|i| i.creates_variable).unwrap();
    assert_eq!(created.variable, "xDoorOpen");
    assert_eq!(created.iec_type.as_deref(), Some("BOOL"));
    assert_eq!(created.parameter.as_deref(), Some("_IN"));
    assert_eq!(src.project_pool.objects.len(), 1);
    assert!(!src.diagnostics.is_empty(), "broken XML reported");

    // and the model on top
    let model = Arc::new(SymbolModel::build(&src, &Catalog::builtin()));
    let idx = SymbolIndex::build(model.clone(), 0, &IndexOptions::default());
    for p in [
        "PLC_PRG.fbMotor.xOn",
        "PLC_PRG.fbMotor.rSpeed",
        "PLC_PRG.fbMotor.Speed",
        "GVL.visu_rSetpoint",
        "xDoorOpen",
        "PLC_PRG.aVals",
    ] {
        assert!(idx.find(p).is_some(), "{p} missing");
    }
    assert!(idx.find("Old.xOld").is_none(), "excluded object indexed");
    let speed = resolve_str(
        idx.app(),
        "PLC_PRG.fbMotor.Speed",
        &ResolveContext::default(),
    )
    .unwrap();
    assert_eq!(
        speed.access,
        Access::ReadOnly(visusys_symbols::resolve::ReadOnlyReason::GetOnlyProperty)
    );
    let a = idx.analyze("PLC_PRG.fbDemo.anything", &ExprContext::default());
    assert!(a.is_ok());
    let d = resolve_str(idx.app(), "PLC_PRG.aVals", &ResolveContext::default()).unwrap();
    assert_eq!(d.doc.as_deref(), Some("values < 100 & > 0"));
    let m = resolve_str(
        idx.app(),
        "motor.xOn",
        &ResolveContext {
            visu: Some("vMotor"),
        },
    )
    .unwrap();
    assert_eq!(m.type_name, "BOOL");
    // the pool DUT is visible in the application
    assert!(!idx.app().registry.by_name("ST_Pool").is_empty());
}

#[test]
fn cts_incremental_refresh() {
    let td = cts_fixture();
    let root = td.path().join("MyProject");
    let cat = Catalog::builtin();
    let mut cache = ParseCache::default();
    let src = load_cts_folder(&root).unwrap();
    let m1 = SymbolModel::build_with(&src, &cat, &mut cache, &BuildOptions::default());
    assert_eq!(m1.stats.reused, 0);
    std::fs::write(
        root.join("project-view/PLC/Plc Logic/Application/GVL.st"),
        "VAR_GLOBAL\n  xExisting : BOOL;\n  visu_rSetpoint : REAL;\n  xAdded : BOOL;\nEND_VAR\n",
    )
    .unwrap();
    let src = load_cts_folder(&root).unwrap();
    let m2 = SymbolModel::build_with(&src, &cat, &mut cache, &BuildOptions::default());
    assert_eq!(m2.stats.parsed, 1, "only the changed GVL is re-parsed");
    assert_eq!(m2.stats.reused, m1.stats.parsed - 1);
}

#[test]
fn not_a_cts_folder() {
    let td = tempfile::tempdir().unwrap();
    assert!(matches!(
        load_cts_folder(td.path()).unwrap_err(),
        LoadError::NotACtsFolder(_)
    ));
}

#[test]
fn cts_to_symbols_json_round_trip() {
    let td = cts_fixture();
    let src = load_cts_folder(&td.path().join("MyProject")).unwrap();
    let again = parse_symbols_json(&to_symbols_json(&src)).unwrap();
    assert_eq!(src, again);
}
