//! Faceplate generation from an FB or STRUCT type.
//!
//! One row per selected member: a label (from the declaration comment, or
//! the member name), the value (a text field with the default format of
//! the type, numpad/keyboard input for writable members), a unit (parsed
//! from `[°C]` / `(%)` in the comment), a toggle box for writable BOOLs and
//! a lamp for BOOL status members. The rows can be laid out in several
//! columns. Optionally the faceplate becomes a new **frame visualization**
//! with a `VAR_IN_OUT` interface of the type, bound to the interface
//! variable, so it can be reused per instance through a Frame.

use visusys_model::geometry::{Point, Rect};
use visusys_model::visusys_schema::Repository;
use visusys_model::{ColorValue, Document, Element, PageId, PropValue, UsageType, ids, props};
use visusys_symbols::ast::VarKind;
use visusys_symbols::format::{self, VarTypeInfo};
use visusys_symbols::model::DefKind;
use visusys_symbols::{ExprContext, SymbolIndex, Ty, TypeClass, ValueType};

use super::{
    FrameLayout, ValueInput, ValueRow, keys, placed, set_complex_input, set_expr, set_h_align,
};
use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};

/// Generate the faceplate as a new frame visualization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameOptions {
    /// Name of the new visualization.
    pub visu_name: String,
    /// Name of the `VAR_IN_OUT` interface variable.
    pub parameter: String,
}

/// The visual style of a faceplate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Look {
    /// The toolbox defaults (style colours and fonts of the project).
    #[default]
    Codesys,
    /// White value boxes with a light frame, left-aligned labels.
    Clean,
}

/// Parameters of [`faceplate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceplateSpec {
    /// Instance path (`PLC_PRG.fbPump1`); its type is resolved through the
    /// symbols unless `type_name` is given. May be empty for frame
    /// faceplates with `type_name`.
    pub instance: String,
    /// Type name (FB or STRUCT); `None` = the instance's type.
    pub type_name: Option<String>,
    /// Members to show, in this order (`None` = inputs, outputs and
    /// in-outs of an FB, every member of a STRUCT; scalar types only).
    pub members: Option<Vec<String>>,
    /// Top-left (page coordinates; for frame faceplates inside the frame).
    pub origin: Point,
    /// Number of columns.
    pub columns: u32,
    /// Row height.
    pub row_height: i32,
    /// Vertical gap between rows.
    pub row_gap: i32,
    /// Horizontal gap between columns.
    pub column_gap: i32,
    /// Label width.
    pub label_width: i32,
    /// Value width.
    pub value_width: i32,
    /// Unit width.
    pub unit_width: i32,
    /// Title row text (`None` = no title).
    pub title: Option<String>,
    /// Style.
    pub look: Look,
    /// Generate as frame visualization.
    pub frame: Option<FrameOptions>,
    /// Frame mode: instance paths to stamp one Frame each for on the target
    /// page ("one faceplate, many pumps"); empty = one Frame for
    /// [`FaceplateSpec::instance`] if given.
    pub frame_instances: Vec<String>,
    /// Frame mode: placement of the Frames on the target page (origin
    /// defaults to [`FaceplateSpec::origin`], size to the faceplate size).
    pub frame_layout: FrameLayout,
}

impl Default for FaceplateSpec {
    fn default() -> Self {
        FaceplateSpec {
            instance: String::new(),
            type_name: None,
            members: None,
            origin: Point::new(10, 10),
            columns: 1,
            row_height: 30,
            row_gap: 6,
            column_gap: 24,
            label_width: 180,
            value_width: 100,
            unit_width: 40,
            title: None,
            look: Look::Codesys,
            frame: None,
            frame_instances: Vec::new(),
            frame_layout: FrameLayout::default(),
        }
    }
}

/// How a member is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldKind {
    /// Text field with the value (input dialog if writable).
    Value,
    /// Toggle box for a writable BOOL.
    Toggle,
    /// Lamp for a BOOL status member.
    Lamp,
}

/// One generated row (the preview table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceplateField {
    /// Member name.
    pub member: String,
    /// The binding expression.
    pub path: String,
    /// Label text.
    pub label: String,
    /// Unit from the comment.
    pub unit: Option<String>,
    /// Type name.
    pub type_name: String,
    /// Type class.
    pub class: TypeClass,
    /// Writable from the visualization.
    pub writable: bool,
    /// Representation.
    pub kind: FieldKind,
    /// Format string of the value.
    pub format: String,
}

/// The generated faceplate.
#[derive(Clone, Debug, PartialEq)]
pub struct Faceplate {
    /// Insert (or add-page) plan.
    pub plan: Plan,
    /// The rows.
    pub fields: Vec<FaceplateField>,
    /// The detached elements (page coordinates of the target).
    pub elements: Vec<Element>,
    /// Bounds of the elements.
    pub bounds: Rect,
    /// The interface text of a frame faceplate.
    pub interface: Option<String>,
    /// Frame mode: the Frame elements (page coordinates of the target page)
    /// referencing the new visualization, one per instance, with the
    /// instance assigned to the `VAR_IN_OUT` parameter.
    pub frames: Vec<Element>,
}

/// Splits a declaration comment into label and unit: `Supply temperature
/// [°C]` → (`Supply temperature`, `°C`); `Valve position (%)` →
/// (`Valve position`, `%`). Units are short (≤ 12 characters) bracket
/// contents.
pub fn label_and_unit(comment: &str) -> (String, Option<String>) {
    let c = comment.trim();
    for (o, cl) in [('[', ']'), ('(', ')')] {
        if let (Some(a), Some(b)) = (c.rfind(o), c.rfind(cl))
            && a < b
        {
            let inner = c[a + o.len_utf8()..b].trim();
            if !inner.is_empty() && inner.chars().count() <= 12 && !inner.contains(' ') {
                let label = format!("{}{}", &c[..a], &c[b + cl.len_utf8()..]);
                let label = label
                    .trim()
                    .trim_end_matches([':', ',', ';', '-'])
                    .trim()
                    .to_string();
                return (label, Some(inner.to_string()));
            }
        }
    }
    (c.to_string(), None)
}

fn resolve_type(ix: &SymbolIndex, spec: &FaceplateSpec) -> EditResult<usize> {
    let app = ix.app();
    if let Some(t) = &spec.type_name {
        let ids = app.registry.by_name(t.trim());
        return ids
            .first()
            .copied()
            .ok_or_else(|| EditError::invalid(format!("type {t:?} not found in the symbols")));
    }
    if spec.instance.trim().is_empty() {
        return Err(EditError::invalid("give an instance path or a type name"));
    }
    let a = ix.analyze(spec.instance.trim(), &ExprContext::default());
    let ValueType::Ty(t) = &a.value_type else {
        return Err(EditError::invalid(format!(
            "cannot resolve the type of {:?}",
            spec.instance
        )));
    };
    let mut cur = app.unalias(t);
    for _ in 0..8 {
        match cur {
            Ty::Reference(x) | Ty::Pointer(x) => cur = app.unalias(x),
            _ => break,
        }
    }
    match cur {
        Ty::Def(id) => Ok(*id),
        _ => Err(EditError::invalid(format!(
            "{:?} is a {}, not a function block or structure",
            spec.instance, a.type_name
        ))),
    }
}

/// Generates a faceplate. Without [`FaceplateSpec::frame`] the elements
/// are inserted on `page`; with it a new visualization is added (and
/// `page` is not needed).
pub fn faceplate(
    doc: &Document,
    page: Option<PageId>,
    ix: &SymbolIndex,
    spec: &FaceplateSpec,
) -> EditResult<Faceplate> {
    if spec.columns == 0 || spec.row_height <= 0 || spec.value_width <= 0 {
        return Err(EditError::invalid(
            "columns, row height and value width must be positive",
        ));
    }
    let app = ix.app();
    let tid = resolve_type(ix, spec)?;
    let def = app.registry.get(tid);
    let is_struct = matches!(def.kind, DefKind::Struct | DefKind::Union);
    if !is_struct && !matches!(def.kind, DefKind::FunctionBlock | DefKind::Program) {
        return Err(EditError::invalid(format!(
            "{} is not a function block or structure",
            def.name
        )));
    }
    let base = match &spec.frame {
        Some(f) => {
            if f.parameter.trim().is_empty() || f.visu_name.trim().is_empty() {
                return Err(EditError::invalid(
                    "the frame visualization needs a name and a parameter name",
                ));
            }
            if doc.page_by_name(f.visu_name.trim()).is_some() {
                return Err(EditError::invalid(format!(
                    "a visualization named {:?} already exists",
                    f.visu_name
                )));
            }
            f.parameter.trim().to_string()
        }
        None => {
            if spec.instance.trim().is_empty() {
                return Err(EditError::invalid("the faceplate needs an instance path"));
            }
            spec.instance.trim().to_string()
        }
    };
    let all = app.all_members(tid);
    let chosen: Vec<_> = match &spec.members {
        Some(names) => {
            let mut v = Vec::new();
            for n in names {
                let m = all
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case(n.trim()))
                    .ok_or_else(|| {
                        EditError::invalid(format!("{} has no member {n:?}", def.name))
                    })?;
                v.push(*m);
            }
            v
        }
        None => all
            .iter()
            .copied()
            .filter(|m| m.is_bindable() && !m.hidden && m.property.is_none())
            .filter(|m| {
                is_struct || matches!(m.section, VarKind::Input | VarKind::Output | VarKind::InOut)
            })
            .collect(),
    };
    let mut fields = Vec::new();
    for m in chosen {
        let class = app.class_of(&m.ty);
        if !class.is_scalar() {
            continue;
        }
        let elementary = match app.unalias(&m.ty) {
            Ty::Elem(e) => Some(*e),
            Ty::Subrange { base, .. } => Some(*base),
            _ => None,
        };
        let writable = !m.constant
            && m.property.is_none()
            && (is_struct || !matches!(m.section, VarKind::Output));
        let (label, unit) = match m.doc.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            Some(d) => {
                let (l, u) = label_and_unit(d);
                (if l.is_empty() { m.name.clone() } else { l }, u)
            }
            None => (m.name.clone(), None),
        };
        let kind = match (class, writable) {
            (TypeClass::Bool, true) => FieldKind::Toggle,
            (TypeClass::Bool, false) => FieldKind::Lamp,
            _ => FieldKind::Value,
        };
        fields.push(FaceplateField {
            member: m.name.clone(),
            path: format!("{base}.{}", m.name),
            label,
            unit,
            type_name: app.type_name(&m.ty),
            class,
            writable,
            kind,
            format: format::default_format(VarTypeInfo { class, elementary }, false),
        });
    }
    if fields.is_empty() {
        return Err(EditError::noop(format!(
            "{} has no scalar members to show",
            def.name
        )));
    }
    let repo = doc.repo();
    let elements = layout(repo, spec, &fields)?;
    let bounds = crate::scope::union(elements.iter().map(|e| {
        crate::scope::snap_bounds(visusys_model::geometry::bounds(e, Default::default()))
    }))
    .unwrap_or_default();
    let mut frames = Vec::new();
    let (plan, interface) = match &spec.frame {
        Some(f) => {
            let ty = def.qualified_name();
            let itf = format!("VAR_IN_OUT\n\t{} : {ty};\nEND_VAR\n", f.parameter.trim());
            let size = (
                (bounds.x + bounds.w + spec.origin.x.max(0)).max(1),
                (bounds.y + bounds.h + spec.origin.y.max(0)).max(1),
            );
            let mut plan = Plan::new("Generate faceplate visualization");
            plan.push(Op::AddPage {
                name: f.visu_name.trim().to_string(),
                size,
                usage: Some(UsageType::Visualization),
                interface: Some(itf.clone()),
                elements: elements.clone(),
            });
            let instances: Vec<String> = if spec.frame_instances.is_empty() {
                Some(spec.instance.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .into_iter()
                    .collect()
            } else {
                spec.frame_instances.clone()
            };
            if !instances.is_empty() {
                let params = visusys_model::frames::interface_frame_parameters(&itf);
                let mut layout = spec.frame_layout.clone();
                layout.origin = layout.origin.or(Some(spec.origin));
                layout.size = layout.size.or(Some(size));
                frames = super::frame_elements(f.visu_name.trim(), &params, &instances, &layout)?;
                if let Some(page) = page.filter(|p| doc.page(*p).is_some()) {
                    plan.push(Op::Insert {
                        page,
                        parent: None,
                        index: None,
                        elements: frames.clone(),
                    });
                }
            }
            (plan, Some(itf))
        }
        None => {
            let page = page.ok_or_else(|| EditError::invalid("no target page"))?;
            if doc.page(page).is_none() {
                return Err(EditError::invalid("page not found"));
            }
            (
                super::insert_plan("Generate faceplate", page, elements.clone()),
                None,
            )
        }
    };
    Ok(Faceplate {
        plan,
        fields,
        elements,
        bounds,
        interface,
        frames,
    })
}

fn apply_look(repo: &Repository, look: Look, value: &mut Element) -> EditResult<()> {
    if look == Look::Clean {
        props::set(
            repo,
            value,
            ids::FILL_COLOR,
            PropValue::Color(ColorValue::Argb(0xFFFF_FFFF)),
        )?;
        props::set(
            repo,
            value,
            ids::FRAME_COLOR,
            PropValue::Color(ColorValue::Argb(0xFFB8_BCC2)),
        )?;
    }
    Ok(())
}

fn layout(
    repo: &Repository,
    spec: &FaceplateSpec,
    fields: &[FaceplateField],
) -> EditResult<Vec<Element>> {
    let mut out = Vec::new();
    let rows = fields.len().div_ceil(spec.columns as usize) as i32;
    let col_w = spec.label_width + 4 + spec.value_width + 4 + spec.unit_width + spec.column_gap;
    let mut y0 = spec.origin.y;
    if let Some(t) = &spec.title {
        let total_w = col_w * spec.columns as i32 - spec.column_gap;
        let mut l = placed(
            keys::LABEL,
            Rect::new(spec.origin.x, y0, total_w.max(1), spec.row_height),
        )?;
        super::set_text(repo, &mut l, t)?;
        set_h_align(repo, &mut l, "LEFT")?;
        if let PropValue::Font(mut f) = props::get(repo, &l, ids::FONT) {
            f.style |= 1;
            props::set(repo, &mut l, ids::FONT, PropValue::Font(f))?;
        }
        out.push(l);
        y0 += spec.row_height + spec.row_gap;
    }
    for (i, f) in fields.iter().enumerate() {
        let i = i as i32;
        let col = i / rows;
        let row = i % rows;
        let x = spec.origin.x + col * col_w;
        let y = y0 + row * (spec.row_height + spec.row_gap);
        match f.kind {
            FieldKind::Value => {
                let input = if !f.writable {
                    ValueInput::None
                } else if f.class == TypeClass::String {
                    ValueInput::Keypad
                } else {
                    ValueInput::Numpad {
                        min: String::new(),
                        max: String::new(),
                    }
                };
                let r = ValueRow {
                    label: f.label.clone(),
                    expression: f.path.clone(),
                    format: f.format.clone(),
                    unit: f.unit.clone().unwrap_or_default(),
                    input,
                    origin: Point::new(x, y),
                    label_width: spec.label_width,
                    value_width: spec.value_width,
                    unit_width: spec.unit_width,
                    height: spec.row_height,
                    gap: 4,
                };
                let mut els = super::value_row_elements(repo, &r)?;
                if let Some(v) = els.get_mut(1) {
                    apply_look(repo, spec.look, v)?;
                }
                out.extend(els);
            }
            FieldKind::Toggle | FieldKind::Lamp => {
                let mut l = placed(
                    keys::LABEL,
                    Rect::new(x, y, spec.label_width, spec.row_height),
                )?;
                super::set_text(repo, &mut l, &f.label)?;
                set_h_align(repo, &mut l, "LEFT")?;
                out.push(l);
                let vx = x + spec.label_width + 4;
                if f.kind == FieldKind::Toggle {
                    let w = spec.row_height.min(spec.value_width) * 2;
                    let mut t = placed(
                        keys::ROUNDED,
                        Rect::new(vx, y, w.min(spec.value_width), spec.row_height),
                    )?;
                    set_complex_input(repo, &mut t, "Toggle", &f.path)?;
                    set_expr(repo, &mut t, ids::TOGGLE_COLOR, ids::TOGGLE_PLACEHOLDER)?;
                    props::set(
                        repo,
                        &mut t,
                        ids::FILL_COLOR,
                        PropValue::Color(ColorValue::Argb(0xFFD0_D4D9)),
                    )?;
                    props::set(
                        repo,
                        &mut t,
                        ids::ALARM_FILL_COLOR,
                        PropValue::Color(ColorValue::Argb(0xFF2E_9D4F)),
                    )?;
                    out.push(t);
                } else {
                    let s = spec.row_height;
                    let mut lamp = placed(keys::LAMP, Rect::new(vx, y, s, s))?;
                    set_expr(repo, &mut lamp, ids::VARIABLE, &f.path)?;
                    out.push(lamp);
                }
            }
        }
    }
    Ok(out)
}
