//! `symbols import|find|check`.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use visusys_symbols::{
    Catalog, CompletionContext, IndexOptions, ProjectSource, Severity, SymbolIndex, SymbolModel,
    TypeFilter, load_cts_folder, load_symbols_json, to_symbols_json,
};

use crate::cli::{SymbolsCmd, TypeArg};
use crate::ctx::Ctx;
use crate::errors;
use crate::input;
use crate::output::{style, table};
#[cfg(not(feature = "edit"))]
use crate::view;
#[cfg(not(feature = "edit"))]
use visusys_symbols::ExprContext;

pub fn run(ctx: &Ctx, c: SymbolsCmd) -> anyhow::Result<()> {
    match c {
        SymbolsCmd::Import {
            source,
            summary,
            output,
        } => import(ctx, &source, summary, output.as_deref()),
        SymbolsCmd::Find {
            query,
            symbols,
            type_filter,
            visu,
            limit,
        } => find(ctx, &query, &symbols, type_filter, visu, limit),
        SymbolsCmd::Check {
            file,
            symbols,
            page,
            all,
        } => {
            #[cfg(feature = "edit")]
            {
                super::binding_check(ctx, &file, &symbols, page.as_deref(), all)
            }
            #[cfg(not(feature = "edit"))]
            {
                check(ctx, &file, &symbols, page.as_deref(), all)
            }
        }
    }
}

pub fn load_source(p: &Path) -> anyhow::Result<ProjectSource> {
    let r = if p.is_dir() {
        load_cts_folder(p)
    } else {
        load_symbols_json(p)
    };
    r.map_err(|e| {
        errors::input_hint(
            format!("cannot load symbols from {}: {e}", p.display()),
            "give the symbols.json written by the CODESYS toolbar button, or a cds-text-sync \
             project folder",
        )
    })
}

pub fn build(src: &ProjectSource) -> (Arc<SymbolModel>, SymbolIndex) {
    let model = Arc::new(SymbolModel::build(src, &Catalog::builtin()));
    let app = model.active_app();
    let index = SymbolIndex::build(model.clone(), app, &IndexOptions::default());
    (model, index)
}

fn import(ctx: &Ctx, p: &Path, summary: bool, output: Option<&Path>) -> anyhow::Result<()> {
    let src = load_source(p)?;
    let (model, index) = build(&src);
    if let Some(o) = output {
        input::write_file(o, to_symbols_json(&src).as_bytes())?;
    }
    let app = index.app();
    let diags: Vec<_> = model.diagnostics_at_least(Severity::Warning).collect();
    let st = &model.stats;
    let mut v = json!({
        "source": p,
        "project": model.project_name,
        "applications": model.apps.iter().map(|a| json!({
            "name": a.name, "active": a.active,
            "programs": a.programs.len(), "gvls": a.gvls.len(),
            "visus": a.visus.len(), "libraries": a.libraries.len(),
        })).collect::<Vec<_>>(),
        "active_application": app.name,
        "symbols": index.len(),
        "leaf_symbols": index.leaf_count(),
        "stats": {
            "objects": st.objects, "declarations": st.declarations,
            "types_resolved": st.types_resolved,
            "types_library_opaque": st.types_library_opaque,
            "types_unresolved": st.types_unresolved,
        },
        "diagnostics": diags.iter().take(200).map(|d| json!({
            "object": d.object, "app": d.app,
            "severity": format!("{:?}", d.diagnostic.severity).to_lowercase(),
            "code": d.diagnostic.code.as_str(), "message": d.diagnostic.message,
        })).collect::<Vec<_>>(),
        "diagnostic_count": diags.len(),
        "written": output,
    });
    if !summary {
        v["entries"] = json!(
            index
                .entries()
                .iter()
                .filter(|e| e.insertable)
                .map(|e| json!({
                    "path": e.path, "type": e.type_name,
                    "writable": !matches!(e.access, visusys_symbols::Access::ReadOnly(_)),
                    "verified": e.verified,
                }))
                .collect::<Vec<_>>()
        );
    }
    ctx.out.emit(&v, || {
        let mut s = format!(
            "{} {}: application {:?}, {} symbols ({} leaves), {} objects, {} warning(s)/error(s)\n",
            style::bold("project"),
            model.project_name,
            app.name,
            index.len(),
            index.leaf_count(),
            st.objects,
            diags.len()
        );
        for a in &model.apps {
            s.push_str(&format!(
                "  app {:?}{}: {} programs, {} GVLs, {} visus, {} libraries\n",
                a.name,
                if a.active { " (active)" } else { "" },
                a.programs.len(),
                a.gvls.len(),
                a.visus.len(),
                a.libraries.len()
            ));
        }
        for d in diags.iter().take(20) {
            s.push_str(&format!(
                "  {} {}: {} ({})\n",
                style::warn(&format!("{:?}", d.diagnostic.severity).to_lowercase()),
                d.object,
                d.diagnostic.message,
                d.diagnostic.code.as_str()
            ));
        }
        if !summary {
            let rows: Vec<Vec<String>> = index
                .entries()
                .iter()
                .filter(|e| e.insertable)
                .map(|e| vec![e.path.clone(), e.type_name.clone()])
                .collect();
            s.push_str(&table(&["symbol", "type"], &rows));
        }
        if let Some(o) = output {
            s.push_str(&format!("wrote {}\n", o.display()));
        }
        s
    });
    Ok(())
}

fn filter_of(t: Option<TypeArg>) -> TypeFilter {
    match t {
        None => TypeFilter::Any,
        Some(TypeArg::Bool) => TypeFilter::Bool,
        Some(TypeArg::Numeric) => TypeFilter::Numeric,
        Some(TypeArg::Integer) => TypeFilter::Integer,
        Some(TypeArg::Real) => TypeFilter::Real,
        Some(TypeArg::String) => TypeFilter::String,
        Some(TypeArg::Time) => TypeFilter::TimeOrDate,
    }
}

fn find(
    ctx: &Ctx,
    query: &str,
    symbols: &Path,
    t: Option<TypeArg>,
    visu: Option<String>,
    limit: usize,
) -> anyhow::Result<()> {
    let src = load_source(symbols)?;
    let (_, index) = build(&src);
    let cc = CompletionContext {
        visu,
        expected: filter_of(t),
        ..Default::default()
    };
    let hits = index.complete(&cc, query, limit);
    let v = json!(
        hits.iter()
            .map(|c| json!({
                "insert": c.insert_text, "label": c.label, "type": c.detail,
                "kind": format!("{:?}", c.kind).to_lowercase(),
                "writable": c.writable, "verified": c.verified, "doc": c.doc,
            }))
            .collect::<Vec<_>>()
    );
    ctx.out.emit(&v, || {
        if hits.is_empty() {
            return "no match\n".into();
        }
        let rows: Vec<Vec<String>> = hits
            .iter()
            .map(|c| {
                vec![
                    c.insert_text.clone(),
                    c.detail.clone(),
                    if c.writable { "rw" } else { "r" }.into(),
                    c.doc.clone().unwrap_or_default(),
                ]
            })
            .collect();
        table(&["symbol", "type", "access", "comment"], &rows)
    });
    Ok(())
}

/// Expected type of a binding from the descriptor's type class.
#[cfg(not(feature = "edit"))]
fn filter_for_class(tc: &str) -> TypeFilter {
    let t = tc.to_ascii_lowercase();
    if t.is_empty() {
        TypeFilter::Any
    } else if t == "bool" || t == "bit" {
        TypeFilter::Bool
    } else if t.contains("string") {
        TypeFilter::String
    } else if t.contains("real") {
        TypeFilter::Real
    } else if [
        "int", "dint", "sint", "lint", "uint", "udint", "usint", "ulint", "byte", "word", "dword",
        "lword",
    ]
    .contains(&t.as_str())
    {
        TypeFilter::Numeric
    } else if t.contains("time") || t.contains("date") || t == "tod" || t == "dt" {
        TypeFilter::TimeOrDate
    } else {
        TypeFilter::Any
    }
}

/// Fallback binding check without the lint engine (feature `edit` off).
#[cfg(not(feature = "edit"))]
fn check(
    ctx: &Ctx,
    file: &Path,
    symbols: &Path,
    page: Option<&str>,
    all: bool,
) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let src = load_source(symbols)?;
    let (_, index) = build(&src);
    let l = input::load(file, &schema)?;
    let pages = view::build(&l);
    let mut rows_json = Vec::new();
    let mut rows = Vec::new();
    let (mut checked, mut errors_n, mut warnings_n) = (0usize, 0usize, 0usize);
    for p in view::select_pages(&pages, page)? {
        for v in p.flat() {
            for b in view::bindings(repo, &v.elem, &ctx.lang) {
                checked += 1;
                // Text and tooltip variables accept any type: CODESYS formats
                // the value with the %-placeholder of the static text.
                let any_type = matches!(
                    b.id,
                    Some(visusys_model::ids::TEXT_VARIABLE | visusys_model::ids::TOOLTIP_VARIABLE)
                );
                let filter = if any_type {
                    TypeFilter::Any
                } else {
                    filter_for_class(&b.type_class)
                };
                let mut ec = if b.write {
                    ExprContext::write(filter)
                } else {
                    ExprContext::read(filter)
                };
                if p.page_id.is_some() {
                    ec = ec.in_visu(&p.name);
                }
                let a = index.analyze(&b.expression, &ec);
                for d in &a.diagnostics {
                    match d.severity {
                        Severity::Error => errors_n += 1,
                        Severity::Warning => warnings_n += 1,
                        Severity::Info if !all => continue,
                        Severity::Info => {}
                    }
                    let sev = format!("{:?}", d.severity).to_lowercase();
                    rows.push(vec![
                        p.name.clone(),
                        v.elem.identifier().to_string(),
                        b.property.clone(),
                        b.expression.clone(),
                        sev.clone(),
                        format!("{} {}", d.code.as_str(), d.message),
                    ]);
                    rows_json.push(json!({
                        "page": p.name,
                        "path": view::path_text(&v.path),
                        "element": v.elem.identifier(),
                        "property": b.property,
                        "expression": b.expression,
                        "severity": sev,
                        "code": d.code.as_str(),
                        "message": d.message,
                        "span": [d.span.start, d.span.end],
                    }));
                }
            }
        }
    }
    let v = json!({
        "file": file,
        "symbols": symbols,
        "bindings_checked": checked,
        "errors": errors_n,
        "warnings": warnings_n,
        "diagnostics": rows_json,
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        if !rows.is_empty() {
            s.push_str(&table(
                &[
                    "page",
                    "element",
                    "property",
                    "expression",
                    "severity",
                    "diagnostic",
                ],
                &rows,
            ));
        }
        s.push_str(&format!(
            "{} binding(s) checked: {} error(s), {} warning(s)\n",
            checked,
            if errors_n > 0 {
                style::err(&errors_n.to_string())
            } else {
                style::ok("0")
            },
            warnings_n
        ));
        s
    });
    if errors_n > 0 {
        return Err(errors::check(format!(
            "{errors_n} binding error(s) in {}",
            file.display()
        )));
    }
    Ok(())
}
