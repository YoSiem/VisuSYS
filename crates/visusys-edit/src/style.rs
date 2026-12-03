//! Style helpers: literal colours/fonts ↔ style tokens in bulk, and the
//! format painter.

use std::collections::{BTreeMap, HashMap};

use visusys_model::ops::element_has_property;
use visusys_model::props::{self, PropKind};
use visusys_model::{ColorValue, Document, ElemId, Element, PageId, PropValue, TemplateStore, ids};
use visusys_schema::ResolvedStyle;

use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};
use crate::scope::{self, Scope};

/// The document's style (settings), else the Flat style.
pub fn document_style(doc: &Document) -> Option<ResolvedStyle> {
    doc.schema()
        .style(doc.settings.style.as_deref().unwrap_or("Flat style"))
}

fn channel_distance(a: u32, b: u32) -> u32 {
    (0..4)
        .map(|k| {
            let x = (a >> (k * 8)) & 0xFF;
            let y = (b >> (k * 8)) & 0xFF;
            x.abs_diff(y)
        })
        .max()
        .unwrap_or(0)
}

fn color_members(doc: &Document, e: &Element) -> Vec<u32> {
    e.member_ids()
        .into_iter()
        .filter(|&id| props::describe(doc.repo(), e.type_name(), id).kind == PropKind::Color)
        .collect()
}

/// Options of [`literals_to_style`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ToStyleOptions {
    /// Maximum per-channel difference (0 = exact match only; alpha must
    /// always match).
    pub tolerance: u8,
    /// Also convert explicit fonts that equal a style font.
    pub fonts: bool,
}

/// Picks the style colour for a literal: exact (or nearest within the
/// tolerance), preferring the toolbox default's name for this member, then
/// the name the document uses most for this member, then alphabetical.
fn pick_color(style: &ResolvedStyle, v: u32, tol: u8, preferred: &[&str]) -> Option<(String, u32)> {
    let mut best: Option<(u32, usize, String, u32)> = None;
    for (name, &c) in &style.colors {
        if c >> 24 != v >> 24 {
            continue;
        }
        let d = channel_distance(c, v);
        if d > u32::from(tol) {
            continue;
        }
        let rank = preferred
            .iter()
            .position(|p| p == name)
            .unwrap_or(preferred.len());
        let cand = (d, rank, name.clone(), c);
        if best
            .as_ref()
            .is_none_or(|b| (cand.0, cand.1, &cand.2) < (b.0, b.1, &b.2))
        {
            best = Some(cand);
        }
    }
    best.map(|(_, _, n, c)| (n, c))
}

/// Converts literal colours (and, optionally, explicit fonts) to style
/// tokens of `style` (default: the document's style).
pub fn literals_to_style(
    doc: &Document,
    scope: &Scope,
    style: Option<&ResolvedStyle>,
    opts: ToStyleOptions,
) -> EditResult<Plan> {
    let owned;
    let style = match style {
        Some(s) => s,
        None => {
            owned = document_style(doc).ok_or_else(|| EditError::invalid("no style available"))?;
            &owned
        }
    };
    let repo = doc.repo();
    // names the document uses per member id, most used first
    let mut usage: HashMap<u32, BTreeMap<String, usize>> = HashMap::new();
    for p in doc.pages() {
        for id in p.all_ids() {
            let Some(e) = p.element(id) else { continue };
            for mid in color_members(doc, e) {
                if let PropValue::Color(ColorValue::Named { name, .. }) = props::get(repo, e, mid) {
                    *usage.entry(mid).or_default().entry(name).or_default() += 1;
                }
            }
        }
    }
    let mut plan = Plan::new("Convert to style tokens");
    for (pid, eid) in scope::elements(doc, scope) {
        let Some(cur) = doc.page(pid).and_then(|p| p.element(eid)) else {
            continue;
        };
        let mut e = cur.clone();
        let mut changed = false;
        for mid in color_members(doc, &e) {
            let PropValue::Color(ColorValue::Argb(v)) = props::get(repo, &e, mid) else {
                continue;
            };
            let variant = props::variant_of(&e);
            let default_name = TemplateStore::builtin()
                .default_member(e.type_name(), variant.as_deref(), mid)
                .and_then(visusys_model::value::decode_color)
                .and_then(|c| match c {
                    ColorValue::Named { name, .. } => Some(name),
                    _ => None,
                });
            let mut preferred: Vec<String> = default_name.into_iter().collect();
            if let Some(u) = usage.get(&mid) {
                let mut v: Vec<(&String, &usize)> = u.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                preferred.extend(v.into_iter().map(|(n, _)| n.clone()));
            }
            let pref: Vec<&str> = preferred.iter().map(String::as_str).collect();
            if let Some((name, cached)) = pick_color(style, v, opts.tolerance, &pref) {
                props::set(
                    repo,
                    &mut e,
                    mid,
                    PropValue::Color(ColorValue::Named { name, cached }),
                )?;
                changed = true;
            }
        }
        if opts.fonts
            && let PropValue::Font(f) = props::get(repo, &e, ids::FONT)
            && f.style_name.is_none()
        {
            let hit = style.fonts.iter().find(|(_, sf)| {
                sf.family.eq_ignore_ascii_case(&f.family)
                    && (sf.size.round() as i32) == f.size
                    && sf.style.0 == f.style
            });
            if let Some((name, _)) = hit {
                let mut nf = f.clone();
                nf.style_name = Some(name.clone());
                props::set(repo, &mut e, ids::FONT, PropValue::Font(nf))?;
                changed = true;
            }
        }
        if changed {
            plan.push(Op::Replace {
                page: pid,
                id: eid,
                element: Box::new(e),
            });
        }
    }
    plan.finish(doc, "no literal colour or font matches a style token")
}

/// Detaches elements from the style: named colours become their literal
/// value (from `style`, else the cached value), style fonts become explicit
/// fonts.
pub fn detach_from_style(
    doc: &Document,
    scope: &Scope,
    style: Option<&ResolvedStyle>,
) -> EditResult<Plan> {
    let owned = document_style(doc);
    let style = style.or(owned.as_ref());
    let lookup = |n: &str| style.and_then(|s| s.color(n));
    let repo = doc.repo();
    let mut plan = Plan::new("Detach from style");
    for (pid, eid) in scope::elements(doc, scope) {
        let Some(cur) = doc.page(pid).and_then(|p| p.element(eid)) else {
            continue;
        };
        let mut e = cur.clone();
        let mut changed = false;
        for mid in color_members(doc, &e) {
            if let PropValue::Color(c @ ColorValue::Named { .. }) = props::get(repo, &e, mid) {
                let v = c.resolve(&lookup);
                props::set(repo, &mut e, mid, PropValue::Color(ColorValue::Argb(v)))?;
                changed = true;
            }
        }
        if let PropValue::Font(f) = props::get(repo, &e, ids::FONT)
            && (f.style_name.is_some() || matches!(f.color, ColorValue::Named { .. }))
        {
            let mut nf = f.clone();
            nf.style_name = None;
            nf.color = ColorValue::Argb(f.color.resolve(&lookup));
            props::set(repo, &mut e, ids::FONT, PropValue::Font(nf))?;
            changed = true;
        }
        if changed {
            plan.push(Op::Replace {
                page: pid,
                id: eid,
                element: Box::new(e),
            });
        }
    }
    plan.finish(doc, "nothing uses the style")
}

/// Which groups of look members the format painter copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookParts {
    /// Fill colours, fill style, gradient.
    pub fill: bool,
    /// Frame colours, line width and style of shapes.
    pub frame: bool,
    /// Colour, width and style of line elements.
    pub line: bool,
    /// Font and font colours.
    pub font: bool,
    /// Text alignment and text format.
    pub text_layout: bool,
    /// Corner radius.
    pub corners: bool,
}

impl Default for LookParts {
    fn default() -> Self {
        LookParts {
            fill: true,
            frame: true,
            line: true,
            font: true,
            text_layout: true,
            corners: true,
        }
    }
}

impl LookParts {
    /// The member ids of the selected parts.
    pub fn member_ids(&self) -> Vec<u32> {
        let mut v = Vec::new();
        if self.fill {
            v.extend([
                ids::FILL_COLOR,
                ids::ALARM_FILL_COLOR,
                ids::FILL_FLAGS,
                ids::USE_GRADIENT,
                ids::GRADIENT,
            ]);
        }
        if self.frame {
            v.extend([
                ids::FRAME_COLOR,
                ids::ALARM_FRAME_COLOR,
                ids::LINE_WIDTH,
                ids::LINE_STYLE,
            ]);
        }
        if self.line {
            v.extend([
                ids::COLOR,
                ids::ALARM_COLOR,
                ids::LINE_ELEMENT_WIDTH,
                ids::LINE_ELEMENT_STYLE,
            ]);
        }
        if self.font {
            v.extend([
                ids::FONT,
                ids::FONT_NAME,
                ids::FONT_HEIGHT,
                ids::FONT_FLAGS,
                ids::FONT_COLOR,
                ids::FONT_ALARM_COLOR,
            ]);
        }
        if self.text_layout {
            v.extend([ids::H_ALIGN, ids::V_ALIGN, ids::TEXT_FORMAT]);
        }
        if self.corners {
            v.extend([ids::RADIUS_MODE, ids::RADIUS]);
        }
        v
    }
}

/// Format painter: copies the look members of `source` to `targets`,
/// limited to members the target's type has.
pub fn copy_look(
    doc: &Document,
    page: PageId,
    source: ElemId,
    targets: &[ElemId],
    parts: LookParts,
) -> EditResult<Plan> {
    let p = doc
        .page(page)
        .ok_or_else(|| EditError::invalid("page not found"))?;
    let src = p
        .element(source)
        .ok_or_else(|| EditError::invalid("source element not found"))?;
    let repo = doc.repo();
    let mut plan = Plan::new("Copy look");
    let members: Vec<(u32, visusys_model::visusys_archive::Node)> = parts
        .member_ids()
        .into_iter()
        .filter_map(|id| src.member(id).map(|n| (id, n.clone())))
        .collect();
    if members.is_empty() {
        return Err(EditError::noop(
            "the source element has none of these properties",
        ));
    }
    for (pid, eid) in scope::elements(
        doc,
        &Scope::Selection {
            page,
            ids: targets.to_vec(),
        },
    ) {
        if eid == source || !targets.contains(&eid) {
            continue;
        }
        let Some(cur) = doc.page(pid).and_then(|p| p.element(eid)) else {
            continue;
        };
        let mut e = cur.clone();
        for (id, node) in &members {
            if element_has_property(repo, &e, *id) {
                props::set(repo, &mut e, *id, PropValue::Raw(node.clone()))?;
            }
        }
        plan.push(Op::Replace {
            page: pid,
            id: eid,
            element: Box::new(e),
        });
    }
    plan.finish(doc, "the targets already look like the source")
}
