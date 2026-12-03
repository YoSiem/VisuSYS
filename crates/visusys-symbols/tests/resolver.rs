//! Semantic model and path-resolution rules.

mod common;
use common::*;
use visusys_symbols::resolve::{ReadOnlyReason, RootKind, Target};
use visusys_symbols::source::ObjectKind;
use visusys_symbols::*;

fn res(idx: &SymbolIndex, path: &str) -> Result<Resolved, Diagnostic> {
    resolve_str(idx.app(), path, &ResolveContext::default())
}

fn res_visu(idx: &SymbolIndex, visu: &str, path: &str) -> Result<Resolved, Diagnostic> {
    resolve_str(idx.app(), path, &ResolveContext { visu: Some(visu) })
}

#[test]
fn program_members_and_fb_instances() {
    let (_, idx) = build(&plant_with_owners());
    let r = res(&idx, "PLC_PRG.fbPump1.xEnable").unwrap();
    assert_eq!(r.type_name, "BOOL");
    assert_eq!(r.canonical, "PLC_PRG.fbPump1.xEnable");
    assert!(r.verified);
    // inherited from FB_Base
    assert_eq!(
        res(&idx, "PLC_PRG.fbPump1.uiErrors").unwrap().type_name,
        "UINT"
    );
    // library FB from the catalogue
    assert_eq!(
        res(&idx, "plc_prg.FBPUMP1.tonDelay.ET").unwrap().type_name,
        "TIME"
    );
    // property with monitoring attribute
    let p = res(&idx, "PLC_PRG.fbPump1.rFlow").unwrap();
    assert_eq!(p.type_name, "REAL");
    assert!(p.property.is_some());
    // methods are not bindable
    let e = res(&idx, "PLC_PRG.fbPump1.Reset").unwrap_err();
    assert_eq!(e.code, DiagCode::NotAValue);
    // VAR_TEMP never
    assert_eq!(
        res(&idx, "PLC_PRG.fbPump1.tmp").unwrap_err().code,
        DiagCode::UnknownMember
    );
}

#[test]
fn struct_inheritance_and_arrays() {
    let (_, idx) = build(&plant());
    let r = res(&idx, "PLC_PRG.aPumps[2].xRun").unwrap();
    assert_eq!(r.type_name, "BOOL");
    let r = res(&idx, "PLC_PRG.aPumps").unwrap();
    assert_eq!(r.type_name, "ARRAY[1..4] OF ST_Pump");
    assert_eq!(
        res(&idx, "PLC_PRG.aPumps[5].xRun").unwrap_err().code,
        DiagCode::IndexOutOfBounds
    );
    assert_eq!(
        res(&idx, "PLC_PRG.aPumps[1, 2]").unwrap_err().code,
        DiagCode::WrongIndexCount
    );
    // variable index: type checked by the analyser, value not
    assert!(res(&idx, "PLC_PRG.aPumps[GVL.i].rTemp").is_ok());
    // 2-dim
    assert_eq!(res(&idx, "GVL.aMatrix[2, 3]").unwrap().type_name, "INT");
    assert_eq!(
        res(&idx, "GVL.aMatrix[0, 0]").unwrap_err().code,
        DiagCode::IndexOutOfBounds
    );
    // string length folded from a global constant
    assert_eq!(res(&idx, "GVL.sName").unwrap().type_name, "STRING(20)");
}

#[test]
fn gvl_rules() {
    let (_, idx) = build(&plant());
    // qualified_only GVL: bare name is unknown
    assert!(res(&idx, "GVL_Visu.visu_rPumpeSoll").is_ok());
    assert_eq!(
        res(&idx, "visu_rPumpeSoll").unwrap_err().code,
        DiagCode::UnknownSymbol
    );
    // normal GVL: both work
    assert_eq!(res(&idx, "xRun").unwrap().canonical, "xRun");
    assert_eq!(res(&idx, "GVL.xRun").unwrap().root, RootKind::Global);
    // GVL alone is not a value
    assert_eq!(res(&idx, "GVL").unwrap().target, Target::Gvl(2));
    assert_eq!(
        res(&idx, "GVL.nothing").unwrap_err().code,
        DiagCode::UnknownMember
    );
    // constants are read-only
    let c = res(&idx, "GVL_Const.cMaxPumps").unwrap();
    assert_eq!(c.access, Access::ReadOnly(ReadOnlyReason::Constant));
    let c = res(&idx, "PLC_PRG.cLimit").unwrap();
    assert_eq!(c.access, Access::ReadOnly(ReadOnlyReason::Constant));
}

#[test]
fn ambiguous_bare_global() {
    use ObjectKind::*;
    let p = project(&[
        (Gvl, "GVL_A", "VAR_GLOBAL x : INT; END_VAR"),
        (Gvl, "GVL_B", "VAR_GLOBAL x : INT; END_VAR"),
    ]);
    let (_, idx) = build(&p);
    let e = res(&idx, "x").unwrap_err();
    assert!(e.message.contains("ambiguous"), "{e}");
    assert!(res(&idx, "GVL_B.x").is_ok());
}

#[test]
fn enums_pointers_bits() {
    let (_, idx) = build(&plant());
    let e = res(&idx, "E_Mode.Auto").unwrap();
    assert_eq!(e.root, RootKind::EnumLiteral);
    assert_eq!(e.access, Access::ReadOnly(ReadOnlyReason::EnumLiteral));
    assert_eq!(
        res(&idx, "E_Mode.Nope").unwrap_err().code,
        DiagCode::UnknownMember
    );
    // qualified_only enum: bare value unknown
    assert!(res(&idx, "Auto").is_err());
    // pointer deref
    assert_eq!(res(&idx, "GVL.pValue^").unwrap().type_name, "REAL");
    assert_eq!(
        res(&idx, "GVL.xRun^").unwrap_err().code,
        DiagCode::NotAPointer
    );
    // bit access
    assert_eq!(res(&idx, "GVL.wStatus.3").unwrap().type_name, "BOOL");
    assert_eq!(
        res(&idx, "GVL.wStatus.16").unwrap_err().code,
        DiagCode::InvalidBitAccess
    );
    assert_eq!(
        res(&idx, "GVL_Visu.rIstwert.1").unwrap_err().code,
        DiagCode::InvalidBitAccess
    );
    // enum values folded (implicit + explicit)
    let app = idx.app();
    let id = app.registry.by_name("E_Mode")[0];
    let vals: Vec<_> = app
        .registry
        .get(id)
        .enum_values
        .iter()
        .map(|v| v.value)
        .collect();
    assert_eq!(vals, vec![Some(0), Some(1), Some(10)]);
    assert_eq!(
        app.registry.get(id).enum_values[0].doc.as_deref(),
        Some("switched off")
    );
}

#[test]
fn references_and_application_prefix() {
    let (_, idx) = build(&plant());
    // REFERENCE TO is dereferenced implicitly
    assert_eq!(
        res(&idx, "PLC_PRG.refPump.xEnable").unwrap().type_name,
        "BOOL"
    );
    // optional leading application name
    assert_eq!(
        res(&idx, "Application.PLC_PRG.rTemp").unwrap().canonical,
        "PLC_PRG.rTemp"
    );
}

#[test]
fn visu_interface_scope() {
    let (_, idx) = build(&plant());
    assert!(res(&idx, "fbPump.xEnable").is_err());
    let r = res_visu(&idx, "vPump", "fbPump.xEnable").unwrap();
    assert_eq!(r.root, RootKind::VisuInterface);
    assert!(r.access.is_writable());
    let t = res_visu(&idx, "vPump", "sTitle").unwrap();
    assert_eq!(t.access, Access::ReadOnly(ReadOnlyReason::VisuInput));
}

#[test]
fn io_variables_are_globals() {
    let (_, idx) = build(&plant());
    let r = res(&idx, "xEmergencyStop").unwrap();
    assert_eq!(r.root, RootKind::Io);
    assert_eq!(r.type_name, "BOOL");
    assert!(res(&idx, "IoConfig_Globals_Mapping.xEmergencyStop").is_ok());
}

#[test]
fn hidden_members_warn() {
    let (_, idx) = build(&plant());
    let r = res(&idx, "PLC_PRG.fbPump1._iInternal").unwrap();
    assert!(r.hidden);
    assert!(r.warnings.iter().any(|w| w.code == DiagCode::HiddenSymbol));
}

#[test]
fn library_types_opaque_and_catalogued() {
    use ObjectKind::*;
    let p = project_full(
        &[(
            PouProgram,
            "PRG",
            "PROGRAM PRG\nVAR\n  fbSun : WagoAppBuilding.FbSunshade;\n  t : Standard.TON;\n  bad : NoSuchType;\n  e : WagoAppBuilding.eMode := WagoAppBuilding.eMode.On;\nEND_VAR",
        )],
        &[],
        &[
            lib("WagoAppBuilding", "WagoAppBuilding", true),
            lib("Standard", "Standard", false),
        ],
        &[],
    );
    let (model, idx) = build(&p);
    // opaque library type: any member accepted but unverified
    let r = res(&idx, "PRG.fbSun.anything.deeper").unwrap();
    assert!(!r.verified);
    assert!(r.warnings.iter().any(|w| w.code == DiagCode::Unverified));
    // qualified catalogue type
    assert_eq!(res(&idx, "PRG.t.Q").unwrap().type_name, "BOOL");
    // unknown type -> opaque with diagnostic
    assert!(!res(&idx, "PRG.bad.x").unwrap().verified);
    assert!(
        model
            .diagnostics
            .iter()
            .any(|d| d.diagnostic.code == DiagCode::UnresolvedType
                && d.diagnostic.message.contains("NoSuchType"))
    );
    assert_eq!(model.stats.types_unresolved, 1);
    assert!(model.stats.types_library_opaque >= 2);
    // library namespace root
    assert!(!res(&idx, "WagoAppBuilding.eMode.On").unwrap().verified);
}

#[test]
fn catalogue_extension_at_runtime() {
    use ObjectKind::*;
    let p = project_full(
        &[(
            PouProgram,
            "PRG",
            "PROGRAM PRG\nVAR\n  fbSun : WagoAppBuilding.FbSunshade;\nEND_VAR",
        )],
        &[],
        &[lib("WagoAppBuilding", "WagoAppBuilding", true)],
        &[],
    );
    let mut cat = Catalog::builtin();
    cat.extend_from_json(
        r#"{"schema":"visusys.catalog/1","libraries":[{"title":"WagoAppBuilding","namespace":"WagoAppBuilding",
          "types":[{"name":"FbSunshade","kind":"function_block","members":[
             {"name":"xUp","type":"BOOL","section":"input","doc":"move up"},
             {"name":"aPos","type":"ARRAY[1..2] OF REAL","section":"output"}]},
           {"name":"eMode","kind":"enum","values":[{"name":"Off","value":0},{"name":"On","value":1}]}],
          "globals":[{"name":"cVersion","type":"INT","constant":true,"value":"3"}]}]}"#,
    )
    .unwrap();
    let model = std::sync::Arc::new(SymbolModel::build(&p, &cat));
    let idx = SymbolIndex::build(model.clone(), 0, &IndexOptions::default());
    let r = res(&idx, "PRG.fbSun.xUp").unwrap();
    assert!(r.verified);
    assert_eq!(r.doc.as_deref(), Some("move up"));
    assert_eq!(res(&idx, "PRG.fbSun.aPos[2]").unwrap().type_name, "REAL");
    assert_eq!(
        res(&idx, "PRG.fbSun.nope").unwrap_err().code,
        DiagCode::UnknownMember
    );
    assert!(res(&idx, "WagoAppBuilding.eMode.On").unwrap().verified);
    let g = res(&idx, "WagoAppBuilding.cVersion").unwrap();
    assert_eq!(g.access, Access::ReadOnly(ReadOnlyReason::Constant));
}

#[test]
fn extends_cycles_are_safe() {
    use ObjectKind::*;
    let p = project(&[
        (
            PouFb,
            "FB_A",
            "FUNCTION_BLOCK FB_A EXTENDS FB_B\nVAR a : INT; END_VAR",
        ),
        (
            PouFb,
            "FB_B",
            "FUNCTION_BLOCK FB_B EXTENDS FB_A\nVAR b : INT; END_VAR",
        ),
        (
            Dut,
            "ST_Self",
            "TYPE ST_Self EXTENDS ST_Self : STRUCT x : INT; END_STRUCT END_TYPE",
        ),
        (
            PouProgram,
            "P",
            "PROGRAM P\nVAR fa : FB_A; s : ST_Self; END_VAR",
        ),
    ]);
    let (model, idx) = build(&p);
    assert!(
        model
            .diagnostics
            .iter()
            .any(|d| d.diagnostic.code == DiagCode::InheritanceCycle)
    );
    assert!(res(&idx, "P.fa.a").is_ok());
    assert!(res(&idx, "P.s.x").is_ok());
    // index building terminates
    assert!(idx.len() < 100);
}

#[test]
fn recursive_types_terminate_in_index() {
    use ObjectKind::*;
    let p = project(&[
        (
            Dut,
            "ST_Node",
            "TYPE ST_Node : STRUCT\n  pNext : POINTER TO ST_Node;\n  refSelf : REFERENCE TO ST_Node;\n  v : INT;\nEND_STRUCT\nEND_TYPE",
        ),
        (PouProgram, "P", "PROGRAM P\nVAR n : ST_Node; END_VAR"),
    ]);
    let (_, idx) = build(&p);
    let paths: Vec<&str> = idx.entries().iter().map(|e| e.path.as_str()).collect();
    assert!(idx.find("P.n.v").is_some(), "{paths:?}");
    assert!(idx.find("P.n.pNext").is_some());
    assert!(idx.len() < 50, "{}", idx.len());
    assert_eq!(
        res(&idx, "P.n.pNext^.pNext^.refSelf.v").unwrap().type_name,
        "INT"
    );
}

#[test]
fn local_constant_bounds_and_unfoldable_bounds() {
    use ObjectKind::*;
    let p = project(&[
        (
            PouProgram,
            "P",
            "PROGRAM P\nVAR CONSTANT\n  cN : INT := 2 * 3;\nEND_VAR\nVAR\n  a : ARRAY[0..cN - 1] OF BOOL;\n  b : ARRAY[0..Lib.MAX] OF BOOL;\n  c : ARRAY[E.X..E.Y] OF BOOL;\nEND_VAR",
        ),
        (Dut, "E", "TYPE E : (X := 2, Y) ; END_TYPE"),
    ]);
    let (model, idx) = build(&p);
    assert_eq!(res(&idx, "P.a").unwrap().type_name, "ARRAY[0..5] OF BOOL");
    assert_eq!(res(&idx, "P.b").unwrap().type_name, "ARRAY[0..?] OF BOOL");
    assert_eq!(res(&idx, "P.c").unwrap().type_name, "ARRAY[2..3] OF BOOL");
    assert!(
        model
            .diagnostics
            .iter()
            .any(|d| d.diagnostic.code == DiagCode::NonConstantBound)
    );
    // unknown bound: no bounds check
    assert!(res(&idx, "P.b[1000]").is_ok());
}

#[test]
fn persistent_list_paths_are_not_new_symbols() {
    use ObjectKind::*;
    let p = project(&[
        (PouProgram, "PRG_A", "PROGRAM PRG_A\nVAR x : INT; END_VAR"),
        (
            PersistentGvl,
            "PersistentVars",
            "{attribute 'qualified_only'}\nVAR_GLOBAL PERSISTENT RETAIN\n  // instance path\n  PRG_A.x : INT;\n  yOwn : REAL;\nEND_VAR",
        ),
    ]);
    let (_, idx) = build(&p);
    let g = idx.app().gvl("PersistentVars").unwrap();
    assert_eq!(g.vars.len(), 1);
    assert!(g.vars[0].persistent && g.vars[0].retain);
    assert!(res(&idx, "PersistentVars.yOwn").is_ok());
}

#[test]
fn combined_cts4_file_members_attach_to_owner() {
    use ObjectKind::*;
    let text = "FUNCTION_BLOCK FB_Motor\nVAR_INPUT\n  xOn : BOOL;\nEND_VAR\n// --- implementation ---\nIF xOn THEN\n  ;\nEND_IF\n\n{attribute 'monitoring' := 'call'}\nPROPERTY rSpeed : REAL\nGET\nVAR\nEND_VAR\nrSpeed := 1.0;\nEND_GET\nEND_PROPERTY\n\nPROPERTY rOnlySet : REAL\nSET\nVAR\nEND_VAR\n;\nEND_SET\nEND_PROPERTY\n\nMETHOD Start : BOOL\nVAR_INPUT\n  x : INT;\nEND_VAR\nStart := TRUE;\nEND_METHOD\n\nACTION A_Reset:\nxOn := FALSE;\nEND_ACTION\n";
    let p = project(&[
        (PouFb, "FB_Motor", text),
        (PouProgram, "P", "PROGRAM P\nVAR m : FB_Motor; END_VAR"),
    ]);
    let (model, idx) = build(&p);
    let app = idx.app();
    let id = app.registry.by_name("FB_Motor")[0];
    let d = app.registry.get(id);
    assert_eq!(d.methods, vec!["Start"]);
    assert_eq!(d.actions, vec!["A_Reset"]);
    let speed = res(&idx, "P.m.rSpeed").unwrap();
    assert_eq!(
        speed.access,
        Access::ReadOnly(ReadOnlyReason::GetOnlyProperty)
    );
    let only_set = res(&idx, "P.m.rOnlySet").unwrap();
    assert!(
        only_set
            .warnings
            .iter()
            .any(|w| w.code == DiagCode::PropertyNotMonitored)
    );
    assert!(
        model
            .diagnostics
            .iter()
            .all(|d| d.diagnostic.severity < Severity::Error),
        "{:#?}",
        model.diagnostics
    );
}

#[test]
fn incremental_refresh_reparses_only_changed_objects() {
    let mut src = plant();
    let cat = Catalog::builtin();
    let mut cache = ParseCache::default();
    let m1 = SymbolModel::build_with(&src, &cat, &mut cache, &BuildOptions::default());
    assert_eq!(m1.stats.reused, 0);
    let first = m1.stats.parsed;
    assert!(first > 10);
    // change one declaration (sha1 recomputed because decl_sha1 is absent)
    let o = src.applications[0]
        .objects
        .iter_mut()
        .find(|o| o.name == "GVL")
        .unwrap();
    o.declaration = Some(
        o.declaration
            .clone()
            .unwrap()
            .replace("xRun : BOOL;", "xRun : BOOL; xNew : INT;"),
    );
    let m2 = SymbolModel::build_with(&src, &cat, &mut cache, &BuildOptions::default());
    assert_eq!(m2.stats.parsed, 1);
    assert_eq!(m2.stats.reused, first - 1);
    let idx = SymbolIndex::build(std::sync::Arc::new(m2), 0, &IndexOptions::default());
    assert!(idx.find("GVL.xNew").is_some());
}

#[test]
fn conditional_pragmas_use_defines() {
    use ObjectKind::*;
    let decl = "VAR_GLOBAL\n{IF defined(WITH_PUMP)}\n  xPump : BOOL;\n{ELSE}\n  xNoPump : BOOL;\n{END_IF}\nEND_VAR";
    let p = project(&[(Gvl, "G", decl)]);
    let (_, idx) = build(&p);
    assert!(idx.find("G.xNoPump").is_some());
    assert!(idx.find("G.xPump").is_none());
    let opts = BuildOptions {
        parse: ParseOptions::default().define("WITH_PUMP", ""),
        ..Default::default()
    };
    let m = SymbolModel::build_with(&p, &Catalog::builtin(), &mut ParseCache::default(), &opts);
    let idx = SymbolIndex::build(std::sync::Arc::new(m), 0, &IndexOptions::default());
    assert!(idx.find("G.xPump").is_some());
}
