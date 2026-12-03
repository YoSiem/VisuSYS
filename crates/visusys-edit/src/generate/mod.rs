//! Generators: ready-made element sets built **only from the IDE toolbox
//! templates** ([`visusys_model::TemplateStore`]), so everything they
//! produce is 1:1 what CODESYS itself would create, just configured.
//!
//! * [`faceplate`](mod@faceplate) — a faceplate from an FB/STRUCT type and an
//!   instance path (or as a frame visualization with a `VAR_IN_OUT`
//!   interface);
//! * [`value_row`] — label + value + unit;
//! * [`composite_button`] — a grouped multi-element button (background,
//!   optional icon, caption, pressed/disabled overlays, invisible input on
//!   top carrying the action);
//! * [`button_bar`], [`navigation_bar`] — rows/columns of composite
//!   buttons, the latter from the document's pages;
//! * [`array_grid`] — a table-like grid of fields over `arr[i].member`.
//!
//! Every generator returns detached elements (page coordinates) and a
//! [`Plan`] that inserts them as one undo step.

pub mod faceplate;

use visusys_model::actions::{self, EventActions, InputAction};
use visusys_model::geometry::{self, Point, Rect};
use visusys_model::visusys_schema::Repository;
use visusys_model::{
    ColorValue, Document, Element, FontValue, PageId, PropValue, TemplateStore, UsageType, ids,
    props,
};

use crate::error::{EditError, EditResult};
use crate::plan::{Op, Plan};

pub use faceplate::{Faceplate, FaceplateField, FaceplateSpec, FieldKind, FrameOptions, faceplate};

/// Toolbox template keys used by the generators.
pub mod keys {
    /// Rectangle.
    pub const RECTANGLE: &str = "Basis/Rechteck";
    /// Rounded rectangle.
    pub const ROUNDED: &str = "Basis/Abgerundetes_Rechteck";
    /// Label.
    pub const LABEL: &str = "Allgemeine_Steuerelemente/Beschriftung";
    /// Text field.
    pub const TEXT_FIELD: &str = "Allgemeine_Steuerelemente/Textfeld";
    /// Lamp.
    pub const LAMP: &str = "Lampen_Schalter_Bilder/Lampe";
    /// Invisible input.
    pub const INVISIBLE_INPUT: &str = "Allgemeine_Steuerelemente/Unsichtbare_Eingabe";
    /// Image.
    pub const IMAGE: &str = "Basis/Bild";
    /// Group shell.
    pub const GROUP: &str = "Intern/Gruppe";
    /// Frame.
    pub const FRAME: &str = "Basis/Frame";
}

/// A fresh element from a toolbox template (IDE defaults).
pub fn template(key: &str) -> EditResult<Element> {
    let t = TemplateStore::builtin()
        .get(key)
        .ok_or_else(|| EditError::invalid(format!("toolbox template {key} not found")))?;
    Ok(t.element()?)
}

/// A template element placed at `r` (page coordinates).
pub fn placed(key: &str, r: Rect) -> EditResult<Element> {
    let mut e = template(key)?;
    geometry::set_frame(&mut e, r);
    Ok(e)
}

fn set(repo: &Repository, e: &mut Element, id: u32, v: PropValue) -> EditResult<()> {
    props::set(repo, e, id, v)?;
    Ok(())
}

/// Sets the static text.
pub fn set_text(repo: &Repository, e: &mut Element, text: &str) -> EditResult<()> {
    set(repo, e, ids::TEXT, PropValue::Text(text.to_string()))
}

/// Sets an expression member.
pub fn set_expr(repo: &Repository, e: &mut Element, id: u32, text: &str) -> EditResult<()> {
    set(repo, e, id, PropValue::Expression(text.to_string()))
}

/// Sets the horizontal text alignment (`LEFT` / `HCENTER` / `RIGHT`).
pub fn set_h_align(repo: &Repository, e: &mut Element, a: &str) -> EditResult<()> {
    set(repo, e, ids::H_ALIGN, PropValue::Enum(a.to_string()))
}

/// Replaces the `OnMouseClick` actions.
pub fn set_click_actions(
    repo: &Repository,
    e: &mut Element,
    list: Vec<InputAction>,
) -> EditResult<()> {
    actions::set_input_actions(
        e,
        &[EventActions {
            event: "OnMouseClick".to_string(),
            actions: list,
        }],
    )?;
    props::apply_invariants(repo, e, &[]);
    Ok(())
}

/// Configures a Tap or Toggle input (`name` = `Tap` / `Toggle`).
pub fn set_complex_input(
    repo: &Repository,
    e: &mut Element,
    name: &str,
    variable: &str,
) -> EditResult<()> {
    let desc = repo
        .complex_input(name)
        .and_then(|c| c.description.clone())
        .unwrap_or_default();
    if !actions::set_complex_input_variable(e, name, variable, &desc) && variable.trim().is_empty()
    {
        return Ok(());
    }
    props::apply_invariants(repo, e, &[]);
    Ok(())
}

/// A write-variable action (`numpad`: numeric input dialog; `min`/`max`
/// expressions may be empty).
pub fn write_action(variable: &str, numpad: bool, min: &str, max: &str) -> InputAction {
    InputAction::WriteVariable {
        variable: variable.to_string(),
        input_type: if numpad {
            "VisuDialogs.Numpad".to_string()
        } else {
            "Default".to_string()
        },
        min: min.to_string(),
        max: max.to_string(),
        title: String::new(),
        password: false,
        use_text_output_variable: true,
        text_output_variable_initialized: false,
        conversion: String::new(),
        format: String::new(),
        dialog_position: "UseGlobalSetting".to_string(),
        dialog_x: String::new(),
        dialog_y: String::new(),
        input_type_4_9: String::new(),
    }
}

/// Builds a detached group from elements given in page coordinates: the
/// group box is the union of the children's bounds, children become
/// group-relative (the model's grouping rules).
pub fn group(children: Vec<Element>) -> EditResult<Element> {
    if children.is_empty() {
        return Err(EditError::invalid("a group needs children"));
    }
    let r = crate::scope::union(
        children
            .iter()
            .map(|c| crate::scope::snap_bounds(geometry::bounds(c, Default::default()))),
    )
    .unwrap_or_default();
    let mut g = template(keys::GROUP)?;
    g.set_children(Vec::new())?;
    geometry::set_stored_rect(&mut g, r);
    geometry::set_pivot(&mut g, r.center());
    let kids = children
        .into_iter()
        .map(|mut c| {
            geometry::translate(&mut c, -r.x, -r.y);
            c
        })
        .collect();
    g.set_children(kids)?;
    Ok(g)
}

/// A plan inserting detached elements at the top level of a page.
pub fn insert_plan(label: &str, page: PageId, elements: Vec<Element>) -> Plan {
    let mut plan = Plan::new(label);
    plan.push(Op::Insert {
        page,
        parent: None,
        index: None,
        elements,
    });
    plan
}

// ------------------------------------------------------------------ value row

/// The kind of input of a value field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueInput {
    /// Display only.
    None,
    /// Numeric input dialog with optional limits.
    Numpad {
        /// Minimum expression.
        min: String,
        /// Maximum expression.
        max: String,
    },
    /// Text input (keyboard).
    Keypad,
}

/// Label + value + unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueRow {
    /// Label text.
    pub label: String,
    /// Variable expression.
    pub expression: String,
    /// Format string (`%.1f`, `%d`, `%s` …).
    pub format: String,
    /// Unit text (`°C`), empty for none.
    pub unit: String,
    /// Input.
    pub input: ValueInput,
    /// Top-left (page coordinates).
    pub origin: Point,
    /// Label width.
    pub label_width: i32,
    /// Value width.
    pub value_width: i32,
    /// Unit width.
    pub unit_width: i32,
    /// Row height.
    pub height: i32,
    /// Gap between the parts.
    pub gap: i32,
}

impl Default for ValueRow {
    fn default() -> Self {
        ValueRow {
            label: String::new(),
            expression: String::new(),
            format: "%.1f".to_string(),
            unit: String::new(),
            input: ValueInput::None,
            origin: Point::new(0, 0),
            label_width: 160,
            value_width: 90,
            unit_width: 40,
            height: 30,
            gap: 4,
        }
    }
}

/// The elements of a value row (label, value text field, unit label).
pub fn value_row_elements(repo: &Repository, r: &ValueRow) -> EditResult<Vec<Element>> {
    let mut out = Vec::new();
    let mut x = r.origin.x;
    if r.label_width > 0 {
        let mut l = placed(
            keys::LABEL,
            Rect::new(x, r.origin.y, r.label_width, r.height),
        )?;
        set_text(repo, &mut l, &r.label)?;
        set_h_align(repo, &mut l, "LEFT")?;
        out.push(l);
        x += r.label_width + r.gap;
    }
    let mut v = placed(
        keys::TEXT_FIELD,
        Rect::new(x, r.origin.y, r.value_width, r.height),
    )?;
    set_text(repo, &mut v, &r.format)?;
    set_expr(repo, &mut v, ids::TEXT_VARIABLE, &r.expression)?;
    set_h_align(repo, &mut v, "RIGHT")?;
    match &r.input {
        ValueInput::None => {}
        ValueInput::Numpad { min, max } => {
            set_click_actions(repo, &mut v, vec![write_action("", true, min, max)])?;
        }
        ValueInput::Keypad => {
            set_click_actions(repo, &mut v, vec![write_action("", false, "", "")])?;
        }
    }
    out.push(v);
    x += r.value_width + r.gap;
    if !r.unit.is_empty() && r.unit_width > 0 {
        let mut u = placed(
            keys::LABEL,
            Rect::new(x, r.origin.y, r.unit_width, r.height),
        )?;
        set_text(repo, &mut u, &r.unit)?;
        set_h_align(repo, &mut u, "LEFT")?;
        out.push(u);
    }
    Ok(out)
}

/// Inserts a value row.
pub fn value_row(doc: &Document, page: PageId, r: &ValueRow) -> EditResult<Plan> {
    if r.expression.trim().is_empty() {
        return Err(EditError::invalid("the value row needs a variable"));
    }
    page_exists(doc, page)?;
    let els = value_row_elements(doc.repo(), r)?;
    Ok(insert_plan("Insert value row", page, els))
}

fn page_exists(doc: &Document, page: PageId) -> EditResult<()> {
    doc.page(page)
        .map(|_| ())
        .ok_or_else(|| EditError::invalid("page not found"))
}

// ------------------------------------------------------------------ buttons

/// What a composite button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// Nothing (design only).
    None,
    /// Tap: the variable is TRUE while pressed.
    Tap(String),
    /// Toggle the BOOL variable.
    Toggle(String),
    /// Open the input dialog for a variable (`numpad` for numbers).
    Write {
        /// The variable.
        variable: String,
        /// Numeric input.
        numpad: bool,
    },
    /// Show another visualization.
    ChangeVisu(String),
    /// Open a dialog visualization.
    OpenDialog(String),
    /// Execute ST code.
    ExecuteSt(String),
}

/// Colour presets of composite buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonPreset {
    /// Filled blue, white caption.
    Primary,
    /// Light grey, dark caption.
    Secondary,
    /// Filled red, white caption.
    Danger,
    /// Transparent with a frame.
    Outline,
}

/// Parameters of a composite button.
#[derive(Clone, Debug, PartialEq)]
pub struct CompositeButton {
    /// Caption.
    pub caption: String,
    /// Bounds (page coordinates).
    pub rect: Rect,
    /// Corner radius (0 = square corners).
    pub radius: i32,
    /// Background fill.
    pub fill: ColorValue,
    /// Background frame.
    pub frame: ColorValue,
    /// Caption colour.
    pub text_color: ColorValue,
    /// Caption font size in pixels (`None` = template font).
    pub font_size: Option<i32>,
    /// Bold caption.
    pub bold: bool,
    /// Image id (`Pool.Id`) of an icon left of the caption.
    pub icon: Option<String>,
    /// Icon size in pixels.
    pub icon_size: i32,
    /// Pressed overlay colour (semi-transparent); `None` = no overlay.
    pub pressed_overlay: Option<ColorValue>,
    /// Expression that is TRUE while the button shows pressed (`None` =
    /// the Tap/Toggle variable, if any).
    pub pressed_expr: Option<String>,
    /// Expression that disables the button (`None` = always enabled).
    pub disabled_expr: Option<String>,
    /// Disabled overlay colour.
    pub disabled_overlay: ColorValue,
    /// The action.
    pub action: ButtonAction,
}

impl CompositeButton {
    /// A button with a colour preset.
    pub fn preset(p: ButtonPreset, caption: &str, rect: Rect, action: ButtonAction) -> Self {
        let (fill, frame, text) = match p {
            ButtonPreset::Primary => (0xFF1E_6FD9, 0xFF16_58B0, 0xFFFF_FFFF),
            ButtonPreset::Secondary => (0xFFE8_EAED, 0xFFB8_BCC2, 0xFF20_2124),
            ButtonPreset::Danger => (0xFFD9_3025, 0xFFA8_2318, 0xFFFF_FFFF),
            ButtonPreset::Outline => (0x00FF_FFFF, 0xFF1E_6FD9, 0xFF1E_6FD9),
        };
        CompositeButton {
            caption: caption.to_string(),
            rect,
            radius: 6,
            fill: ColorValue::Argb(fill),
            frame: ColorValue::Argb(frame),
            text_color: ColorValue::Argb(text),
            font_size: None,
            bold: true,
            icon: None,
            icon_size: 24,
            pressed_overlay: Some(ColorValue::Argb(0x4000_0000)),
            pressed_expr: None,
            disabled_expr: None,
            disabled_overlay: ColorValue::Argb(0x99FF_FFFF),
            action,
        }
    }
}

fn shape(r: Rect, radius: i32) -> EditResult<Element> {
    placed(
        if radius > 0 {
            keys::ROUNDED
        } else {
            keys::RECTANGLE
        },
        r,
    )
}

fn overlay(
    repo: &Repository,
    r: Rect,
    radius: i32,
    color: &ColorValue,
    visible_when: &str,
) -> EditResult<Element> {
    let mut o = shape(r, radius)?;
    set_radius(repo, &mut o, radius)?;
    set(
        repo,
        &mut o,
        ids::FILL_COLOR,
        PropValue::Color(color.clone()),
    )?;
    set(
        repo,
        &mut o,
        ids::FRAME_COLOR,
        PropValue::Color(ColorValue::Argb(0)),
    )?;
    set(
        repo,
        &mut o,
        ids::LINE_STYLE,
        PropValue::Enum("PS_HOLLOW".to_string()),
    )?;
    set_expr(
        repo,
        &mut o,
        ids::INVISIBLE,
        &format!("NOT ({})", visible_when.trim()),
    )?;
    Ok(o)
}

fn set_radius(repo: &Repository, e: &mut Element, radius: i32) -> EditResult<()> {
    if radius > 0 {
        set(
            repo,
            e,
            ids::RADIUS_MODE,
            PropValue::Enum("VISU_ST_EXPLICIT".to_string()),
        )?;
        set(repo, e, ids::RADIUS, PropValue::int(i64::from(radius)))?;
    }
    Ok(())
}

fn caption_font(
    repo: &Repository,
    e: &mut Element,
    color: &ColorValue,
    size: Option<i32>,
    bold: bool,
) -> EditResult<()> {
    if let PropValue::Font(mut f) = props::get(repo, e, ids::FONT) {
        f = FontValue {
            style_name: None,
            color: color.clone(),
            size: size.unwrap_or(f.size),
            style: if bold { f.style | 1 } else { f.style & !1 },
            ..f
        };
        set(repo, e, ids::FONT, PropValue::Font(f))?;
    }
    Ok(())
}

/// The detached group of a composite button.
pub fn composite_button_element(repo: &Repository, b: &CompositeButton) -> EditResult<Element> {
    if b.rect.w <= 0 || b.rect.h <= 0 {
        return Err(EditError::invalid("the button needs a positive size"));
    }
    let r = b.rect;
    let mut parts = Vec::new();
    // 1. background
    let mut bg = shape(r, b.radius)?;
    set_radius(repo, &mut bg, b.radius)?;
    set(
        repo,
        &mut bg,
        ids::FILL_COLOR,
        PropValue::Color(b.fill.clone()),
    )?;
    set(
        repo,
        &mut bg,
        ids::FRAME_COLOR,
        PropValue::Color(b.frame.clone()),
    )?;
    parts.push(bg);
    // 2. icon
    let mut text_rect = Rect::new(r.x + 4, r.y, r.w - 8, r.h);
    if let Some(icon) = b.icon.as_deref().filter(|s| !s.trim().is_empty()) {
        let s = b.icon_size.clamp(1, r.h.max(1));
        let ir = Rect::new(r.x + 8, r.y + (r.h - s) / 2, s, s);
        let mut im = placed(keys::IMAGE, ir)?;
        set(
            repo,
            &mut im,
            ids::IMAGE_ID,
            PropValue::Text(icon.to_string()),
        )?;
        parts.push(im);
        let tx = ir.x + ir.w + 6;
        text_rect = Rect::new(tx, r.y, (r.x + r.w - 4 - tx).max(0), r.h);
    }
    // 3. caption
    let mut cap = placed(keys::LABEL, text_rect)?;
    set_text(repo, &mut cap, &b.caption)?;
    set_h_align(repo, &mut cap, "HCENTER")?;
    caption_font(repo, &mut cap, &b.text_color, b.font_size, b.bold)?;
    parts.push(cap);
    // 4. pressed overlay
    let pressed = b.pressed_expr.clone().or_else(|| match &b.action {
        ButtonAction::Tap(v) | ButtonAction::Toggle(v) if !v.trim().is_empty() => Some(v.clone()),
        _ => None,
    });
    if let (Some(c), Some(p)) = (&b.pressed_overlay, pressed.as_deref()) {
        parts.push(overlay(repo, r, b.radius, c, p)?);
    }
    // 5. disabled overlay
    if let Some(d) = b.disabled_expr.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(overlay(repo, r, b.radius, &b.disabled_overlay, d)?);
    }
    // 6. invisible input on top
    if b.action != ButtonAction::None {
        let mut inp = placed(keys::INVISIBLE_INPUT, r)?;
        match &b.action {
            ButtonAction::None => {}
            ButtonAction::Tap(v) => set_complex_input(repo, &mut inp, "Tap", v)?,
            ButtonAction::Toggle(v) => set_complex_input(repo, &mut inp, "Toggle", v)?,
            ButtonAction::Write { variable, numpad } => set_click_actions(
                repo,
                &mut inp,
                vec![write_action(variable, *numpad, "", "")],
            )?,
            ButtonAction::ChangeVisu(t) => set_click_actions(
                repo,
                &mut inp,
                vec![InputAction::ChangeVisu {
                    kind: "Assignment".to_string(),
                    target: t.clone(),
                    expr: String::new(),
                }],
            )?,
            ButtonAction::OpenDialog(d) => {
                let mut a = InputAction::decode(
                    &InputAction::default_node(actions::OPEN_DIALOG)
                        .ok_or_else(|| EditError::invalid("no open-dialog default"))?,
                );
                if let InputAction::OpenDialog { dialog, .. } = &mut a {
                    *dialog = d.clone();
                }
                set_click_actions(repo, &mut inp, vec![a])?
            }
            ButtonAction::ExecuteSt(c) => set_click_actions(
                repo,
                &mut inp,
                vec![InputAction::ExecuteSt { code: c.clone() }],
            )?,
        }
        if let Some(d) = b.disabled_expr.as_deref().filter(|s| !s.trim().is_empty()) {
            set_expr(repo, &mut inp, ids::INPUT_DEACTIVATED, d)?;
        }
        parts.push(inp);
    }
    group(parts)
}

/// Inserts a composite button.
pub fn composite_button(doc: &Document, page: PageId, b: &CompositeButton) -> EditResult<Plan> {
    page_exists(doc, page)?;
    let g = composite_button_element(doc.repo(), b)?;
    Ok(insert_plan("Insert button", page, vec![g]))
}

/// Layout of a button bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLayout {
    /// Top-left (page coordinates).
    pub origin: Point,
    /// Button width.
    pub width: i32,
    /// Button height.
    pub height: i32,
    /// Gap between buttons.
    pub gap: i32,
    /// `true` for a vertical bar.
    pub vertical: bool,
}

impl Default for BarLayout {
    fn default() -> Self {
        BarLayout {
            origin: Point::new(0, 0),
            width: 120,
            height: 40,
            gap: 8,
            vertical: false,
        }
    }
}

fn bar_rect(l: &BarLayout, k: usize) -> Rect {
    let k = k as i32;
    if l.vertical {
        Rect::new(
            l.origin.x,
            l.origin.y + k * (l.height + l.gap),
            l.width,
            l.height,
        )
    } else {
        Rect::new(
            l.origin.x + k * (l.width + l.gap),
            l.origin.y,
            l.width,
            l.height,
        )
    }
}

/// A bar of composite buttons from `(caption, action)` items.
pub fn button_bar(
    doc: &Document,
    page: PageId,
    items: &[(String, ButtonAction)],
    layout: &BarLayout,
    preset: ButtonPreset,
) -> EditResult<Plan> {
    page_exists(doc, page)?;
    if items.is_empty() {
        return Err(EditError::noop("no buttons given"));
    }
    let mut els = Vec::with_capacity(items.len());
    for (k, (cap, act)) in items.iter().enumerate() {
        let b = CompositeButton::preset(preset, cap, bar_rect(layout, k), act.clone());
        els.push(composite_button_element(doc.repo(), &b)?);
    }
    Ok(insert_plan("Insert button bar", page, els))
}

/// A navigation bar with one button per visualization page of the
/// document (dialogs, numpads and login pages excluded); the button of
/// `page` itself uses the `Primary` preset, the others `Secondary`.
pub fn navigation_bar(doc: &Document, page: PageId, layout: &BarLayout) -> EditResult<Plan> {
    page_exists(doc, page)?;
    let targets: Vec<(PageId, String)> = doc
        .pages()
        .iter()
        .filter(|p| p.usage_type() == UsageType::Visualization)
        .map(|p| (p.id(), p.name().to_string()))
        .collect();
    if targets.is_empty() {
        return Err(EditError::noop("the document has no visualization pages"));
    }
    let mut els = Vec::new();
    for (k, (pid, name)) in targets.iter().enumerate() {
        let preset = if *pid == page {
            ButtonPreset::Primary
        } else {
            ButtonPreset::Secondary
        };
        let b = CompositeButton::preset(
            preset,
            name,
            bar_rect(layout, k),
            ButtonAction::ChangeVisu(name.clone()),
        );
        els.push(composite_button_element(doc.repo(), &b)?);
    }
    Ok(insert_plan("Insert navigation bar", page, els))
}

// ------------------------------------------------------------------ frames

/// Placement of stamped Frame elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameLayout {
    /// Top-left of the first Frame (`None` = 0,0 or the caller's default).
    pub origin: Option<Point>,
    /// Frame size (`None` = the size of the referenced visualization).
    pub size: Option<(i32, i32)>,
    /// Frames per row (≥ 1).
    pub columns: u32,
    /// Horizontal gap.
    pub gap_x: i32,
    /// Vertical gap.
    pub gap_y: i32,
}

impl Default for FrameLayout {
    fn default() -> Self {
        FrameLayout {
            origin: None,
            size: None,
            columns: 4,
            gap_x: 10,
            gap_y: 10,
        }
    }
}

/// The parameters of a reference with `instance` assigned to the first
/// `VAR_IN_OUT` parameter (else the first parameter).
fn assign_instance(
    params: &[visusys_model::frames::FrameParameter],
    instance: &str,
) -> Vec<visusys_model::frames::FrameParameter> {
    use visusys_model::frames::ParamScope;
    let target = params
        .iter()
        .position(|p| p.scope == ParamScope::VarInOut)
        .or(if params.is_empty() { None } else { Some(0) });
    params
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let mut p = p.clone();
            if Some(k) == target {
                p.value_expression = Some(instance.trim().to_string());
            }
            p
        })
        .collect()
}

/// One Frame element (toolbox template) at `r` referencing `visu` with the
/// given parameters.
pub fn frame_element(
    visu: &str,
    params: &[visusys_model::frames::FrameParameter],
    r: Rect,
) -> EditResult<Element> {
    let mut e = placed(keys::FRAME, r)?;
    visusys_model::frames::set_frame_references(
        &mut e,
        &[visusys_model::frames::FrameReference {
            visu_name: visu.to_string(),
            parameters: params.to_vec(),
        }],
    )?;
    Ok(e)
}

/// Frames for a list of instances, laid out in rows (page coordinates).
pub fn frame_elements(
    visu: &str,
    params: &[visusys_model::frames::FrameParameter],
    instances: &[String],
    layout: &FrameLayout,
) -> EditResult<Vec<Element>> {
    let (w, h) = layout
        .size
        .ok_or_else(|| EditError::invalid("the frame size is unknown"))?;
    if w <= 0 || h <= 0 {
        return Err(EditError::invalid("frames need a positive size"));
    }
    let cols = layout.columns.max(1) as usize;
    let o = layout.origin.unwrap_or(Point::new(0, 0));
    instances
        .iter()
        .enumerate()
        .map(|(k, inst)| {
            let (c, r) = ((k % cols) as i32, (k / cols) as i32);
            let rect = Rect::new(
                o.x + c * (w + layout.gap_x),
                o.y + r * (h + layout.gap_y),
                w,
                h,
            );
            frame_element(visu, &assign_instance(params, inst), rect)
        })
        .collect()
}

/// Stamps one Frame per instance on `page`, each referencing the document
/// page `visu` with the instance assigned to its first `VAR_IN_OUT`
/// parameter (else its first parameter) — "one faceplate, many pumps".
/// The parameters come from `visu`'s interface; the default frame size is
/// the size of `visu`.
pub fn frames_for_instances(
    doc: &Document,
    page: PageId,
    visu: &str,
    instances: &[String],
    layout: &FrameLayout,
) -> EditResult<Plan> {
    page_exists(doc, page)?;
    if instances.is_empty() {
        return Err(EditError::noop("no instances given"));
    }
    let target = doc.page_by_name(visu.trim()).ok_or_else(|| {
        EditError::invalid(format!("visualization {visu:?} is not in the document"))
    })?;
    let params = visusys_model::frames::interface_frame_parameters(target.interface());
    if params.is_empty() {
        return Err(EditError::invalid(format!(
            "{visu:?} has no VAR_INPUT / VAR_IN_OUT interface to assign instances to"
        )));
    }
    let mut layout = layout.clone();
    layout.size = layout.size.or(target.size());
    let els = frame_elements(target.name(), &params, instances, &layout)?;
    Ok(insert_plan("Insert frames", page, els))
}

// ------------------------------------------------------------------ array grid

/// One column of an [`ArrayGrid`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridColumn {
    /// Header text.
    pub header: String,
    /// Member path below the array element (`rTemp`, `stState.xRun`; empty
    /// for arrays of scalars).
    pub member: String,
    /// Format string.
    pub format: String,
    /// Column width.
    pub width: i32,
    /// Input.
    pub input: ValueInput,
}

/// A table-like grid of fields over `array[i].member`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayGrid {
    /// The array path (`GVL.aPumps`).
    pub array: String,
    /// First index.
    pub first: i64,
    /// Last index (inclusive).
    pub last: i64,
    /// Columns.
    pub columns: Vec<GridColumn>,
    /// Top-left (page coordinates).
    pub origin: Point,
    /// Row height.
    pub row_height: i32,
    /// Gap between cells.
    pub gap: i32,
    /// Header row with the column titles.
    pub header: bool,
    /// Index column (`#`) with this width (0 = none).
    pub index_width: i32,
}

/// The elements of an array grid.
pub fn array_grid_elements(repo: &Repository, g: &ArrayGrid) -> EditResult<Vec<Element>> {
    if g.last < g.first {
        return Err(EditError::invalid("the index range is empty"));
    }
    if g.last - g.first >= 1000 {
        return Err(EditError::invalid("more than 1000 rows"));
    }
    if g.columns.is_empty() {
        return Err(EditError::invalid("the grid needs at least one column"));
    }
    let mut out = Vec::new();
    let mut y = g.origin.y;
    let col_x = |k: usize| -> i32 {
        let mut x = g.origin.x;
        if g.index_width > 0 {
            x += g.index_width + g.gap;
        }
        for c in &g.columns[..k] {
            x += c.width + g.gap;
        }
        x
    };
    if g.header {
        for (k, c) in g.columns.iter().enumerate() {
            let mut l = placed(keys::LABEL, Rect::new(col_x(k), y, c.width, g.row_height))?;
            set_text(repo, &mut l, &c.header)?;
            out.push(l);
        }
        y += g.row_height + g.gap;
    }
    for i in g.first..=g.last {
        if g.index_width > 0 {
            let mut l = placed(
                keys::LABEL,
                Rect::new(g.origin.x, y, g.index_width, g.row_height),
            )?;
            set_text(repo, &mut l, &i.to_string())?;
            out.push(l);
        }
        for (k, c) in g.columns.iter().enumerate() {
            let m = c.member.trim().trim_start_matches('.');
            let expr = if m.is_empty() {
                format!("{}[{i}]", g.array.trim())
            } else {
                format!("{}[{i}].{m}", g.array.trim())
            };
            let row = ValueRow {
                label: String::new(),
                expression: expr,
                format: c.format.clone(),
                unit: String::new(),
                input: c.input.clone(),
                origin: Point::new(col_x(k), y),
                label_width: 0,
                value_width: c.width,
                unit_width: 0,
                height: g.row_height,
                gap: 0,
            };
            out.extend(value_row_elements(repo, &row)?);
        }
        y += g.row_height + g.gap;
    }
    Ok(out)
}

/// Inserts an array grid.
pub fn array_grid(doc: &Document, page: PageId, g: &ArrayGrid) -> EditResult<Plan> {
    page_exists(doc, page)?;
    let els = array_grid_elements(doc.repo(), g)?;
    Ok(insert_plan("Insert array grid", page, els))
}
