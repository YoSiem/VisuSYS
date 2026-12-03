//! `props get|set`.

use std::path::PathBuf;

use serde_json::json;
use visusys_archive::Node;
use visusys_model::ops::element_has_property;
use visusys_model::{Element, PropValue, props};

use crate::cli::PropsCmd;
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Body, Kind};
use crate::output::{style, table};
use crate::values;
use crate::view;

pub fn run(ctx: &Ctx, c: PropsCmd) -> anyhow::Result<()> {
    match c {
        PropsCmd::Get {
            file,
            element,
            page,
            property,
        } => get(ctx, file, element, page, property),
        PropsCmd::Set {
            file,
            element,
            page,
            property,
            value,
            reset,
            output,
            in_place,
        } => set(
            ctx, file, element, page, property, value, reset, output, in_place,
        ),
    }
}

fn get(
    ctx: &Ctx,
    file: PathBuf,
    element: Vec<String>,
    page: Option<String>,
    property: Option<String>,
) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let l = input::load(&file, &schema)?;
    let pages = view::build(&l);
    let sels = view::parse_selectors(&element)?;
    let mut rows_json = Vec::new();
    let mut rows = Vec::new();
    let mut any = false;
    for p in view::select_pages(&pages, page.as_deref())? {
        let chosen = view::select(p, &sels);
        any |= !chosen.is_empty();
        for v in chosen {
            let e = &v.elem;
            let base = json!({
                "page": p.name,
                "path": view::path_text(&v.path),
                "identifier": e.identifier(),
                "type": e.type_name(),
            });
            match &property {
                Some(k) => {
                    let r = values::resolve_key(repo, e.type_name(), k, &ctx.lang)?;
                    let val = props::get(repo, e, r.id);
                    let mut j = base.clone();
                    j["property"] = json!(r.display());
                    j["id"] = json!(r.id);
                    j["member"] = json!(r.path);
                    j["kind"] = json!(values::value_kind(&val));
                    j["value"] = values::value_json(&val);
                    j["text"] = json!(values::value_text(&val));
                    j["set"] = json!(props::is_set(e, r.id));
                    rows.push(vec![
                        e.identifier().to_string(),
                        r.display(),
                        values::value_text(&val),
                    ]);
                    rows_json.push(j);
                }
                None => {
                    for r in view::prop_rows(repo, e, &ctx.lang) {
                        let mut j = base.clone();
                        j["property"] = json!(r.label);
                        j["row"] = r.json();
                        rows.push(vec![
                            e.identifier().to_string(),
                            r.label.clone(),
                            values::value_text(&r.value),
                        ]);
                        rows_json.push(j);
                    }
                }
            }
        }
    }
    if !any {
        return Err(errors::input_hint(
            format!("no element matches {}", element.join(" / ")),
            format!(
                "list the elements with `visusys-cli inspect {}`",
                file.display()
            ),
        ));
    }
    let single = property.is_some() && rows.len() == 1;
    ctx.out.emit(&json!(rows_json), || {
        if single {
            // just the value: easy to use in scripts
            format!("{}\n", rows[0][2])
        } else {
            table(&["element", "property", "value"], &rows)
        }
    });
    Ok(())
}

/// Applies `f` to the detached element at `path` (children live in the
/// `Elements` list of their group).
fn edit_detached(
    elems: &mut [Element],
    path: &[usize],
    f: &mut dyn FnMut(&mut Element) -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let (first, rest) = path
        .split_first()
        .ok_or_else(|| errors::input("empty element path"))?;
    let e = elems
        .get_mut(*first)
        .ok_or_else(|| errors::input("element path out of range"))?;
    if rest.is_empty() {
        return f(e);
    }
    edit_child(e.node_mut(), rest, f)
}

fn edit_child(
    node: &mut Node,
    path: &[usize],
    f: &mut dyn FnMut(&mut Element) -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let (first, rest) = path
        .split_first()
        .ok_or_else(|| errors::input("empty element path"))?;
    let kids = node
        .field_mut("Elements")
        .and_then(Node::children_mut)
        .ok_or_else(|| errors::input("element has no children"))?;
    let ix: Vec<usize> = kids
        .iter()
        .enumerate()
        .filter(|(_, n)| n.type_name() == Some(visusys_model::ids::class::ELEMENT))
        .map(|(i, _)| i)
        .collect();
    let slot = ix
        .get(*first)
        .copied()
        .ok_or_else(|| errors::input("element path out of range"))?;
    let child = &mut kids[slot];
    if rest.is_empty() {
        let mut e = Element::from_node(child.clone())?;
        let changed = f(&mut e)?;
        if changed {
            let name = child.name().map(str::to_string);
            let mut n = e.into_node();
            n.set_name(name.as_deref());
            *child = n;
        }
        Ok(changed)
    } else {
        edit_child(child, rest, f)
    }
}

#[allow(clippy::too_many_arguments)]
fn set(
    ctx: &Ctx,
    file: PathBuf,
    element: Vec<String>,
    page: Option<String>,
    property: String,
    value: Option<String>,
    reset: bool,
    output: Option<PathBuf>,
    in_place: bool,
) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let mut l = input::load(&file, &schema)?;
    if l.kind == Kind::DumpFolder {
        return Err(errors::input_hint(
            "a clipboard dump folder cannot be edited",
            "convert it first: `visusys-cli convert <folder> -o elements.bin`",
        ));
    }
    let out_path = match (output, in_place) {
        (Some(o), _) => o,
        (None, true) => file.clone(),
        (None, false) => return Err(errors::input("give -o <file> or --in-place")),
    };
    if !in_place && input::same_file(&file, &out_path) {
        return Err(errors::input_hint(
            "output is the input file",
            "use --in-place to overwrite the input",
        ));
    }
    let out_kind = input::kind_for_output(&out_path)?;
    if out_kind != l.kind {
        return Err(errors::input_hint(
            format!(
                "props set writes the input format ({}), not {}",
                l.kind.key(),
                out_kind.key()
            ),
            "use `visusys-cli convert` afterwards to change the format",
        ));
    }
    let sels = view::parse_selectors(&element)?;
    // collect targets: (page id, elem id or path, element snapshot)
    struct Target {
        page: Option<visusys_model::PageId>,
        id: Option<visusys_model::ElemId>,
        path: Vec<usize>,
        elem: Element,
        page_name: String,
    }
    let mut targets = Vec::new();
    {
        let pages = view::build(&l);
        for p in view::select_pages(&pages, page.as_deref())? {
            for v in view::select(p, &sels) {
                targets.push(Target {
                    page: p.page_id,
                    id: v.id,
                    path: v.path.clone(),
                    elem: v.elem.clone(),
                    page_name: p.name.clone(),
                });
            }
        }
    }
    if targets.is_empty() {
        return Err(errors::input_hint(
            format!("no element matches {}", element.join(" / ")),
            format!(
                "list the elements with `visusys-cli inspect {}`",
                file.display()
            ),
        ));
    }
    let mut report = Vec::new();
    let mut changed_any = false;
    for t in &targets {
        let r = values::resolve_key(repo, t.elem.type_name(), &property, &ctx.lang)?;
        if !element_has_property(repo, &t.elem, r.id) {
            return Err(errors::input_hint(
                format!(
                    "{} ({}) has no property {}",
                    t.elem.identifier(),
                    t.elem.type_name(),
                    r.display()
                ),
                "narrow the selector, e.g. type:Rectangle",
            ));
        }
        let new_val = match (&value, reset) {
            (_, true) => None,
            (Some(v), false) => Some(values::parse_value(&schema, &t.elem, r.id, v)?),
            (None, false) => return Err(errors::input("a value or --reset is required")),
        };
        let before = props::get(repo, &t.elem, r.id);
        let changed = match &mut l.body {
            Body::Doc(doc) => {
                let (pid, id) = (
                    t.page.ok_or_else(|| errors::input("page"))?,
                    t.id.ok_or_else(|| errors::input("element"))?,
                );
                let rep = match new_val.clone() {
                    Some(v) => doc.set_property(pid, &[id], r.id, v),
                    None => doc.reset_property(pid, &[id], r.id),
                }
                .map_err(|e| errors::input(format!("{}: {e}", r.display())))?;
                !rep.is_empty()
            }
            Body::Payload { elements, .. } => {
                let nv = new_val.clone();
                edit_detached(elements, &t.path, &mut |e| match &nv {
                    Some(v) => props::set(repo, e, r.id, v.clone())
                        .map_err(|err| errors::input(format!("{}: {err}", r.display()))),
                    None => Ok(props::reset_to_default(repo, e, r.id)),
                })?
            }
        };
        changed_any |= changed;
        let after = match &l.body {
            Body::Doc(doc) => t
                .page
                .zip(t.id)
                .and_then(|(p, i)| doc.property(p, i, r.id).ok())
                .unwrap_or(PropValue::Unset),
            Body::Payload { elements, .. } => {
                let pages = view::build(&input::Loaded {
                    path: l.path.clone(),
                    kind: l.kind,
                    body: Body::Payload {
                        bytes: Vec::new(),
                        elements: elements.clone(),
                    },
                });
                pages
                    .first()
                    .and_then(|p| p.flat().into_iter().find(|v| v.path == t.path))
                    .map(|v| props::get(repo, &v.elem, r.id))
                    .unwrap_or(PropValue::Unset)
            }
        };
        report.push(json!({
            "page": t.page_name,
            "path": view::path_text(&t.path),
            "identifier": t.elem.identifier(),
            "property": r.display(),
            "id": r.id,
            "before": values::value_json(&before),
            "after": values::value_json(&after),
            "changed": changed,
        }));
    }
    let bytes = match &l.body {
        Body::Doc(doc) => input::write_doc(doc, l.kind, None, false, None)?,
        Body::Payload { bytes, elements } => {
            if changed_any {
                input::encode_elements(elements, input::payload_editor(bytes), true, None)?
            } else {
                bytes.clone()
            }
        }
    };
    input::write_file(&out_path, &bytes)?;
    let v = json!({ "output": out_path, "changes": report });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        for r in &report {
            s.push_str(&format!(
                "{} {} {}: {} -> {}\n",
                if r["changed"] == true {
                    style::ok("set")
                } else {
                    style::dim("unchanged")
                },
                r["identifier"].as_str().unwrap_or(""),
                r["property"].as_str().unwrap_or(""),
                r["before"],
                r["after"]
            ));
        }
        s.push_str(&format!("wrote {}\n", out_path.display()));
        s
    });
    Ok(())
}
