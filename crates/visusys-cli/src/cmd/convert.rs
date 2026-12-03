//! `convert` and the round-trip comparison shared with `selftest`.

use std::sync::Arc;

use serde_json::json;
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::{Document, Element, Form, PageId, geometry, ids};
use visusys_schema::Schema;

use crate::cli::ConvertArgs;
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Body, Kind};
use crate::output::style;
use crate::view;

pub fn run(ctx: &Ctx, a: ConvertArgs) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let out_kind = input::kind_for_output(&a.output)?;
    if input::same_file(&a.input, &a.output) {
        return Err(errors::input_hint(
            "input and output are the same file",
            "write to another file; `props set --in-place` is the only command that overwrites",
        ));
    }
    let l = input::load(&a.input, &schema)?;
    let size = a.page_size.as_deref().map(input::parse_size).transpose()?;
    let pages = resolve_pages(&l, &a.page)?;
    let bytes = match (&l.body, out_kind) {
        (Body::Doc(doc), Kind::Native | Kind::Project) => {
            if a.as_new && out_kind != Kind::Native {
                ctx.out.warn("--as-new only affects .export output");
            }
            input::write_doc(doc, out_kind, pages.as_deref(), a.as_new, a.seed)?
        }
        (Body::Doc(doc), _) => {
            let pid = one_page_id(doc, pages.as_deref())?;
            doc_page_payload(doc, pid, a.keep_identity, a.seed)?
        }
        (Body::Payload { bytes, elements }, Kind::Payload) => input::encode_elements(
            elements,
            input::payload_editor(bytes),
            a.keep_identity,
            a.seed,
        )?,
        (Body::Payload { elements, .. }, _) => {
            let (doc, _) =
                input::doc_from_elements(&schema, elements.clone(), &a.page_name, size, a.seed)?;
            input::write_doc(&doc, out_kind, None, true, a.seed)?
        }
    };
    input::write_file(&a.output, &bytes)?;
    let mut v = json!({
        "input": a.input,
        "input_kind": l.kind.key(),
        "output": a.output,
        "output_kind": out_kind.key(),
        "bytes": bytes.len(),
    });
    let mut text = format!(
        "{} {} ({}) -> {} ({}, {} bytes)\n",
        style::ok("converted"),
        a.input.display(),
        l.kind.key(),
        a.output.display(),
        out_kind.key(),
        bytes.len()
    );
    let mut failed = None;
    if a.check_roundtrip {
        let r = roundtrip(&schema, &l, out_kind, &bytes, pages.as_deref())?;
        v["roundtrip"] = json!({ "ok": r.ok, "level": r.level, "detail": r.detail });
        text.push_str(&format!(
            "round trip: {} {}{}\n",
            if r.ok {
                style::ok("OK")
            } else {
                style::err("FAILED")
            },
            r.level,
            if r.detail.is_empty() {
                String::new()
            } else {
                format!(" ({})", r.detail)
            }
        ));
        if !r.ok {
            failed = Some(r.detail);
        }
    }
    ctx.out.emit(&v, || text);
    if let Some(d) = failed {
        return Err(errors::check(format!("round trip differs: {d}")));
    }
    Ok(())
}

fn resolve_pages(l: &input::Loaded, sel: &[String]) -> anyhow::Result<Option<Vec<PageId>>> {
    if sel.is_empty() {
        return Ok(None);
    }
    let Body::Doc(_) = &l.body else {
        return Err(errors::input(
            "--page applies to .export / .visusys input only",
        ));
    };
    let pages = view::build(l);
    let mut out = Vec::new();
    for s in sel {
        for p in view::select_pages(&pages, Some(s))? {
            if let Some(id) = p.page_id
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
    }
    Ok(Some(out))
}

fn one_page_id(doc: &Document, pages: Option<&[PageId]>) -> anyhow::Result<PageId> {
    match pages {
        Some([p]) => Ok(*p),
        Some(_) => Err(errors::input(
            "a clipboard payload holds the elements of one page; give one --page",
        )),
        None => match doc.pages() {
            [p] => Ok(p.id()),
            [] => Err(errors::input("the file contains no visualization page")),
            _ => Err(errors::input_hint(
                format!("the file has {} pages", doc.pages().len()),
                "choose one with --page <name or number>",
            )),
        },
    }
}

/// All top-level elements of a page as a payload.
pub fn doc_page_payload(
    doc: &Document,
    pid: PageId,
    keep_identity: bool,
    seed: Option<u64>,
) -> anyhow::Result<Vec<u8>> {
    let page = doc
        .page(pid)
        .ok_or_else(|| errors::input("page not found"))?;
    if page.roots().is_empty() {
        return Err(errors::input(format!(
            "page {:?} has no elements",
            page.name()
        )));
    }
    let mut opts = if keep_identity {
        PayloadOptions::keep_identity()
    } else {
        PayloadOptions::default()
    };
    opts.seed = seed;
    Ok(mclip::selection_to_payload(page, page.roots(), &opts)?)
}

// ---------------------------------------------------------------- round trip

pub struct Roundtrip {
    pub ok: bool,
    /// `byte-identical`, `identical trees`, `equivalent`, `different`.
    pub level: &'static str,
    pub detail: String,
}

/// Exact canonical tree of an element (XML form, no layout hints).
pub fn canonical(e: &Element) -> String {
    match e.to_form(Form::Xml) {
        Ok(x) => {
            let mut n = x.into_node();
            n.clear_layout();
            n.set_name(None);
            n.dump()
        }
        Err(_) => String::from("<unconvertible>"),
    }
}

/// Identity-independent signature: type, toolbox name, frame, members
/// (except text ids and the static flag, which CODESYS regenerates) and
/// children.
pub fn signature(e: &Element) -> String {
    fn sig(e: &Element, depth: usize, out: &mut String) {
        let x = e.to_form(Form::Xml).unwrap_or_else(|_| e.clone());
        let f = geometry::frame(&x);
        out.push_str(&format!(
            "{}{} {} {},{} {}x{}\n",
            "  ".repeat(depth),
            x.type_name(),
            x.element_name(),
            f.x,
            f.y,
            f.w,
            f.h
        ));
        for id in x.member_ids() {
            if id == ids::TEXT_ID || id == ids::STATIC_ELEMENT {
                continue;
            }
            if let Some(n) = x.member(id) {
                let mut n = n.clone();
                n.clear_layout();
                out.push_str(&format!("{}  {id} {}", "  ".repeat(depth), n.dump()));
            }
        }
        for c in x.children() {
            sig(&c, depth + 1, out);
        }
    }
    let mut s = String::new();
    sig(e, 0, &mut s);
    s
}

/// Compares two element lists: identical trees, equivalent, or the first
/// difference.
pub fn compare_elements(a: &[Element], b: &[Element]) -> Roundtrip {
    if a.len() != b.len() {
        return Roundtrip {
            ok: false,
            level: "different",
            detail: format!("{} element(s) before, {} after", a.len(), b.len()),
        };
    }
    if a.iter().zip(b).all(|(x, y)| canonical(x) == canonical(y)) {
        return Roundtrip {
            ok: true,
            level: "identical trees",
            detail: String::new(),
        };
    }
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let (sx, sy) = (signature(x), signature(y));
        if sx != sy {
            let line = sx
                .lines()
                .zip(sy.lines())
                .find(|(p, q)| p != q)
                .map(|(p, q)| format!("{} vs {}", p.trim(), q.trim()))
                .unwrap_or_else(|| "different member count".into());
            return Roundtrip {
                ok: false,
                level: "different",
                detail: format!("element {i} ({}): {line}", x.identifier()),
            };
        }
    }
    Roundtrip {
        ok: true,
        level: "equivalent",
        detail: "element identities regenerated".into(),
    }
}

fn page_elements(doc: &Document, pid: PageId) -> Vec<Element> {
    doc.page(pid)
        .map(|p| {
            p.roots()
                .iter()
                .filter_map(|&id| p.extract(id).ok())
                .collect()
        })
        .unwrap_or_default()
}

fn compare_docs(a: &Document, a_pages: &[PageId], b: &Document) -> Roundtrip {
    if a_pages.len() != b.pages().len() {
        return Roundtrip {
            ok: false,
            level: "different",
            detail: format!(
                "{} page(s) before, {} after",
                a_pages.len(),
                b.pages().len()
            ),
        };
    }
    let mut worst = Roundtrip {
        ok: true,
        level: "identical trees",
        detail: String::new(),
    };
    for (pa, pb) in a_pages.iter().zip(b.pages()) {
        let r = compare_elements(&page_elements(a, *pa), &page_elements(b, pb.id()));
        if !r.ok {
            return Roundtrip {
                detail: format!("page {:?}: {}", pb.name(), r.detail),
                ..r
            };
        }
        if r.level == "equivalent" {
            worst = r;
        }
    }
    worst
}

/// Reads the output back and compares it with the input.
pub fn roundtrip(
    schema: &Arc<Schema>,
    l: &input::Loaded,
    out_kind: Kind,
    out: &[u8],
    pages: Option<&[PageId]>,
) -> anyhow::Result<Roundtrip> {
    let read_doc = |kind: Kind| -> anyhow::Result<Document> {
        Ok(match kind {
            Kind::Native => Document::from_native(out, schema.clone())?,
            _ => Document::from_project_json(std::str::from_utf8(out)?, schema.clone())?,
        })
    };
    Ok(match &l.body {
        Body::Payload { bytes, elements } => {
            if out_kind == Kind::Payload {
                if out == bytes.as_slice() {
                    byte_identical()
                } else {
                    compare_elements(elements, &mclip::payload_to_elements(out)?)
                }
            } else {
                let d = read_doc(out_kind)?;
                let back: Vec<Element> = d
                    .pages()
                    .first()
                    .map(|p| page_elements(&d, p.id()))
                    .unwrap_or_default();
                compare_elements(elements, &back)
            }
        }
        Body::Doc(doc) => {
            let in_bytes = std::fs::read(&l.path).unwrap_or_default();
            if out_kind == Kind::Payload {
                let pid = one_page_id(doc, pages)?;
                compare_elements(&page_elements(doc, pid), &mclip::payload_to_elements(out)?)
            } else if out == in_bytes.as_slice() {
                byte_identical()
            } else {
                let d = read_doc(out_kind)?;
                // .export -> .visusys keeps the source file: writing it back
                // must give the original bytes.
                if l.kind == Kind::Native
                    && out_kind == Kind::Project
                    && pages.is_none()
                    && d.to_native().ok().as_deref() == Some(in_bytes.as_slice())
                {
                    Roundtrip {
                        ok: true,
                        level: "byte-identical",
                        detail: "the .visusys file writes the original .export back".into(),
                    }
                } else {
                    let sel: Vec<PageId> = pages
                        .map(<[PageId]>::to_vec)
                        .unwrap_or_else(|| doc.pages().iter().map(|p| p.id()).collect());
                    compare_docs(doc, &sel, &d)
                }
            }
        }
    })
}

fn byte_identical() -> Roundtrip {
    Roundtrip {
        ok: true,
        level: "byte-identical",
        detail: String::new(),
    }
}
