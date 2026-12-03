//! `inspect` (also used by `clipboard show`).

use serde_json::{Value, json};
use visusys_archive::clipboard::ClipboardPayload;

use crate::cli::InspectArgs;
use crate::ctx::Ctx;
use crate::input::{self, Body, Loaded};
use crate::output::style;
use crate::view::{self, ViewElem};

pub fn run(ctx: &Ctx, a: InspectArgs) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let l = input::load(&a.file, &schema)?;
    show(ctx, &l, a.page.as_deref(), &a.element, a.props, a.raw)
}

/// Prints a loaded file (tree, `--props`, `--raw`).
pub fn show(
    ctx: &Ctx,
    l: &Loaded,
    page: Option<&str>,
    element: &[String],
    props: bool,
    raw: bool,
) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let repo = &schema.repository;
    let pages = view::build(l);
    let sel_pages = view::select_pages(&pages, page)?;
    let sels = view::parse_selectors(element)?;
    if raw {
        return show_raw(ctx, l, &sel_pages, &sels, element);
    }
    let mut jpages = Vec::new();
    let mut text = format!(
        "{}  {}\n",
        style::bold(&l.path.display().to_string()),
        style::dim(&format!("{}, {} page(s)", l.kind.name(), pages.len()))
    );
    for p in &sel_pages {
        let chosen: Vec<&ViewElem> = if sels.is_empty() {
            p.roots.iter().collect()
        } else {
            view::select_some(p, &sels, element)?
        };
        let recurse = sels.is_empty();
        text.push_str(&format!(
            "page {} {}  {}  {} element(s)\n",
            p.number,
            style::bold(&format!("{:?}", p.name)),
            p.size
                .map(|(w, h)| format!("{w}x{h}"))
                .unwrap_or_else(|| "size n/a".into()),
            p.count()
        ));
        view::print_elems(repo, &chosen, &ctx.lang, props, recurse, &mut text);
        jpages.push(json!({
            "number": p.number,
            "name": p.name,
            "size": p.size.map(|(w, h)| json!({ "w": w, "h": h })),
            "element_count": p.count(),
            "elements": chosen
                .iter()
                .map(|v| {
                    let mut j = view::elem_json(repo, v, &ctx.lang, props);
                    if !recurse {
                        j["children"] = Value::Array(Vec::new());
                    }
                    j
                })
                .collect::<Vec<_>>(),
        }));
    }
    let mut v = json!({
        "file": l.path,
        "kind": l.kind.key(),
        "pages": jpages,
    });
    if let Body::Payload { bytes, elements } = &l.body {
        v["payload"] = json!({
            "bytes": bytes.len(),
            "archives": elements.len(),
            "editor_guid": input::payload_editor(bytes).map(|g| g.to_string()),
        });
    }
    ctx.out.emit(&v, || text);
    Ok(())
}

fn show_raw(
    ctx: &Ctx,
    l: &Loaded,
    pages: &[&view::ViewPage],
    sels: &[view::Selector],
    element: &[String],
) -> anyhow::Result<()> {
    let mut dumps: Vec<(String, String)> = Vec::new();
    match &l.body {
        Body::Payload { bytes, .. } if sels.is_empty() => {
            let p = ClipboardPayload::parse(bytes)?;
            for (i, r) in p.roots().iter().enumerate() {
                dumps.push((format!("archive {i}"), r.dump()));
            }
        }
        Body::Doc(doc) if sels.is_empty() => {
            for p in pages {
                if let Some(pg) = p.page_id.and_then(|id| doc.page(id)) {
                    dumps.push((
                        format!("page {} {:?}", p.number, p.name),
                        pg.to_entry().dump(),
                    ));
                }
            }
        }
        body => {
            for p in pages {
                for v in view::select_some(p, sels, element)? {
                    let node = match (body, v.id, p.page_id) {
                        (Body::Doc(doc), Some(id), Some(pid)) => doc
                            .page(pid)
                            .and_then(|pg| pg.extract(id).ok())
                            .map(|e| e.into_node())
                            .unwrap_or_else(|| v.elem.node().clone()),
                        _ => v.elem.node().clone(),
                    };
                    dumps.push((
                        format!(
                            "element {} {}",
                            view::path_text(&v.path),
                            v.elem.identifier()
                        ),
                        node.dump(),
                    ));
                }
            }
        }
    }
    let v = json!({
        "file": l.path,
        "kind": l.kind.key(),
        "dumps": dumps.iter().map(|(k, d)| json!({ "what": k, "tree": d })).collect::<Vec<_>>(),
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        for (k, d) in &dumps {
            s.push_str(&format!("{}\n{d}\n", style::bold(&format!("== {k}"))));
        }
        s
    });
    Ok(())
}
