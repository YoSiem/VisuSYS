//! A uniform read-only view of pages and element trees for documents and
//! clipboard payloads, element selectors and the element printer.

use serde_json::{Value, json};
use visusys_model::access;
use visusys_model::actions;
use visusys_model::frames;
use visusys_model::props::{self, PropKind};
use visusys_model::{Document, ElemId, Element, PageId, PropValue, geometry};
use visusys_schema::{PanelNode, Repository};

use crate::errors;
use crate::input::{Body, Loaded};
use crate::values::{self, describe_ref};

/// One element of the view.
pub struct ViewElem {
    /// z-order path (`[1, 0]` = first child of the second top-level element).
    pub path: Vec<usize>,
    /// The element (inside a document: without its children).
    pub elem: Element,
    /// Model id when the view comes from a document.
    pub id: Option<ElemId>,
    pub children: Vec<ViewElem>,
}

/// One page of the view.
pub struct ViewPage {
    /// 1-based number.
    pub number: usize,
    pub name: String,
    pub size: Option<(i32, i32)>,
    pub page_id: Option<PageId>,
    pub roots: Vec<ViewElem>,
}

impl ViewPage {
    /// Depth-first list of all elements.
    pub fn flat(&self) -> Vec<&ViewElem> {
        fn walk<'a>(v: &'a [ViewElem], out: &mut Vec<&'a ViewElem>) {
            for e in v {
                out.push(e);
                walk(&e.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.roots, &mut out);
        out
    }

    pub fn count(&self) -> usize {
        self.flat().len()
    }
}

fn doc_elems(doc: &Document, pid: PageId, ids: &[ElemId], prefix: &[usize]) -> Vec<ViewElem> {
    let Some(page) = doc.page(pid) else {
        return Vec::new();
    };
    ids.iter()
        .enumerate()
        .filter_map(|(i, &id)| {
            let mut path = prefix.to_vec();
            path.push(i);
            let elem = page.element(id)?.clone();
            let children = doc_elems(doc, pid, page.children(id), &path);
            Some(ViewElem {
                path,
                elem,
                id: Some(id),
                children,
            })
        })
        .collect()
}

fn detached_elems(elems: &[Element], prefix: &[usize]) -> Vec<ViewElem> {
    elems
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut path = prefix.to_vec();
            path.push(i);
            let children = detached_elems(&e.children(), &path);
            ViewElem {
                path,
                elem: e.clone(),
                id: None,
                children,
            }
        })
        .collect()
}

/// The view of a document.
pub fn build_doc(doc: &Document) -> Vec<ViewPage> {
    doc.pages()
        .iter()
        .enumerate()
        .map(|(i, p)| ViewPage {
            number: i + 1,
            name: p.name().to_string(),
            size: p.size(),
            page_id: Some(p.id()),
            roots: doc_elems(doc, p.id(), p.roots(), &[]),
        })
        .collect()
}

/// Builds the view of a loaded file.
pub fn build(l: &Loaded) -> Vec<ViewPage> {
    match &l.body {
        Body::Doc(doc) => build_doc(doc),
        Body::Payload { elements, .. } => vec![ViewPage {
            number: 1,
            name: "(clipboard)".into(),
            size: None,
            page_id: None,
            roots: detached_elems(elements, &[]),
        }],
    }
}

/// Selects pages by name (case-insensitive) or 1-based number.
pub fn select_pages<'a>(
    pages: &'a [ViewPage],
    sel: Option<&str>,
) -> anyhow::Result<Vec<&'a ViewPage>> {
    let Some(s) = sel else {
        return Ok(pages.iter().collect());
    };
    if let Some(p) = pages.iter().find(|p| p.name.eq_ignore_ascii_case(s)) {
        return Ok(vec![p]);
    }
    if let Ok(n) = s.trim().parse::<usize>()
        && let Some(p) = pages.iter().find(|p| p.number == n)
    {
        return Ok(vec![p]);
    }
    Err(errors::input_hint(
        format!("no page {s:?}"),
        format!(
            "pages: {}",
            pages
                .iter()
                .map(|p| format!("{} {:?}", p.number, p.name))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

/// Exactly one page (the given one, or the only one, or the first).
pub fn one_page<'a>(pages: &'a [ViewPage], sel: Option<&str>) -> anyhow::Result<&'a ViewPage> {
    let v = select_pages(pages, sel)?;
    v.first()
        .copied()
        .ok_or_else(|| errors::input("the file contains no visualization page"))
}

// ------------------------------------------------------------------ selectors

/// An element selector.
#[derive(Debug, Clone, PartialEq)]
pub enum Selector {
    All,
    Name(String),
    Id(i64),
    Type(String),
    Guid(String),
    Text(String),
    Path(Vec<usize>),
}

impl Selector {
    /// `*`, `id:N`, `type:T`, `guid:G`, `text:S`, `path:1.0` (or `@1.0`),
    /// `name:N` or a bare element name. `=` may replace `:`.
    pub fn parse(s: &str) -> anyhow::Result<Selector> {
        let t = s.trim();
        if t == "*" || t.eq_ignore_ascii_case("all") {
            return Ok(Selector::All);
        }
        if let Some(p) = t.strip_prefix('@') {
            return parse_path(p).map(Selector::Path);
        }
        let (k, v) = match t.split_once([':', '=']) {
            Some((k, v)) if !k.contains(' ') => (k.trim().to_ascii_lowercase(), v.trim()),
            _ => return Ok(Selector::Name(t.to_string())),
        };
        Ok(match k.as_str() {
            "name" => Selector::Name(v.to_string()),
            "id" => Selector::Id(
                v.parse()
                    .map_err(|_| errors::input(format!("selector {s:?}: id must be a number")))?,
            ),
            "type" => Selector::Type(v.to_string()),
            "guid" => Selector::Guid(v.trim_matches(['{', '}']).to_ascii_lowercase()),
            "text" => Selector::Text(v.to_string()),
            "path" => Selector::Path(parse_path(v)?),
            _ => {
                return Err(errors::input_hint(
                    format!("selector {s:?}: unknown key {k:?}"),
                    "use NAME, name:N, id:N, type:T, guid:G, text:S, path:1.0 or *",
                ));
            }
        })
    }

    pub fn matches(&self, v: &ViewElem) -> bool {
        let e = &v.elem;
        match self {
            Selector::All => true,
            Selector::Name(n) => e.identifier().eq_ignore_ascii_case(n),
            Selector::Id(i) => e.element_id() == Some(*i),
            Selector::Type(t) => {
                let tb = access::toolbox_identity(e);
                // a toolbox entry name (Rectangle, Ellipse, Rechteck, Basis/Rechteck)
                // selects exactly that entry, not every shape variant of its type
                let entries: Vec<&str> = visusys_model::TemplateStore::builtin()
                    .entries()
                    .iter()
                    .filter(|te| {
                        te.record.key.eq_ignore_ascii_case(t)
                            || te.record.entry_en.eq_ignore_ascii_case(t)
                            || te.record.entry_de.eq_ignore_ascii_case(t)
                    })
                    .map(|te| te.record.key.as_str())
                    .collect();
                if entries.is_empty() {
                    e.type_name().eq_ignore_ascii_case(t)
                        || e.element_name().eq_ignore_ascii_case(t)
                        || tb
                            .variant
                            .as_deref()
                            .is_some_and(|k| k.eq_ignore_ascii_case(t))
                } else {
                    tb.template_key
                        .as_deref()
                        .is_some_and(|k| entries.contains(&k))
                }
            }
            Selector::Guid(g) => e.guid().is_some_and(|x| {
                x.to_string()
                    .trim_matches(['{', '}'])
                    .eq_ignore_ascii_case(g)
            }),
            Selector::Text(s) => {
                let s = s.to_lowercase();
                access::text(e).is_some_and(|t| t.to_lowercase().contains(&s))
            }
            Selector::Path(p) => v.path == *p,
        }
    }
}

fn parse_path(s: &str) -> anyhow::Result<Vec<usize>> {
    s.split(['.', '/'])
        .map(|x| {
            x.trim()
                .parse()
                .map_err(|_| errors::input(format!("path {s:?}: expected numbers like 1.0")))
        })
        .collect()
}

pub fn parse_selectors(v: &[String]) -> anyhow::Result<Vec<Selector>> {
    v.iter().map(|s| Selector::parse(s)).collect()
}

/// Elements of a page matching any selector (depth-first order).
pub fn select<'a>(page: &'a ViewPage, sels: &[Selector]) -> Vec<&'a ViewElem> {
    page.flat()
        .into_iter()
        .filter(|v| sels.iter().any(|s| s.matches(v)))
        .collect()
}

/// [`select`] that fails when nothing matches.
pub fn select_some<'a>(
    page: &'a ViewPage,
    sels: &[Selector],
    raw: &[String],
) -> anyhow::Result<Vec<&'a ViewElem>> {
    let v = select(page, sels);
    if v.is_empty() {
        let names: Vec<String> = page
            .flat()
            .iter()
            .take(12)
            .map(|e| format!("{} ({})", path_text(&e.path), e.elem.identifier()))
            .collect();
        return Err(errors::input_hint(
            format!(
                "no element on page {} {:?} matches {}",
                page.number,
                page.name,
                raw.join(" / ")
            ),
            format!(
                "elements: {}{}",
                names.join(", "),
                if page.count() > 12 { ", ..." } else { "" }
            ),
        ));
    }
    Ok(v)
}

pub fn path_text(p: &[usize]) -> String {
    p.iter().map(usize::to_string).collect::<Vec<_>>().join(".")
}

// ------------------------------------------------------------------ printing

/// Non-empty bindings: expression members, Tap/Toggle variables and
/// expressions inside input actions.
pub fn bindings(repo: &Repository, e: &Element, lang: &str) -> Vec<Binding> {
    let mut out = Vec::new();
    let ty = e.type_name().to_string();
    for id in e.member_ids() {
        let info = props::describe(repo, &ty, id);
        let PropKind::Expression { type_class, .. } = &info.kind else {
            continue;
        };
        let Some(text) = e.member_str(id) else {
            continue;
        };
        if props::expression_is_empty(text) {
            continue;
        }
        let r = describe_ref(repo, &ty, id, lang);
        out.push(Binding {
            property: r.display(),
            id: Some(id),
            expression: text.to_string(),
            type_class: type_class.clone(),
            write: false,
        });
    }
    for ci in actions::complex_inputs(e) {
        if !props::expression_is_empty(&ci.variable) {
            out.push(Binding {
                property: format!("Input configuration > {}", ci.name),
                id: None,
                expression: ci.variable.clone(),
                type_class: "Bool".into(),
                write: true,
            });
        }
    }
    for ev in actions::input_actions(e) {
        for (i, a) in ev.actions.iter().enumerate() {
            let found = std::cell::RefCell::new(Vec::new());
            let mut a2 = a.clone();
            a2.rewrite_expressions(&|s: &str| {
                found.borrow_mut().push(s.to_string());
                None
            });
            for s in found.into_inner() {
                out.push(Binding {
                    property: format!("Input configuration > {} > action {}", ev.event, i + 1),
                    id: None,
                    expression: s,
                    type_class: String::new(),
                    write: false,
                });
            }
        }
    }
    out
}

/// One binding expression of an element.
#[derive(Debug, Clone)]
pub struct Binding {
    pub property: String,
    pub id: Option<u32>,
    pub expression: String,
    /// Expected type class from the descriptor (`Bool`, `Int`, …); empty =
    /// any.
    #[cfg_attr(feature = "edit", allow(dead_code))]
    pub type_class: String,
    /// Write target (Tap / Toggle variable).
    pub write: bool,
}

/// Summary JSON of one element (recursive with `children`).
pub fn elem_json(repo: &Repository, v: &ViewElem, lang: &str, with_props: bool) -> Value {
    let e = &v.elem;
    let tb = access::toolbox_identity(e);
    let f = geometry::frame(e);
    let mut o = json!({
        "path": path_text(&v.path),
        "identifier": e.identifier(),
        "name": e.element_name(),
        "type": e.type_name(),
        "variant": tb.variant,
        "template": tb.template_key,
        "id": e.element_id(),
        "guid": e.guid().map(|g| g.to_string()),
        "frame": { "x": f.x, "y": f.y, "w": f.w, "h": f.h },
        "angle": geometry::angle(e),
        "text": access::text(e),
        "tooltip": access::tooltip(e),
        "bindings": bindings(repo, e, lang).iter().map(|b| json!({
            "property": b.property,
            "id": b.id,
            "expression": b.expression,
            "write": b.write,
        })).collect::<Vec<_>>(),
    });
    let refs = frames::frame_references(e);
    if !refs.is_empty() {
        o["references"] = json!(
            refs.iter()
                .map(|r| json!({
                    "visu": r.visu_name,
                    "parameters": r.parameters.iter().map(|p| json!({
                        "name": p.name,
                        "type": p.iec_type,
                        "scope": format!("{:?}", p.scope),
                        "value": p.value_expression,
                    })).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>()
        );
    }
    if with_props {
        o["props"] = Value::Array(prop_rows(repo, e, lang).iter().map(PropRow::json).collect());
    }
    o["children"] = Value::Array(
        v.children
            .iter()
            .map(|c| elem_json(repo, c, lang, with_props))
            .collect(),
    );
    o
}

/// One property row of an element.
pub struct PropRow {
    pub label: String,
    pub id: u32,
    pub path: Option<String>,
    pub kind: String,
    pub value: PropValue,
    pub set: bool,
    pub default: bool,
    pub in_panel: bool,
}

impl PropRow {
    pub fn json(&self) -> Value {
        json!({
            "label": self.label,
            "id": self.id,
            "path": self.path,
            "kind": self.kind,
            "value": values::value_json(&self.value),
            "text": values::value_text(&self.value),
            "set": self.set,
            "default": self.default,
            "in_panel": self.in_panel,
        })
    }
}

/// Every panel row with a value (leaf rows), then stored members that have
/// no panel row.
pub fn prop_rows(repo: &Repository, e: &Element, lang: &str) -> Vec<PropRow> {
    let ty = e.type_name().to_string();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    fn walk(
        repo: &Repository,
        e: &Element,
        ty: &str,
        nodes: &[PanelNode],
        prefix: &mut Vec<String>,
        seen: &mut std::collections::HashSet<u32>,
        out: &mut Vec<PropRow>,
    ) {
        for n in nodes {
            prefix.push(n.label.clone());
            let info = props::describe(repo, ty, n.id);
            let value = props::get(repo, e, n.id);
            let no_points = info.kind == PropKind::Points && value == PropValue::Unset;
            if info.kind != PropKind::Struct && !no_points && seen.insert(n.id) {
                out.push(PropRow {
                    label: prefix.join(" > "),
                    id: n.id,
                    path: info.path.clone(),
                    kind: values::kind_name(&info.kind),
                    value,
                    set: props::is_set(e, n.id),
                    default: props::is_default(repo, e, n.id),
                    in_panel: true,
                });
            }
            walk(repo, e, ty, &n.children, prefix, seen, out);
            prefix.pop();
        }
    }
    if let Some(panel) = repo.panel(&ty, lang) {
        walk(repo, e, &ty, &panel, &mut Vec::new(), &mut seen, &mut out);
    }
    for id in e.member_ids() {
        if seen.insert(id) {
            let info = props::describe(repo, &ty, id);
            let r = describe_ref(repo, &ty, id, lang);
            out.push(PropRow {
                label: r.display(),
                id,
                path: info.path.clone(),
                kind: values::kind_name(&info.kind),
                value: props::get(repo, e, id),
                set: true,
                default: props::is_default(repo, e, id),
                in_panel: false,
            });
        }
    }
    out
}

fn clip(s: &str, n: usize) -> String {
    let one_line = s.replace(['\r', '\n'], " ");
    if one_line.chars().count() > n {
        format!("{}…", one_line.chars().take(n).collect::<String>())
    } else {
        one_line
    }
}

/// Human tree of elements.
pub fn print_elems(
    repo: &Repository,
    elems: &[&ViewElem],
    lang: &str,
    with_props: bool,
    recurse: bool,
    out: &mut String,
) {
    use crate::output::style;
    for v in elems {
        let e = &v.elem;
        let depth = v.path.len().saturating_sub(1);
        let pad = "  ".repeat(depth + 1);
        let tb = access::toolbox_identity(e);
        let f = geometry::frame(e);
        let ident = if e.identifier().is_empty() {
            "(unnamed)".to_string()
        } else {
            e.identifier().to_string()
        };
        let mut kind = e.type_name().to_string();
        if let Some(var) = &tb.variant {
            kind.push('/');
            kind.push_str(var);
        }
        out.push_str(&format!(
            "{pad}{} {}  {}  {}{}\n",
            style::dim(&format!("[{}]", path_text(&v.path))),
            style::bold(&ident),
            e.element_name(),
            style::accent(&kind),
            tb.template_key
                .as_deref()
                .map(|k| format!("  ({k})"))
                .unwrap_or_default()
        ));
        let mut line = format!("{pad}    frame {},{} {}x{}", f.x, f.y, f.w, f.h);
        let angle = geometry::angle(e);
        if angle != 0 {
            line.push_str(&format!("  angle {angle}"));
        }
        if let Some(id) = e.element_id() {
            line.push_str(&format!("  id {id}"));
        }
        if let Some(t) = access::text(e).filter(|t| !t.is_empty()) {
            line.push_str(&format!("  text {:?}", clip(t, 60)));
        }
        out.push_str(&line);
        out.push('\n');
        for b in bindings(repo, e, lang) {
            out.push_str(&format!(
                "{pad}    {} {} = {}\n",
                style::dim(if b.write { "write" } else { "bind " }),
                b.property,
                clip(&b.expression, 80)
            ));
        }
        for r in frames::frame_references(e) {
            let params = r
                .parameters
                .iter()
                .map(|p| match p.value_expression.as_deref() {
                    Some(v) if !v.trim().is_empty() => format!("{} := {v}", p.name),
                    _ => format!("{} (unassigned)", p.name),
                })
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!(
                "{pad}    {} {} ({params})\n",
                style::dim("ref  "),
                r.visu_name
            ));
        }
        if with_props {
            for r in prop_rows(repo, e, lang) {
                let state = if !r.set {
                    style::dim("(not set)")
                } else if r.default {
                    style::dim("(default)")
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "{pad}      {} {} = {} {}\n",
                    r.label,
                    style::dim(&format!(
                        "[{}{}]",
                        r.id,
                        r.path
                            .as_deref()
                            .map(|p| format!(" {p}"))
                            .unwrap_or_default()
                    )),
                    clip(&values::value_text(&r.value), 100),
                    state
                ));
            }
        }
        if recurse {
            let kids: Vec<&ViewElem> = v.children.iter().collect();
            print_elems(repo, &kids, lang, with_props, true, out);
        }
    }
}
