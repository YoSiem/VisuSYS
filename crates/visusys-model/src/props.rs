//! The schema-driven typed property layer: one generic API over every member
//! of every element type.
//!
//! * [`describe`] classifies a member ([`PropKind`]) from the element
//!   type's descriptor (`visusys-schema`), with the well-known structured
//!   members (font, gradient, point arrays) recognised by id.
//! * [`get`] / [`set`] / [`reset_to_default`] / [`is_set`] / [`is_default`]
//!   read and write the archive tree through [`crate::value`].
//!
//! Members the schema does not know (legacy, other profiles, HTML5 controls
//! not installed) are still readable — their stored shape decides the
//! variant, anything structured is [`PropValue::Raw`].

use visusys_archive::{Node, Value};
use visusys_schema::{DefaultValue, Member, MemberKind, Repository, property_id};

use crate::element::Element;
use crate::error::{ModelError, Result};
use crate::geometry;
use crate::ids;
use crate::templates::TemplateStore;
use crate::tree;
use crate::value::{self, IntWidth, PropValue};

/// Addresses a property: by id or by member path text
/// (`m_StaticPosition.iX`, `m_StaticPosition.pPoints.[3].iX`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropKey {
    /// Property id (CRC-32 of the member path).
    Id(u32),
    /// Member path.
    Path(String),
}

impl PropKey {
    /// The property id.
    pub fn id(&self) -> u32 {
        match self {
            PropKey::Id(i) => *i,
            PropKey::Path(p) => property_id(p),
        }
    }
}

impl From<u32> for PropKey {
    fn from(v: u32) -> Self {
        PropKey::Id(v)
    }
}

impl From<&str> for PropKey {
    fn from(v: &str) -> Self {
        PropKey::Path(v.to_string())
    }
}

/// The editor/value class of a property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// Integer literal of the given stored width.
    Int(IntWidth),
    /// Floating point literal.
    Float,
    /// Boolean literal.
    Bool,
    /// Literal string.
    Text,
    /// IEC expression; `type_class` is the expected type class from the
    /// descriptor (`Bool`, `Int`, `String`, `DWord` …).
    Expression {
        /// Expected type class.
        type_class: String,
        /// IEC type name.
        iec_type: String,
    },
    /// Enumeration with its legal member names.
    Enum(Vec<String>),
    /// Colour.
    Color,
    /// Font.
    Font,
    /// Gradient.
    Gradient,
    /// Point list.
    Points,
    /// Image id (`Pool.Id`).
    ImageId,
    /// A structure node without own value (panel group).
    Struct,
    /// Anything else.
    Raw,
}

/// Description of one property of an element type.
#[derive(Clone, Debug)]
pub struct PropInfo<'a> {
    /// Property id.
    pub id: u32,
    /// The descriptor member (`None` for unknown ids).
    pub member: Option<&'a Member>,
    /// Member path text, if known.
    pub path: Option<String>,
    /// Kind.
    pub kind: PropKind,
}

const POINT_ARRAY_IDS: [u32; 4] = [
    ids::POLYGON_POSITION,
    ids::LINE_POSITION,
    1602607585, // m_StaticPosition.pPoints
    1976098288, // m_StaticPositionPolygon.pPoints
];

/// `true` if the id can address a point array (struct or `pPoints`
/// member). Note that `m_StaticPosition` (1223594359) is also the plain
/// X/Y/Width/Height structure of every rectangle-type element: use
/// [`addresses_points`] to decide for a concrete element.
pub fn is_points_id(id: u32) -> bool {
    POINT_ARRAY_IDS.contains(&id)
}

/// `true` if `id` addresses the point list of this element (it has point
/// members and `id` is its point-array struct or `pPoints` id).
pub fn addresses_points(e: &Element, id: u32) -> bool {
    is_points_id(id) && geometry::points_base(e).is_some()
}

/// The `pPoints` member ids (the only rows CODESYS shows as point lists).
const POINT_LIST_IDS: [u32; 2] = [1602607585, 1976098288];

fn iec_int_width(iec: &str) -> Option<IntWidth> {
    Some(match iec.to_ascii_uppercase().as_str() {
        "SINT" => IntWidth::I8,
        "USINT" | "BYTE" => IntWidth::U8,
        "INT" => IntWidth::I16,
        "UINT" | "WORD" => IntWidth::U16,
        "DINT" => IntWidth::I32,
        "UDINT" | "DWORD" => IntWidth::U32,
        "LINT" => IntWidth::I64,
        "ULINT" | "LWORD" => IntWidth::U64,
        _ => return None,
    })
}

/// The archive type a new member `id` gets: the type observed in the IDE
/// templates, else derived from the IEC type.
pub fn storage_type(id: u32, member: Option<&Member>) -> &'static str {
    if let Some(t) = TemplateStore::builtin().observed_type(id) {
        return t;
    }
    let Some(m) = member else { return "string" };
    if m.is_enum() || m.accepts_expression {
        return "string";
    }
    match m.iec_type.to_ascii_uppercase().as_str() {
        "BOOL" => "bool",
        "REAL" => "float",
        "LREAL" => "double",
        t => iec_int_width(t).map_or("string", IntWidth::type_name),
    }
}

fn is_color_member(m: &Member) -> bool {
    if m.accepts_expression {
        return false;
    }
    if m.editor_type
        .as_deref()
        .is_some_and(|t| t.to_ascii_lowercase().contains("color"))
    {
        return true;
    }
    m.iec_type.eq_ignore_ascii_case("DWORD") && m.name.to_ascii_lowercase().contains("color")
}

/// Classifies property `id` of element type `type_name`.
pub fn describe<'a>(repo: &'a Repository, type_name: &str, id: u32) -> PropInfo<'a> {
    let resolved = repo.resolve(type_name, id);
    let member = resolved.as_ref().map(|r| r.member);
    let path = resolved.as_ref().map(|r| r.path.to_string());
    let kind = if id == ids::FONT {
        PropKind::Font
    } else if id == ids::GRADIENT {
        PropKind::Gradient
    } else if POINT_LIST_IDS.contains(&id) {
        PropKind::Points
    } else if id == ids::IMAGE_ID {
        PropKind::ImageId
    } else if let Some(m) = member {
        if m.is_enum() {
            PropKind::Enum(m.enum_values.clone())
        } else if m.accepts_expression {
            PropKind::Expression {
                type_class: m.type_class.clone(),
                iec_type: m.iec_type.clone(),
            }
        } else if m.iec_type.eq_ignore_ascii_case("VisuStructGradientColour") {
            // every gradient structure (also those of table cells …) is
            // stored as the positional gradient list
            PropKind::Gradient
        } else if m.iec_type.eq_ignore_ascii_case("VisuStructFont") {
            PropKind::Font
        } else if !m.children.is_empty()
            || matches!(
                m.kind,
                MemberKind::Struct | MemberKind::Pointer | MemberKind::Array
            )
        {
            PropKind::Struct
        } else if is_color_member(m) {
            PropKind::Color
        } else {
            match m.iec_type.to_ascii_uppercase().as_str() {
                "BOOL" => PropKind::Bool,
                "REAL" | "LREAL" => PropKind::Float,
                "STRING" | "WSTRING" => PropKind::Text,
                t => match TemplateStore::builtin()
                    .observed_type(id)
                    .and_then(IntWidth::from_type_name)
                    .or_else(|| iec_int_width(t))
                {
                    Some(w) => PropKind::Int(w),
                    None => PropKind::Raw,
                },
            }
        }
    } else {
        PropKind::Raw
    };
    PropInfo {
        id,
        member,
        path,
        kind,
    }
}

/// Decodes a stored value by its shape only (for unknown members or a
/// shape the schema does not expect).
pub fn decode_by_shape(n: &Node) -> PropValue {
    match n {
        Node::Scalar(s) => {
            if let Some(w) = IntWidth::from_type_name(&s.ty)
                && let Some(v) = n.as_i64()
            {
                return PropValue::Int { value: v, width: w };
            }
            match s.ty.as_str() {
                "bool" => n
                    .as_bool()
                    .map_or(PropValue::Raw(n.clone()), PropValue::Bool),
                "float" | "double" => n
                    .as_f64()
                    .map_or(PropValue::Raw(n.clone()), PropValue::Float),
                "string" | "System.String" => match &s.value {
                    Value::Text(t) => PropValue::Text(t.clone()),
                    _ => PropValue::Raw(n.clone()),
                },
                _ => PropValue::Raw(n.clone()),
            }
        }
        _ => {
            if let Some(c) = value::decode_color(n) {
                PropValue::Color(c)
            } else {
                PropValue::Raw(n.clone())
            }
        }
    }
}

fn decode(kind: &PropKind, n: &Node) -> PropValue {
    let shaped = || decode_by_shape(n);
    match kind {
        PropKind::Int(_) => match shaped() {
            v @ PropValue::Int { .. } => v,
            _ => PropValue::Raw(n.clone()),
        },
        PropKind::Bool => n.as_bool().map_or_else(&shaped, PropValue::Bool),
        PropKind::Float => n.as_f64().map_or_else(&shaped, PropValue::Float),
        PropKind::Text | PropKind::ImageId => match n.as_str() {
            Some(s) => PropValue::Text(s.to_string()),
            None => shaped(),
        },
        PropKind::Expression { .. } => match n.as_str() {
            Some(s) => PropValue::Expression(s.to_string()),
            None => shaped(),
        },
        PropKind::Enum(_) => match n.as_str() {
            Some(s) => PropValue::Enum(s.to_string()),
            None => shaped(),
        },
        PropKind::Color => value::decode_color(n).map_or_else(&shaped, PropValue::Color),
        PropKind::Font => {
            value::decode_font(n).map_or_else(|| PropValue::Raw(n.clone()), PropValue::Font)
        }
        PropKind::Gradient => {
            value::decode_gradient(n).map_or_else(|| PropValue::Raw(n.clone()), PropValue::Gradient)
        }
        PropKind::Points | PropKind::Struct | PropKind::Raw => shaped(),
    }
}

/// Reads a property. Point arrays are addressed by the array struct id
/// (`m_StaticPosition`) or the `pPoints` id and return
/// [`PropValue::Points`]; a missing member is [`PropValue::Unset`].
pub fn get(repo: &Repository, e: &Element, key: impl Into<PropKey>) -> PropValue {
    let id = key.into().id();
    let info = describe(repo, e.type_name(), id);
    if addresses_points(e, id) {
        return PropValue::Points(geometry::points(e));
    }
    if info.kind == PropKind::Points {
        // a pPoints id on an element without points
        return PropValue::Unset;
    }
    match e.member(id) {
        Some(n) => decode(&info.kind, n),
        None => PropValue::Unset,
    }
}

/// `true` if the member is present in the element's member list.
pub fn is_set(e: &Element, key: impl Into<PropKey>) -> bool {
    e.has_member(key.into().id())
}

fn int_type_for(e: &Element, id: u32, info: &PropInfo<'_>) -> String {
    if let Some(t) = e.member(id).and_then(Node::type_name)
        && IntWidth::from_type_name(t).is_some()
    {
        return t.to_string();
    }
    match &info.kind {
        PropKind::Int(w) => w.type_name().to_string(),
        _ => storage_type(id, info.member).to_string(),
    }
}

/// Writes a property in the current (ElementVersion 1) shape and maintains
/// the element invariants (see [`apply_invariants`]). Returns `true` if the
/// tree changed.
///
/// * integers keep the stored width of an existing member and are range
///   checked;
/// * enum values must be member names of the schema enum;
/// * colours are written as `uint` or `List[NamedStyleColor]`;
/// * fonts edit the existing FontDescription/NamedStyleFont in place and
///   keep the flat font leaves (name, height, flags, colour) consistent;
/// * `X/Y/Width/Height` of non-point elements move/resize through
///   [`geometry::set_frame`] so the centre follows;
/// * [`PropValue::Unset`] removes the member.
pub fn set(
    repo: &Repository,
    e: &mut Element,
    key: impl Into<PropKey>,
    v: PropValue,
) -> Result<bool> {
    let id = key.into().id();
    let type_name = e.type_name().to_string();
    let info = describe(repo, &type_name, id);
    let what = || info.path.clone().unwrap_or_else(|| format!("member {id}"));
    let form = e.form();
    let changed = match v {
        PropValue::Unset => {
            if addresses_points(e, id) || info.kind == PropKind::Points {
                false
            } else {
                e.remove_member(id).is_some()
            }
        }
        PropValue::Int { value, .. } => {
            if !matches!(
                info.kind,
                PropKind::Int(_) | PropKind::Raw | PropKind::Float | PropKind::Bool
            ) {
                return Err(ModelError::illegal(what(), "integer not accepted"));
            }
            if matches!(info.kind, PropKind::Bool) {
                set_bool(e, id, value != 0)
            } else if matches!(info.kind, PropKind::Float) {
                set_float(e, id, value as f64, &info)
            } else {
                let ty = int_type_for(e, id, &info);
                if let Some(w) = IntWidth::from_type_name(&ty) {
                    let (lo, hi) = w.range();
                    if value < lo || value > hi {
                        return Err(ModelError::illegal(
                            what(),
                            format!("{value} out of range for {ty}"),
                        ));
                    }
                }
                let geo = [ids::X, ids::Y, ids::WIDTH, ids::HEIGHT];
                if geo.contains(&id) && geometry::points_base(e).is_none() {
                    let mut r = geometry::stored_rect(e);
                    match id {
                        ids::X => r.x = value as i32,
                        ids::Y => r.y = value as i32,
                        ids::WIDTH => r.w = value as i32,
                        _ => r.h = value as i32,
                    }
                    let mut c = geometry::set_frame(e, r);
                    c |= e.set_member_i64(id, value, &ty);
                    c
                } else {
                    e.set_member_i64(id, value, &ty)
                }
            }
        }
        PropValue::Float(f) => {
            if !matches!(info.kind, PropKind::Float | PropKind::Raw) {
                return Err(ModelError::illegal(what(), "float not accepted"));
            }
            set_float(e, id, f, &info)
        }
        PropValue::Bool(b) => {
            if !matches!(info.kind, PropKind::Bool | PropKind::Raw) {
                return Err(ModelError::illegal(what(), "boolean not accepted"));
            }
            set_bool(e, id, b)
        }
        PropValue::Text(s) | PropValue::Expression(s) | PropValue::Enum(s) => {
            match &info.kind {
                PropKind::Enum(values) => {
                    if !values.contains(&s) {
                        return Err(ModelError::illegal(
                            what(),
                            format!("{s:?} is not one of {values:?}"),
                        ));
                    }
                }
                PropKind::Text
                | PropKind::Expression { .. }
                | PropKind::ImageId
                | PropKind::Raw => {}
                PropKind::Bool => {
                    return Err(ModelError::illegal(what(), "text for a boolean literal"));
                }
                _ => return Err(ModelError::illegal(what(), "text not accepted")),
            }
            e.set_member_str(id, &s)
        }
        PropValue::Color(c) => {
            if !matches!(info.kind, PropKind::Color | PropKind::Raw) {
                return Err(ModelError::illegal(what(), "colour not accepted"));
            }
            e.set_member(id, value::encode_color(&c, form))
        }
        PropValue::Font(f) => {
            if !matches!(info.kind, PropKind::Font | PropKind::Raw) {
                return Err(ModelError::illegal(what(), "font not accepted"));
            }
            let node = value::encode_font(&f, form, e.member(id));
            let mut c = e.set_member(id, node);
            c |= sync_flat_font(e, &f);
            c
        }
        PropValue::Gradient(g) => {
            if !matches!(info.kind, PropKind::Gradient | PropKind::Raw) {
                return Err(ModelError::illegal(what(), "gradient not accepted"));
            }
            let node = value::encode_gradient(&g, form, e.member(id));
            e.set_member(id, node)
        }
        PropValue::Points(p) => {
            if !addresses_points(e, id) {
                return Err(ModelError::illegal(what(), "points not accepted"));
            }
            if p.is_empty() {
                return Err(ModelError::illegal(what(), "at least one point required"));
            }
            geometry::set_points(e, &p)
        }
        PropValue::Raw(n) => {
            let n = form.convert(&n)?;
            e.set_member(id, n)
        }
    };
    if changed {
        apply_invariants(repo, e, &[id]);
    }
    Ok(changed)
}

fn set_bool(e: &mut Element, id: u32, b: bool) -> bool {
    let form = e.form();
    if let Some(n) = e.member_mut(id) {
        if n.as_bool() == Some(b) {
            return false;
        }
        if n.type_name() == Some("bool") && n.set_bool(b).is_ok() {
            return true;
        }
    }
    e.set_member(
        id,
        tree::scalar(
            form,
            Some("Value"),
            "bool",
            if b { "True" } else { "False" },
        ),
    )
}

fn set_float(e: &mut Element, id: u32, f: f64, info: &PropInfo<'_>) -> bool {
    let form = e.form();
    if let Some(n) = e.member_mut(id) {
        if n.as_f64() == Some(f) {
            return false;
        }
        if matches!(n.type_name(), Some("double" | "float")) && n.set_f64(f).is_ok() {
            return true;
        }
    }
    let ty = match storage_type(id, info.member) {
        t @ ("float" | "double") => t,
        _ => "double",
    };
    e.set_member(
        id,
        tree::scalar(
            form,
            Some("Value"),
            ty,
            Value::F64(f).to_text().into_owned(),
        ),
    )
}

/// Keeps the flat font leaves consistent with a written font (only leaves
/// that are present are updated; the IDE itself leaves them stale, but a
/// consistent set never hurts).
fn sync_flat_font(e: &mut Element, f: &value::FontValue) -> bool {
    let mut c = false;
    if e.has_member(ids::FONT_NAME) {
        c |= e.set_member_str(ids::FONT_NAME, &f.family);
    }
    if e.has_member(ids::FONT_HEIGHT) {
        c |= e.set_member_i64(ids::FONT_HEIGHT, i64::from(f.size), "short");
    }
    if e.has_member(ids::FONT_FLAGS) {
        c |= e.set_member_i64(ids::FONT_FLAGS, i64::from(f.style), "uint");
    }
    if e.has_member(ids::FONT_COLOR) {
        c |= e.set_member_i64(ids::FONT_COLOR, i64::from(f.color.argb()), "uint");
    }
    c
}

/// `true` if an expression text counts as "no expression" (empty or the
/// toggle/tap placeholders).
pub fn expression_is_empty(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t == ids::TOGGLE_PLACEHOLDER || t == ids::TOGGLE_PLACEHOLDER_NOT
}

/// `true` if the element has anything dynamic: a non-empty expression
/// member, an input action or a configured complex input.
pub fn is_dynamic(repo: &Repository, e: &Element) -> bool {
    let ty = e.type_name().to_string();
    for m in e.members() {
        let Some(id) = crate::element::member_id(m) else {
            continue;
        };
        let Some(r) = repo.resolve(&ty, id) else {
            continue;
        };
        if r.member.accepts_expression
            && m.field("Value")
                .and_then(Node::as_str)
                .is_some_and(|s| !expression_is_empty(s))
        {
            return true;
        }
    }
    let has_actions = e
        .input_actions_node()
        .is_some_and(|d| d.entries().iter().any(|en| !en.value.children().is_empty()));
    let has_ci = e
        .complex_inputs_node()
        .is_some_and(|a| !a.children().is_empty());
    has_actions || has_ci
}

/// Maintains the invariants CODESYS expects after members `changed` were
/// edited:
///
/// * a static text or tooltip that is non-empty carries its GlobalTextList
///   id member (`_pstTextId` / `_pstTooltipId`, also the ids of texts inside
///   structures such as tab titles): editing the text resets the id to
///   `''` (unregistered — the IDE assigns and registers a real id on
///   paste/import; a stale id would show the old text in other languages),
///   clearing the text removes it. CODESYS silently drops a pasted element
///   whose non-empty text has no id member (verified live);
/// * `__StaticElementMember`, if present, is recomputed: `False` whenever
///   the element has any expression, input action or complex input
///   (the IDE recomputes it on paste anyway; this keeps `.export` output
///   sensible);
/// * `VisualElementIsRectangle` follows the type geometry.
pub fn apply_invariants(repo: &Repository, e: &mut Element, changed: &[u32]) {
    for &c in changed {
        if let Some((text, id)) = crate::element::TEXT_ID_PAIRS.iter().find(|(t, _)| *t == c) {
            e.renew_text_id(*text, *id);
        } else if let Some(sib) = text_id_sibling(repo, e.type_name(), c) {
            // structure texts (tab titles, unit labels …): the IDE keeps
            // the id member also for empty texts
            if e.member_str(c).is_some_and(|t| !t.is_empty()) || e.has_member(sib) {
                e.set_member_str(sib, "");
            }
        }
    }
    e.normalize_text_ids();
    refresh_static_flag(repo, e);
    let geometry = repo.element(e.type_name()).map(|t| t.geometry.clone());
    e.fix_rectangle_flag(geometry.as_deref());
}

/// The GlobalTextList id member that accompanies a text member inside a
/// structure (`Tabs.Tabs.[k].pstTabTitle` → `Tabs.Tabs.[k].sTextId`,
/// `…Tooltip.<text>` → `…Tooltip.sTooltipId`): the single sibling named
/// `sTextId` / `sTextID` / `_pstTextId` (tooltips: `sTooltipId` /
/// `_pstTooltipId`) of a literal STRING member that is the only text-like
/// member of its structure. `None` for the element-level text and tooltip
/// (see [`crate::element::TEXT_ID_PAIRS`]) and for anything else.
pub fn text_id_sibling(repo: &Repository, type_name: &str, id: u32) -> Option<u32> {
    if crate::element::TEXT_ID_PAIRS
        .iter()
        .any(|(t, i)| *t == id || *i == id)
    {
        return None;
    }
    let r = repo.resolve(type_name, id)?;
    let m = r.member;
    if m.accepts_expression
        || !m.iec_type.to_ascii_uppercase().contains("STRING")
        || is_text_id_name(&m.name)
    {
        return None;
    }
    let et = r.element?;
    let parent = et.members.get(m.parent?)?;
    let text_like = |x: &Member| {
        x.iec_type.to_ascii_uppercase().contains("STRING")
            && !x.accepts_expression
            && !is_text_id_name(&x.name)
            && !x.name.to_ascii_lowercase().contains("image")
    };
    let siblings: Vec<&Member> = parent
        .children
        .iter()
        .filter_map(|&i| et.members.get(i))
        .collect();
    if siblings.iter().filter(|x| text_like(x)).count() != 1 || !text_like(m) {
        return None;
    }
    let tooltip = m.name.to_ascii_lowercase().contains("tooltip");
    let wanted: &[&str] = if tooltip {
        &["sTooltipId", "_pstTooltipId"]
    } else {
        &["sTextId", "sTextID", "_pstTextId"]
    };
    let sib = siblings
        .iter()
        .find(|x| wanted.contains(&x.name.as_str()))?;
    let mut segs = r.path.segments().to_vec();
    segs.pop();
    let mut p = visusys_schema::MemberPath(segs);
    p.push(visusys_schema::Segment::Field(sib.name.clone()));
    Some(property_id(&p.to_string()))
}

fn is_text_id_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    l.ends_with("textid") || l.ends_with("tooltipid")
}

/// Recomputes `__StaticElementMember` if present.
pub fn refresh_static_flag(repo: &Repository, e: &mut Element) -> bool {
    if !e.has_member(ids::STATIC_ELEMENT) {
        return false;
    }
    let want = !is_dynamic(repo, e);
    let form = e.form();
    match e.member_mut(ids::STATIC_ELEMENT) {
        Some(n) if n.as_bool() == Some(want) => false,
        Some(n) => {
            if n.set_bool(want).is_err() {
                *n = tree::scalar(
                    form,
                    Some("Value"),
                    "bool",
                    if want { "True" } else { "False" },
                );
            }
            true
        }
        None => false,
    }
}

fn geometry_id(id: u32) -> bool {
    matches!(
        id,
        ids::X | ids::Y | ids::WIDTH | ids::HEIGHT | ids::CENTER_X | ids::CENTER_Y
    ) || is_points_id(id)
}

/// The default value node of member `id` for this element: the IDE default
/// of the matching toolbox template (same type and variant), else the
/// descriptor default. Geometry members have no default.
pub fn default_node(repo: &Repository, e: &Element, id: u32) -> Option<Node> {
    if geometry_id(id) {
        return None;
    }
    let store = TemplateStore::builtin();
    if let Some(n) = store.default_member(e.type_name(), variant_of(e).as_deref(), id) {
        return e.form().convert(n).ok().map(|mut n| {
            n.set_name(Some("Value"));
            n
        });
    }
    let info = describe(repo, e.type_name(), id);
    let m = info.member?;
    let d = m.default.as_ref()?;
    let ty = storage_type(id, Some(m));
    let text = match d {
        DefaultValue::Bool(b) => {
            if ty == "bool" {
                (if *b { "True" } else { "False" }).to_string()
            } else {
                (if *b { "TRUE" } else { "FALSE" }).to_string()
            }
        }
        DefaultValue::Int(i) => i.to_string(),
        DefaultValue::UInt(u) => u.to_string(),
        DefaultValue::Float(f) => Value::F64(*f).to_text().into_owned(),
        DefaultValue::Text(t) => t.clone(),
    };
    Some(tree::scalar(e.form(), Some("Value"), ty, text))
}

/// The variant (shape) member value used to pick a template.
pub fn variant_of(e: &Element) -> Option<String> {
    e.member_str(ids::SHAPE).map(str::to_string)
}

/// Resets a member to its default ([`default_node`]); members without a
/// default are removed (geometry members are left alone).
pub fn reset_to_default(repo: &Repository, e: &mut Element, key: impl Into<PropKey>) -> bool {
    let id = key.into().id();
    if geometry_id(id) {
        return false;
    }
    let changed = match default_node(repo, e, id) {
        Some(n) => e.set_member(id, n),
        None => e.remove_member(id).is_some(),
    };
    if changed {
        apply_invariants(repo, e, &[id]);
    }
    changed
}

/// `true` if the member holds its default value (or is absent and has no
/// default).
pub fn is_default(repo: &Repository, e: &Element, key: impl Into<PropKey>) -> bool {
    let id = key.into().id();
    if geometry_id(id) {
        return false;
    }
    let cur = e.member(id);
    match (default_node(repo, e, id), cur) {
        (None, None) => true,
        (None, Some(_)) | (Some(_), None) => false,
        (Some(d), Some(c)) => {
            let mut c = c.clone();
            c.set_name(Some("Value"));
            d == c || values_equal(&d, &c)
        }
    }
}

fn values_equal(a: &Node, b: &Node) -> bool {
    match (a.value(), b.value()) {
        (Some(x), Some(y)) => x.to_text() == y.to_text(),
        _ => false,
    }
}

/// Applies `rewrite` to every expression-typed member; returns the ids of
/// changed members.
pub fn rewrite_expressions(
    repo: &Repository,
    e: &mut Element,
    rewrite: &dyn Fn(&str) -> Option<String>,
) -> Vec<u32> {
    let ty = e.type_name().to_string();
    let mut changed = Vec::new();
    for id in e.member_ids() {
        let info = describe(repo, &ty, id);
        if !matches!(info.kind, PropKind::Expression { .. }) {
            continue;
        }
        let Some(cur) = e.member_str(id).map(str::to_string) else {
            continue;
        };
        if expression_is_empty(&cur) {
            continue;
        }
        if let Some(new) = rewrite(&cur)
            && new != cur
            && e.set_member_str(id, &new)
        {
            changed.push(id);
        }
    }
    changed
}

/// Number of members and how many of them decode into a non-raw value
/// (diagnostic used by the corpus test).
pub fn decode_coverage(repo: &Repository, e: &Element) -> (usize, usize) {
    let mut total = 0;
    let mut typed = 0;
    for id in e.member_ids() {
        total += 1;
        if !get(repo, e, id).is_raw() {
            typed += 1;
        }
    }
    (total, typed)
}
