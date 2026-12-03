//! Property tests: arbitrary input never panics (lexer, parsers, analysis, rewrite, formats).

mod common;
use common::*;
use proptest::prelude::*;
use std::ops::ControlFlow;
use std::sync::OnceLock;
use visusys_symbols::format::{VarTypeInfo, check_format, parse_format};
use visusys_symbols::rewrite::{Occurrence, increment_indices, rewrite_prefix, scan_paths};
use visusys_symbols::*;

const FRAGMENTS: &[&str] = &[
    "VAR",
    "VAR_GLOBAL",
    "VAR_INPUT",
    "END_VAR",
    "CONSTANT",
    "(*",
    "*)",
    "/*",
    "*/",
    "//",
    "{",
    "}",
    "'",
    "\"",
    "$",
    ":",
    ";",
    ":=",
    "=>",
    "ARRAY",
    "[",
    "]",
    "..",
    "*",
    "OF",
    "STRUCT",
    "END_STRUCT",
    "UNION",
    "TYPE",
    "END_TYPE",
    "PROGRAM",
    "FUNCTION_BLOCK",
    "EXTENDS",
    "IMPLEMENTS",
    "METHOD",
    "PROPERTY",
    "GET",
    "SET",
    "END_GET",
    "ACTION",
    "INTERFACE",
    "x",
    "GVL",
    "PLC_PRG",
    "INT",
    "REAL",
    "STRING",
    "STRING(",
    "POINTER TO",
    "REFERENCE TO",
    "AT",
    "%IX1.0",
    "%",
    "16#FF",
    "T#5s",
    "DT#2024-01-01-00:00:00",
    "{attribute 'hide'}",
    "{IF defined(A)}",
    "{ELSE}",
    "{END_IF}",
    "{ELSIF",
    "(",
    ")",
    ".",
    "^",
    ",",
    "\n",
    " ",
    "\t",
    "1",
    "-",
    "+",
    "NOT",
    "AND",
    "OR",
    "MOD",
    "<toggle/tap variable>",
    "%d",
    "%t[",
    "%%",
    "%2.1f",
    "ü",
    "€",
    "\u{0}",
    "\r\n",
    "#",
    "// --- implementation ---",
    "SEL(",
    "E_Mode.Auto",
    "fbPump1",
    "aPumps[",
    "REF=",
];

fn soup() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(FRAGMENTS), 0..60).prop_map(|v| v.concat())
}

fn index() -> &'static SymbolIndex {
    static IDX: OnceLock<SymbolIndex> = OnceLock::new();
    IDX.get_or_init(|| build(&plant_with_owners()).1)
}

fn exercise(s: &str) {
    let _ = lexer::lex(s);
    let p = parse_declaration(s);
    for d in &p.diagnostics {
        assert!(d.span.start <= d.span.end && d.span.end <= s.len(), "{d:?}");
    }
    let _ = parse_declaration_with(s, &ParseOptions::default().define("A", "1"));
    let e = expr::parse_expression(s);
    for d in &e.diagnostics {
        assert!(d.span.end <= s.len());
    }
    let idx = index();
    let a = idx.analyze(s, &ExprContext::write(TypeFilter::Bool).in_visu("vPump"));
    for r in &a.references {
        assert!(r.span.end <= s.len());
    }
    let _ = idx.complete(&CompletionContext::default(), s, 5);
    let _ = idx.complete(
        &CompletionContext {
            purpose: Purpose::Write,
            expected: TypeFilter::Integer,
            visu: Some("vPump".into()),
            include_hidden: true,
        },
        s,
        5,
    );
    let _ = scan_paths(s);
    let _ = rewrite_prefix(s, "PLC_PRG.fbPump1", "PLC_PRG.fbPump2");
    let _ = rewrite_prefix("PLC_PRG.fbPump1.x", s, "y");
    let _ = increment_indices(s, None, Occurrence::All, None, 1);
    let _ = parse_format(s);
    let _ = check_format(
        s,
        Some(VarTypeInfo {
            class: TypeClass::Integer,
            elementary: Some(Elementary::Int),
        }),
    );
    let _ = visusys_symbols::xmlscan::scan(s, |_| ControlFlow::Continue(()));
    let _ = parse_symbols_json(s);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn arbitrary_unicode_never_panics(s in "\\PC{0,200}") {
        exercise(&s);
    }

    #[test]
    fn st_token_soup_never_panics(s in soup()) {
        exercise(&s);
    }

    #[test]
    fn soup_as_project_never_panics(s in soup(), t in soup()) {
        use visusys_symbols::source::ObjectKind::*;
        let p = project_full(
            &[(Gvl, "G", &s), (PouProgram, "P", &t), (Dut, "D", &format!("TYPE D : {s} END_TYPE"))],
            &[("v", &t)],
            &[],
            &[],
        );
        let (model, idx) = build(&p);
        let _ = idx.complete(&CompletionContext::default(), "p.", 10);
        let _ = model.stats.objects;
    }
}

#[test]
fn deep_nesting_does_not_overflow() {
    let deep = "(".repeat(5000) + &")".repeat(5000);
    exercise(&deep);
    let nots = "NOT ".repeat(5000) + "x";
    exercise(&nots);
    let arr = "ARRAY[1..2] OF ".repeat(2000) + "INT";
    let _ = parse_declaration(&format!("VAR a : {arr}; END_VAR"));
    let comments = "(*".repeat(10000);
    exercise(&comments);
}
