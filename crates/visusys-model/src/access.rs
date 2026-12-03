//! Convenience accessors every tool needs, built on the typed property
//! layer: toolbox identity, display name, texts, colours, line look,
//! visibility, image, points, frame references and parameters, inputs.

use visusys_archive::Node;
use visusys_schema::{Repository, property_id};

use crate::actions::{self, ComplexInput, EventActions};
use crate::element::Element;
use crate::geometry::{self, Point, ShapeKind};
use crate::ids;
use crate::props;
use crate::templates::TemplateStore;
use crate::tree;
use crate::value::{ColorValue, FontValue, PropValue};

/// Which toolbox entry an element corresponds to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolboxIdentity {
    /// `VisualElementTypeName`.
    pub type_name: String,
    /// Shape variant (`VISU_ST_ROUNDRECT` …) for types with several entries.
    pub variant: Option<String>,
    /// The matching template key, if any.
    pub template_key: Option<String>,
    /// Icon key (`type` or `type/variant`).
    pub icon_key: String,
}

/// The toolbox identity (type + shape variant).
pub fn toolbox_identity(e: &Element) -> ToolboxIdentity {
    let variant = props::variant_of(e);
    let store = TemplateStore::builtin();
    let first_ref = |x: &Element| {
        frame_references(x)
            .first()
            .map(|r| r.visualization.clone())
            .unwrap_or_default()
    };
    let mine = first_ref(e);
    let candidates: Vec<_> = store
        .entries()
        .iter()
        .filter(|t| t.record.type_name.eq_ignore_ascii_case(e.type_name()))
        .filter(|t| variant.is_none() || t.record.variant.is_none() || t.record.variant == variant)
        .collect();
    let refs: Vec<String> = candidates
        .iter()
        .map(|t| t.element().map(|x| first_ref(&x)).unwrap_or_default())
        .collect();
    // several entries of one type (Frame / ControlPanel): the one whose
    // referenced visualization matches, else the one without a reference
    let t = candidates
        .iter()
        .zip(&refs)
        .find(|(_, r)| !r.is_empty() && **r == mine)
        .or_else(|| candidates.iter().zip(&refs).find(|(_, r)| r.is_empty()))
        .map(|(t, _)| *t)
        .or_else(|| candidates.first().copied());
    let multi = matches!(e.type_name(), "VisuFbElemSimple" | "VisuFbElemPolygon");
    let icon_key = match (&variant, multi) {
        (Some(v), true) => format!("{}/{v}", e.type_name()),
        _ => e.type_name().to_string(),
    };
    ToolboxIdentity {
        type_name: e.type_name().to_string(),
        variant,
        template_key: t.map(|t| t.record.key.clone()),
        icon_key,
    }
}

/// The basic shape kind.
pub fn kind(e: &Element) -> ShapeKind {
    geometry::shape_kind(e)
}

/// Display name: the instance name (`GenElemInst_3`) or, if empty, the
/// toolbox name.
pub fn display_name(e: &Element) -> String {
    let id = e.identifier();
    if id.is_empty() {
        e.element_name().to_string()
    } else {
        id.to_string()
    }
}

/// Static text (`m_StaticTexts.pstText`).
pub fn text(e: &Element) -> Option<&str> {
    e.member_str(ids::TEXT)
}

/// Tooltip.
pub fn tooltip(e: &Element) -> Option<&str> {
    e.member_str(ids::TOOLTIP)
}

/// Text variable.
pub fn text_variable(e: &Element) -> Option<&str> {
    e.member_str(ids::TEXT_VARIABLE)
        .filter(|s| !props::expression_is_empty(s))
}

/// Text properties.
#[derive(Clone, Debug, PartialEq)]
pub struct TextProperties {
    /// `LEFT` / `HCENTER` / `RIGHT`.
    pub h_align: Option<String>,
    /// `TOP` / `VCENTER` / `BOTTOM`.
    pub v_align: Option<String>,
    /// `NONE` / `LINEBREAK` / `ELLIPSIS`.
    pub format: Option<String>,
    /// Font.
    pub font: Option<FontValue>,
    /// Font alarm colour.
    pub alarm_color: Option<ColorValue>,
}

/// Reads the text properties.
pub fn text_properties(repo: &Repository, e: &Element) -> TextProperties {
    let s = |id| e.member_str(id).map(str::to_string);
    TextProperties {
        h_align: s(ids::H_ALIGN),
        v_align: s(ids::V_ALIGN),
        format: s(ids::TEXT_FORMAT),
        font: match props::get(repo, e, ids::FONT) {
            PropValue::Font(f) => Some(f),
            _ => None,
        },
        alarm_color: color(repo, e, ids::FONT_ALARM_COLOR),
    }
}

/// A colour member.
pub fn color(repo: &Repository, e: &Element, id: u32) -> Option<ColorValue> {
    match props::get(repo, e, id) {
        PropValue::Color(c) => Some(c),
        PropValue::Int { value, .. } => Some(ColorValue::Argb((value & 0xFFFF_FFFF) as u32)),
        _ => None,
    }
}

/// Normal/alarm colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// Fill (normal).
    pub fill: Option<ColorValue>,
    /// Frame (normal).
    pub frame: Option<ColorValue>,
    /// Fill (alarm).
    pub alarm_fill: Option<ColorValue>,
    /// Frame (alarm).
    pub alarm_frame: Option<ColorValue>,
    /// Single colour of line-like elements (`m_StaticColors.dwNormalColor`).
    pub line: Option<ColorValue>,
    /// Alarm colour of line-like elements.
    pub alarm_line: Option<ColorValue>,
}

/// Reads the colours.
pub fn colors(repo: &Repository, e: &Element) -> Colors {
    Colors {
        fill: color(repo, e, ids::FILL_COLOR),
        frame: color(repo, e, ids::FRAME_COLOR),
        alarm_fill: color(repo, e, ids::ALARM_FILL_COLOR),
        alarm_frame: color(repo, e, ids::ALARM_FRAME_COLOR),
        line: color(repo, e, ids::COLOR),
        alarm_line: color(repo, e, ids::ALARM_COLOR),
    }
}

fn is_line(e: &Element) -> bool {
    e.type_name().eq_ignore_ascii_case("VisuFbElemLine")
}

/// Effective line width (line elements use their own member; the
/// rectangle-style one they also carry is ignored by CODESYS). Width 0
/// renders as 1.
pub fn line_width(e: &Element) -> i64 {
    let id = if is_line(e) {
        ids::LINE_ELEMENT_WIDTH
    } else {
        ids::LINE_WIDTH
    };
    e.member_i64(id).unwrap_or(1)
}

/// Effective line style (`PS_SOLID` …).
pub fn line_style(e: &Element) -> String {
    let id = if is_line(e) {
        ids::LINE_ELEMENT_STYLE
    } else {
        ids::LINE_STYLE
    };
    e.member_str(id).unwrap_or("PS_SOLID").to_string()
}

/// The invisibility expression, if any.
pub fn visibility_expression(e: &Element) -> Option<&str> {
    e.member_str(ids::INVISIBLE)
        .filter(|s| !props::expression_is_empty(s))
}

/// Static image id.
pub fn image_id(e: &Element) -> Option<&str> {
    e.member_str(ids::IMAGE_ID).filter(|s| !s.is_empty())
}

/// Points of polygon / polyline / Bézier / line elements.
pub fn points(e: &Element) -> Vec<Point> {
    geometry::points(e)
}

/// One parameter of a referenced visualization.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameParameter {
    /// Interface variable name.
    pub name: String,
    /// Scope from the type node's `Flags` (`None` for type nodes that are
    /// not interface parameters, e.g. a tab struct).
    pub scope: Option<crate::frames::ParamScope>,
    /// Member id `crc32("m_References.pReferences.[k].<name>")`.
    pub id: u32,
    /// Type class (`Reference` for VAR_IN_OUT, …).
    pub type_class: String,
    /// IEC type.
    pub iec_type: String,
    /// Assigned expression (`None` while unassigned).
    pub value: Option<String>,
}

/// One frame / tab reference.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameReference {
    /// Index in the reference list.
    pub index: usize,
    /// Referenced visualization name.
    pub visualization: String,
    /// Parameters from the referenced interface.
    pub parameters: Vec<FrameParameter>,
}

impl FrameReference {
    /// The reference as input for [`crate::frames::set_frame_references`]
    /// (parameters without a scope are dropped).
    pub fn to_spec(&self) -> crate::frames::FrameReference {
        crate::frames::FrameReference {
            visu_name: self.visualization.clone(),
            parameters: self
                .parameters
                .iter()
                .filter_map(|p| {
                    Some(crate::frames::FrameParameter {
                        name: p.name.clone(),
                        iec_type: p.iec_type.clone(),
                        scope: p.scope?,
                        value_expression: p.value.clone(),
                    })
                })
                .collect(),
        }
    }
}

/// Reads the frame references (`m_References.pReferences.[k]`).
pub fn frame_references(e: &Element) -> Vec<FrameReference> {
    let mut out = Vec::new();
    for k in 0..1024usize {
        let id = property_id(&format!("m_References.pReferences.[{k}]"));
        let Some(n) = e.member(id) else { break };
        let visualization = tree::field_str(n, "VisNodeRefs33")
            .unwrap_or("")
            .to_string();
        let parameters = n
            .field("TypeNodeChildren")
            .map(|c| {
                c.children()
                    .iter()
                    .filter(|t| t.type_name() == Some(ids::class::BASIC_TYPE_NODE))
                    .filter_map(|t| {
                        let name = tree::field_str(t, "TypeNodeName")?.to_string();
                        let pid = t
                            .field("TypeNodeIdLong")
                            .and_then(Node::as_i64)
                            .and_then(|v| u32::try_from(v).ok())?;
                        Some(FrameParameter {
                            type_class: t
                                .at("TypeNodeType/TypeClass")
                                .and_then(|x| x.value().map(|v| v.to_text().into_owned()))
                                .unwrap_or_default(),
                            iec_type: t
                                .at("TypeNodeType/Name")
                                .and_then(Node::as_str)
                                .unwrap_or("")
                                .to_string(),
                            value: e.member_str(pid).map(str::to_string).or_else(|| {
                                t.field("BasicTypeNodeValue")
                                    .and_then(Node::as_str)
                                    .filter(|v| !v.is_empty())
                                    .map(str::to_string)
                            }),
                            scope: t
                                .field("Flags")
                                .and_then(Node::as_i64)
                                .and_then(crate::frames::ParamScope::from_flags),
                            name,
                            id: pid,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(FrameReference {
            index: k,
            visualization,
            parameters,
        });
    }
    out
}

/// Input actions per event.
pub fn input_actions(e: &Element) -> Vec<EventActions> {
    actions::input_actions(e)
}

/// Configured Tap/Toggle inputs.
pub fn complex_inputs(e: &Element) -> Vec<ComplexInput> {
    actions::complex_inputs(e)
}
