//! Path resolution: `Instance.member.sub[3].x`, `GVL.x`, bare globals, `E_Mode.Run`,
//! `p^`, `w.3`, `Lib.Type`, optional leading application name.
//!
//! Root lookup order (research §6.7): visu interface variables of the visu being edited →
//! PROGRAM instances → GVL names → unqualified globals (GVL not `qualified_only`, name
//! unique) → library namespaces → types (enum literals) → unqualified enum values;
//! a leading application name is stripped when nothing else matches.

use crate::ast::{Attribute, VarKind, expr_text, find_attr};
use crate::diag::{DiagCode, Diagnostic, Span};
use crate::expr::{Expr, ExprKind, Literal, Name, Path, PathStep, parse_expression};
use crate::model::{AppModel, DefKind, Member, PropertyInfo, RootRef};
use crate::types::{Elementary, Ty, TypeClass, TypeId};

/// Context of a resolution.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveContext<'a> {
    /// Name of the visualization whose interface variables are in scope.
    pub visu: Option<&'a str>,
}

/// Why a symbol cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOnlyReason {
    /// Declared in a `CONSTANT` section.
    Constant,
    /// `VAR_INPUT` of the visu interface.
    VisuInput,
    /// Property without SET accessor.
    GetOnlyProperty,
    /// Enumeration literal.
    EnumLiteral,
}

/// Write access of a resolved symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Readable and writable.
    ReadWrite,
    /// Read-only.
    ReadOnly(ReadOnlyReason),
}

impl Access {
    /// True if writable.
    pub fn is_writable(self) -> bool {
        self == Access::ReadWrite
    }
}

/// What kind of root a path starts at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootKind {
    /// Visu interface variable.
    VisuInterface,
    /// PROGRAM instance.
    Program,
    /// Variable of a GVL (`GVL.x` or unqualified).
    Global,
    /// IO-created variable.
    Io,
    /// Enum literal.
    EnumLiteral,
    /// Library symbol.
    Library,
    /// Type name.
    Type,
}

/// What a path denotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A value (variable, member, literal).
    Value,
    /// A PROGRAM instance (also a value of the program type).
    Program(TypeId),
    /// A GVL name.
    Gvl(usize),
    /// A type name.
    Type(TypeId),
    /// A library namespace.
    Library(usize),
}

/// Result of a successful resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// What the path denotes.
    pub target: Target,
    /// Type of the value.
    pub ty: Ty,
    /// Display name of the type.
    pub type_name: String,
    /// Type class.
    pub class: TypeClass,
    /// False if the path went through an opaque (library/unknown) type.
    pub verified: bool,
    /// Write access.
    pub access: Access,
    /// Root kind.
    pub root: RootKind,
    /// Documentation of the last member.
    pub doc: Option<String>,
    /// Path with declared spelling, e.g. `PLC_PRG.fbPump.xRun`.
    pub canonical: String,
    /// Some segment is hidden (`{attribute 'hide'}`).
    pub hidden: bool,
    /// Property information if the last member is a property.
    pub property: Option<PropertyInfo>,
    /// Attributes of the last member (e.g. `{attribute 'displaymode' := 'hex'}`).
    pub attributes: Vec<Attribute>,
    /// Non-fatal findings (unverified, hidden, property not monitored, …).
    pub warnings: Vec<Diagnostic>,
}

struct State {
    target: Target,
    ty: Ty,
    verified: bool,
    access: Access,
    root: RootKind,
    doc: Option<String>,
    canonical: String,
    hidden: bool,
    property: Option<PropertyInfo>,
    attributes: Vec<Attribute>,
    warnings: Vec<Diagnostic>,
}

impl State {
    /// `_span` documents which source range the root covers (kept for call-site clarity).
    fn value(ty: Ty, root: RootKind, canonical: String, _span: Span) -> Self {
        State {
            target: Target::Value,
            ty,
            verified: true,
            access: Access::ReadWrite,
            root,
            doc: None,
            canonical,
            hidden: false,
            property: None,
            attributes: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn with_member(mut self, m: &Member, span: Span) -> Self {
        self.ty = m.ty.clone();
        self.doc = m.doc.clone();
        self.property = m.property.clone();
        self.attributes = m.attributes.clone();
        if m.constant {
            self.access = Access::ReadOnly(ReadOnlyReason::Constant);
        }
        if let Some(p) = &m.property {
            if !p.set && self.access == Access::ReadWrite {
                self.access = Access::ReadOnly(ReadOnlyReason::GetOnlyProperty);
            }
            if p.monitoring.is_none() {
                self.warnings.push(Diagnostic::warning(
                    DiagCode::PropertyNotMonitored,
                    span,
                    format!(
                        "property '{}' has no {{attribute 'monitoring'}}; the visualization cannot read it",
                        m.name
                    ),
                ));
            }
        }
        if m.hidden {
            self.hidden = true;
            self.warnings.push(Diagnostic::info(
                DiagCode::HiddenSymbol,
                span,
                format!("'{}' is hidden by an attribute", m.name),
            ));
        }
        self.target = Target::Value;
        self
    }
}

/// Parses `text` as an expression and resolves it as a path.
pub fn resolve_str(
    app: &AppModel,
    text: &str,
    ctx: &ResolveContext,
) -> Result<Resolved, Diagnostic> {
    let p = parse_expression(text);
    if let Some(d) = p.diagnostics.first() {
        return Err(d.clone());
    }
    match p.expr.as_path() {
        Some(path) => resolve(app, &path, ctx),
        None => Err(Diagnostic::error(
            DiagCode::NotAnLvalue,
            p.expr.span,
            "not a variable path",
        )),
    }
}

/// Resolves a flattened path.
pub fn resolve(app: &AppModel, path: &Path, ctx: &ResolveContext) -> Result<Resolved, Diagnostic> {
    let (mut st, consumed) = match resolve_root(app, &path.root, &path.steps, ctx) {
        Ok(x) => x,
        Err(e) => {
            // optional leading application name
            if app.name.eq_ignore_ascii_case(&path.root.text)
                && let Some(PathStep::Member(first)) = path.steps.first()
            {
                let rest = Path {
                    root: first.clone(),
                    steps: path.steps[1..].to_vec(),
                    span: path.span,
                };
                return resolve(app, &rest, ctx);
            }
            return Err(e);
        }
    };
    for step in &path.steps[consumed..] {
        st = apply_step(app, st, step)?;
    }
    let class = match st.target {
        Target::Gvl(_) | Target::Library(_) => TypeClass::Unknown,
        _ => app.class_of(&st.ty),
    };
    Ok(Resolved {
        target: st.target,
        type_name: match st.target {
            Target::Gvl(_) => "GVL".into(),
            Target::Library(_) => "namespace".into(),
            _ => app.type_name(&st.ty),
        },
        ty: st.ty,
        class,
        verified: st.verified,
        access: st.access,
        root: st.root,
        doc: st.doc,
        canonical: st.canonical,
        hidden: st.hidden,
        property: st.property,
        attributes: st.attributes,
        warnings: st.warnings,
    })
}

fn unknown(name: &Name) -> Diagnostic {
    Diagnostic::error(
        DiagCode::UnknownSymbol,
        name.span,
        format!("unknown symbol '{}'", name.text),
    )
}

fn resolve_root(
    app: &AppModel,
    root: &Name,
    steps: &[PathStep],
    ctx: &ResolveContext,
) -> Result<(State, usize), Diagnostic> {
    let next_member = match steps.first() {
        Some(PathStep::Member(n)) => Some(n),
        _ => None,
    };
    // 1. visu interface
    if let Some(v) = ctx.visu.and_then(|v| app.visu(v))
        && let Some(m) = v
            .interface
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(&root.text))
    {
        let mut st = State::value(
            m.ty.clone(),
            RootKind::VisuInterface,
            m.name.clone(),
            root.span,
        )
        .with_member(m, root.span);
        if m.section == VarKind::Input {
            st.access = Access::ReadOnly(ReadOnlyReason::VisuInput);
        }
        return Ok((st, 0));
    }
    let cands = app.roots(&root.text);
    if cands.is_empty() {
        return Err(unknown(root));
    }
    // 2. programs
    if let Some(RootRef::Program(id)) = cands.iter().find(|c| matches!(c, RootRef::Program(_))) {
        let d = app.registry.get(*id);
        let mut st = State::value(Ty::Def(*id), RootKind::Program, d.name.clone(), root.span);
        st.target = Target::Program(*id);
        st.doc = d.doc.clone();
        return Ok((st, 0));
    }
    // 3. GVL names
    if let Some(RootRef::Gvl(gi)) = cands.iter().find(|c| matches!(c, RootRef::Gvl(_))) {
        let g = &app.gvls[*gi];
        let Some(n) = next_member else {
            if steps.is_empty() {
                let mut st = State::value(
                    Ty::Opaque {
                        name: g.name.clone(),
                        library: None,
                    },
                    RootKind::Global,
                    g.name.clone(),
                    root.span,
                );
                st.target = Target::Gvl(*gi);
                return Ok((st, 0));
            }
            return Err(Diagnostic::error(
                DiagCode::NotAValue,
                root.span,
                format!(
                    "'{}' is a global variable list; select a variable with '.'",
                    g.name
                ),
            ));
        };
        let Some(m) = g.vars.iter().find(|m| m.name.eq_ignore_ascii_case(&n.text)) else {
            return Err(Diagnostic::error(
                DiagCode::UnknownMember,
                n.span,
                format!("'{}' has no variable '{}'", g.name, n.text),
            ));
        };
        let kind = if g.synthetic {
            RootKind::Io
        } else {
            RootKind::Global
        };
        let st = State::value(
            m.ty.clone(),
            kind,
            format!("{}.{}", g.name, m.name),
            root.span.to(n.span),
        )
        .with_member(m, n.span);
        return Ok((st, 1));
    }
    // 4. unqualified globals
    let globals: Vec<(usize, usize)> = cands
        .iter()
        .filter_map(|c| match c {
            RootRef::GlobalVar(g, v) => Some((*g, *v)),
            _ => None,
        })
        .collect();
    if globals.len() > 1 {
        let lists: Vec<&str> = globals
            .iter()
            .map(|(g, _)| app.gvls[*g].name.as_str())
            .collect();
        return Err(Diagnostic::error(
            DiagCode::UnknownSymbol,
            root.span,
            format!(
                "'{}' is ambiguous (declared in {}); qualify it with the GVL name",
                root.text,
                lists.join(", ")
            ),
        ));
    }
    if let Some((gi, vi)) = globals.first() {
        let g = &app.gvls[*gi];
        let m = &g.vars[*vi];
        let kind = if g.synthetic {
            RootKind::Io
        } else {
            RootKind::Global
        };
        let st =
            State::value(m.ty.clone(), kind, m.name.clone(), root.span).with_member(m, root.span);
        return Ok((st, 0));
    }
    // 5. library namespaces
    if let Some(RootRef::Library(li)) = cands.iter().find(|c| matches!(c, RootRef::Library(_))) {
        return resolve_library(app, *li, root, steps);
    }
    // 6. types / enum literals
    if let Some(RootRef::Type(id)) = cands.iter().find(|c| matches!(c, RootRef::Type(_))) {
        return type_root(app, *id, root, steps, 0);
    }
    // 7. unqualified enum values
    let evs: Vec<(TypeId, usize)> = cands
        .iter()
        .filter_map(|c| match c {
            RootRef::EnumValue(t, v) => Some((*t, *v)),
            _ => None,
        })
        .collect();
    if evs.len() == 1 {
        let (t, v) = evs[0];
        let d = app.registry.get(t);
        let mut st = State::value(
            Ty::Def(t),
            RootKind::EnumLiteral,
            d.enum_values[v].name.clone(),
            root.span,
        );
        st.access = Access::ReadOnly(ReadOnlyReason::EnumLiteral);
        st.doc = d.enum_values[v].doc.clone();
        return Ok((st, 0));
    }
    if evs.len() > 1 {
        return Err(Diagnostic::error(
            DiagCode::UnknownSymbol,
            root.span,
            format!(
                "enum value '{}' is ambiguous; qualify it with the enum type",
                root.text
            ),
        ));
    }
    Err(unknown(root))
}

/// `Type` or `Type.Value` (enum literal) starting at `steps[skip]`.
fn type_root(
    app: &AppModel,
    id: TypeId,
    root: &Name,
    steps: &[PathStep],
    skip: usize,
) -> Result<(State, usize), Diagnostic> {
    let d = app.registry.get(id);
    match steps.get(skip) {
        None => {
            let mut st = State::value(Ty::Def(id), RootKind::Type, d.qualified_name(), root.span);
            st.target = Target::Type(id);
            st.doc = d.doc.clone();
            Ok((st, skip))
        }
        Some(PathStep::Member(n)) if d.kind == DefKind::Enum => {
            match d
                .enum_values
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case(&n.text))
            {
                Some(v) => {
                    let mut st = State::value(
                        Ty::Def(id),
                        RootKind::EnumLiteral,
                        format!("{}.{}", d.qualified_name(), v.name),
                        root.span.to(n.span),
                    );
                    st.access = Access::ReadOnly(ReadOnlyReason::EnumLiteral);
                    st.doc = v.doc.clone();
                    Ok((st, skip + 1))
                }
                None => Err(Diagnostic::error(
                    DiagCode::UnknownMember,
                    n.span,
                    format!("enumeration '{}' has no value '{}'", d.name, n.text),
                )),
            }
        }
        Some(s) => Err(Diagnostic::error(
            DiagCode::NotAValue,
            root.span.to(s.span()),
            format!("'{}' is a type, not a variable", d.name),
        )),
    }
}

fn resolve_library(
    app: &AppModel,
    li: usize,
    root: &Name,
    steps: &[PathStep],
) -> Result<(State, usize), Diagnostic> {
    let lib = &app.libraries[li];
    let Some(PathStep::Member(n)) = steps.first() else {
        let mut st = State::value(
            Ty::Opaque {
                name: lib.namespace.clone(),
                library: Some(lib.namespace.clone()),
            },
            RootKind::Library,
            lib.namespace.clone(),
            root.span,
        );
        st.target = Target::Library(li);
        return Ok((st, 0));
    };
    if let Some(id) = app.registry.by_qualified(&lib.namespace, &n.text) {
        return type_root(app, id, n, steps, 1).map(|(mut st, c)| {
            st.root = if st.root == RootKind::Type {
                RootKind::Type
            } else {
                st.root
            };
            (st, c)
        });
    }
    // catalogue global variable / constant
    if let Some(m) = lib
        .globals
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(&n.text))
    {
        let st = State::value(
            m.ty.clone(),
            RootKind::Library,
            format!("{}.{}", lib.namespace, m.name),
            root.span.to(n.span),
        )
        .with_member(m, n.span);
        return Ok((st, 1));
    }
    // unknown library symbol: opaque
    let mut st = State::value(
        Ty::Opaque {
            name: format!("{}.{}", lib.namespace, n.text),
            library: Some(lib.namespace.clone()),
        },
        RootKind::Library,
        format!("{}.{}", lib.namespace, n.text),
        root.span.to(n.span),
    );
    st.verified = false;
    st.warnings.push(Diagnostic::warning(
        DiagCode::Unverified,
        root.span.to(n.span),
        format!(
            "'{}.{}' belongs to library '{}' whose content is not catalogued; it cannot be verified",
            lib.namespace, n.text, lib.title
        ),
    ));
    Ok((st, 1))
}

fn deref_refs<'a>(app: &'a AppModel, ty: &'a Ty) -> &'a Ty {
    let mut cur = app.unalias(ty);
    for _ in 0..8 {
        match cur {
            Ty::Reference(t) => cur = app.unalias(t),
            _ => break,
        }
    }
    cur
}

fn opaque_step(mut st: State, what: String, span: Span, ty: Ty) -> State {
    if st.verified {
        st.warnings.push(Diagnostic::warning(
            DiagCode::Unverified,
            span,
            format!("cannot verify '{what}': the type is opaque (library or unknown type)"),
        ));
    }
    st.verified = false;
    st.ty = ty;
    st.target = Target::Value;
    st.doc = None;
    st.property = None;
    st.attributes.clear();
    st
}

fn apply_step(app: &AppModel, mut st: State, step: &PathStep) -> Result<State, Diagnostic> {
    match step {
        PathStep::Member(n) => {
            if n.text.is_empty() {
                return Err(Diagnostic::error(
                    DiagCode::ExpressionSyntax,
                    n.span,
                    "member name expected",
                ));
            }
            let cur = deref_refs(app, &st.ty).clone();
            st.canonical.push('.');
            match &cur {
                Ty::Opaque { name, library } => {
                    st.canonical.push_str(&n.text);
                    let what = st.canonical.clone();
                    let t = Ty::Opaque {
                        name: format!("{name}.{}", n.text),
                        library: library.clone(),
                    };
                    Ok(opaque_step(st, what, n.span, t))
                }
                Ty::Def(id) => {
                    let d = app.registry.get(*id);
                    match d.kind {
                        DefKind::Struct
                        | DefKind::Union
                        | DefKind::FunctionBlock
                        | DefKind::Program
                        | DefKind::Interface => match app.find_member(*id, &n.text) {
                            Some((m, _)) => {
                                if m.section == VarKind::Temp {
                                    return Err(Diagnostic::error(
                                        DiagCode::UnknownMember,
                                        n.span,
                                        format!(
                                            "'{}' is VAR_TEMP and cannot be accessed from outside",
                                            m.name
                                        ),
                                    ));
                                }
                                st.canonical.push_str(&m.name);
                                Ok(st.with_member(m, n.span))
                            }
                            None => {
                                if d.methods.iter().any(|x| x.eq_ignore_ascii_case(&n.text)) {
                                    return Err(Diagnostic::error(
                                        DiagCode::NotAValue,
                                        n.span,
                                        format!(
                                            "'{}' is a method; methods cannot be bound",
                                            n.text
                                        ),
                                    ));
                                }
                                // base type unresolved (library FB): cannot verify
                                if has_unresolved_base(app, *id) {
                                    st.canonical.push_str(&n.text);
                                    let what = st.canonical.clone();
                                    return Ok(opaque_step(
                                        st,
                                        what,
                                        n.span,
                                        Ty::Opaque {
                                            name: format!("{}.{}", d.name, n.text),
                                            library: None,
                                        },
                                    ));
                                }
                                Err(Diagnostic::error(
                                    DiagCode::UnknownMember,
                                    n.span,
                                    format!("'{}' has no member '{}'", d.qualified_name(), n.text),
                                ))
                            }
                        },
                        _ => Err(Diagnostic::error(
                            DiagCode::UnknownMember,
                            n.span,
                            format!(
                                "'{}' of type {} has no members",
                                st.canonical.trim_end_matches('.'),
                                d.qualified_name()
                            ),
                        )),
                    }
                }
                Ty::Pointer(_) => Err(Diagnostic::error(
                    DiagCode::UnknownMember,
                    n.span,
                    "pointer must be dereferenced with '^' before accessing a member",
                )),
                other => Err(Diagnostic::error(
                    DiagCode::UnknownMember,
                    n.span,
                    format!("type {} has no members", app.type_name(other)),
                )),
            }
        }
        PathStep::Bit(bit, span) => {
            let cur = deref_refs(app, &st.ty).clone();
            st.canonical.push_str(&format!(".{bit}"));
            match &cur {
                Ty::Opaque { .. } => {
                    let what = st.canonical.clone();
                    Ok(opaque_step(st, what, *span, Ty::BOOL))
                }
                Ty::Elem(e) if e.is_integer_like() => {
                    if *bit >= e.bits() {
                        return Err(Diagnostic::error(
                            DiagCode::InvalidBitAccess,
                            *span,
                            format!(
                                "bit {bit} is out of range for {} (0..{})",
                                e.name(),
                                e.bits() - 1
                            ),
                        ));
                    }
                    st.ty = Ty::BOOL;
                    st.property = None;
                    Ok(st)
                }
                Ty::Subrange { base, .. } => {
                    if *bit >= base.bits() {
                        return Err(Diagnostic::error(
                            DiagCode::InvalidBitAccess,
                            *span,
                            format!("bit {bit} is out of range"),
                        ));
                    }
                    st.ty = Ty::BOOL;
                    Ok(st)
                }
                other => Err(Diagnostic::error(
                    DiagCode::InvalidBitAccess,
                    *span,
                    format!(
                        "bit access needs an integer or bit-string type, found {}",
                        app.type_name(other)
                    ),
                )),
            }
        }
        PathStep::Index(indices, span) => {
            let cur = deref_refs(app, &st.ty).clone();
            st.canonical.push_str(&format!(
                "[{}]",
                indices.iter().map(expr_text).collect::<Vec<_>>().join(", ")
            ));
            match &cur {
                Ty::Opaque { name, library } => {
                    let what = st.canonical.clone();
                    let t = Ty::Opaque {
                        name: format!("{name}[]"),
                        library: library.clone(),
                    };
                    Ok(opaque_step(st, what, *span, t))
                }
                Ty::Array { dims, elem } => {
                    if indices.len() != dims.len() {
                        return Err(Diagnostic::error(
                            DiagCode::WrongIndexCount,
                            *span,
                            format!(
                                "array has {} dimension(s), {} index(es) given",
                                dims.len(),
                                indices.len()
                            ),
                        ));
                    }
                    for (ix, d) in indices.iter().zip(dims) {
                        if let Some(v) = const_index(ix) {
                            let lo_bad = d.lo.is_some_and(|lo| v < lo);
                            let hi_bad = d.hi.is_some_and(|hi| v > hi);
                            if lo_bad || hi_bad {
                                return Err(Diagnostic::error(
                                    DiagCode::IndexOutOfBounds,
                                    ix.span,
                                    format!(
                                        "index {v} is outside {}..{}",
                                        d.lo.map_or("?".into(), |x| x.to_string()),
                                        d.hi.map_or("?".into(), |x| x.to_string())
                                    ),
                                ));
                            }
                        }
                    }
                    st.ty = (**elem).clone();
                    st.property = None;
                    st.doc = None;
                    Ok(st)
                }
                Ty::String { wide, .. } => {
                    st.ty = Ty::Elem(if *wide {
                        Elementary::Word
                    } else {
                        Elementary::Byte
                    });
                    Ok(st)
                }
                Ty::Pointer(t) => {
                    st.ty = (**t).clone();
                    Ok(st)
                }
                other => Err(Diagnostic::error(
                    DiagCode::NotIndexable,
                    *span,
                    format!("type {} cannot be indexed", app.type_name(other)),
                )),
            }
        }
        PathStep::Deref(span) => {
            let cur = app.unalias(&st.ty).clone();
            st.canonical.push('^');
            match &cur {
                Ty::Pointer(t) => {
                    st.ty = (**t).clone();
                    st.property = None;
                    Ok(st)
                }
                Ty::Opaque { name, library } => {
                    let what = st.canonical.clone();
                    let t = Ty::Opaque {
                        name: format!("{name}^"),
                        library: library.clone(),
                    };
                    Ok(opaque_step(st, what, *span, t))
                }
                other => Err(Diagnostic::error(
                    DiagCode::NotAPointer,
                    *span,
                    format!("'^' needs a POINTER, found {}", app.type_name(other)),
                )),
            }
        }
    }
}

fn has_unresolved_base(app: &AppModel, id: TypeId) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![id];
    while let Some(t) = stack.pop() {
        if !seen.insert(t) {
            continue;
        }
        let d = app.registry.get(t);
        if d.extends.len() < d.extends_names.len() {
            return true;
        }
        stack.extend(d.extends.iter().copied());
    }
    false
}

/// Value of a constant integer index literal.
fn const_index(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Literal(Literal::Int(Some(v))) => i64::try_from(*v).ok(),
        ExprKind::Paren(i) => const_index(i),
        _ => None,
    }
}

/// True if the member is a property without the monitoring attribute.
pub fn is_unmonitored_property(m: &Member) -> bool {
    m.property.as_ref().is_some_and(|p| p.monitoring.is_none())
        && find_attr(&m.attributes, "monitoring").is_none()
}
