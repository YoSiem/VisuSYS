//! Binding-expression analysis, rewriting and format strings against a model.

mod common;
use common::*;
use visusys_symbols::analysis::ValueType;
use visusys_symbols::format::{VarTypeInfo, check_format, default_format};
use visusys_symbols::rewrite::{self, Occurrence};
use visusys_symbols::*;

fn codes(a: &ExprAnalysis) -> Vec<DiagCode> {
    a.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn references_with_spans() {
    let (_, idx) = build(&plant());
    let text = "SEL(GVL.xRun, PLC_PRG.aPumps[GVL.i].rTemp, 16#FF00FF00)";
    let a = idx.analyze(text, &ExprContext::read(TypeFilter::Any));
    let refs: Vec<(&str, bool)> = a
        .references
        .iter()
        .map(|r| (r.text.as_str(), r.in_index))
        .collect();
    assert_eq!(
        refs,
        vec![
            ("GVL.xRun", false),
            ("GVL.i", true),
            ("PLC_PRG.aPumps[GVL.i].rTemp", false)
        ]
    );
    for r in &a.references {
        assert_eq!(r.span.text(text), r.text);
        assert!(r.resolved.is_some());
    }
    assert!(a.is_ok(), "{:?}", a.diagnostics);
}

#[test]
fn type_inference() {
    let (_, idx) = build(&plant());
    let t = |s: &str| idx.analyze(s, &ExprContext::default()).type_name;
    assert_eq!(t("NOT GVL.xRun"), "BOOL");
    assert_eq!(t("PLC_PRG.rTemp > 25.0"), "BOOL");
    assert_eq!(t("PLC_PRG.rTemp * 2"), "REAL");
    assert_eq!(t("GVL.i + 1"), "INT");
    assert_eq!(t("GVL.i + PLC_PRG.rTemp"), "REAL");
    assert_eq!(t("GVL.wStatus AND 16#00FF"), "WORD");
    assert_eq!(
        t("SEL(GVL.xRun, 16#FF00FF00, 16#FFFF0000)"),
        "integer literal"
    );
    assert_eq!(t("SEL(GVL.xRun, GVL.i, 3)"), "INT");
    assert_eq!(t("LIMIT(0, PLC_PRG.rTemp, 100)"), "REAL");
    assert_eq!(t("INT_TO_REAL(GVL.i)"), "REAL");
    assert_eq!(t("TO_STRING(GVL.i)"), "STRING");
    assert_eq!(t("LEN(GVL.sName)"), "INT");
    assert_eq!(t("CONCAT('a', GVL.sName)"), "STRING");
    assert_eq!(t("T#5s + T#1s"), "TIME");
    assert_eq!(t("'text'"), "STRING");
    assert_eq!(t("\"wide\""), "WSTRING");
    assert_eq!(t("E_Mode.Auto"), "E_Mode");
    assert_eq!(t("E_Mode#Manual"), "E_Mode");
    assert_eq!(t("GVL.wStatus.3"), "BOOL");
    assert_eq!(t("<toggle/tap variable>"), "BOOL");
    assert_eq!(t("(PLC_PRG.rTemp)"), "REAL");
    assert_eq!(t("ABS(GVL.i)"), "INT");
    assert_eq!(t("SQRT(PLC_PRG.rTemp)"), "REAL");
}

#[test]
fn expected_type_checks() {
    let (_, idx) = build(&plant());
    let a = idx.analyze("PLC_PRG.rTemp", &ExprContext::read(TypeFilter::Bool));
    assert_eq!(codes(&a), vec![DiagCode::TypeMismatch]);
    assert!(
        idx.analyze("PLC_PRG.rTemp > 1", &ExprContext::read(TypeFilter::Bool))
            .is_ok()
    );
    assert!(
        idx.analyze("GVL.i", &ExprContext::read(TypeFilter::Real))
            .is_ok()
    ); // convertible
    assert!(
        idx.analyze("42", &ExprContext::read(TypeFilter::Numeric))
            .is_ok()
    );
    assert!(
        !idx.analyze("'x'", &ExprContext::read(TypeFilter::Numeric))
            .is_ok()
    );
    assert!(
        idx.analyze(
            "GVL.eMode",
            &ExprContext::read(TypeFilter::Named("e_mode".into()))
        )
        .is_ok()
    );
    // index must be an integer
    let a = idx.analyze(
        "PLC_PRG.aPumps[PLC_PRG.rTemp].xRun",
        &ExprContext::default(),
    );
    assert!(codes(&a).contains(&DiagCode::TypeMismatch));
    // bad operand types
    let a = idx.analyze("GVL.sName + 'x'", &ExprContext::default());
    assert!(codes(&a).contains(&DiagCode::TypeMismatch));
    let a = idx.analyze("NOT PLC_PRG.rTemp", &ExprContext::default());
    assert!(codes(&a).contains(&DiagCode::TypeMismatch));
    let a = idx.analyze("SEL(PLC_PRG.rTemp, 1, 2)", &ExprContext::default());
    assert!(codes(&a).contains(&DiagCode::TypeMismatch));
}

#[test]
fn unknown_symbols_and_members() {
    let (_, idx) = build(&plant());
    let a = idx.analyze(
        "GVL.xRunn OR PLC_PRG.fbPump1.xNope",
        &ExprContext::default(),
    );
    assert_eq!(
        codes(&a),
        vec![DiagCode::UnknownMember, DiagCode::UnknownMember]
    );
    assert_eq!(
        a.diagnostics[0]
            .span
            .text("GVL.xRunn OR PLC_PRG.fbPump1.xNope"),
        "xRunn"
    );
    let a = idx.analyze("nothing + 1", &ExprContext::default());
    assert_eq!(codes(&a), vec![DiagCode::UnknownSymbol]);
    let a = idx.analyze("FOO(1)", &ExprContext::default());
    assert_eq!(codes(&a), vec![DiagCode::UnknownFunction]);
    let a = idx.analyze("GVL", &ExprContext::default());
    assert_eq!(codes(&a), vec![DiagCode::NotAValue]);
    let a = idx.analyze("E_Mode", &ExprContext::default());
    assert_eq!(codes(&a), vec![DiagCode::NotAValue]);
}

#[test]
fn write_target_rules() {
    let (_, idx) = build(&plant());
    let w = |s: &str| idx.analyze(s, &ExprContext::write(TypeFilter::Any));
    assert!(w("PLC_PRG.fbPump1.xEnable").is_ok());
    assert!(w("(PLC_PRG.rTemp)").is_ok());
    assert_eq!(
        codes(&w("GVL_Const.cMaxPumps")),
        vec![DiagCode::NotWritable]
    );
    assert_eq!(codes(&w("PLC_PRG.cLimit")), vec![DiagCode::NotWritable]);
    assert_eq!(codes(&w("PLC_PRG.rTemp + 1")), vec![DiagCode::NotAnLvalue]);
    assert_eq!(codes(&w("5")), vec![DiagCode::NotAnLvalue]);
    assert_eq!(codes(&w("E_Mode.Auto")), vec![DiagCode::NotAnLvalue]);
    let a = idx.analyze(
        "sTitle",
        &ExprContext::write(TypeFilter::Any).in_visu("vPump"),
    );
    assert_eq!(codes(&a), vec![DiagCode::NotWritable]);
    assert!(a.diagnostics[0].message.contains("VAR_INPUT"));
    assert!(
        idx.analyze(
            "fbPump.xEnable",
            &ExprContext::write(TypeFilter::Bool).in_visu("vPump")
        )
        .is_ok()
    );
    assert!(w("<toggle/tap variable>").is_ok());
}

#[test]
fn syntax_errors_still_extract_references() {
    let (_, idx) = build(&plant());
    let a = idx.analyze("GVL.xRun AND AND PLC_PRG.rTemp >", &ExprContext::default());
    assert!(codes(&a).contains(&DiagCode::ExpressionSyntax));
    let texts: Vec<&str> = a.references.iter().map(|r| r.text.as_str()).collect();
    assert!(texts.contains(&"GVL.xRun"));
    assert!(texts.contains(&"PLC_PRG.rTemp"), "{texts:?}");
    let a = idx.analyze("", &ExprContext::default());
    assert!(!a.is_ok());
    assert_eq!(a.value_type, ValueType::Unknown);
}

#[test]
fn opaque_paths_are_warnings_not_errors() {
    use visusys_symbols::source::ObjectKind;
    let p = project_full(
        &[(
            ObjectKind::PouProgram,
            "P",
            "PROGRAM P\nVAR fb : WagoAppX.FbThing; END_VAR",
        )],
        &[],
        &[lib("WagoAppX", "WagoAppX", true)],
        &[],
    );
    let (_, idx) = build(&p);
    let a = idx.analyze("P.fb.xOut", &ExprContext::read(TypeFilter::Bool));
    assert!(a.is_ok(), "{:?}", a.diagnostics);
    assert_eq!(codes(&a), vec![DiagCode::Unverified]);
    assert!(!a.references[0].resolved.as_ref().unwrap().verified);
}

#[test]
fn rewrite_for_duplicate_with_increment() {
    let (_, idx) = build(&plant());
    let src = "PLC_PRG.fbPump1.xRunning AND NOT PLC_PRG.fbPump1.stData.xErr (* PLC_PRG.fbPump1 *)";
    let r = rewrite::increment_name_suffix(src, "PLC_PRG.fbPump1", 1).unwrap();
    assert_eq!(
        r.text,
        "PLC_PRG.fbPump2.xRunning AND NOT PLC_PRG.fbPump2.stData.xErr (* PLC_PRG.fbPump1 *)"
    );
    assert!(
        idx.analyze(&r.text, &ExprContext::read(TypeFilter::Bool))
            .is_ok()
    );
    let r = rewrite::increment_indices(
        "PLC_PRG.aPumps[1].rTemp",
        Some("PLC_PRG.aPumps"),
        Occurrence::First,
        None,
        3,
    );
    assert_eq!(r.text, "PLC_PRG.aPumps[4].rTemp");
    // the result can be validated against the model: index 5 is out of range
    let r = rewrite::increment_indices(&r.text, None, Occurrence::All, None, 1);
    let a = idx.analyze(&r.text, &ExprContext::default());
    assert_eq!(codes(&a), vec![DiagCode::IndexOutOfBounds]);
}

#[test]
fn format_strings_against_resolved_types() {
    let (_, idx) = build(&plant());
    let info = |path: &str| {
        let a = idx.analyze(path, &ExprContext::default());
        let r = a.references[0].resolved.clone().unwrap();
        let el = match idx.app().unalias(&r.ty) {
            Ty::Elem(e) => Some(*e),
            _ => None,
        };
        VarTypeInfo {
            class: r.class,
            elementary: el,
        }
    };
    assert!(check_format("Temp %2.1f °C", Some(info("PLC_PRG.rTemp"))).is_empty());
    assert!(!check_format("Temp %d", Some(info("GVL.sName"))).is_empty());
    assert_eq!(default_format(info("GVL.sName"), false), "%s");
    assert_eq!(default_format(info("GVL.i"), false), "%d");
    assert_eq!(
        default_format(info("PLC_PRG.fbPump1.tonDelay.ET"), false),
        "%t[HH:mm:ss]"
    );
    assert_eq!(default_format(info("GVL.eMode"), false), "%d");
}
