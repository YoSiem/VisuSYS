//! Property keys and values as text: resolving "Label path", member paths
//! and ids; parsing and formatting [`PropValue`]s.

use serde_json::{Value, json};
use visusys_model::props::{self, PropKind};
use visusys_model::value::{ColorValue, FontValue, Gradient, Point};
use visusys_model::{Element, PropValue};
use visusys_schema::{PanelNode, Repository, Resolution, Schema, property_id};

use crate::errors;

/// A resolved property of an element type.
#[derive(Debug, Clone)]
pub struct PropRef {
    pub id: u32,
    /// Properties-panel label path (empty if the member has no panel row).
    pub label: Vec<String>,
    /// Member path, if known.
    pub path: Option<String>,
}

impl PropRef {
    pub fn label_text(&self) -> String {
        self.label.join(" > ")
    }

    /// The best human name: label path, else member path, else id.
    pub fn display(&self) -> String {
        if !self.label.is_empty() {
            self.label_text()
        } else if let Some(p) = &self.path {
            p.clone()
        } else {
            self.id.to_string()
        }
    }
}

/// Label path, member path and id of property `id` of `type_name`.
pub fn describe_ref(repo: &Repository, type_name: &str, id: u32, lang: &str) -> PropRef {
    PropRef {
        id,
        label: repo.label_path(type_name, id, lang).unwrap_or_default(),
        path: repo.resolve(type_name, id).map(|r| r.path.to_string()),
    }
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

fn collect_paths(nodes: &[PanelNode], prefix: &mut Vec<String>, out: &mut Vec<(Vec<String>, u32)>) {
    for n in nodes {
        prefix.push(n.label.clone());
        out.push((prefix.clone(), n.id));
        collect_paths(&n.children, prefix, out);
        prefix.pop();
    }
}

/// Drops later entries with an id already seen (order kept).
fn unique_ids(hits: Vec<&(Vec<String>, u32)>) -> Vec<&(Vec<String>, u32)> {
    let mut seen = std::collections::HashSet::new();
    hits.into_iter()
        .filter(|(_, id)| seen.insert(*id))
        .collect()
}

/// `Label > Path [member.path]; …` (at most 8).
fn candidates(repo: &Repository, type_name: &str, hits: &[&(Vec<String>, u32)]) -> String {
    let mut s = hits
        .iter()
        .take(8)
        .map(|(p, id)| match repo.resolve(type_name, *id) {
            Some(r) => format!("{} [{}]", p.join(" > "), r.path),
            None => p.join(" > "),
        })
        .collect::<Vec<_>>()
        .join("; ");
    if hits.len() > 8 {
        s.push_str(&format!("; … ({} in all)", hits.len()));
    }
    s
}

fn example(repo: &Repository, type_name: &str, hit: &(Vec<String>, u32)) -> String {
    let label = format!("\"{}\"", hit.0.join("/"));
    match repo.resolve(type_name, hit.1) {
        Some(r) => format!("{label} or {}", r.path),
        None => label,
    }
}

/// `a > B/c ` → `a/b/c` (case, blanks and the separator kind ignored).
fn key_norm(s: &str) -> String {
    s.replace('>', "/")
        .split('/')
        .map(norm)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `id` is a member of `type_name` itself (its descriptor, a
/// dynamic-array element or a synthetic member) — not a member that only
/// another element type declares.
pub fn is_own_member(repo: &Repository, type_name: &str, id: u32) -> bool {
    matches!(
        repo.resolve(type_name, id).map(|r| r.how),
        Some(Resolution::Descriptor | Resolution::ArrayElement { .. } | Resolution::Synthetic)
    )
}

/// Resolves a property given as numeric id, member path or Properties-panel
/// label path (`Colors/Normal state/Fill color`, `>` also separates, case
/// does not matter). Order: id, the exact label path, a member path of the
/// type itself, a unique label-path suffix. Ambiguous and unknown keys are
/// refused with the candidates.
pub fn resolve_key(
    repo: &Repository,
    type_name: &str,
    key: &str,
    lang: &str,
) -> anyhow::Result<PropRef> {
    let k = key.trim();
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()) {
        let id: u32 = k
            .parse()
            .map_err(|_| errors::input(format!("property id {k:?} is out of range")))?;
        return Ok(describe_ref(repo, type_name, id, lang));
    }
    let mut all = Vec::new();
    if let Some(panel) = repo.panel(type_name, lang) {
        collect_paths(&panel, &mut Vec::new(), &mut all);
    }
    let want = key_norm(k);
    let ambiguous = |hits: &[&(Vec<String>, u32)]| {
        errors::input_hint(
            format!(
                "property {k:?} is ambiguous for {type_name}: {}",
                candidates(repo, type_name, hits)
            ),
            format!(
                "give the full label path or the member path, e.g. {}",
                example(repo, type_name, hits[0])
            ),
        )
    };
    // 1. the exact label path (labels may contain '/' themselves)
    let exact = unique_ids(
        all.iter()
            .filter(|(p, _)| !want.is_empty() && key_norm(&p.join("/")) == want)
            .collect(),
    );
    match exact.len() {
        0 => {}
        1 => return Ok(describe_ref(repo, type_name, exact[0].1, lang)),
        _ => return Err(ambiguous(&exact)),
    }
    // 2. a member path of this type (a member that only another type
    // declares does not count: setting it would have no visible effect)
    if !k.contains(['/', '>', ' ']) {
        let id = property_id(k);
        let by_path = repo
            .element(type_name)
            .and_then(|t| t.member_by_path(k))
            .map(|m| m.id);
        if let Some(id) = by_path.or(is_own_member(repo, type_name, id).then_some(id)) {
            return Ok(describe_ref(repo, type_name, id, lang));
        }
    }
    // 3. a unique label-path suffix ("Fill color" if only one exists)
    let suffix = unique_ids(
        all.iter()
            .filter(|(p, _)| {
                !want.is_empty()
                    && (1..p.len()).any(|n| key_norm(&p[p.len() - n..].join("/")) == want)
            })
            .collect(),
    );
    match suffix.len() {
        0 => {}
        1 => return Ok(describe_ref(repo, type_name, suffix[0].1, lang)),
        _ => return Err(ambiguous(&suffix)),
    }
    // nothing matched: offer the properties with the same last label
    let near = unique_ids(
        all.iter()
            .filter(|(p, _)| {
                let last = p.last().map(|l| key_norm(l)).unwrap_or_default();
                !last.is_empty() && (want == last || want.ends_with(&format!("/{last}")))
            })
            .collect(),
    );
    if !near.is_empty() {
        return Err(errors::input_hint(
            format!(
                "{type_name} has no property {k:?}; properties named {:?}: {}",
                near[0].0.last().cloned().unwrap_or_default(),
                candidates(repo, type_name, &near)
            ),
            format!(
                "give one of these label paths or member paths, e.g. {}",
                example(repo, type_name, near[0])
            ),
        ));
    }
    Err(errors::input_hint(
        format!("{type_name} has no property {k:?}"),
        format!(
            "list the properties with `visusys-cli schema show {type_name}` (label paths, member \
             paths and ids are accepted; labels are in --lang {lang})"
        ),
    ))
}

// ---------------------------------------------------------------- formatting

/// `#AARRGGBB`.
pub fn hex_color(v: u32) -> String {
    format!("#{v:08X}")
}

fn color_text(c: &ColorValue) -> String {
    match c {
        ColorValue::Argb(v) | ColorValue::Legacy(v) => hex_color(*v),
        ColorValue::Named { name, .. } => format!("style:{name}"),
    }
}

fn font_text(f: &FontValue) -> String {
    let mut parts = vec![f.family.clone(), f.size.to_string()];
    for (bit, n) in [
        (1, "bold"),
        (2, "italic"),
        (4, "underline"),
        (8, "strikeout"),
    ] {
        if f.style & bit != 0 {
            parts.push(n.into());
        }
    }
    parts.push(format!("color={}", color_text(&f.color)));
    let s = parts.join(", ");
    match &f.style_name {
        Some(n) => format!("style:{n} ({s})"),
        None => s,
    }
}

fn points_text(p: &[Point]) -> String {
    p.iter()
        .map(|p| format!("{},{}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Text form of a value (readable back by [`parse_value`] for every kind
/// except raw trees).
pub fn value_text(v: &PropValue) -> String {
    match v {
        PropValue::Unset => String::new(),
        PropValue::Int { value, .. } => value.to_string(),
        PropValue::Float(f) => f.to_string(),
        PropValue::Bool(b) => b.to_string(),
        PropValue::Text(s) | PropValue::Expression(s) | PropValue::Enum(s) => s.clone(),
        PropValue::Color(c) => color_text(c),
        PropValue::Font(f) => font_text(f),
        PropValue::Gradient(g) => serde_json::to_string(g).unwrap_or_default(),
        PropValue::Points(p) => points_text(p),
        PropValue::Raw(n) => format!("<raw {}>", n.type_name().unwrap_or("node")),
    }
}

/// `"int"`, `"color"`, ...
pub fn value_kind(v: &PropValue) -> &'static str {
    match v {
        PropValue::Unset => "unset",
        PropValue::Int { .. } => "int",
        PropValue::Float(_) => "float",
        PropValue::Bool(_) => "bool",
        PropValue::Text(_) => "text",
        PropValue::Expression(_) => "expression",
        PropValue::Enum(_) => "enum",
        PropValue::Color(_) => "color",
        PropValue::Font(_) => "font",
        PropValue::Gradient(_) => "gradient",
        PropValue::Points(_) => "points",
        PropValue::Raw(_) => "raw",
    }
}

/// JSON form of a value.
pub fn value_json(v: &PropValue) -> Value {
    match v {
        PropValue::Unset => Value::Null,
        PropValue::Int { value, .. } => json!(value),
        PropValue::Float(f) => json!(f),
        PropValue::Bool(b) => json!(b),
        PropValue::Text(s) | PropValue::Expression(s) | PropValue::Enum(s) => json!(s),
        PropValue::Color(c) => match c {
            ColorValue::Argb(x) | ColorValue::Legacy(x) => json!(hex_color(*x)),
            ColorValue::Named { name, cached } => {
                json!({ "style": name, "cached": hex_color(*cached) })
            }
        },
        PropValue::Font(f) => serde_json::to_value(f).unwrap_or(Value::Null),
        PropValue::Gradient(g) => serde_json::to_value(g).unwrap_or(Value::Null),
        PropValue::Points(p) => json!(p.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()),
        PropValue::Raw(n) => json!({ "raw": n.dump() }),
    }
}

/// Name of a [`PropKind`].
pub fn kind_name(k: &PropKind) -> String {
    match k {
        PropKind::Int(w) => format!("int ({})", w.type_name()),
        PropKind::Float => "float".into(),
        PropKind::Bool => "bool".into(),
        PropKind::Text => "text".into(),
        PropKind::Expression { type_class, .. } => format!("expression ({type_class})"),
        PropKind::Enum(_) => "enum".into(),
        PropKind::Color => "color".into(),
        PropKind::Font => "font".into(),
        PropKind::Gradient => "gradient".into(),
        PropKind::Points => "points".into(),
        PropKind::ImageId => "image id".into(),
        PropKind::Struct => "group".into(),
        PropKind::Raw => "raw".into(),
    }
}

// ------------------------------------------------------------------- parsing

fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim().replace('_', "");
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.to_string()),
        None => (false, t),
    };
    let v = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(h) = t.strip_prefix("16#") {
        i64::from_str_radix(h, 16).ok()?
    } else {
        t.parse().ok()?
    };
    Some(if neg { -v } else { v })
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Parses a colour: `#RRGGBB`, `#AARRGGBB`, `0xAARRGGBB`, decimal, or
/// `style:<canonical name>`.
pub fn parse_color(schema: &Schema, s: &str) -> anyhow::Result<ColorValue> {
    let t = s.trim();
    if let Some(name) = t.strip_prefix("style:") {
        let name = name.trim();
        let cached = schema
            .style("Flat style")
            .and_then(|st| st.color(name))
            .unwrap_or(0xFF00_0000);
        return Ok(ColorValue::Named {
            name: name.to_string(),
            cached,
        });
    }
    let bad = || {
        errors::input_hint(
            format!("colour {t:?} not understood"),
            "use #RRGGBB, #AARRGGBB, 0xAARRGGBB or style:<style colour name>",
        )
    };
    if let Some(h) = t.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).map_err(|_| bad())?;
        return match h.len() {
            6 => Ok(ColorValue::Argb(0xFF00_0000 | v)),
            8 => Ok(ColorValue::Argb(v)),
            _ => Err(bad()),
        };
    }
    let v = parse_int(t).ok_or_else(bad)?;
    u32::try_from(v).map(ColorValue::Argb).map_err(|_| bad())
}

fn default_font() -> FontValue {
    FontValue {
        style_name: None,
        family: "Arial".into(),
        size: 12,
        style: 0,
        additional_style: 0,
        color: ColorValue::Argb(0xFF00_0000),
        display_name: String::new(),
        script: 0,
        double_size: 0.0,
        legacy: false,
    }
}

/// Parses a font: `style:<name>`, JSON, or `Family, size[, bold][, italic]
/// [, underline][, strikeout][, color=#RRGGBB]` (size in pixels) on top of
/// the current value.
pub fn parse_font(
    schema: &Schema,
    s: &str,
    current: Option<FontValue>,
) -> anyhow::Result<FontValue> {
    let t = s.trim();
    let mut f = current.unwrap_or_else(default_font);
    if t.starts_with('{') {
        return serde_json::from_str(t).map_err(|e| errors::input(format!("font JSON: {e}")));
    }
    if let Some(name) = t.strip_prefix("style:") {
        // `style:Font-Standard (Arial, 12, ...)` as printed by `props get`
        let name = name.split(" (").next().unwrap_or(name).trim().to_string();
        if let Some(sf) = schema
            .style("Flat style")
            .and_then(|st| st.font(&name).cloned())
        {
            f.family = sf.family.clone();
            f.size = sf.size.round() as i32;
            f.style = sf.style.0;
        }
        f.style_name = Some(name);
        return Ok(f);
    }
    f.style_name = None;
    f.style = 0;
    for (i, part) in t.split(',').map(str::trim).enumerate() {
        if part.is_empty() {
            continue;
        }
        let low = part.to_ascii_lowercase();
        match low.as_str() {
            "bold" => f.style |= 1,
            "italic" => f.style |= 2,
            "underline" => f.style |= 4,
            "strikeout" => f.style |= 8,
            "regular" => {}
            _ if low.starts_with("color=") => {
                f.color = parse_color(schema, &part["color=".len()..])?;
            }
            _ if i == 0 => f.family = part.to_string(),
            _ => {
                let px = part.trim_end_matches("px").trim();
                f.size = px.parse().map_err(|_| {
                    errors::input_hint(
                        format!("font part {part:?} not understood"),
                        "use \"Family, size, bold, italic, color=#RRGGBB\" (size in pixels)",
                    )
                })?;
            }
        }
    }
    Ok(f)
}

/// Parses points `x,y x,y …` (`;` also separates).
pub fn parse_points(s: &str) -> anyhow::Result<Vec<Point>> {
    let mut out = Vec::new();
    for tok in s.split([' ', ';', '\t']).filter(|t| !t.is_empty()) {
        let p = crate::input::parse_point(tok)?;
        out.push(Point::new(p.x, p.y));
    }
    if out.is_empty() {
        return Err(errors::input("at least one point X,Y is required"));
    }
    Ok(out)
}

/// Parses `text` for property `id` of element `e`.
pub fn parse_value(schema: &Schema, e: &Element, id: u32, text: &str) -> anyhow::Result<PropValue> {
    let repo = &schema.repository;
    let info = props::describe(repo, e.type_name(), id);
    let what = info.path.clone().unwrap_or_else(|| id.to_string());
    let bad = |expect: &str| errors::input(format!("{what}: {text:?} is not {expect}"));
    Ok(match &info.kind {
        PropKind::Int(w) => PropValue::Int {
            value: parse_int(text).ok_or_else(|| bad("an integer"))?,
            width: *w,
        },
        PropKind::Float => PropValue::Float(text.trim().parse().map_err(|_| bad("a number"))?),
        PropKind::Bool => PropValue::Bool(parse_bool(text).ok_or_else(|| bad("true/false"))?),
        PropKind::Text | PropKind::ImageId => PropValue::Text(text.to_string()),
        PropKind::Expression { .. } => PropValue::Expression(text.to_string()),
        PropKind::Enum(values) => {
            let t = text.trim();
            let v = values
                .iter()
                .find(|v| v.eq_ignore_ascii_case(t))
                .ok_or_else(|| {
                    errors::input_hint(
                        format!("{what}: {t:?} is not a value of this enumeration"),
                        format!("one of: {}", values.join(", ")),
                    )
                })?;
            PropValue::Enum(v.clone())
        }
        PropKind::Color => PropValue::Color(parse_color(schema, text)?),
        PropKind::Font => {
            let cur = match props::get(repo, e, id) {
                PropValue::Font(f) => Some(f),
                _ => None,
            };
            PropValue::Font(parse_font(schema, text, cur)?)
        }
        PropKind::Gradient => {
            let g: Gradient = serde_json::from_str(text).map_err(|err| {
                errors::input_hint(
                    format!("{what}: gradient JSON: {err}"),
                    "print the current value with `props get` (it is JSON) and edit it",
                )
            })?;
            PropValue::Gradient(g)
        }
        PropKind::Points => PropValue::Points(parse_points(text)?),
        PropKind::Struct => {
            return Err(errors::input_hint(
                format!("{what} is a group row without its own value"),
                "set one of its child rows (see `visusys-cli schema show <type>`)",
            ));
        }
        PropKind::Raw => {
            if let Some(i) = parse_int(text) {
                PropValue::int(i)
            } else if let Some(b) = parse_bool(text) {
                PropValue::Bool(b)
            } else {
                PropValue::Text(text.to_string())
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every label the Properties panel shows, for every element type,
    /// resolves (full path and last label alone) to its row or is refused as
    /// ambiguous — never "no property". Checks the built-in schema and, when
    /// present, the installed CODESYS profile.
    fn audit_labels(repo: &Repository, source: &str) {
        let mut bad = Vec::new();
        let mut checked = 0usize;
        for t in repo.elements() {
            let ty = &t.type_name;
            let Some(panel) = repo.panel(ty, "en") else {
                continue;
            };
            let mut all = Vec::new();
            collect_paths(&panel, &mut Vec::new(), &mut all);
            for (path, id) in &all {
                for key in [path.join("/"), path.last().cloned().unwrap_or_default()] {
                    checked += 1;
                    match resolve_key(repo, ty, &key, "en") {
                        Ok(r) if r.id == *id => {}
                        Ok(r) => {
                            // the same label path on another row: only
                            // acceptable for the bare last label
                            let same = all.iter().any(|(p, i)| {
                                *i == r.id && key_norm(&p.join("/")) == key_norm(&key)
                            });
                            let suffix = key != path.join("/");
                            if !(same || suffix) {
                                bad.push(format!("{ty}: {key:?} -> {} instead of {id}", r.id));
                            }
                        }
                        Err(e) if e.to_string().contains("ambiguous") => {}
                        Err(e) => bad.push(format!("{ty}: {key:?}: {e}")),
                    }
                }
            }
        }
        assert!(checked > 1000, "{source}: only {checked} labels checked");
        assert!(
            bad.is_empty(),
            "{source}: {} label(s) fail:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }

    #[test]
    fn every_panel_label_resolves_builtin() {
        let s = Schema::builtin().unwrap();
        audit_labels(&s.repository, "builtin");
    }

    #[test]
    fn every_panel_label_resolves_installed() {
        match Schema::load_installed() {
            Ok(s) => audit_labels(&s.repository, "installed"),
            Err(e) => eprintln!("skipped: no installed CODESYS profile ({e})"),
        }
    }

    #[test]
    fn label_wins_over_a_member_of_another_type() {
        // "Value" is the meter's main variable; its hash is also the id of a
        // member that only another element type declares
        for s in [
            Some(Schema::builtin().unwrap()),
            Schema::load_installed().ok(),
        ]
        .into_iter()
        .flatten()
        {
            let r = resolve_key(&s.repository, "VisuFbElemMeter360", "Value", "en").unwrap();
            assert_eq!(r.id, 2216112);
            assert!(is_own_member(&s.repository, "VisuFbElemMeter360", r.id));
        }
    }

    #[test]
    fn ints() {
        assert_eq!(parse_int("0x10"), Some(16));
        assert_eq!(parse_int("-5"), Some(-5));
        assert_eq!(parse_int("16#FF"), Some(255));
        assert_eq!(parse_int("x"), None);
    }

    #[test]
    fn colors() {
        let s = Schema::builtin().unwrap();
        assert_eq!(
            parse_color(&s, "#FF0000").unwrap(),
            ColorValue::Argb(0xFFFF_0000)
        );
        assert_eq!(
            parse_color(&s, "#80FF0000").unwrap(),
            ColorValue::Argb(0x80FF_0000)
        );
        assert!(parse_color(&s, "#F00").is_err());
        assert!(matches!(
            parse_color(&s, "style:Element-Fill-Color").unwrap(),
            ColorValue::Named { .. }
        ));
    }

    #[test]
    fn font_text_roundtrip() {
        let s = Schema::builtin().unwrap();
        let f = parse_font(&s, "Tahoma, 16, bold, italic, color=#FF112233", None).unwrap();
        assert_eq!(f.family, "Tahoma");
        assert_eq!(f.size, 16);
        assert_eq!(f.style, 3);
        let back = parse_font(&s, &font_text(&f), None).unwrap();
        assert_eq!(back.family, f.family);
        assert_eq!(back.style, f.style);
        assert_eq!(back.color, f.color);
    }

    #[test]
    fn points() {
        let p = parse_points("0,0 10,5;20,0").unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(points_text(&p), "0,0 10,5 20,0");
    }
}
