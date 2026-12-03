//! The built-in lint rules.

use std::collections::{BTreeMap, HashMap, HashSet};

use visusys_model::actions::InputAction;
use visusys_model::frames;
use visusys_model::geometry::{self, Rect, ShapeKind};
use visusys_model::ops::element_has_property;
use visusys_model::visusys_archive::Node;
use visusys_model::{ColorValue, ElemId, Element, PropValue, access, ids, props};
use visusys_schema::property_id;
use visusys_symbols::ast::VarKind;
use visusys_symbols::format::{self, VarTypeInfo};
use visusys_symbols::{
    DiagCode, ExprAnalysis, ExprContext, Severity, Ty, TypeClass, ValueType, expr,
};

use super::{Finding, Fix, Level, Needs, PageCx, Rule};
use crate::bindings::{self, Binding};
use crate::plan::{Op, Plan};

type CheckFn = fn(&PageCx<'_>, &mut Vec<Finding>, &'static str, Level);

struct R {
    id: &'static str,
    description: &'static str,
    level: Level,
    needs: Needs,
    check: CheckFn,
}

impl Rule for R {
    fn id(&self) -> &'static str {
        self.id
    }
    fn description(&self) -> &'static str {
        self.description
    }
    fn default_level(&self) -> Level {
        self.level
    }
    fn needs(&self) -> Needs {
        self.needs
    }
    fn check(&self, pc: &PageCx<'_>, out: &mut Vec<Finding>) {
        (self.check)(pc, out, self.id, self.level);
    }
}

const NONE: Needs = Needs {
    symbols: false,
    measurer: false,
    visu_list: false,
};
const VISUS: Needs = Needs {
    symbols: false,
    measurer: false,
    visu_list: true,
};
const MEASURER: Needs = Needs {
    symbols: false,
    measurer: true,
    visu_list: false,
};

/// Every built-in rule, in documentation order.
pub fn all_rules() -> Vec<Box<dyn Rule>> {
    let r = |id, description, level, needs, check: CheckFn| -> Box<dyn Rule> {
        Box::new(R {
            id,
            description,
            level,
            needs,
            check,
        })
    };
    vec![
        r(
            "binding-syntax",
            "An expression cannot be parsed.",
            Level::Error,
            NONE,
            binding_syntax,
        ),
        r(
            "binding-unknown-symbol",
            "An expression references a variable, member or array index that does not exist (names are resolved in the page's own interface first, then in the project symbols; without symbols only interface variables are checked).",
            Level::Error,
            NONE,
            binding_unknown,
        ),
        r(
            "binding-type-mismatch",
            "The type of an expression does not fit the property (BOOL for a colour toggle, number for a position …).",
            Level::Warning,
            NONE,
            binding_type,
        ),
        r(
            "binding-not-writable",
            "A write target (Tap/Toggle, write/toggle variable, switch variable, VAR_IN_OUT frame parameter) is CONSTANT, a visu VAR_INPUT, a GET-only property or not a variable.",
            Level::Error,
            NONE,
            binding_not_writable,
        ),
        r(
            "text-placeholder-without-variable",
            "The text or tooltip contains a % placeholder but no text/tooltip variable is set.",
            Level::Warning,
            NONE,
            placeholder_without_variable,
        ),
        r(
            "text-variable-without-placeholder",
            "A text/tooltip variable is set but the text has no % placeholder, so the value is never shown.",
            Level::Warning,
            NONE,
            variable_without_placeholder,
        ),
        r(
            "format-invalid",
            "The format string of a text with a text variable is malformed or has more than one placeholder.",
            Level::Warning,
            NONE,
            format_invalid,
        ),
        r(
            "format-type-mismatch",
            "The % placeholder does not fit the type of the text variable.",
            Level::Warning,
            NONE,
            format_type_mismatch,
        ),
        r(
            "toggle-placeholder-without-input",
            "Colours are switched by <toggle/tap variable>, alarm colours are configured, but no Tap/Toggle input is configured, so they never show.",
            Level::Off,
            NONE,
            toggle_placeholder,
        ),
        r(
            "action-missing-field",
            "An input action lacks a required field (variable, target visualization, dialog, language, code).",
            Level::Error,
            NONE,
            action_missing_field,
        ),
        r(
            "action-unknown-target",
            "A change-visualization or open-dialog action targets a visualization that does not exist.",
            Level::Warning,
            VISUS,
            action_unknown_target,
        ),
        r(
            "action-target-has-parameters",
            "A change-visualization action shows a visualization with VAR_INPUT / VAR_IN_OUT parameters (a frame visualization); nothing assigns them, and CODESYS does not download such a visualization with the application.",
            Level::Warning,
            NONE,
            action_target_has_parameters,
        ),
        r(
            "numeric-input-without-limits",
            "A numeric input (numpad, or a numeric write variable) has no minimum and maximum.",
            Level::Info,
            NONE,
            numeric_without_limits,
        ),
        r(
            "element-off-page",
            "An element lies (partly) outside the page.",
            Level::Warning,
            NONE,
            off_page,
        ),
        r(
            "element-zero-size",
            "An element has zero width or height.",
            Level::Warning,
            NONE,
            zero_size,
        ),
        r(
            "element-covered",
            "An element is completely hidden behind a later opaque rectangle.",
            Level::Warning,
            NONE,
            covered,
        ),
        r(
            "input-covered",
            "An element with input actions is covered (at its centre) by a later element; in the WebVisu the click goes to the top element and the action does not fire.",
            Level::Warning,
            NONE,
            input_covered,
        ),
        r(
            "duplicate-element-name",
            "Two elements of a page have the same name.",
            Level::Error,
            NONE,
            duplicate_names,
        ),
        r(
            "inconsistent-fonts",
            "The text elements of one group use different fonts or sizes.",
            Level::Info,
            NONE,
            inconsistent_fonts,
        ),
        r(
            "literal-color-matches-style",
            "A literal colour equals a style colour that the same property uses elsewhere in the document.",
            Level::Info,
            NONE,
            literal_color,
        ),
        r(
            "font-color-ignored",
            "An explicit font colour is ignored by CODESYS because the font still names a style colour.",
            Level::Info,
            NONE,
            font_color_ignored,
        ),
        r(
            "line-rectangle-members",
            "A Line element sets the rectangle-style line width/style/colour members, which CODESYS ignores for lines.",
            Level::Warning,
            NONE,
            line_rectangle_members,
        ),
        r(
            "frame-missing-visu",
            "A frame references a visualization that does not exist.",
            Level::Error,
            VISUS,
            frame_missing,
        ),
        r(
            "frame-parameter-mismatch",
            "The parameters of a frame reference do not match the interface of the referenced visualization.",
            Level::Warning,
            NONE,
            frame_parameters,
        ),
        r(
            "frame-too-many-references",
            "A frame switched by index has more than 21 references (CODESYS supports at most 21 for \"switch to any visualization\").",
            Level::Warning,
            NONE,
            frame_too_many,
        ),
        r(
            "text-overflow",
            "A static text does not fit into its element.",
            Level::Warning,
            MEASURER,
            text_overflow,
        ),
    ]
}

// ------------------------------------------------------------------ helpers

fn elements<'a>(pc: &'a PageCx<'_>) -> impl Iterator<Item = (ElemId, &'a Element)> + 'a {
    pc.order
        .iter()
        .filter_map(move |&id| pc.page.element(id).map(|e| (id, e)))
}

fn replace_fix(
    pc: &PageCx<'_>,
    id: ElemId,
    label: impl Into<String>,
    f: impl FnOnce(&mut Element) -> bool,
) -> Option<Fix> {
    let mut e = pc.page.element(id)?.clone();
    if !f(&mut e) {
        return None;
    }
    let label = label.into();
    let mut plan = Plan::new(label.clone());
    plan.push(Op::Replace {
        page: pc.page.id(),
        id,
        element: Box::new(e),
    });
    Some(Fix { label, plan })
}

/// Analyses an expression of this page: the page's own interface first,
/// then the project symbols (if loaded).
/// The page-scoped application model (built on first use).
fn scoped_app<'a>(pc: &'a PageCx<'_>) -> Option<&'a visusys_symbols::model::AppModel> {
    pc.cache
        .app
        .get_or_init(|| crate::scoped::page_scoped_app(pc.cx.doc, pc.cx.symbols))
        .as_ref()
}

fn analyze_text(pc: &PageCx<'_>, text: &str, ctx: &ExprContext) -> Option<ExprAnalysis> {
    let app = scoped_app(pc)?;
    let key = (
        pc.page.id(),
        text.to_string(),
        ctx.write_target,
        ctx.expected.clone(),
    );
    if let Some(a) = pc.cache.analyses.borrow().get(&key) {
        return Some(a.clone());
    }
    let a = crate::scoped::analyze_on_page(app, pc.page.name(), text, ctx);
    pc.cache.analyses.borrow_mut().insert(key, a.clone());
    Some(a)
}

fn analyze(pc: &PageCx<'_>, b: &Binding) -> Option<ExprAnalysis> {
    if b.is_code || b.text.contains('$') {
        return None;
    }
    let ctx = if b.write {
        ExprContext::write(b.expected.clone())
    } else {
        ExprContext::read(b.expected.clone())
    };
    analyze_text(pc, &b.text, &ctx)
}

/// Writes to a *member* of a structured `VAR_INPUT` interface variable
/// (`fbIn.xCmd`) are common in real projects (the WAGO templates do it
/// thousands of times) and work in practice; only a write to the
/// `VAR_INPUT` variable itself is reported. Passing a `VAR_INPUT` variable
/// on to a frame's `VAR_IN_OUT` parameter compiles in CODESYS and is not
/// reported either.
fn tolerated(a: &ExprAnalysis, d: &visusys_symbols::Diagnostic, b: &Binding) -> bool {
    use visusys_symbols::resolve::ReadOnlyReason;
    let frame_param = matches!(b.site, bindings::BindingSite::FrameParameter { .. });
    d.code == DiagCode::NotWritable
        && a.references.iter().any(|r| {
            !r.in_index
                && (frame_param || r.text.contains('.') || r.text.contains('['))
                && r.resolved.as_ref().is_some_and(|x| {
                    matches!(
                        x.access,
                        visusys_symbols::Access::ReadOnly(ReadOnlyReason::VisuInput)
                    )
                })
        })
}

/// Without project symbols only the page interfaces are known: references
/// to anything else cannot be judged and are not reported.
fn judgeable(pc: &PageCx<'_>, code: DiagCode) -> bool {
    pc.cx.symbols.is_some()
        || !matches!(
            code,
            DiagCode::UnknownSymbol
                | DiagCode::UnknownFunction
                | DiagCode::NotAValue
                | DiagCode::Unverified
                | DiagCode::HiddenSymbol
                | DiagCode::PropertyNotMonitored
        )
}

fn level_of(s: Severity) -> Level {
    match s {
        Severity::Error => Level::Error,
        Severity::Warning => Level::Warning,
        Severity::Info => Level::Info,
    }
}

fn symbol_rule(
    pc: &PageCx<'_>,
    out: &mut Vec<Finding>,
    id: &'static str,
    codes: &[DiagCode],
    only_write: bool,
    fixed_level: Option<Level>,
) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        for b in bindings::bindings_cached(repo, e, &pc.cache.kinds) {
            if only_write && !b.write {
                continue;
            }
            let Some(a) = analyze(pc, &b) else { continue };
            if let Some(d) = a
                .diagnostics
                .iter()
                .find(|d| codes.contains(&d.code) && judgeable(pc, d.code) && !tolerated(&a, d, &b))
            {
                let level = fixed_level.unwrap_or_else(|| level_of(d.severity));
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    b.label.clone(),
                    format!("{} in `{}`", d.message, b.text),
                ));
            }
        }
    }
}

/// Resolved ARGB of a colour member (style names looked up).
fn color_value(pc: &PageCx<'_>, e: &Element, id: u32) -> Option<u32> {
    let lookup = |n: &str| pc.style.and_then(|s| s.color(n));
    access::color(pc.cx.doc.repo(), e, id).map(|c| c.resolve(&lookup))
}

/// `true` if a colour member differs from the toolbox default (compared
/// by resolved value, so literal and named forms of one colour are equal).
fn color_changed(pc: &PageCx<'_>, e: &Element, id: u32) -> bool {
    let lookup = |n: &str| pc.style.and_then(|s| s.color(n));
    let Some(v) = color_value(pc, e, id) else {
        return false;
    };
    props::default_node(pc.cx.doc.repo(), e, id)
        .and_then(|n| visusys_model::value::decode_color(&n))
        .is_some_and(|d| d.resolve(&lookup) != v)
}

/// `true` if the element's texts come from a text list (dynamic texts).
fn has_dynamic_text(e: &Element) -> bool {
    ["m_pDynamicText..stTextList", "m_pDynamicText..stTextIndex"]
        .iter()
        .any(|p| variable_of(e, property_id(p)).is_some())
}

/// `true` if a Write-variable action writes the element's text variable
/// (empty action variable).
fn writes_text_variable(e: &Element) -> bool {
    access::input_actions(e).iter().any(|ev| {
        ev.actions.iter().any(|a| {
            matches!(a, InputAction::WriteVariable { variable, .. } if props::expression_is_empty(variable))
        })
    })
}

// ------------------------------------------------------------------ bindings

fn binding_syntax(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        for b in bindings::bindings_cached(repo, e, &pc.cache.kinds) {
            if b.is_code || b.text.contains('$') {
                continue;
            }
            let p = expr::parse_expression(&b.text);
            if let Some(d) = p.diagnostics.iter().find(|d| d.severity == Severity::Error) {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    b.label.clone(),
                    format!("{} in `{}`", d.message, b.text),
                ));
            }
        }
    }
}

fn binding_unknown(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    symbol_rule(
        pc,
        out,
        id,
        &[
            DiagCode::UnknownSymbol,
            DiagCode::UnknownMember,
            DiagCode::IndexOutOfBounds,
            DiagCode::NotIndexable,
            DiagCode::WrongIndexCount,
            DiagCode::UnknownFunction,
            DiagCode::NotAValue,
        ],
        false,
        Some(level),
    );
}

fn binding_type(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, _level: Level) {
    symbol_rule(pc, out, id, &[DiagCode::TypeMismatch], false, None);
}

fn binding_not_writable(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    symbol_rule(
        pc,
        out,
        id,
        &[DiagCode::NotWritable, DiagCode::NotAnLvalue],
        true,
        Some(level),
    );
}

// ------------------------------------------------------------------ texts

const TEXT_PAIRS: [(u32, u32, &str); 2] = [
    (ids::TEXT, ids::TEXT_VARIABLE, "Text"),
    (ids::TOOLTIP, ids::TOOLTIP_VARIABLE, "Tooltip"),
];

fn variable_of(e: &Element, id: u32) -> Option<&str> {
    e.member_str(id).filter(|s| !props::expression_is_empty(s))
}

fn has_value_placeholder(text: &str) -> bool {
    format::parse_format(text)
        .placeholders
        .iter()
        .any(|p| !matches!(p.kind, format::PlaceholderKind::DateTime { .. }))
}

fn placeholder_without_variable(
    pc: &PageCx<'_>,
    out: &mut Vec<Finding>,
    id: &'static str,
    level: Level,
) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        for (tid, vid, what) in TEXT_PAIRS {
            let Some(t) = e.member_str(tid) else { continue };
            if !t.contains('%') || variable_of(e, vid).is_some() || has_dynamic_text(e) {
                continue;
            }
            if !element_has_property(repo, e, vid) {
                continue;
            }
            if has_value_placeholder(t) {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    what,
                    format!(
                        "{what} {t:?} contains a placeholder but no {} variable is set (write %% for a percent sign)",
                        what.to_ascii_lowercase()
                    ),
                ));
            }
        }
    }
}

fn variable_without_placeholder(
    pc: &PageCx<'_>,
    out: &mut Vec<Finding>,
    id: &'static str,
    level: Level,
) {
    for (eid, e) in elements(pc) {
        for (tid, vid, what) in TEXT_PAIRS {
            let Some(var) = variable_of(e, vid) else {
                continue;
            };
            if tid == ids::TEXT && writes_text_variable(e) {
                // the text variable is the target of an input action
                continue;
            }
            let t = e.member_str(tid).unwrap_or("");
            if format::parse_format(t).placeholders.is_empty() {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    what,
                    format!(
                        "{} variable `{var}` is set but the {} {t:?} has no placeholder, so its value is not shown",
                        what,
                        what.to_ascii_lowercase()
                    ),
                ));
            }
        }
    }
}

fn format_invalid(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        for (tid, vid, what) in TEXT_PAIRS {
            if variable_of(e, vid).is_none() {
                continue;
            }
            let t = e.member_str(tid).unwrap_or("");
            if let Some(d) = format::check_format(t, None).into_iter().find(|d| {
                d.severity == Severity::Error
                    && matches!(
                        d.code,
                        DiagCode::FormatInvalidPlaceholder | DiagCode::FormatTooManyPlaceholders
                    )
            }) {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    what,
                    format!("{} in {t:?}", d.message),
                ));
            }
        }
    }
}

fn var_type_info(pc: &PageCx<'_>, a: &ExprAnalysis) -> Option<VarTypeInfo> {
    if a.class == TypeClass::Unknown {
        return None;
    }
    let elementary = match &a.value_type {
        ValueType::Ty(t) => {
            let app = scoped_app(pc)?;
            match app.unalias(t) {
                Ty::Elem(e) => Some(*e),
                Ty::Subrange { base, .. } => Some(*base),
                _ => None,
            }
        }
        _ => None,
    };
    Some(VarTypeInfo {
        class: a.class,
        elementary,
    })
}

fn format_type_mismatch(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, _l: Level) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        for (tid, vid, what) in TEXT_PAIRS {
            let Some(var) = variable_of(e, vid) else {
                continue;
            };
            let t = e.member_str(tid).unwrap_or("");
            let Some(a) = analyze_text(pc, var, &ExprContext::default()) else {
                continue;
            };
            let Some(info) = var_type_info(pc, &a) else {
                continue;
            };
            let Some(d) = format::check_format(t, Some(info)).into_iter().find(|d| {
                d.code == DiagCode::FormatTypeMismatch && d.severity >= Severity::Warning
            }) else {
                continue;
            };
            let suggestion = format::default_format(info, false);
            let mut f = pc.finding(
                id,
                level_of(d.severity),
                Some(eid),
                what,
                format!(
                    "{} `{var}` ({}) — use {suggestion:?}",
                    d.message, a.type_name
                ),
            );
            let span = d.span;
            let new_text = format!(
                "{}{}{}",
                t.get(..span.start).unwrap_or(""),
                suggestion,
                t.get(span.end..).unwrap_or("")
            );
            f.fix = replace_fix(pc, eid, format!("Use format {suggestion:?}"), |e| {
                props::set(repo, e, tid, PropValue::Text(new_text)).unwrap_or(false)
            });
            out.push(f);
        }
    }
}

// ------------------------------------------------------------------ inputs

fn tap_or_toggle(e: &Element) -> bool {
    access::complex_inputs(e)
        .iter()
        .any(|c| !props::expression_is_empty(&c.variable))
}

fn toggle_placeholder(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let digital = property_id("m_pButtonStateVariable..DigitalVar");
    for (eid, e) in elements(pc) {
        let uses = [ids::TOGGLE_COLOR, digital].into_iter().any(|m| {
            e.member_str(m).is_some_and(|s| {
                let s = s.trim();
                s == ids::TOGGLE_PLACEHOLDER || s == ids::TOGGLE_PLACEHOLDER_NOT
            })
        });
        if !uses || tap_or_toggle(e) {
            continue;
        }
        // the user configured alarm colours that differ from the normal ones
        let alarm_set = [
            (ids::ALARM_FILL_COLOR, ids::FILL_COLOR),
            (ids::ALARM_FRAME_COLOR, ids::FRAME_COLOR),
            (ids::ALARM_COLOR, ids::COLOR),
        ]
        .into_iter()
        .any(|(a, n)| {
            e.has_member(a)
                && color_changed(pc, e, a)
                && color_value(pc, e, a) != color_value(pc, e, n)
        });
        if alarm_set {
            out.push(pc.finding(
                id,
                level,
                Some(eid),
                "Colour variables › Toggle colour",
                "the colours follow <toggle/tap variable> but no Tap or Toggle input is configured, so the alarm colours never show",
            ));
        }
    }
}

fn action_missing_field(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        let has_text_var = variable_of(e, ids::TEXT_VARIABLE).is_some();
        for ev in access::input_actions(e) {
            for a in &ev.actions {
                let (lvl, msg) = match a {
                    InputAction::WriteVariable { variable, .. }
                        if props::expression_is_empty(variable) && !has_text_var =>
                    {
                        (
                            level,
                            "Write variable has no variable and the element has no text variable"
                                .to_string(),
                        )
                    }
                    InputAction::ToggleVariable { variable }
                        if props::expression_is_empty(variable) =>
                    {
                        (level, "Toggle variable has no variable".to_string())
                    }
                    InputAction::ChangeVisu { kind, target, expr } => match kind.as_str() {
                        "Assignment" if target.trim().is_empty() => (
                            level,
                            "Change shown visualization has no target visualization".to_string(),
                        ),
                        "AssignExpression" if expr.trim().is_empty() => (
                            level,
                            "Change shown visualization has no target expression".to_string(),
                        ),
                        _ => continue,
                    },
                    InputAction::OpenDialog { dialog, .. } if dialog.trim().is_empty() => {
                        (level, "Open dialog has no dialog".to_string())
                    }
                    InputAction::ChangeLanguage { language } if language.trim().is_empty() => {
                        (level, "Change language has no language".to_string())
                    }
                    InputAction::ExecuteSt { code } if code.trim().is_empty() => {
                        (Level::Info, "Execute ST code has no code".to_string())
                    }
                    _ => continue,
                };
                out.push(pc.finding(id, lvl, Some(eid), ev.event.clone(), msg));
            }
        }
    }
}

fn action_unknown_target(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        for ev in access::input_actions(e) {
            for a in &ev.actions {
                let (what, name) = match a {
                    InputAction::ChangeVisu { kind, target, .. } if kind == "Assignment" => {
                        ("Change shown visualization", target)
                    }
                    InputAction::OpenDialog { dialog, .. } => ("Open dialog", dialog),
                    _ => continue,
                };
                if name.trim().is_empty() || name.eq_ignore_ascii_case("Current Dialog") {
                    continue;
                }
                if pc.visu_exists(name) == Some(false) {
                    out.push(pc.finding(
                        id,
                        level,
                        Some(eid),
                        ev.event.clone(),
                        format!("{what}: visualization {name:?} does not exist"),
                    ));
                }
            }
        }
    }
}

/// Parameter names of visualization `name` (document page interface, else
/// the project symbols); empty if unknown or parameterless.
pub(crate) fn visu_parameters(pc: &PageCx<'_>, name: &str) -> Vec<String> {
    let n = name.trim();
    if let Some(p) = pc.cx.doc.page_by_name(n) {
        return frames::interface_frame_parameters(p.interface())
            .into_iter()
            .map(|p| p.name)
            .collect();
    }
    pc.cx
        .symbols
        .and_then(|ix| {
            ix.app()
                .visus
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case(n))
        })
        .map(|v| {
            v.interface
                .iter()
                .filter(|m| matches!(m.section, VarKind::Input | VarKind::InOut))
                .map(|m| m.name.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn action_target_has_parameters(
    pc: &PageCx<'_>,
    out: &mut Vec<Finding>,
    id: &'static str,
    level: Level,
) {
    for (eid, e) in elements(pc) {
        for ev in access::input_actions(e) {
            for a in &ev.actions {
                let InputAction::ChangeVisu { kind, target, .. } = a else {
                    continue;
                };
                if kind != "Assignment" || target.trim().is_empty() {
                    continue;
                }
                let params = visu_parameters(pc, target);
                if !params.is_empty() {
                    out.push(pc.finding(
                        id,
                        level,
                        Some(eid),
                        ev.event.clone(),
                        format!(
                            "Change shown visualization: {target:?} has interface parameters ({}); \
                             show it in a Frame instead",
                            params.join(", ")
                        ),
                    ));
                }
            }
        }
    }
}

fn numeric_without_limits(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        for ev in access::input_actions(e) {
            for a in &ev.actions {
                let InputAction::WriteVariable {
                    variable,
                    input_type,
                    min,
                    max,
                    ..
                } = a
                else {
                    continue;
                };
                if !min.trim().is_empty() || !max.trim().is_empty() {
                    continue;
                }
                let numpad = input_type.to_ascii_lowercase().contains("numpad");
                let numeric = numpad || {
                    let var = if props::expression_is_empty(variable) {
                        variable_of(e, ids::TEXT_VARIABLE).unwrap_or("")
                    } else {
                        variable.as_str()
                    };
                    !var.is_empty()
                        && analyze_text(pc, var, &ExprContext::default())
                            .is_some_and(|a| a.class.is_numeric())
                };
                if numeric {
                    out.push(pc.finding(
                        id,
                        level,
                        Some(eid),
                        ev.event.clone(),
                        "numeric input without minimum and maximum",
                    ));
                }
            }
        }
    }
}

// ------------------------------------------------------------------ geometry

fn off_page(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let Some((w, h)) = pc.page.size() else { return };
    if w <= 0 || h <= 0 {
        return;
    }
    for &eid in pc.page.roots() {
        let Some(b) = pc.bounds(eid) else { continue };
        let outside = b.x >= w || b.y >= h || b.x + b.w <= 0 || b.y + b.h <= 0;
        let partly = b.x < 0 || b.y < 0 || b.x + b.w > w || b.y + b.h > h;
        if outside {
            out.push(pc.finding(
                id,
                level,
                Some(eid),
                "",
                format!(
                    "the element ({},{} {}×{}) lies outside the {w}×{h} page",
                    b.x, b.y, b.w, b.h
                ),
            ));
        } else if partly {
            out.push(pc.finding(
                id,
                Level::Info,
                Some(eid),
                "",
                format!(
                    "the element ({},{} {}×{}) extends beyond the {w}×{h} page",
                    b.x, b.y, b.w, b.h
                ),
            ));
        }
    }
}

fn zero_size(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        if e.is_group() {
            continue;
        }
        let f = geometry::frame(e);
        let linear = matches!(
            geometry::shape_kind(e),
            ShapeKind::Line { .. } | ShapeKind::Polyline(_) | ShapeKind::Bezier(_)
        );
        let zero = if linear {
            f.w == 0 && f.h == 0
        } else {
            f.w == 0 || f.h == 0
        };
        if zero {
            out.push(pc.finding(
                id,
                level,
                Some(eid),
                "",
                format!("the element has size {}×{}", f.w, f.h),
            ));
        }
    }
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.w <= outer.x + outer.w
        && inner.y + inner.h <= outer.y + outer.h
}

fn color_alpha(c: &ColorValue) -> u32 {
    c.argb() >> 24
}

/// Opaque rectangles: basic rectangles with a solid, non-transparent fill,
/// no dynamic visibility and no static rotation.
fn is_opaque_rect(e: &Element) -> bool {
    if !e.type_name().eq_ignore_ascii_case("VisuFbElemSimple") {
        return false;
    }
    if !matches!(geometry::shape_kind(e), ShapeKind::Rectangle) || geometry::angle(e) % 360 != 0 {
        return false;
    }
    if access::visibility_expression(e).is_some() {
        return false;
    }
    if e.member_str(ids::FILL_FLAGS)
        .is_some_and(|s| s.eq_ignore_ascii_case("BS_HOLLOW"))
    {
        return false;
    }
    if e.member(ids::USE_GRADIENT).is_some_and(|g| {
        g.as_bool() == Some(true)
            || g.as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("TRUE"))
    }) {
        return false;
    }
    e.member(ids::FILL_COLOR)
        .and_then(visusys_model::value::decode_color)
        .is_some_and(|c| color_alpha(&c) == 0xFF)
}

fn leaves<'a>(pc: &'a PageCx<'_>) -> Vec<(ElemId, &'a Element, Rect)> {
    elements(pc)
        .filter(|(_, e)| !e.is_group() && !e.editor.hidden)
        .filter_map(|(id, e)| pc.bounds(id).map(|b| (id, e, b)))
        .collect()
}

fn covered(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let leaves = leaves(pc);
    let opaque: Vec<(usize, ElemId, Rect)> = leaves
        .iter()
        .enumerate()
        .filter(|(_, (_, e, b))| b.w > 0 && b.h > 0 && is_opaque_rect(e))
        .map(|(i, (id, _, b))| (i, *id, *b))
        .collect();
    if opaque.is_empty() {
        return;
    }
    for (i, (eid, _, b)) in leaves.iter().enumerate() {
        if let Some((_, cid, _)) = opaque.iter().find(|(j, _, ob)| *j > i && contains(ob, b)) {
            let name = pc
                .page
                .element(*cid)
                .map(access::display_name)
                .unwrap_or_default();
            out.push(pc.finding(
                id,
                level,
                Some(*eid),
                "",
                format!("completely covered by {name}, which is drawn later"),
            ));
        }
    }
}

fn clickable(e: &Element) -> bool {
    access::input_actions(e)
        .iter()
        .any(|ev| !ev.actions.is_empty())
        || tap_or_toggle(e)
}

fn input_covered(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let leaves = leaves(pc);
    for (i, (eid, e, b)) in leaves.iter().enumerate() {
        if !clickable(e) {
            continue;
        }
        let covering: Vec<(ElemId, &Element)> = leaves[i + 1..]
            .iter()
            .filter(|(_, o, ob)| {
                !matches!(
                    geometry::shape_kind(o),
                    ShapeKind::Line { .. } | ShapeKind::Polyline(_) | ShapeKind::Bezier(_)
                ) && ob.w > 0
                    && ob.h > 0
                    && ob.x < b.x + b.w
                    && b.x < ob.x + ob.w
                    && ob.y < b.y + b.h
                    && b.y < ob.y + ob.h
            })
            .map(|(oid, o, _)| (*oid, *o))
            .collect();
        if covering.is_empty() {
            continue;
        }
        let Some((pct, by)) = coverage(pc, *eid, e, *b, &covering) else {
            continue;
        };
        if pct >= INPUT_COVERED_MIN_PERCENT {
            let names: Vec<String> = by
                .iter()
                .take(3)
                .filter_map(|o| pc.page.element(*o))
                .map(|o| format!("{} ({})", access::display_name(o), o.element_name()))
                .collect();
            let more = if by.len() > 3 {
                format!(" and {} more", by.len() - 3)
            } else {
                String::new()
            };
            out.push(pc.finding(
                id,
                level,
                Some(*eid),
                "",
                format!(
                    "{pct}% of the input area is covered by {}{more}; in the WebVisu clicks there do not reach this element",
                    names.join(", ")
                ),
            ));
        }
    }
}

/// Minimum covered share of an input area that `input-covered` reports.
const INPUT_COVERED_MIN_PERCENT: u32 = 25;
/// Samples per axis of the input area.
const COVER_SAMPLES: i32 = 8;

/// Samples the hit area of `e` (an 8×8 grid inside its bounds, kept where
/// `e` itself is hit) and returns the percentage of samples that hit one
/// of the later elements `over` (shape- and rotation-aware hit tests),
/// with the elements that cover anything (in z-order).
fn coverage(
    pc: &PageCx<'_>,
    eid: ElemId,
    e: &Element,
    b: Rect,
    over: &[(ElemId, &Element)],
) -> Option<(u32, Vec<ElemId>)> {
    let off = pc.page.offset_of(eid);
    let offs: Vec<visusys_model::PointF> =
        over.iter().map(|(o, _)| pc.page.offset_of(*o)).collect();
    let mut inside = 0u32;
    let mut covered = 0u32;
    let mut by: Vec<ElemId> = Vec::new();
    for iy in 0..COVER_SAMPLES {
        for ix in 0..COVER_SAMPLES {
            let p = visusys_model::PointF::new(
                f64::from(b.x) + (f64::from(ix) + 0.5) * f64::from(b.w) / f64::from(COVER_SAMPLES),
                f64::from(b.y) + (f64::from(iy) + 0.5) * f64::from(b.h) / f64::from(COVER_SAMPLES),
            );
            if !geometry::hit_test(e, off, p, 0.0) {
                continue;
            }
            inside += 1;
            let mut hit = false;
            for (k, (oid, o)) in over.iter().enumerate() {
                if geometry::hit_test(o, offs[k], p, 0.0) {
                    hit = true;
                    if !by.contains(oid) {
                        by.push(*oid);
                    }
                }
            }
            covered += u32::from(hit);
        }
    }
    if inside == 0 || covered == 0 {
        return None;
    }
    Some(((covered * 100 + inside / 2) / inside, by))
}

fn duplicate_names(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let mut seen: HashMap<String, ElemId> = HashMap::new();
    let used: HashSet<String> = pc
        .page
        .identifiers()
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for (eid, e) in elements(pc) {
        let n = e.identifier();
        if n.is_empty() {
            continue;
        }
        let key = n.to_ascii_lowercase();
        if let Some(first) = seen.get(&key) {
            let first_z = pc.z(*first);
            let mut f = pc.finding(
                id,
                level,
                Some(eid),
                "",
                format!("the name {n:?} is already used by the element at z-index {first_z}"),
            );
            let mut k = 2;
            let mut cand = format!("{n}_{k}");
            while used.contains(&cand.to_ascii_lowercase()) {
                k += 1;
                cand = format!("{n}_{k}");
            }
            f.fix = replace_fix(pc, eid, format!("Rename to {cand}"), |e| {
                e.set_identifier(&cand)
            });
            out.push(f);
        } else {
            seen.insert(key, eid);
        }
    }
}

fn font_key(f: &visusys_model::FontValue) -> String {
    match &f.style_name {
        Some(s) => format!("style {s}"),
        None => format!("{} {} px style {}", f.family, f.size, f.style),
    }
}

fn inconsistent_fonts(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let repo = pc.cx.doc.repo();
    for (gid, g) in elements(pc) {
        if !g.is_group() {
            continue;
        }
        let mut fonts: BTreeMap<String, usize> = BTreeMap::new();
        for &c in pc.page.children(gid) {
            let Some(e) = pc.page.element(c) else {
                continue;
            };
            if e.member_str(ids::TEXT).is_none_or(|t| t.trim().is_empty()) {
                continue;
            }
            if let PropValue::Font(f) = props::get(repo, e, ids::FONT) {
                *fonts.entry(font_key(&f)).or_default() += 1;
            }
        }
        if fonts.len() > 1 {
            let list: Vec<String> = fonts.iter().map(|(k, n)| format!("{k} ×{n}")).collect();
            out.push(pc.finding(
                id,
                level,
                Some(gid),
                "",
                format!(
                    "the texts of this group use {} fonts: {}",
                    fonts.len(),
                    list.join(", ")
                ),
            ));
        }
    }
}

// ------------------------------------------------------------------ style

fn color_members(pc: &PageCx<'_>, e: &Element) -> Vec<(u32, ColorValue)> {
    color_members_of(pc.cx.doc.repo(), &pc.cache.kinds, e)
}

fn color_members_of(
    repo: &visusys_model::visusys_schema::Repository,
    kinds: &bindings::KindCache,
    e: &Element,
) -> Vec<(u32, ColorValue)> {
    e.members()
        .iter()
        .filter_map(|m| {
            let id = m.field("Id").and_then(Node::as_i64)? as u32;
            if !kinds.is_color(repo, e.type_name(), id) {
                return None;
            }
            visusys_model::value::decode_color(m.field("Value")?).map(|c| (id, c))
        })
        .collect()
}

fn literal_color(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    // named colours per member id used anywhere in the document
    let named = pc
        .cache
        .named_colors
        .get_or_init(|| shared_named_colors(pc));
    if named.is_empty() {
        return;
    }
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        for (mid, c) in color_members(pc, e) {
            let ColorValue::Argb(v) = c else { continue };
            let Some(name) = named.get(&(e.type_name().to_ascii_lowercase(), mid, v)) else {
                continue;
            };
            let label = bindings::member_label(repo, e.type_name(), mid);
            let mut f = pc.finding(
                id,
                level,
                Some(eid),
                label,
                format!("literal colour 0x{v:08X} equals style colour {name:?}, which other {} elements use for this property", e.element_name()),
            );
            let name = name.clone();
            f.fix = replace_fix(pc, eid, format!("Use style colour {name:?}"), |e| {
                props::set(
                    repo,
                    e,
                    mid,
                    PropValue::Color(ColorValue::Named { name, cached: v }),
                )
                .unwrap_or(false)
            });
            out.push(f);
        }
    }
}

/// `(element type, member id, argb) → style colour name` over the whole
/// document (the most used name wins, ties by name).
fn shared_named_colors(this: &PageCx<'_>) -> HashMap<(String, u32, u32), String> {
    {
        let self_ = this;
        let mut counts: HashMap<(String, u32, u32), BTreeMap<String, usize>> = HashMap::new();
        let repo = self_.cx.doc.repo();
        for p in self_.cx.doc.pages() {
            for id in p.all_ids() {
                let Some(e) = p.element(id) else { continue };
                for (mid, c) in color_members_of(repo, &self_.cache.kinds, e) {
                    if let ColorValue::Named { name, cached } = c {
                        let v = self_.style.and_then(|s| s.color(&name)).unwrap_or(cached);
                        *counts
                            .entry((e.type_name().to_ascii_lowercase(), mid, v))
                            .or_default()
                            .entry(name)
                            .or_default() += 1;
                    }
                }
            }
        }
        counts
            .into_iter()
            .filter_map(|(k, names)| {
                names
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                    .map(|(n, _)| (k, n))
            })
            .collect()
    }
}

fn font_color_ignored(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        let Some(list) = e.member(ids::FONT) else {
            continue;
        };
        let Some(obj) = list.children().first() else {
            continue;
        };
        if obj.type_name() != Some(visusys_model::ids::class::FONT_DESCRIPTION) {
            continue;
        }
        let Some(named) = obj.field("NamedColor").filter(|n| !n.is_null()) else {
            continue;
        };
        let Some(explicit) = obj.field("ExplicitColor").and_then(Node::as_i64) else {
            continue;
        };
        let explicit = (explicit & 0xFFFF_FFFF) as u32;
        let cached = named
            .field("Color")
            .and_then(Node::as_i64)
            .map(|v| (v & 0xFFFF_FFFF) as u32);
        let name = named
            .field("CanonicalName")
            .and_then(Node::as_str)
            .unwrap_or("")
            .to_string();
        if cached == Some(explicit) {
            continue;
        }
        let mut f = pc.finding(
            id,
            level,
            Some(eid),
            "Text properties › Font",
            format!(
                "the font names the style colour {name:?}, so its explicit colour 0x{explicit:08X} is not used"
            ),
        );
        f.fix = replace_fix(
            pc,
            eid,
            format!("Use the explicit colour 0x{explicit:08X}"),
            |e| match props::get(repo, e, ids::FONT) {
                PropValue::Font(mut fv) => {
                    fv.color = ColorValue::Argb(explicit);
                    props::set(repo, e, ids::FONT, PropValue::Font(fv)).unwrap_or(false)
                }
                _ => false,
            },
        );
        out.push(f);
    }
}

fn line_rectangle_members(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        if !e.type_name().eq_ignore_ascii_case("VisuFbElemLine") {
            continue;
        }
        let default_int = |m: u32, d: i64| {
            props::default_node(repo, e, m)
                .and_then(|n| n.as_i64())
                .unwrap_or(d)
        };
        if let Some(w) = e.member_i64(ids::LINE_WIDTH) {
            let eff = access::line_width(e);
            if w != eff && w != default_int(ids::LINE_WIDTH, 1) {
                let own = e.has_member(ids::LINE_ELEMENT_WIDTH);
                let mut f = pc.finding(
                    id,
                    level,
                    Some(eid),
                    "m_StaticElementLook.iLineWidth",
                    format!("line width {w} is ignored for lines; the effective width is {eff}"),
                );
                f.fix = if own {
                    replace_fix(pc, eid, format!("Set the ignored width to {eff}"), |e| {
                        props::set(repo, e, ids::LINE_WIDTH, PropValue::int(eff)).unwrap_or(false)
                    })
                } else {
                    replace_fix(pc, eid, format!("Use line width {w}"), |e| {
                        props::set(repo, e, ids::LINE_ELEMENT_WIDTH, PropValue::int(w))
                            .unwrap_or(false)
                    })
                };
                out.push(f);
            }
        }
        if let Some(s) = e.member_str(ids::LINE_STYLE) {
            let eff = access::line_style(e);
            let def = props::default_node(repo, e, ids::LINE_STYLE)
                .and_then(|n| n.as_str().map(str::to_string))
                .unwrap_or_else(|| "PS_SOLID".to_string());
            if s != eff && s != def {
                let s = s.to_string();
                let own = e.has_member(ids::LINE_ELEMENT_STYLE);
                let mut f = pc.finding(
                    id,
                    level,
                    Some(eid),
                    "m_StaticElementLook.dwFrameFlags",
                    format!("line style {s} is ignored for lines; the effective style is {eff}"),
                );
                f.fix = if own {
                    replace_fix(pc, eid, format!("Set the ignored style to {eff}"), |e| {
                        props::set(repo, e, ids::LINE_STYLE, PropValue::Enum(eff.clone()))
                            .unwrap_or(false)
                    })
                } else {
                    replace_fix(pc, eid, format!("Use line style {s}"), |e| {
                        props::set(repo, e, ids::LINE_ELEMENT_STYLE, PropValue::Enum(s.clone()))
                            .unwrap_or(false)
                    })
                };
                out.push(f);
            }
        }
        if let (Some(fc), Some(lc)) = (
            access::color(repo, e, ids::FRAME_COLOR),
            access::color(repo, e, ids::COLOR),
        ) {
            let lookup = |n: &str| pc.style.and_then(|s| s.color(n));
            if fc.resolve(&lookup) != lc.resolve(&lookup) && color_changed(pc, e, ids::FRAME_COLOR)
            {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    "m_StaticColors.NormalColors.dwFrameColor",
                    format!(
                        "frame colour 0x{:08X} is ignored for lines; the line is drawn in 0x{:08X} (m_StaticColors.dwNormalColor)",
                        fc.resolve(&lookup),
                        lc.resolve(&lookup)
                    ),
                ));
            }
        }
    }
}

// ------------------------------------------------------------------ frames

fn interface_vars(text: &str) -> Vec<String> {
    let p = visusys_symbols::parse_declaration(text);
    let mut v = Vec::new();
    for u in &p.units {
        for s in &u.sections {
            if !matches!(s.kind, VarKind::Input | VarKind::InOut) {
                continue;
            }
            for d in &s.vars {
                v.push(d.name.text.clone());
            }
        }
    }
    v
}

fn target_interface(pc: &PageCx<'_>, name: &str) -> Option<Vec<String>> {
    if let Some(p) = pc.cx.doc.page_by_name(name) {
        let mut v = interface_vars(p.interface());
        if v.is_empty() {
            // tolerant fallback of the model
            v = frames::interface_frame_parameters(p.interface())
                .into_iter()
                .map(|x| x.name)
                .collect();
        }
        return Some(v);
    }
    let ix = pc.cx.symbols?;
    ix.app().visu(name).map(|v| {
        v.interface
            .iter()
            .filter(|m| matches!(m.section, VarKind::Input | VarKind::InOut))
            .map(|m| m.name.clone())
            .collect()
    })
}

fn frame_missing(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        for r in access::frame_references(e) {
            let n = r.visualization.trim();
            if n.is_empty() {
                continue;
            }
            if pc.visu_exists(n) == Some(false) {
                out.push(pc.finding(
                    id,
                    level,
                    Some(eid),
                    format!("References › {}", r.index),
                    format!("referenced visualization {n:?} does not exist"),
                ));
            }
        }
    }
}

fn frame_parameters(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    for (eid, e) in elements(pc) {
        for r in access::frame_references(e) {
            let n = r.visualization.trim();
            if n.is_empty() || n.contains('.') {
                continue;
            }
            let Some(itf) = target_interface(pc, n) else {
                continue;
            };
            let itf_l: HashSet<String> = itf.iter().map(|s| s.to_ascii_lowercase()).collect();
            let params: Vec<&String> = r
                .parameters
                .iter()
                .filter(|p| p.scope.is_some() || !p.name.starts_with('['))
                .map(|p| &p.name)
                .filter(|n| !n.starts_with('['))
                .collect();
            if params.is_empty() {
                // no parameter nodes stored (older formats, unconfigured)
                continue;
            }
            let have: HashSet<String> = params.iter().map(|p| p.to_ascii_lowercase()).collect();
            let mut missing: Vec<&String> = itf
                .iter()
                .filter(|v| !have.contains(&v.to_ascii_lowercase()))
                .collect();
            missing.sort();
            let mut extra: Vec<&String> = params
                .iter()
                .copied()
                .filter(|v| !itf_l.contains(&v.to_ascii_lowercase()))
                .collect();
            extra.sort();
            if missing.is_empty() && extra.is_empty() {
                continue;
            }
            let mut parts = Vec::new();
            if !missing.is_empty() {
                parts.push(format!(
                    "missing {}",
                    missing
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !extra.is_empty() {
                parts.push(format!(
                    "not in the interface {}",
                    extra
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            let mut f = pc.finding(
                id,
                level,
                Some(eid),
                format!("References › {n}"),
                format!(
                    "parameters do not match the interface of {n:?}: {}",
                    parts.join("; ")
                ),
            );
            f.fix = frame_sync_fix(pc, eid, e);
            out.push(f);
        }
    }
}

/// The "update frame parameters" fix: the references of `e` re-derived
/// from the interfaces of the document's pages (assigned values kept by
/// name), like `Document::sync_frame_references`.
fn frame_sync_fix(pc: &PageCx<'_>, eid: ElemId, e: &Element) -> Option<Fix> {
    let doc = pc.cx.doc;
    let cur = frames::frame_references(e);
    let new = frames::refresh_parameters(&cur, &|name| {
        doc.page_by_name(name)
            .map(|p| frames::interface_frame_parameters(p.interface()))
    });
    if new == cur {
        return None;
    }
    let label = "Update frame parameters".to_string();
    let mut plan = Plan::new(label.clone());
    plan.push(Op::SetFrameReferences {
        page: pc.page.id(),
        id: eid,
        refs: new,
    });
    Some(Fix { label, plan })
}

fn frame_too_many(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let switch_var = property_id("m_pSwitchFrameVariable..pVarNumber");
    // frames targeted by "switch frame visualization" actions on this page
    let mut targeted: HashSet<visusys_model::visusys_archive::Guid> = HashSet::new();
    for (_, e) in elements(pc) {
        for ev in access::input_actions(e) {
            for a in &ev.actions {
                if let InputAction::FrameSelection {
                    frame, step_frame, ..
                } = a
                {
                    targeted.insert(*frame);
                    targeted.insert(*step_frame);
                }
            }
        }
    }
    for (eid, e) in elements(pc) {
        let refs = access::frame_references(e);
        if refs.len() <= 21 {
            continue;
        }
        let switched =
            variable_of(e, switch_var).is_some() || e.guid().is_some_and(|g| targeted.contains(&g));
        if switched {
            out.push(pc.finding(
                id,
                level,
                Some(eid),
                "References",
                format!(
                    "{} references; switching to any visualization supports at most 21",
                    refs.len()
                ),
            ));
        }
    }
}

// ------------------------------------------------------------------ text

fn text_overflow(pc: &PageCx<'_>, out: &mut Vec<Finding>, id: &'static str, level: Level) {
    let Some(m) = pc.cx.measurer else { return };
    let repo = pc.cx.doc.repo();
    for (eid, e) in elements(pc) {
        let Some(t) = e.member_str(ids::TEXT) else {
            continue;
        };
        if t.trim().is_empty() || t.contains('%') {
            continue;
        }
        let tp = access::text_properties(repo, e);
        let Some(font) = tp.font else { continue };
        let mode = tp.format.as_deref().unwrap_or("NONE");
        if mode.eq_ignore_ascii_case("ELLIPSIS") {
            continue;
        }
        let f = geometry::frame(e);
        let avail_w = f64::from(f.w - 6).max(0.0);
        let avail_h = f64::from(f.h).max(0.0);
        let mut width: f64 = 0.0;
        let mut height: f64 = 0.0;
        let mut lines = 0.0;
        for line in t.lines() {
            let (w, h) = m.measure(line, &font);
            width = width.max(w);
            height = height.max(h);
            lines += if mode.eq_ignore_ascii_case("LINEBREAK") && avail_w > 0.0 {
                (w / avail_w).ceil().max(1.0)
            } else {
                1.0
            };
        }
        let total_h = lines * height;
        let wraps = mode.eq_ignore_ascii_case("LINEBREAK");
        let overflow_w = !wraps && width > avail_w + 0.5;
        let overflow_h = total_h > avail_h + 0.5;
        if overflow_w || overflow_h {
            out.push(pc.finding(
                id,
                level,
                Some(eid),
                "Texts › Text",
                format!(
                    "the text needs {:.0}×{:.0} px but the element offers {:.0}×{:.0} px",
                    if wraps { avail_w.min(width) } else { width },
                    total_h,
                    avail_w,
                    avail_h
                ),
            ));
        }
    }
}
