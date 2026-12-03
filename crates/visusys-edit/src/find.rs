//! Find & replace across a selection, a page or the whole document.
//!
//! Searches variable expressions (all bindings: expression members, frame
//! parameters, input-action fields, Tap/Toggle variables), static texts and
//! tooltips, element names, image ids and style colour/font names. Three
//! modes:
//!
//! * [`MatchMode::InstancePath`] — symbol-aware: replaces an instance-path
//!   prefix segment by segment (`PLC_PRG.fbPump1` does not match
//!   `fbPump10`), never inside string literals or comments, never in
//!   unrelated identifiers (expressions only);
//! * [`MatchMode::Plain`] — literal text, optional case sensitivity and
//!   whole-word matching;
//! * [`MatchMode::Regex`] — regular expressions with `$1` group references
//!   in the replacement.
//!
//! [`find`] returns a typed hit list with before/after for the preview;
//! [`replace`] turns all or selected hits into one undoable plan.

use std::collections::BTreeMap;

use regex::{NoExpand, Regex, RegexBuilder};
use visusys_model::props::PropKind;
use visusys_model::{ColorValue, Document, ElemId, Element, PageId, PropValue, access, ids, props};
use visusys_symbols::rewrite;

use crate::bindings::{self, BindingSite};
use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Scope};

/// How the search text is matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchMode {
    /// Literal text.
    Plain {
        /// Match case.
        case_sensitive: bool,
        /// Only whole words (identifier boundaries).
        whole_word: bool,
    },
    /// Regular expression (`regex` crate syntax); `$1`, `${name}` in the
    /// replacement.
    Regex {
        /// Match case.
        case_sensitive: bool,
    },
    /// Instance-path prefix in expressions (symbol-aware).
    InstancePath,
}

/// What to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Targets {
    /// Variable expressions.
    pub expressions: bool,
    /// Static texts and tooltips.
    pub texts: bool,
    /// Element names.
    pub names: bool,
    /// Image ids.
    pub image_ids: bool,
    /// Style colour and font names.
    pub style_names: bool,
}

impl Default for Targets {
    fn default() -> Self {
        Targets {
            expressions: true,
            texts: false,
            names: false,
            image_ids: false,
            style_names: false,
        }
    }
}

impl Targets {
    /// Everything.
    pub fn all() -> Self {
        Targets {
            expressions: true,
            texts: true,
            names: true,
            image_ids: true,
            style_names: true,
        }
    }
}

/// A find & replace query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// Search text, pattern or instance path.
    pub find: String,
    /// Replacement.
    pub replace: String,
    /// Matching mode.
    pub mode: MatchMode,
    /// What to search.
    pub targets: Targets,
    /// Where to search.
    pub scope: Scope,
}

/// Where a hit is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HitSite {
    /// A binding.
    Binding(BindingSite),
    /// Static text (`ids::TEXT`) or tooltip (`ids::TOOLTIP`).
    Text(u32),
    /// The element name.
    Name,
    /// An image-id member.
    ImageId(u32),
    /// The style name of a colour member.
    StyleColor(u32),
    /// The style name of the font.
    StyleFont,
}

/// One hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Index in the hit list (pass to [`replace`] to select hits).
    pub index: usize,
    /// Page.
    pub page: PageId,
    /// Page name.
    pub page_name: String,
    /// Element.
    pub element: ElemId,
    /// Element name.
    pub element_name: String,
    /// Where.
    pub site: HitSite,
    /// Human-readable location.
    pub label: String,
    /// Value before.
    pub before: String,
    /// Value after replacement.
    pub after: String,
    /// Number of matches in the value.
    pub count: usize,
    /// Why this hit cannot be replaced (invalid or duplicate name …).
    pub problem: Option<String>,
}

enum Matcher {
    Re(Regex, bool),
    Path(String),
}

impl Matcher {
    fn new(q: &Query) -> EditResult<Matcher> {
        if q.find.is_empty() {
            return Err(EditError::invalid("the search text is empty"));
        }
        Ok(match &q.mode {
            MatchMode::Plain {
                case_sensitive,
                whole_word,
            } => {
                let mut pat = regex::escape(&q.find);
                if *whole_word {
                    pat = format!(r"(?:^|\b){pat}(?:\b|$)");
                }
                let re = RegexBuilder::new(&pat)
                    .case_insensitive(!case_sensitive)
                    .build()
                    .map_err(|e| EditError::invalid(e.to_string()))?;
                Matcher::Re(re, false)
            }
            MatchMode::Regex { case_sensitive } => {
                let re = RegexBuilder::new(&q.find)
                    .case_insensitive(!case_sensitive)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| EditError::invalid(format!("invalid pattern: {e}")))?;
                Matcher::Re(re, true)
            }
            MatchMode::InstancePath => {
                if rewrite::parse_path_pattern(&q.find).is_none() {
                    return Err(EditError::invalid(format!(
                        "{:?} is not an instance path",
                        q.find
                    )));
                }
                Matcher::Path(q.find.clone())
            }
        })
    }

    /// `(new text, matches)` or `None` for no match.
    fn apply(&self, text: &str, replacement: &str, expression: bool) -> Option<(String, usize)> {
        match self {
            Matcher::Re(re, expand) => {
                let n = re.find_iter(text).count();
                if n == 0 {
                    return None;
                }
                let out = if *expand {
                    re.replace_all(text, replacement).into_owned()
                } else {
                    re.replace_all(text, NoExpand(replacement)).into_owned()
                };
                Some((out, n))
            }
            Matcher::Path(from) => {
                if !expression {
                    return None;
                }
                let r = rewrite::rewrite_prefix(text, from, replacement);
                (r.count() > 0).then(|| (r.text.clone(), r.count()))
            }
        }
    }
}

fn is_identifier(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(f) if f.is_ascii_alphabetic() || f == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Image-id members of an element (string members whose path names a
/// bitmap/static image id).
pub fn image_members(doc: &Document, e: &Element) -> Vec<u32> {
    e.member_ids()
        .into_iter()
        .filter(|&id| {
            if id == ids::IMAGE_ID {
                return true;
            }
            let info = props::describe(doc.repo(), e.type_name(), id);
            let path = info.path.unwrap_or_default().to_ascii_lowercase();
            matches!(info.kind, PropKind::Text | PropKind::ImageId)
                && (path.ends_with("bitmapid") || path.contains("staticid"))
        })
        .collect()
}

/// Finds every match of a query.
pub fn find(doc: &Document, q: &Query) -> EditResult<Vec<Hit>> {
    let m = Matcher::new(q)?;
    let repo = doc.repo();
    let mut hits = Vec::new();
    for (pid, eid) in scope::elements(doc, &q.scope) {
        let Some(p) = doc.page(pid) else { continue };
        let Some(e) = p.element(eid) else { continue };
        let ename = access::display_name(e);
        let mut push = |site: HitSite, label: String, before: &str, after: String, n: usize| {
            hits.push(Hit {
                index: 0,
                page: pid,
                page_name: p.name().to_string(),
                element: eid,
                element_name: ename.clone(),
                site,
                label,
                before: before.to_string(),
                after,
                count: n,
                problem: None,
            });
        };
        if q.targets.expressions {
            for b in bindings::bindings(repo, e) {
                if let Some((after, n)) = m.apply(&b.text, &q.replace, true) {
                    push(
                        HitSite::Binding(b.site.clone()),
                        b.label.clone(),
                        &b.text,
                        after,
                        n,
                    );
                }
            }
        }
        if q.targets.texts {
            for (id, label) in [(ids::TEXT, "Text"), (ids::TOOLTIP, "Tooltip")] {
                if let Some(t) = e.member_str(id)
                    && let Some((after, n)) = m.apply(t, &q.replace, false)
                {
                    push(HitSite::Text(id), label.to_string(), t, after, n);
                }
            }
        }
        if q.targets.names {
            let name = e.identifier();
            if let Some((after, n)) = m.apply(name, &q.replace, false) {
                push(HitSite::Name, "Element name".to_string(), name, after, n);
            }
        }
        if q.targets.image_ids {
            for id in image_members(doc, e) {
                if let Some(t) = e.member_str(id)
                    && let Some((after, n)) = m.apply(t, &q.replace, false)
                {
                    let label = bindings::member_label(repo, e.type_name(), id);
                    push(HitSite::ImageId(id), label, t, after, n);
                }
            }
        }
        if q.targets.style_names {
            for id in e.member_ids() {
                match props::get(repo, e, id) {
                    PropValue::Color(ColorValue::Named { name, .. }) => {
                        if let Some((after, n)) = m.apply(&name, &q.replace, false) {
                            let label = bindings::member_label(repo, e.type_name(), id);
                            push(HitSite::StyleColor(id), label, &name, after, n);
                        }
                    }
                    PropValue::Font(f) if id == ids::FONT => {
                        if let Some(sn) = &f.style_name
                            && let Some((after, n)) = m.apply(sn, &q.replace, false)
                        {
                            push(HitSite::StyleFont, "Font".to_string(), sn, after, n);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // validate names: IEC identifiers, unique per page after the change
    let renames: BTreeMap<(PageId, ElemId), String> = hits
        .iter()
        .filter(|h| h.site == HitSite::Name)
        .map(|h| ((h.page, h.element), h.after.to_ascii_lowercase()))
        .collect();
    let mut final_names: BTreeMap<PageId, Vec<String>> = BTreeMap::new();
    for &(pid, _) in renames.keys() {
        if final_names.contains_key(&pid) {
            continue;
        }
        let Some(p) = doc.page(pid) else { continue };
        let names = p
            .all_ids()
            .into_iter()
            .filter_map(|o| {
                renames
                    .get(&(pid, o))
                    .cloned()
                    .or_else(|| p.element(o).map(|e| e.identifier().to_ascii_lowercase()))
            })
            .collect();
        final_names.insert(pid, names);
    }
    for h in hits.iter_mut().filter(|h| h.site == HitSite::Name) {
        if !is_identifier(&h.after) {
            h.problem = Some(format!("{:?} is not an IEC identifier", h.after));
            continue;
        }
        let lower = h.after.to_ascii_lowercase();
        let uses = final_names
            .get(&h.page)
            .map_or(0, |v| v.iter().filter(|n| **n == lower).count());
        if uses > 1 {
            h.problem = Some(format!("{:?} is already used on this page", h.after));
        }
    }
    for (i, h) in hits.iter_mut().enumerate() {
        h.index = i;
    }
    Ok(hits)
}

/// Builds the replacement plan for all hits (`selected = None`) or the hits
/// with the given indexes. Hits with a problem are skipped.
pub fn replace(doc: &Document, q: &Query, selected: Option<&[usize]>) -> EditResult<Plan> {
    let hits = find(doc, q)?;
    if hits.is_empty() {
        return Err(EditError::noop(format!("{:?} not found", q.find)));
    }
    let chosen: Vec<&Hit> = hits
        .iter()
        .filter(|h| selected.is_none_or(|s| s.contains(&h.index)))
        .filter(|h| h.problem.is_none())
        .collect();
    let mut by_elem: BTreeMap<(PageId, ElemId), Vec<&Hit>> = BTreeMap::new();
    for h in chosen {
        by_elem.entry((h.page, h.element)).or_default().push(h);
    }
    let repo = doc.repo();
    let style = doc
        .schema()
        .style(doc.settings.style.as_deref().unwrap_or("Flat style"));
    let mut plan = Plan::new("Replace");
    let (mut nb, mut nt) = (0, 0);
    for ((pid, eid), hs) in by_elem {
        let Some(cur) = doc.page(pid).and_then(|p| p.element(eid)) else {
            continue;
        };
        let mut e = cur.clone();
        for h in hs {
            match &h.site {
                HitSite::Binding(site) => {
                    if bindings::set_binding(repo, &mut e, site, &h.after)? {
                        nb += 1;
                    }
                }
                HitSite::Text(id) => {
                    props::set(repo, &mut e, *id, PropValue::Text(h.after.clone()))?;
                    nt += 1;
                }
                HitSite::Name => {
                    e.set_identifier(&h.after);
                }
                HitSite::ImageId(id) => {
                    props::set(repo, &mut e, *id, PropValue::Text(h.after.clone()))?;
                }
                HitSite::StyleColor(id) => {
                    if let PropValue::Color(ColorValue::Named { cached, .. }) =
                        props::get(repo, &e, *id)
                    {
                        let cached = style
                            .as_ref()
                            .and_then(|s| s.color(&h.after))
                            .unwrap_or(cached);
                        props::set(
                            repo,
                            &mut e,
                            *id,
                            PropValue::Color(ColorValue::Named {
                                name: h.after.clone(),
                                cached,
                            }),
                        )?;
                    }
                }
                HitSite::StyleFont => {
                    if let PropValue::Font(mut f) = props::get(repo, &e, ids::FONT) {
                        f.style_name = Some(h.after.clone());
                        props::set(repo, &mut e, ids::FONT, PropValue::Font(f))?;
                    }
                }
            }
        }
        plan.push(Op::Replace {
            page: pid,
            id: eid,
            element: Box::new(e),
        });
    }
    plan.count(nb, nt, 0);
    plan.finish(doc, "no replaceable hits")
}
