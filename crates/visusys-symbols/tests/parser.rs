//! Declaration parser: one test per grammar feature plus error recovery.

use visusys_symbols::ast::*;
use visusys_symbols::*;

fn ok(text: &str) -> ParsedDecl {
    let p = parse_declaration(text);
    let errs: Vec<_> = p
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "unexpected errors for:\n{text}\n{errs:#?}");
    p
}

fn vars(u: &DeclUnit) -> Vec<(String, String)> {
    u.vars()
        .map(|(_, v)| (v.name.text.clone(), v.ty.to_string()))
        .collect()
}

#[test]
fn program_with_sections_and_qualifiers() {
    let p = ok(
        "PROGRAM PLC_PRG\nVAR_INPUT\n  a : INT;\nEND_VAR\nVAR_OUTPUT b : BOOL; END_VAR\nVAR_IN_OUT c : REAL; END_VAR\nVAR_IN_OUT CONSTANT d : STRING; END_VAR\nVAR RETAIN e : INT; END_VAR\nVAR PERSISTENT RETAIN f : INT; END_VAR\nVAR CONSTANT g : INT := 5; END_VAR\nVAR_TEMP h : INT; END_VAR\nVAR_STAT i : INT; END_VAR\nVAR_INST j : INT; END_VAR\nVAR_EXTERNAL k : INT; END_VAR\n",
    );
    let u = &p.units[0];
    assert_eq!(u.kind, UnitKind::Program);
    assert_eq!(u.name_text(), "PLC_PRG");
    let kinds: Vec<VarKind> = u.sections.iter().map(|s| s.kind).collect();
    use VarKind::*;
    assert_eq!(
        kinds,
        vec![
            Input, Output, InOut, InOut, Var, Var, Var, Temp, Stat, Inst, External
        ]
    );
    assert!(u.sections[3].constant);
    assert!(u.sections[4].retain && !u.sections[4].persistent);
    assert!(u.sections[5].retain && u.sections[5].persistent);
    assert!(u.sections[6].constant);
    assert_eq!(u.sections[6].vars[0].init.as_deref(), Some("5"));
}

#[test]
fn fb_header_with_modifiers_extends_implements() {
    let p = ok(
        "FUNCTION_BLOCK PUBLIC FINAL FB_Pump EXTENDS Lib.FB_Base IMPLEMENTS I_A, Lib.I_B\nVAR_INPUT x : BOOL; END_VAR",
    );
    let u = &p.units[0];
    assert_eq!(u.kind, UnitKind::FunctionBlock);
    assert_eq!(u.modifiers, vec!["PUBLIC", "FINAL"]);
    assert_eq!(u.extends[0].text(), "Lib.FB_Base");
    assert_eq!(
        u.implements.iter().map(|q| q.text()).collect::<Vec<_>>(),
        vec!["I_A", "Lib.I_B"]
    );
    let p = ok("FUNCTION_BLOCK ABSTRACT FB_A\n");
    assert_eq!(p.units[0].modifiers, vec!["ABSTRACT"]);
}

#[test]
fn function_method_property_interface_action_headers() {
    let p = ok("FUNCTION F_Add : DINT\nVAR_INPUT a, b : DINT; END_VAR");
    assert_eq!(p.units[0].kind, UnitKind::Function);
    assert_eq!(p.units[0].return_type.as_ref().unwrap().to_string(), "DINT");
    assert_eq!(vars(&p.units[0]).len(), 2);
    let p = ok("METHOD PROTECTED ABSTRACT M_Do : WagoTypes.eResult\nVAR_INPUT x : INT; END_VAR");
    let u = &p.units[0];
    assert_eq!(u.kind, UnitKind::Method);
    assert_eq!(u.modifiers, vec!["PROTECTED", "ABSTRACT"]);
    assert_eq!(
        u.return_type.as_ref().unwrap().to_string(),
        "WagoTypes.eResult"
    );
    let p = ok("{attribute 'monitoring' := 'variable'}\nPROPERTY PUBLIC rFlow : REAL");
    let u = &p.units[0];
    assert_eq!(u.kind, UnitKind::Property);
    assert_eq!(
        find_attr(&u.attributes, "monitoring")
            .unwrap()
            .value
            .as_deref(),
        Some("variable")
    );
    let p = ok("INTERFACE I_Pump EXTENDS I_Base, I_Other");
    assert_eq!(p.units[0].kind, UnitKind::Interface);
    assert_eq!(p.units[0].extends.len(), 2);
    let p = ok("ACTION ResetAll\n\n// --- implementation ---\n\nx := 0;\nIF a THEN b := 1; END_IF");
    assert_eq!(p.units[0].kind, UnitKind::Action);
    assert!(p.units[0].has_implementation);
}

#[test]
fn name_lists_addresses_and_initialisers() {
    let p = ok(
        "VAR_GLOBAL\n  a, b, c : INT := 3;\n  xIn AT %IX1.2 : BOOL;\n  wOut AT %QW4 : WORD;\n  xAny AT %I* : BOOL;\n  st : ST_X := (a := 1, b := (c := 2));\n  arr : ARRAY[1..3] OF INT := [1, 2(5)];\n  fb : TON := (PT := T#5s);\n  s : STRING := 'it''s; not the end';\n  r : REAL := -1.5E3;\n  multi : INT :=\n     1 +\n     2;\nEND_VAR",
    );
    let u = &p.units[0];
    let names: Vec<&str> = u.vars().map(|(_, v)| v.name.text.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "a", "b", "c", "xIn", "wOut", "xAny", "st", "arr", "fb", "s", "r", "multi"
        ]
    );
    let v: Vec<&VarDecl> = u.vars().map(|(_, v)| v).collect();
    assert_eq!(v[2].init.as_deref(), Some("3"));
    assert_eq!(v[3].address.as_deref(), Some("%IX1.2"));
    assert_eq!(v[5].address.as_deref(), Some("%I*"));
    assert_eq!(v[6].init.as_deref(), Some("(a := 1, b := (c := 2))"));
    assert_eq!(v[7].init.as_deref(), Some("[1, 2(5)]"));
    assert_eq!(v[8].init.as_deref(), Some("(PT := T#5s)"));
    assert_eq!(v[11].init.as_deref(), Some("1 +\n     2"));
    assert!(v[11].init_expr.is_some());
}

#[test]
fn all_type_forms() {
    let p = ok(
        "VAR\n  a : BOOL;\n  b : STRING(80);\n  c : WSTRING[GVL.cLen];\n  d : ARRAY[0..GVL.cMax - 1, 1..2] OF ARRAY[1..2] OF REAL;\n  e : ARRAY[*] OF INT;\n  f : POINTER TO ST_X;\n  g : REFERENCE TO FB_Y;\n  h : INT (0..100);\n  i : Lib.Ns.T_Z;\n  j : (Red, Green := 5, Blue) DINT;\n  k : FB_Init(1, 'x');\n  l : TIME_OF_DAY;\n  m : __XWORD;\nEND_VAR",
    );
    let types: Vec<String> = p.units[0].vars().map(|(_, v)| v.ty.to_string()).collect();
    assert_eq!(
        types,
        vec![
            "BOOL",
            "STRING(80)",
            "WSTRING(GVL.cLen)",
            "ARRAY[0..GVL.cMax-1, 1..2] OF ARRAY[1..2] OF REAL",
            "ARRAY[*] OF INT",
            "POINTER TO ST_X",
            "REFERENCE TO FB_Y",
            "INT(0..100)",
            "Lib.Ns.T_Z",
            "(Red, Green, Blue) DINT",
            "FB_Init",
            "TIME_OF_DAY",
            "__XWORD",
        ]
    );
    match &p.units[0].sections[0].vars[10].ty {
        TypeExpr::Named { args, .. } => assert_eq!(args.as_deref(), Some("(1, 'x')")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn duts_struct_union_enum_alias_extends() {
    let p = ok(
        "{attribute 'pack_mode' := '1'}\nTYPE ST_B EXTENDS ST_A :\nSTRUCT\n  x : INT; // the x\n  y : REAL;\nEND_STRUCT\nEND_TYPE\n",
    );
    let t = &p.units[0].types[0];
    assert_eq!(t.name.text, "ST_B");
    assert_eq!(t.extends[0].text(), "ST_A");
    assert_eq!(
        find_attr(&t.attributes, "pack_mode")
            .unwrap()
            .value
            .as_deref(),
        Some("1")
    );
    match &t.body {
        TypeBody::Struct { members } => {
            assert_eq!(members.len(), 2);
            assert_eq!(members[0].doc.as_deref(), Some("the x"));
        }
        other => panic!("{other:?}"),
    }
    let p = ok("TYPE U_Bits : UNION\n  b : BYTE;\n  x : ARRAY[0..7] OF BOOL;\nEND_UNION\nEND_TYPE");
    assert!(matches!(p.units[0].types[0].body, TypeBody::Union { .. }));
    let p = ok(
        "{attribute 'qualified_only'}\n{attribute 'strict'}\nTYPE E_Mode :\n(\n  Idle := 0,  // idle\n  Run,\n  {attribute 'hide'}\n  Secret := 16#FF\n) UINT := Idle;\nEND_TYPE",
    );
    let t = &p.units[0].types[0];
    assert_eq!(t.attributes.len(), 2);
    match &t.body {
        TypeBody::Enum {
            values,
            base,
            default,
        } => {
            assert_eq!(values.len(), 3);
            assert_eq!(values[0].doc.as_deref(), Some("idle"));
            assert_eq!(values[2].attributes[0].name, "hide");
            assert_eq!(base.as_ref().unwrap().to_string(), "UINT");
            assert_eq!(default.as_deref(), Some("Idle"));
        }
        other => panic!("{other:?}"),
    }
    let p = ok("TYPE T_Alias : ARRAY[1..4] OF REAL; END_TYPE");
    assert!(matches!(&p.units[0].types[0].body, TypeBody::Alias { .. }));
    let p = ok("TYPE T_Sub : INT (-10..10) := 0; END_TYPE");
    match &p.units[0].types[0].body {
        TypeBody::Alias { ty, init } => {
            assert_eq!(ty.to_string(), "INT(-10..10)");
            assert_eq!(init.as_deref(), Some("0"));
        }
        other => panic!("{other:?}"),
    }
    // several types in one TYPE block (IEC style)
    let p = ok("TYPE\n  A : INT;\n  B : (X, Y);\nEND_TYPE");
    assert_eq!(p.units[0].types.len(), 2);
}

#[test]
fn gvl_and_persistent_list() {
    let p = ok(
        "(* cds-text-sync: TypeGuid=\"{261bd6e6-249c-4232-bb6f-84c2fbeef430}\" *)\n{attribute 'qualified_only'}\nVAR_GLOBAL PERSISTENT RETAIN\n  // instance path\n  PLC_PRG.fb.x : INT;\n  y : REAL;\nEND_VAR",
    );
    let u = &p.units[0];
    assert_eq!(u.kind, UnitKind::Variables);
    assert!(u.has_attr("qualified_only"));
    let v: Vec<&VarDecl> = u.vars().map(|(_, v)| v).collect();
    assert_eq!(v[0].path.len(), 3);
    assert_eq!(v[0].name.text, "x");
    assert_eq!(v[0].doc.as_deref(), Some("instance path"));
    let p = ok("VAR_CONFIG\n  PLC_PRG.fb.xIn AT %IX0.1 : BOOL;\nEND_VAR");
    assert_eq!(p.units[0].sections[0].kind, VarKind::Config);
}

#[test]
fn comments_nested_and_docs() {
    let src = "VAR_GLOBAL // section comment\n  (* leading (* nested *) doc *)\n  a : INT; // trailing\n  /* c style */ b : INT;\n  c : INT; (* t1 *) // t2\nEND_VAR";
    let p = ok(src);
    let v: Vec<&VarDecl> = p.units[0].vars().map(|(_, v)| v).collect();
    assert_eq!(
        v[0].doc.as_deref(),
        Some("leading (* nested *) doc\ntrailing")
    );
    assert_eq!(v[1].doc.as_deref(), Some("c style"));
    assert_eq!(v[2].doc.as_deref(), Some("t1\nt2"));
}

#[test]
fn attributes_attach_to_next_declaration() {
    let p = ok(
        "VAR\n  {attribute 'hide'}\n  a : INT;\n  b : INT;\n  {attribute 'displaymode' := 'hex'} {attribute 'symbol' := 'none'}\n  c : WORD;\nEND_VAR",
    );
    let v: Vec<&VarDecl> = p.units[0].vars().map(|(_, v)| v).collect();
    assert_eq!(v[0].attributes[0].name, "hide");
    assert!(v[1].attributes.is_empty());
    assert_eq!(v[2].attributes.len(), 2);
    assert_eq!(v[2].attributes[0].value.as_deref(), Some("hex"));
}

#[test]
fn conditional_pragmas() {
    let src = "VAR_GLOBAL\n{IF defined(A)}\n  a : INT;\n{ELSIF defined(B) AND NOT defined(C)}\n  b : INT;\n{ELSE}\n  c : INT;\n{END_IF}\n{IF hasvalue(MODE, '2')} m2 : INT; {END_IF}\n{IF defined(variable: x)} v : INT; {END_IF}\nEND_VAR";
    let names = |opts: &ParseOptions| -> Vec<String> {
        parse_declaration_with(src, opts).units[0]
            .vars()
            .map(|(_, v)| v.name.text.clone())
            .collect()
    };
    assert_eq!(names(&ParseOptions::default()), vec!["c"]);
    assert_eq!(names(&ParseOptions::default().define("a", "")), vec!["a"]);
    assert_eq!(names(&ParseOptions::default().define("B", "")), vec!["b"]);
    assert_eq!(
        names(&ParseOptions::default().define("B", "").define("C", "")),
        vec!["c"]
    );
    assert_eq!(
        names(&ParseOptions::default().define("MODE", "2")),
        vec!["c", "m2"]
    );
    let p = parse_declaration(src);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::UnevaluableCondition)
    );
    // {define} inside the text
    let p = ok("{define X}\nVAR {IF defined(X)} a : INT; {END_IF} END_VAR");
    assert_eq!(p.units[0].sections[0].vars.len(), 1);
    // unbalanced
    let p = parse_declaration("VAR {IF defined(X)} a : INT; END_VAR");
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::UnbalancedConditional)
    );
}

#[test]
fn pragma_messages_and_regions() {
    let p = parse_declaration(
        "VAR\n{region \"Inputs\"}\n  a : INT;\n{endregion}\n{warning 'check this'}\n  b : INT;\nEND_VAR",
    );
    assert_eq!(p.units[0].sections[0].vars.len(), 2);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::PragmaWarning && d.message == "check this")
    );
}

#[test]
fn cts4_combined_layout() {
    let src = "FUNCTION_BLOCK FB_M\nVAR_INPUT x : BOOL; END_VAR\n// --- implementation ---\nx := NOT x;\n\nMETHOD M1 : INT\nVAR_INPUT a : INT; END_VAR\nM1 := a;\nEND_METHOD\n\nPROPERTY P1 : REAL\nGET\nVAR END_VAR\nP1 := 1;\nEND_GET\nSET\nVAR END_VAR\n;\nEND_SET\nEND_PROPERTY\n\nACTION A1:\nx := TRUE;\nEND_ACTION\n";
    let p = ok(src);
    let kinds: Vec<(UnitKind, &str, Option<&str>)> = p
        .units
        .iter()
        .map(|u| (u.kind, u.name_text(), u.owner.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            (UnitKind::FunctionBlock, "FB_M", None),
            (UnitKind::Method, "M1", Some("FB_M")),
            (UnitKind::Property, "P1", Some("FB_M")),
            (UnitKind::Getter, "Get", Some("P1")),
            (UnitKind::Setter, "Set", Some("P1")),
            (UnitKind::Action, "A1", Some("FB_M")),
        ]
    );
    assert!(p.units[0].has_implementation);
}

#[test]
fn cts3_accessor_file_with_implementation() {
    let p = ok("VAR\nEND_VAR\n\n// --- implementation ---\n\nThis^._x := x;");
    assert_eq!(p.units[0].kind, UnitKind::Variables);
}

#[test]
fn full_text_export_end_keywords() {
    let p = ok(
        "FUNCTION_BLOCK FB_X\nVAR a : INT; END_VAR\na := 1;\nEND_FUNCTION_BLOCK\nPROGRAM P\nVAR b : FB_X; END_VAR\nEND_PROGRAM",
    );
    assert_eq!(p.units.len(), 2);
    assert_eq!(p.units[1].kind, UnitKind::Program);
}

#[test]
fn multi_line_strings() {
    let p = ok("VAR\n  s : STRING(500) := '{\n   \"a\": 1 }';\n  t : STRING;\nEND_VAR");
    assert_eq!(p.units[0].sections[0].vars.len(), 2);
}

// ---------------------------------------------------------------------------
// error recovery

fn names_of(p: &ParsedDecl) -> Vec<String> {
    p.units
        .iter()
        .flat_map(|u| u.vars().map(|(_, v)| v.name.text.clone()))
        .collect()
}

#[test]
fn recovers_missing_semicolon_and_type() {
    let p =
        parse_declaration("VAR\n  a : INT\n  b : REAL;\n  c : ;\n  d INT;\n  e : BOOL;\nEND_VAR");
    assert_eq!(names_of(&p), vec!["a", "b", "c", "d", "e"]);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::MissingToken)
    );
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::IncompleteDeclaration)
    );
}

#[test]
fn missing_semicolon_before_end_var_is_only_info() {
    let p = parse_declaration("VAR_IN_OUT\n  typX : Lib.typX\nEND_VAR");
    assert_eq!(names_of(&p), vec!["typX"]);
    assert!(p.diagnostics.iter().all(|d| d.severity == Severity::Info));
}

#[test]
fn recovers_missing_end_var() {
    let p = parse_declaration("PROGRAM P\nVAR\n  a : INT;\nVAR_INPUT\n  b : INT;\nEND_VAR");
    assert_eq!(names_of(&p), vec!["a", "b"]);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::MissingToken)
    );
    let p = parse_declaration("VAR\n  a : INT;\n  b : INT;");
    assert_eq!(names_of(&p), vec!["a", "b"]);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::UnclosedBlock)
    );
}

#[test]
fn recovers_garbage_lines() {
    let p = parse_declaration(
        "VAR\n  a : INT;\n  ??? garbage here ;\n  12 : INT;\n  b : ARRAY[1..] OF INT;\n  c : BOOL;\nEND_VAR",
    );
    let n = names_of(&p);
    assert!(
        n.contains(&"a".to_string()) && n.contains(&"c".to_string()),
        "{n:?}"
    );
    assert!(!p.diagnostics.is_empty());
}

#[test]
fn recovers_broken_types_and_enums() {
    let p = parse_declaration("TYPE E : (A, B, ; END_TYPE\nTYPE S : STRUCT a : INT; END_TYPE");
    assert!(!p.diagnostics.is_empty());
    assert!(!p.units.is_empty());
    let p = parse_declaration(
        "TYPE S :\nSTRUCT\n  a : INT;\n  b ARRAY[1..2] OF INT;\n  c : REAL;\nEND_STRUCT\nEND_TYPE",
    );
    match &p.units[0].types[0].body {
        TypeBody::Struct { members } => {
            let n: Vec<&str> = members.iter().map(|m| m.name.text.as_str()).collect();
            assert!(n.contains(&"a") && n.contains(&"c"), "{n:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn unterminated_comment_keeps_previous_declarations() {
    let p = parse_declaration("VAR\n  a : INT;\n  (* oops\n  b : INT;\nEND_VAR");
    assert_eq!(names_of(&p), vec!["a"]);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::UnterminatedComment)
    );
}

#[test]
fn empty_and_whitespace_texts() {
    assert!(parse_declaration("").units.is_empty());
    assert!(parse_declaration("   \n\t ").units.is_empty());
    let p = parse_declaration("// only a comment");
    assert!(p.units.is_empty());
    let p = parse_declaration("x := 1;");
    assert!(p.units.is_empty());
    assert!(!p.diagnostics.is_empty());
}

#[test]
fn header_without_name() {
    let p = parse_declaration("PROGRAM\nVAR a : INT; END_VAR");
    assert_eq!(p.units[0].kind, UnitKind::Program);
    assert_eq!(names_of(&p), vec!["a"]);
    assert!(
        p.diagnostics
            .iter()
            .any(|d| d.code == DiagCode::IncompleteDeclaration)
    );
}

#[test]
fn spans_point_into_the_text() {
    let src = "VAR\n  myVar : INT;\nEND_VAR";
    let p = ok(src);
    let v = &p.units[0].sections[0].vars[0];
    assert_eq!(v.name.span.text(src), "myVar");
    assert_eq!(v.span.text(src), "myVar : INT;");
}
