//! `schema list-types|show`.

use serde_json::{Value, json};
use visusys_model::TemplateStore;
use visusys_model::props::{self, PropKind};
use visusys_schema::{ElementType, PanelNode, Repository, localized};

use crate::cli::SchemaCmd;
use crate::ctx::{Ctx, source_name};
use crate::errors;
use crate::output::{style, table};
use crate::values;

pub fn run(ctx: &Ctx, c: SchemaCmd) -> anyhow::Result<()> {
    match c {
        SchemaCmd::ListTypes { all } => list(ctx, all),
        SchemaCmd::Show { type_name } => show(ctx, &type_name),
    }
}

fn name_of<'a>(t: &'a ElementType, lang: &str) -> &'a str {
    localized(&t.localized_name, lang)
        .filter(|s| !s.is_empty())
        .unwrap_or(&t.name)
}

fn category_of<'a>(t: &'a ElementType, lang: &str) -> &'a str {
    localized(&t.localized_category, lang)
        .filter(|s| !s.is_empty())
        .unwrap_or(&t.category)
}

fn list(ctx: &Ctx, all: bool) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let store = TemplateStore::builtin();
    let types: Vec<&ElementType> = repo
        .elements()
        .iter()
        .filter(|t| all || t.visible)
        .collect();
    let v = json!({
        "schema": source_name(&schema.source),
        "profile": repo.profile.name,
        "types": types.iter().map(|t| json!({
            "type": t.type_name,
            "name": name_of(t, &ctx.lang),
            "category": category_of(t, &ctx.lang),
            "geometry": t.geometry,
            "members": t.members.len(),
            "visible": t.visible,
            "template": store.find(&t.type_name, None).map(|e| e.record.key.clone()),
        })).collect::<Vec<_>>(),
    });
    ctx.out.emit(&v, || {
        let rows: Vec<Vec<String>> = types
            .iter()
            .map(|t| {
                vec![
                    t.type_name.clone(),
                    name_of(t, &ctx.lang).to_string(),
                    category_of(t, &ctx.lang).to_string(),
                    t.members.len().to_string(),
                    store
                        .find(&t.type_name, None)
                        .map(|e| e.record.key.clone())
                        .unwrap_or_default(),
                ]
            })
            .collect();
        format!(
            "{} element types ({} schema, {})\n{}",
            rows.len(),
            source_name(&schema.source),
            repo.profile.name,
            table(&["type", "name", "category", "members", "template"], &rows)
        )
    });
    Ok(())
}

/// Finds an element type by type name, toolbox name or template.
pub fn find_type<'a>(repo: &'a Repository, q: &str) -> anyhow::Result<&'a ElementType> {
    if let Some(t) = repo.element(q) {
        return Ok(t);
    }
    if let Some(t) = repo
        .elements()
        .iter()
        .find(|t| t.type_name.eq_ignore_ascii_case(q))
    {
        return Ok(t);
    }
    if let Some(t) = repo.element_by_toolbox_name(q) {
        return Ok(t);
    }
    if let Ok(te) = super::new::find_template(q)
        && let Some(t) = repo.element(&te.record.type_name)
    {
        return Ok(t);
    }
    Err(errors::input_hint(
        format!("unknown element type {q:?}"),
        "list the types with `visusys-cli schema list-types`",
    ))
}

fn row_json(repo: &Repository, ty: &str, n: &PanelNode, lang: &str) -> Value {
    let info = props::describe(repo, ty, n.id);
    let m = info.member;
    let point_based = repo
        .element(ty)
        .is_some_and(|t| matches!(t.geometry.as_str(), "Polygon" | "Line"));
    let kind = if info.kind == PropKind::Points && !point_based {
        "group".to_string()
    } else {
        values::kind_name(&info.kind)
    };
    let enum_values: Vec<Value> = match &info.kind {
        PropKind::Enum(values) => values
            .iter()
            .map(|v| {
                let label = m.and_then(|m| {
                    let i = m.enum_values.iter().position(|x| x == v)?;
                    let id = m.enum_label_ids.get(i)?.as_deref()?;
                    repo.texts.get(id, lang)
                });
                json!({ "value": v, "label": label })
            })
            .collect(),
        _ => Vec::new(),
    };
    json!({
        "label": n.label,
        "id": n.id,
        "path": info.path,
        "kind": kind,
        "iec_type": m.map(|m| m.iec_type.clone()),
        "expression": m.map(|m| m.accepts_expression),
        "default": m.and_then(|m| m.default.as_ref()).map(|d| serde_json::to_value(d).unwrap_or(Value::Null)),
        "enum": enum_values,
        "children": n.children.iter().map(|c| row_json(repo, ty, c, lang)).collect::<Vec<_>>(),
    })
}

fn row_text(v: &Value, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    let mut extra = Vec::new();
    if let Some(t) = v["iec_type"].as_str().filter(|t| !t.is_empty()) {
        extra.push(t.to_string());
    }
    let kind = v["kind"].as_str().unwrap_or("");
    if kind != "group" {
        extra.push(kind.to_string());
    }
    out.push_str(&format!(
        "{pad}{}  {}{}\n",
        style::bold(v["label"].as_str().unwrap_or("")),
        style::dim(&format!(
            "[{}{}]",
            v["id"],
            v["path"]
                .as_str()
                .map(|p| format!(" {p}"))
                .unwrap_or_default()
        )),
        if extra.is_empty() {
            String::new()
        } else {
            format!("  {}", extra.join(", "))
        }
    ));
    if let Some(e) = v["enum"].as_array().filter(|e| !e.is_empty()) {
        let vals: Vec<String> = e
            .iter()
            .map(|x| match x["label"].as_str() {
                Some(l) => format!("{} ({l})", x["value"].as_str().unwrap_or("")),
                None => x["value"].as_str().unwrap_or("").to_string(),
            })
            .collect();
        out.push_str(&format!("{pad}    = {}\n", vals.join(" | ")));
    }
    for c in v["children"].as_array().cloned().unwrap_or_default() {
        row_text(&c, depth + 1, out);
    }
}

fn show(ctx: &Ctx, q: &str) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let t = find_type(repo, q)?;
    let panel = repo.panel(&t.type_name, &ctx.lang).unwrap_or_default();
    let rows: Vec<Value> = panel
        .iter()
        .map(|n| row_json(repo, &t.type_name, n, &ctx.lang))
        .collect();
    let v = json!({
        "type": t.type_name,
        "name": name_of(t, &ctx.lang),
        "category": category_of(t, &ctx.lang),
        "geometry": t.geometry,
        "lang": ctx.lang,
        "schema": source_name(&schema.source),
        "template": TemplateStore::builtin().find(&t.type_name, None).map(|e| e.record.key.clone()),
        "panel": rows,
    });
    ctx.out.emit(&v, || {
        let mut s = format!(
            "{} {}  ({}, {} schema, labels: {})\n",
            style::bold(&t.type_name),
            name_of(t, &ctx.lang),
            category_of(t, &ctx.lang),
            source_name(&schema.source),
            ctx.lang
        );
        if rows.is_empty() {
            s.push_str("  (no Properties-panel rows in this language)\n");
        }
        for r in &rows {
            row_text(r, 1, &mut s);
        }
        s
    });
    Ok(())
}
