//! Name resolution scopes for bindings: every page's **own interface
//! declaration** first, then the project symbols.
//!
//! A binding on a page may reference that page's interface variables
//! (`VAR_INPUT` / `VAR_IN_OUT` / `VAR_OUTPUT`). The document stores the
//! interface text of every page, so [`page_scoped_app`] parses those
//! declarations with `visusys-symbols` and makes them visible as
//! visualization scopes ([`visusys_symbols::ExprContext::in_visu`]) —
//! also when no project symbols are loaded and also for pages the symbol
//! export does not know yet (a freshly generated frame faceplate). A page's
//! own interface replaces a stale symbol-export copy of the same visu.
//!
//! Interface types are resolved against the project's types when symbols
//! are loaded; types that cannot be resolved stay *opaque*, so members of
//! such parameters are accepted unverified (no false positives).

use visusys_model::Document;
use visusys_symbols::model::{AppModel, VisuModel};
use visusys_symbols::source::{ApplicationSource, ProjectSource, SCHEMA_ID, VisuSource};
use visusys_symbols::{
    BuildOptions, Catalog, ExprAnalysis, ExprContext, ParseCache, SymbolIndex, SymbolModel, Ty,
    analyze_expression,
};

/// The interfaces of the document's pages as an application model (no
/// project declarations).
fn interfaces_only(doc: &Document) -> Option<AppModel> {
    let visus = doc
        .pages()
        .iter()
        .map(|p| VisuSource {
            guid: format!("visusys-page-{}", p.id().0),
            name: p.name().to_string(),
            interface: Some(p.interface().to_string()).filter(|s| !s.trim().is_empty()),
            ..Default::default()
        })
        .collect();
    let src = ProjectSource {
        schema: SCHEMA_ID.to_string(),
        applications: vec![ApplicationSource {
            guid: "visusys-pages".into(),
            name: "Application".into(),
            active: true,
            visus,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut cache = ParseCache::default();
    static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    let model = SymbolModel::build_with(
        &src,
        CATALOG.get_or_init(Catalog::builtin),
        &mut cache,
        &BuildOptions::default(),
    );
    let app = model.active_app();
    model.apps.into_iter().nth(app)
}

/// Re-targets a type of the interfaces-only model at the project model:
/// named types are looked up by (qualified) name; unknown ones become
/// opaque.
fn retarget(t: &Ty, from: &AppModel, to: &AppModel) -> Ty {
    let lookup = |name: &str| -> Option<Ty> {
        let n = name.trim();
        if let Some((ns, last)) = n.rsplit_once('.')
            && let Some(id) = to.registry.by_qualified(ns, last)
        {
            return Some(Ty::Def(id));
        }
        let last = n.rsplit('.').next().unwrap_or(n);
        to.registry.by_name(last).first().map(|id| Ty::Def(*id))
    };
    match t {
        Ty::Def(id) => {
            let Some(d) = from.registry.defs.get(*id) else {
                return Ty::Opaque {
                    name: String::new(),
                    library: None,
                };
            };
            let q = d.qualified_name();
            lookup(&q).unwrap_or(Ty::Opaque {
                name: q,
                library: None,
            })
        }
        Ty::Opaque { name, library } => lookup(name).unwrap_or(Ty::Opaque {
            name: name.clone(),
            library: library.clone(),
        }),
        Ty::Array { dims, elem } => Ty::Array {
            dims: dims.clone(),
            elem: Box::new(retarget(elem, from, to)),
        },
        Ty::Pointer(x) => Ty::Pointer(Box::new(retarget(x, from, to))),
        Ty::Reference(x) => Ty::Reference(Box::new(retarget(x, from, to))),
        other => other.clone(),
    }
}

/// An application model in which every page of `doc` is a visualization
/// scope with its own interface: the project symbols' application with the
/// page interfaces added (replacing same-named visus), or — without
/// symbols — a model holding only the page interfaces.
pub fn page_scoped_app(doc: &Document, symbols: Option<&SymbolIndex>) -> Option<AppModel> {
    let pages = interfaces_only(doc);
    let Some(ix) = symbols else {
        return pages;
    };
    let mut base = ix.app().clone();
    if let Some(pages) = pages {
        for v in &pages.visus {
            let mut nv: VisuModel = v.clone();
            for m in &mut nv.interface {
                m.ty = retarget(&m.ty, &pages, &base);
            }
            match base
                .visus
                .iter_mut()
                .find(|x| x.name.eq_ignore_ascii_case(&nv.name))
            {
                Some(slot) => {
                    // keep the export's interface when the page has none
                    if !nv.interface.is_empty() || slot.interface.is_empty() {
                        slot.interface = nv.interface;
                    }
                }
                None => base.visus.push(nv),
            }
        }
    }
    Some(base)
}

/// Analyses a binding expression of page `page` in a page-scoped model.
pub fn analyze_on_page(app: &AppModel, page: &str, text: &str, ctx: &ExprContext) -> ExprAnalysis {
    let ctx = ctx.clone().in_visu(page);
    analyze_expression(app, text, &ctx)
}
