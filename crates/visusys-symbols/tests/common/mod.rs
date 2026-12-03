//! Shared fixtures (hand-written ST, no vendor sources).
#![allow(dead_code)]

use std::sync::Arc;
use visusys_symbols::source::*;
use visusys_symbols::*;

/// Builds a project from `(kind, name, declaration)` triples.
pub fn project(objects: &[(ObjectKind, &str, &str)]) -> ProjectSource {
    project_full(objects, &[], &[], &[])
}

/// Builds a project with visus `(name, interface)`, libraries and IO entries.
pub fn project_full(
    objects: &[(ObjectKind, &str, &str)],
    visus: &[(&str, &str)],
    libraries: &[LibraryRef],
    io: &[IoEntry],
) -> ProjectSource {
    let objs = objects
        .iter()
        .enumerate()
        .map(|(i, (k, n, d))| ObjectSource {
            guid: format!("g{i}"),
            kind: *k,
            name: n.to_string(),
            tree_path: vec!["PLC".into(), "Application".into(), n.to_string()],
            declaration: Some(d.to_string()),
            ..Default::default()
        })
        .collect();
    ProjectSource {
        schema: source::SCHEMA_ID.into(),
        project: ProjectInfo {
            name: "Test".into(),
            ..Default::default()
        },
        applications: vec![ApplicationSource {
            guid: "app".into(),
            name: "Application".into(),
            active: true,
            objects: objs,
            visus: visus
                .iter()
                .enumerate()
                .map(|(i, (n, itf))| VisuSource {
                    guid: format!("v{i}"),
                    name: n.to_string(),
                    interface: Some(itf.to_string()),
                    ..Default::default()
                })
                .collect(),
            libraries: libraries.to_vec(),
            io: io.to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

pub fn lib(title: &str, ns: &str, qualified_only: bool) -> LibraryRef {
    LibraryRef {
        display: format!("{title}, * (Vendor)"),
        placeholder: Some(title.into()),
        resolved: Some(format!("{title}, 1.0.0.0 (Vendor)")),
        namespace: Some(ns.into()),
        qualified_only,
        system: false,
    }
}

pub fn build(src: &ProjectSource) -> (Arc<SymbolModel>, SymbolIndex) {
    let model = Arc::new(SymbolModel::build(src, &Catalog::builtin()));
    let index = SymbolIndex::build(model.clone(), model.active_app(), &IndexOptions::default());
    (model, index)
}

/// A plant-like fixture used by several tests.
pub fn plant() -> ProjectSource {
    use ObjectKind::*;
    project_full(
        &[
            (
                Gvl,
                "GVL_Visu",
                "{attribute 'qualified_only'}\nVAR_GLOBAL\n    visu_rPumpeSoll : REAL; // Sollwert Pumpe\n    visu_xStart : BOOL;\n    rIstwert : REAL;\nEND_VAR\n",
            ),
            (
                Gvl,
                "GVL_Const",
                "VAR_GLOBAL CONSTANT\n    cMaxPumps : INT := 4;\n    cNameLen : INT := 20;\nEND_VAR\n",
            ),
            (
                Gvl,
                "GVL",
                "VAR_GLOBAL\n    xRun : BOOL;\n    i : INT;\n    wStatus : WORD;\n    sName : STRING(GVL_Const.cNameLen);\n    eMode : E_Mode := E_Mode.Auto;\n    pValue : POINTER TO REAL;\n    aMatrix : ARRAY[0..2, 1..3] OF INT;\nEND_VAR\n",
            ),
            (
                Dut,
                "E_Mode",
                "{attribute 'qualified_only'}\n{attribute 'strict'}\nTYPE E_Mode :\n(\n    Off := 0,   // switched off\n    Manual,\n    Auto := 10\n) INT;\nEND_TYPE\n",
            ),
            (
                Dut,
                "ST_PumpBase",
                "TYPE ST_PumpBase :\nSTRUCT\n    xRun : BOOL;    // running\n    rTemp : REAL;\nEND_STRUCT\nEND_TYPE\n",
            ),
            (
                Dut,
                "ST_Pump",
                "TYPE ST_Pump EXTENDS ST_PumpBase :\nSTRUCT\n    xErr : BOOL;\n    sText : STRING(80);\nEND_STRUCT\nEND_TYPE\n",
            ),
            (
                PouFb,
                "FB_Pump",
                "FUNCTION_BLOCK FB_Pump EXTENDS FB_Base IMPLEMENTS I_Pump\nVAR_INPUT\n    xEnable : BOOL;\n    rSetpoint : REAL;\nEND_VAR\nVAR_OUTPUT\n    xRunning : BOOL;\nEND_VAR\nVAR\n    tonDelay : TON;\n    stData : ST_Pump;\n    {attribute 'hide'}\n    _iInternal : INT;\nEND_VAR\nVAR_TEMP\n    tmp : INT;\nEND_VAR\n",
            ),
            (
                PouFb,
                "FB_Base",
                "FUNCTION_BLOCK ABSTRACT FB_Base\nVAR\n    uiErrors : UINT;\nEND_VAR\n",
            ),
            (Itf, "I_Pump", "INTERFACE I_Pump"),
            (
                Property,
                "rFlow",
                "{attribute 'monitoring' := 'variable'}\nPROPERTY PUBLIC rFlow : REAL",
            ),
            (
                Method,
                "Reset",
                "METHOD Reset : BOOL\nVAR_INPUT\n    x : BOOL;\nEND_VAR\n",
            ),
            (
                PouProgram,
                "PLC_PRG",
                "PROGRAM PLC_PRG\nVAR\n    fbPump1 : FB_Pump;\n    fbPump2 : FB_Pump;\n    fbPump10 : FB_Pump;\n    aPumps : ARRAY[1..GVL_Const.cMaxPumps] OF ST_Pump;\n    rTemp : REAL;\n    refPump : REFERENCE TO FB_Pump;\n    cLocal : INT := 3;\nEND_VAR\nVAR CONSTANT\n    cLimit : REAL := 99.5;\nEND_VAR\n",
            ),
        ],
        &[(
            "vPump",
            "VAR_INPUT\n    sTitle : STRING;\nEND_VAR\nVAR_IN_OUT\n    fbPump : FB_Pump;\nEND_VAR\n",
        )],
        &[],
        &[IoEntry {
            device_path: vec!["PLC".into(), "Kbus".into(), "DI16".into()],
            parameter: Some("_IN".into()),
            variable: "xEmergencyStop".into(),
            creates_variable: true,
            iec_address: Some("%IX0.0".into()),
            iec_type: Some("BOOL".into()),
            description: Some("Digital input".into()),
        }],
    )
}

/// Attach the members (property, method) to FB_Pump via the parent guid.
pub fn plant_with_owners() -> ProjectSource {
    let mut p = plant();
    let objs = &mut p.applications[0].objects;
    let fb = objs
        .iter()
        .find(|o| o.name == "FB_Pump")
        .unwrap()
        .guid
        .clone();
    for o in objs.iter_mut() {
        if o.name == "rFlow" || o.name == "Reset" {
            o.parent_guid = Some(fb.clone());
        }
    }
    p
}
