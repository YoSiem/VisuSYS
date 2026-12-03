//! `lint` and the binding check behind `symbols check`.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde_json::{Value, json};
use visusys_edit::Scope;
use visusys_edit::lint::{
    self, Finding, Level, LintContext, LintOptions, LintReport, TextMeasurer,
};
use visusys_model::Document;
use visusys_symbols::SymbolIndex;

use super::{Work, load_work, page_of, paths, serialize};
use crate::cli::LintArgs;
use crate::cmd::symbols::{build, load_source};
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Kind};
use crate::output::{style, table};

/// The rules `symbols check` runs (the binding rules of the lint engine).
pub const BINDING_RULES: [&str; 4] = [
    "binding-syntax",
    "binding-unknown-symbol",
    "binding-type-mismatch",
    "binding-not-writable",
];

fn needs_text(n: lint::Needs) -> String {
    let mut v = Vec::new();
    if n.symbols {
        v.push("symbols");
    }
    if n.measurer {
        v.push("text measurement");
    }
    if n.visu_list {
        v.push("visualization list");
    }
    v.join(", ")
}

/// Parses `--rule ID=LEVEL` overrides (unknown ids are refused).
pub fn parse_levels(raw: &[String]) -> anyhow::Result<BTreeMap<String, Level>> {
    let ids: Vec<&'static str> = lint::all_rules().iter().map(|r| r.id()).collect();
    let mut m = BTreeMap::new();
    for r in raw {
        let (id, lv) = r.split_once('=').ok_or_else(|| {
            errors::input_hint(
                format!("--rule {r:?}: expected ID=LEVEL"),
                "e.g. --rule element-covered=off --rule binding-type-mismatch=error",
            )
        })?;
        let id = id.trim();
        if !ids.contains(&id) {
            return Err(errors::input_hint(
                format!("unknown lint rule {id:?}"),
                "list the rules with `visusys-cli lint --list-rules`",
            ));
        }
        let level = Level::parse(lv).ok_or_else(|| {
            errors::input(format!(
                "--rule {r:?}: level must be off, info, warn or error"
            ))
        })?;
        m.insert(id.to_string(), level);
    }
    Ok(m)
}

#[cfg(all(feature = "render", windows))]
fn measurer() -> Option<Box<dyn TextMeasurer>> {
    super::measure::GdipMeasurer::new().map(|m| Box::new(m) as Box<dyn TextMeasurer>)
}

#[cfg(not(all(feature = "render", windows)))]
fn measurer() -> Option<Box<dyn TextMeasurer>> {
    None
}

/// Runs the lint engine.
pub fn run_lint(
    doc: &Document,
    symbols: Option<&SymbolIndex>,
    measurer: Option<&dyn TextMeasurer>,
    complete: bool,
    levels: &BTreeMap<String, Level>,
    scope: Option<Scope>,
) -> LintReport {
    let cx = LintContext {
        doc,
        symbols,
        measurer,
        document_is_complete: complete,
    };
    lint::run(
        &cx,
        &LintOptions {
            levels: levels.clone(),
            scope,
        },
    )
}

/// JSON of one finding.
pub fn finding_json(f: &Finding, path: Option<&String>) -> Value {
    json!({
        "rule": f.rule,
        "level": f.level.name(),
        "page": f.page_name,
        "element": f.element_name,
        "path": path,
        "location": f.location,
        "message": f.message,
        "fix": f.fix.as_ref().map(|x| x.label.clone()),
    })
}

fn level_cell(l: Level) -> String {
    match l {
        Level::Error => "error".to_string(),
        Level::Warning => "warning".to_string(),
        other => other.name().to_string(),
    }
}

fn list_rules(ctx: &Ctx) -> anyhow::Result<()> {
    let rules = lint::all_rules();
    let v = json!(
        rules
            .iter()
            .map(|r| json!({
                "id": r.id(),
                "default": r.default_level().name(),
                "needs": needs_text(r.needs()),
                "description": r.description(),
            }))
            .collect::<Vec<_>>()
    );
    ctx.out.emit(&v, || {
        let rows: Vec<Vec<String>> = rules
            .iter()
            .map(|r| {
                vec![
                    r.id().to_string(),
                    r.default_level().name().to_string(),
                    needs_text(r.needs()),
                    r.description().to_string(),
                ]
            })
            .collect();
        table(&["rule", "default", "needs", "description"], &rows)
    });
    Ok(())
}

pub fn run(ctx: &Ctx, a: LintArgs) -> anyhow::Result<()> {
    if a.list_rules {
        return list_rules(ctx);
    }
    let file = a
        .file
        .clone()
        .ok_or_else(|| errors::input("give the file to lint"))?;
    let levels = parse_levels(&a.rule)?;
    let mut w: Work = load_work(ctx, &file)?;
    let index = match &a.symbols {
        Some(p) => Some(build(&load_source(p)?).1),
        None => None,
    };
    let scope = match &a.page {
        Some(p) => Some(Scope::Page(page_of(&w.doc, Some(p))?)),
        None => None,
    };
    let meas = if a.no_measure { None } else { measurer() };
    let out_target = if a.fix {
        match (&a.output, a.in_place) {
            (Some(o), _) => {
                if input::same_file(&file, o) {
                    return Err(errors::input_hint(
                        "output is the input file",
                        "use --in-place to overwrite the input",
                    ));
                }
                Some((o.clone(), input::kind_for_output(o)?))
            }
            (None, true) if w.kind != Kind::DumpFolder => Some((file.clone(), w.kind)),
            (None, true) => {
                return Err(errors::input(
                    "a clipboard dump folder cannot be fixed in place",
                ));
            }
            (None, false) => return Err(errors::input("--fix needs -o <file> or --in-place")),
        }
    } else {
        None
    };
    // apply fixes one at a time and re-lint (fixes are computed against the
    // current document)
    let mut fixed: Vec<Value> = Vec::new();
    if a.fix {
        let mut tried: HashSet<(String, String, String, String)> = HashSet::new();
        for _ in 0..1000 {
            let rep = run_lint(
                &w.doc,
                index.as_ref(),
                meas.as_deref(),
                a.complete,
                &levels,
                scope.clone(),
            );
            let next = rep.findings.iter().find(|f| {
                f.fix.is_some()
                    && !tried.contains(&(
                        f.rule.to_string(),
                        f.element_name.clone(),
                        f.location.clone(),
                        f.message.clone(),
                    ))
            });
            let Some(f) = next else { break };
            tried.insert((
                f.rule.to_string(),
                f.element_name.clone(),
                f.location.clone(),
                f.message.clone(),
            ));
            let fix = f.fix.clone().expect("checked above");
            let mut j = finding_json(f, None);
            match fix.plan.apply(&mut w.doc) {
                Ok(_) => j["applied"] = json!(true),
                Err(e) => {
                    j["applied"] = json!(false);
                    j["error"] = json!(e.to_string());
                }
            }
            fixed.push(j);
        }
    }
    let rep = run_lint(
        &w.doc,
        index.as_ref(),
        meas.as_deref(),
        a.complete,
        &levels,
        scope,
    );
    let mut written = None;
    if let Some((p, k)) = out_target {
        let bytes = serialize(&w.doc, k, None)?;
        input::write_file(&p, &bytes)?;
        written = Some(p);
    }
    let pmap = paths(&w.doc);
    let counts: BTreeMap<&str, usize> = rep.findings.iter().fold(BTreeMap::new(), |mut m, f| {
        *m.entry(f.level.name()).or_insert(0) += 1;
        m
    });
    let problems = rep
        .findings
        .iter()
        .filter(|f| f.level >= Level::Warning)
        .count();
    let v = json!({
        "file": file,
        "symbols": a.symbols,
        "findings": rep.findings.iter().map(|f| finding_json(f, f.element.and_then(|e| pmap.get(&e)))).collect::<Vec<_>>(),
        "counts": counts,
        "by_rule": rep.counts(),
        "skipped": rep.skipped.iter().map(|(r, why)| json!({ "rule": r, "reason": why })).collect::<Vec<_>>(),
        "fixed": fixed,
        "written": written,
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        if !rep.findings.is_empty() {
            let rows: Vec<Vec<String>> = rep
                .findings
                .iter()
                .map(|f| {
                    vec![
                        level_cell(f.level),
                        f.rule.to_string(),
                        f.page_name.clone(),
                        f.element_name.clone(),
                        f.location.clone(),
                        match &f.fix {
                            Some(x) => format!("{} (fix: {})", f.message, x.label),
                            None => f.message.clone(),
                        },
                    ]
                })
                .collect();
            s.push_str(&table(
                &["level", "rule", "page", "element", "location", "message"],
                &rows,
            ));
        }
        for f in &fixed {
            s.push_str(&format!(
                "{} {} {}: {}\n",
                if f["applied"] == true {
                    style::ok("fixed")
                } else {
                    style::err("fix failed")
                },
                f["rule"].as_str().unwrap_or(""),
                f["element"].as_str().unwrap_or(""),
                f["fix"].as_str().unwrap_or("")
            ));
        }
        for (r, why) in &rep.skipped {
            s.push_str(&style::dim(&format!("skipped {r}: {why}\n")));
        }
        s.push_str(&format!(
            "{} finding(s): {} error, {} warning, {} info\n",
            rep.findings.len(),
            counts.get("error").unwrap_or(&0),
            counts.get("warning").unwrap_or(&0),
            counts.get("info").unwrap_or(&0)
        ));
        if let Some(p) = &written {
            s.push_str(&format!("wrote {}\n", p.display()));
        }
        s
    });
    if problems > 0 {
        return Err(errors::check(format!(
            "{problems} lint finding(s) at warning or error level"
        )));
    }
    Ok(())
}

/// `symbols check`: the four binding rules of the lint engine.
pub fn binding_check(
    ctx: &Ctx,
    file: &Path,
    symbols: &Path,
    page: Option<&str>,
    all: bool,
) -> anyhow::Result<()> {
    let index = build(&load_source(symbols)?).1;
    let w = load_work(ctx, file)?;
    let repo = w.doc.repo();
    let levels: BTreeMap<String, Level> = lint::all_rules()
        .iter()
        .filter(|r| !BINDING_RULES.contains(&r.id()))
        .map(|r| (r.id().to_string(), Level::Off))
        .collect();
    let scope = match page {
        Some(p) => Some(Scope::Page(page_of(&w.doc, Some(p))?)),
        None => None,
    };
    let mut checked = 0usize;
    for p in w.doc.pages() {
        if let Some(Scope::Page(id)) = &scope
            && *id != p.id()
        {
            continue;
        }
        for id in p.all_ids() {
            if let Some(e) = p.element(id) {
                checked += visusys_edit::bindings::bindings(repo, e).len();
            }
        }
    }
    let rep = run_lint(&w.doc, Some(&index), None, false, &levels, scope);
    let pmap = paths(&w.doc);
    let findings: Vec<&Finding> = rep
        .findings
        .iter()
        .filter(|f| all || f.level >= Level::Warning)
        .collect();
    let expr_of = |f: &Finding| -> String {
        let Some(id) = f.element else {
            return String::new();
        };
        w.doc
            .pages()
            .iter()
            .find(|p| p.id() == f.page)
            .and_then(|p| p.element(id))
            .and_then(|e| {
                visusys_edit::bindings::bindings(repo, e)
                    .into_iter()
                    .find(|b| b.label == f.location)
                    .map(|b| b.text)
            })
            .unwrap_or_default()
    };
    let errors_n = findings.iter().filter(|f| f.level == Level::Error).count();
    let warnings_n = findings
        .iter()
        .filter(|f| f.level == Level::Warning)
        .count();
    let v = json!({
        "file": file,
        "symbols": symbols,
        "rules": BINDING_RULES,
        "bindings_checked": checked,
        "errors": errors_n,
        "warnings": warnings_n,
        "diagnostics": findings.iter().map(|f| {
            let mut j = finding_json(f, f.element.and_then(|e| pmap.get(&e)));
            j["expression"] = json!(expr_of(f));
            j
        }).collect::<Vec<_>>(),
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        if !findings.is_empty() {
            let rows: Vec<Vec<String>> = findings
                .iter()
                .map(|f| {
                    vec![
                        f.page_name.clone(),
                        f.element_name.clone(),
                        f.location.clone(),
                        expr_of(f),
                        level_cell(f.level),
                        format!("{} {}", f.rule, f.message),
                    ]
                })
                .collect();
            s.push_str(&table(
                &[
                    "page",
                    "element",
                    "binding",
                    "expression",
                    "level",
                    "diagnostic",
                ],
                &rows,
            ));
        }
        s.push_str(&format!(
            "{checked} binding(s) checked: {} error(s), {} warning(s)\n",
            if errors_n > 0 {
                style::err(&errors_n.to_string())
            } else {
                style::ok("0")
            },
            warnings_n
        ));
        s
    });
    if errors_n + warnings_n > 0 {
        return Err(errors::check(format!(
            "{} binding problem(s) in {}",
            errors_n + warnings_n,
            file.display()
        )));
    }
    Ok(())
}
