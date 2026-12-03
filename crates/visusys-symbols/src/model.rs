//! Semantic model: project → applications → programs, GVLs, types, visus, IO variables.
//!
//! [`SymbolModel::build`] parses every declaration of a [`ProjectSource`] (re-using a
//! [`ParseCache`] keyed by `decl_sha1`), resolves type names (project types first, then
//! library types from the [`Catalog`]), folds constant array bounds and resolves `EXTENDS`
//! chains with a cycle guard. Unknown and library types become [`Ty::Opaque`].

use crate::ast::{self, *};
use crate::catalog::{Catalog, CatalogType, CatalogTypeKind};
use crate::consteval::fold_int;
use crate::diag::{DiagCode, Diagnostic, Severity, Span};
use crate::expr::{Expr, parse_expression};
use crate::parser::{ParseOptions, parse_declaration_with};
use crate::source::{
    ApplicationSource, ObjectKind, ObjectSource, PoolSource, ProjectSource, decl_sha1,
};
use crate::types::{Dim, Elementary, Ty, TypeClass, TypeId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Name of the synthetic GVL holding variables created by IO mappings.
pub const IO_GVL_NAME: &str = "IoConfig_Globals_Mapping";

// ---------------------------------------------------------------------------
// parse cache

/// Cache of parsed declarations keyed by `decl_sha1`, for incremental refresh.
#[derive(Debug, Default, Clone)]
pub struct ParseCache {
    map: HashMap<String, Arc<ParsedDecl>>,
    fingerprint: String,
    used: HashSet<String>,
    /// Declarations taken from the cache during the last build.
    pub hits: usize,
    /// Declarations parsed during the last build.
    pub misses: usize,
}

impl ParseCache {
    /// Number of cached declarations.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True if empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn begin(&mut self, opts: &ParseOptions) {
        let fp = format!("{:?}", opts.defines);
        if fp != self.fingerprint {
            self.map.clear();
            self.fingerprint = fp;
        }
        self.used.clear();
        self.hits = 0;
        self.misses = 0;
    }

    fn end(&mut self) {
        let used = std::mem::take(&mut self.used);
        self.map.retain(|k, _| used.contains(k));
    }

    /// Returns the parsed declaration for `text`, parsing it only if `sha` is unknown.
    pub fn get_or_parse(
        &mut self,
        sha: Option<&str>,
        text: &str,
        opts: &ParseOptions,
    ) -> Arc<ParsedDecl> {
        let key = match sha {
            Some(s) if !s.is_empty() => s.to_ascii_lowercase(),
            _ => decl_sha1(text),
        };
        self.used.insert(key.clone());
        if let Some(p) = self.map.get(&key) {
            self.hits += 1;
            return p.clone();
        }
        self.misses += 1;
        let p = Arc::new(parse_declaration_with(text, opts));
        self.map.insert(key, p.clone());
        p
    }
}

// ---------------------------------------------------------------------------
// model types

/// Options for [`SymbolModel::build`].
#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    /// Parser options (compiler defines).
    pub parse: ParseOptions,
    /// Include objects marked `excluded_from_build`.
    pub include_excluded: bool,
}

/// Kind of a property accessor set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyInfo {
    /// Has a GET accessor (readable).
    pub get: bool,
    /// Has a SET accessor (writable).
    pub set: bool,
    /// Value of `{attribute 'monitoring'}` (`variable`/`call`), required for visu binding.
    pub monitoring: Option<String>,
}

/// A variable, struct field, FB member, visu interface variable or property.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// Name.
    pub name: String,
    /// Resolved type.
    pub ty: Ty,
    /// Type as written (for display).
    pub type_text: String,
    /// Section kind.
    pub section: VarKind,
    /// In a `CONSTANT` section.
    pub constant: bool,
    /// In a `RETAIN` section.
    pub retain: bool,
    /// In a `PERSISTENT` section.
    pub persistent: bool,
    /// Property accessors (for properties).
    pub property: Option<PropertyInfo>,
    /// Attributes.
    pub attributes: Vec<Attribute>,
    /// Documentation comment.
    pub doc: Option<String>,
    /// `AT` address.
    pub address: Option<String>,
    /// Initial value text.
    pub init: Option<String>,
    /// Hidden by `{attribute 'hide'}`, `'hide_all_locals'` or `'conditionalshow'`.
    pub hidden: bool,
}

impl Member {
    /// True if visu bindings may read this member (`VAR_TEMP` and methods never).
    pub fn is_bindable(&self) -> bool {
        self.section != VarKind::Temp && self.section != VarKind::External
    }
}

/// Kind of a [`TypeDef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefKind {
    /// STRUCT
    Struct,
    /// UNION
    Union,
    /// Enumeration.
    Enum,
    /// Alias (`TYPE T : INT; END_TYPE`).
    Alias,
    /// FUNCTION_BLOCK
    FunctionBlock,
    /// PROGRAM
    Program,
    /// INTERFACE
    Interface,
    /// FUNCTION
    Function,
}

/// Where a definition comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A project object.
    Project {
        /// Object GUID.
        guid: String,
        /// Tree path joined with `/`.
        path: String,
    },
    /// A catalogue library.
    Library {
        /// Library title.
        title: String,
    },
    /// An anonymous inline enum.
    Inline,
}

/// One enum value.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumValueDef {
    /// Name.
    pub name: String,
    /// Folded value.
    pub value: Option<i64>,
    /// Documentation.
    pub doc: Option<String>,
}

/// A named type (DUT, POU, catalogue type).
#[derive(Debug, Clone, PartialEq)]
pub struct TypeDef {
    /// Name.
    pub name: String,
    /// Library namespace for catalogue types.
    pub namespace: Option<String>,
    /// Kind.
    pub kind: DefKind,
    /// Members (own, not inherited).
    pub members: Vec<Member>,
    /// Resolved `EXTENDS` bases.
    pub extends: Vec<TypeId>,
    /// `EXTENDS` names as written.
    pub extends_names: Vec<String>,
    /// `IMPLEMENTS` names as written.
    pub implements: Vec<String>,
    /// Enum values.
    pub enum_values: Vec<EnumValueDef>,
    /// Enum base type (default INT).
    pub enum_base: Option<Elementary>,
    /// Alias target.
    pub alias: Option<Ty>,
    /// Return type (functions).
    pub return_type: Option<Ty>,
    /// Attributes.
    pub attributes: Vec<Attribute>,
    /// Documentation.
    pub doc: Option<String>,
    /// Origin.
    pub origin: Origin,
    /// Methods (names only; methods are never bindable).
    pub methods: Vec<String>,
    /// Actions (names only).
    pub actions: Vec<String>,
}

impl TypeDef {
    fn new(name: &str, kind: DefKind, origin: Origin) -> Self {
        TypeDef {
            name: name.to_string(),
            namespace: None,
            kind,
            members: Vec::new(),
            extends: Vec::new(),
            extends_names: Vec::new(),
            implements: Vec::new(),
            enum_values: Vec::new(),
            enum_base: None,
            alias: None,
            return_type: None,
            attributes: Vec::new(),
            doc: None,
            origin,
            methods: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// Qualified display name (`Standard.TON` for library types).
    pub fn qualified_name(&self) -> String {
        match &self.namespace {
            Some(ns) => format!("{ns}.{}", self.name),
            None => self.name.clone(),
        }
    }

    /// True if `{attribute 'qualified_only'}` or `'strict'` applies (enums).
    pub fn qualified_only(&self) -> bool {
        find_attr(&self.attributes, "qualified_only").is_some()
    }
}

/// All named types of one application.
#[derive(Debug, Clone, Default)]
pub struct TypeRegistry {
    /// Definitions; [`TypeId`] indexes this vector.
    pub defs: Vec<TypeDef>,
    by_name: HashMap<String, Vec<TypeId>>,
    by_qualified: HashMap<String, TypeId>,
}

impl TypeRegistry {
    fn add(&mut self, def: TypeDef) -> TypeId {
        let id = self.defs.len();
        if def.origin != Origin::Inline {
            self.by_name
                .entry(def.name.to_ascii_lowercase())
                .or_default()
                .push(id);
            if let Some(ns) = &def.namespace {
                self.by_qualified
                    .insert(format!("{}.{}", ns, def.name).to_ascii_lowercase(), id);
            }
        }
        self.defs.push(def);
        id
    }

    /// Definition by id.
    pub fn get(&self, id: TypeId) -> &TypeDef {
        &self.defs[id]
    }

    /// All definitions named `name` (case-insensitive), project types first.
    pub fn by_name(&self, name: &str) -> &[TypeId] {
        self.by_name
            .get(&name.to_ascii_lowercase())
            .map_or(&[], |v| v.as_slice())
    }

    /// Definition `ns.name`.
    pub fn by_qualified(&self, ns: &str, name: &str) -> Option<TypeId> {
        self.by_qualified
            .get(&format!("{ns}.{name}").to_ascii_lowercase())
            .copied()
    }
}

/// A global variable list.
#[derive(Debug, Clone, PartialEq)]
pub struct Gvl {
    /// Name.
    pub name: String,
    /// Object GUID (empty for synthetic lists).
    pub guid: String,
    /// Object kind.
    pub kind: ObjectKind,
    /// `{attribute 'qualified_only'}`.
    pub qualified_only: bool,
    /// Variables.
    pub vars: Vec<Member>,
    /// Attributes.
    pub attributes: Vec<Attribute>,
    /// Synthetic list (IO-created variables).
    pub synthetic: bool,
}

/// A visualization and its interface.
#[derive(Debug, Clone, PartialEq)]
pub struct VisuModel {
    /// Name.
    pub name: String,
    /// GUID.
    pub guid: String,
    /// Size in pixels.
    pub size: Option<[f64; 2]>,
    /// Start visu.
    pub is_start: bool,
    /// Interface variables (`VAR_INPUT`, `VAR_IN_OUT`, `VAR_OUTPUT`).
    pub interface: Vec<Member>,
}

/// A library visible in an application.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryInfo {
    /// Title.
    pub title: String,
    /// Namespace.
    pub namespace: String,
    /// Placeholder name.
    pub placeholder: Option<String>,
    /// Symbols must be qualified.
    pub qualified_only: bool,
    /// Matching catalogue library (index into [`Catalog::libraries`]).
    pub catalog: Option<usize>,
    /// True if the project references it (false for `always_available` catalogue libraries).
    pub referenced: bool,
    /// Global variables/constants from the catalogue.
    pub globals: Vec<Member>,
}

/// A function signature (user FUNCTION or catalogue function).
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionSig {
    /// Name.
    pub name: String,
    /// Return type.
    pub return_type: Ty,
    /// Parameter types (inputs in order).
    pub params: Vec<(String, Ty)>,
    /// Documentation.
    pub doc: Option<String>,
}

/// Root symbol of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootRef {
    /// PROGRAM instance.
    Program(TypeId),
    /// GVL name.
    Gvl(usize),
    /// Unqualified global variable (`gvl`, `var` indices).
    GlobalVar(usize, usize),
    /// Type name (enum types give enum literals).
    Type(TypeId),
    /// Library namespace (index into [`AppModel::libraries`]).
    Library(usize),
    /// Unqualified enum value (`ty`, value index).
    EnumValue(TypeId, usize),
}

/// A diagnostic attached to a project object.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectDiagnostic {
    /// Application name (empty for project-level).
    pub app: String,
    /// Object name.
    pub object: String,
    /// Object GUID.
    pub guid: String,
    /// The diagnostic (span relative to the object's declaration text).
    pub diagnostic: Diagnostic,
}

/// Statistics of a build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildStats {
    /// Objects with a declaration.
    pub objects: usize,
    /// Declarations parsed in this build.
    pub parsed: usize,
    /// Declarations re-used from the cache.
    pub reused: usize,
    /// Variables/members/enum values declared.
    pub declarations: usize,
    /// Type references resolved to a known type.
    pub types_resolved: usize,
    /// Type references to library types without catalogue entry (opaque, expected).
    pub types_library_opaque: usize,
    /// Type references that could not be resolved at all.
    pub types_unresolved: usize,
}

/// The typed model of one application (pool objects merged in).
#[derive(Debug, Clone)]
pub struct AppModel {
    /// Application name.
    pub name: String,
    /// GUID.
    pub guid: String,
    /// Device tree path.
    pub tree_path: Vec<String>,
    /// Active application.
    pub active: bool,
    /// Types.
    pub registry: TypeRegistry,
    /// PROGRAM types (instances are the programs themselves).
    pub programs: Vec<TypeId>,
    /// Global variable lists.
    pub gvls: Vec<Gvl>,
    /// Visualizations.
    pub visus: Vec<VisuModel>,
    /// Libraries.
    pub libraries: Vec<LibraryInfo>,
    /// Functions by lower-case name.
    pub functions: HashMap<String, FunctionSig>,
    roots: HashMap<String, Vec<RootRef>>,
}

/// The complete typed project.
#[derive(Debug, Clone)]
pub struct SymbolModel {
    /// Project name.
    pub project_name: String,
    /// Applications.
    pub apps: Vec<AppModel>,
    /// Catalogue used for the build.
    pub catalog: Catalog,
    /// Diagnostics of all objects.
    pub diagnostics: Vec<ObjectDiagnostic>,
    /// Statistics.
    pub stats: BuildStats,
}

impl SymbolModel {
    /// Builds the model with a fresh cache.
    pub fn build(source: &ProjectSource, catalog: &Catalog) -> SymbolModel {
        let mut cache = ParseCache::default();
        Self::build_with(source, catalog, &mut cache, &BuildOptions::default())
    }

    /// Builds the model, re-using `cache` (only changed declarations are re-parsed).
    pub fn build_with(
        source: &ProjectSource,
        catalog: &Catalog,
        cache: &mut ParseCache,
        opts: &BuildOptions,
    ) -> SymbolModel {
        cache.begin(&opts.parse);
        let mut stats = BuildStats::default();
        let mut diagnostics = Vec::new();
        let mut apps = Vec::new();
        let app_sources: Vec<ApplicationSource> = if source.applications.is_empty() {
            // project without application object: treat the pool as one application
            vec![ApplicationSource {
                name: "Application".into(),
                active: true,
                ..Default::default()
            }]
        } else {
            source.applications.clone()
        };
        let mut seen_objects = HashSet::new();
        for (i, app) in app_sources.iter().enumerate() {
            let m = build_app(
                app,
                &source.project_pool,
                catalog,
                cache,
                opts,
                &mut stats,
                &mut diagnostics,
                &mut seen_objects,
                i == 0,
            );
            apps.push(m);
        }
        if !apps.iter().any(|a| a.active)
            && let Some(a) = apps.first_mut()
        {
            a.active = true;
        }
        stats.parsed = cache.misses;
        stats.reused = cache.hits;
        cache.end();
        SymbolModel {
            project_name: source.project.name.clone(),
            apps,
            catalog: catalog.clone(),
            diagnostics,
            stats,
        }
    }

    /// Index of the active application.
    pub fn active_app(&self) -> usize {
        self.apps.iter().position(|a| a.active).unwrap_or(0)
    }

    /// Application by name (case-insensitive).
    pub fn app_by_name(&self, name: &str) -> Option<usize> {
        self.apps
            .iter()
            .position(|a| a.name.eq_ignore_ascii_case(name))
    }

    /// Diagnostics with severity ≥ `min`.
    pub fn diagnostics_at_least(&self, min: Severity) -> impl Iterator<Item = &ObjectDiagnostic> {
        self.diagnostics
            .iter()
            .filter(move |d| d.diagnostic.severity >= min)
    }
}

// ---------------------------------------------------------------------------
// queries on AppModel

impl AppModel {
    /// Root candidates for an identifier (case-insensitive).
    pub fn roots(&self, name: &str) -> &[RootRef] {
        self.roots
            .get(&name.to_ascii_lowercase())
            .map_or(&[], |v| v.as_slice())
    }

    /// Follows aliases (cycle-safe).
    pub fn unalias<'a>(&'a self, ty: &'a Ty) -> &'a Ty {
        let mut cur = ty;
        for _ in 0..32 {
            match cur {
                Ty::Def(id) => {
                    match (&self.registry.get(*id).kind, &self.registry.get(*id).alias) {
                        (DefKind::Alias, Some(t)) => cur = t,
                        _ => return cur,
                    }
                }
                _ => return cur,
            }
        }
        cur
    }

    /// Coarse class of a type.
    pub fn class_of(&self, ty: &Ty) -> TypeClass {
        match self.unalias(ty) {
            Ty::Elem(e) => e.class(),
            Ty::String { .. } => TypeClass::String,
            Ty::Array { .. } => TypeClass::Array,
            Ty::Pointer(_) => TypeClass::Pointer,
            Ty::Reference(t) => self.class_of(t),
            Ty::Subrange { .. } => TypeClass::Integer,
            Ty::Opaque { .. } => TypeClass::Unknown,
            Ty::Def(id) => match self.registry.get(*id).kind {
                DefKind::Struct | DefKind::Union => TypeClass::Struct,
                DefKind::Enum => TypeClass::Enum,
                DefKind::FunctionBlock => TypeClass::FunctionBlock,
                DefKind::Program => TypeClass::Program,
                DefKind::Interface => TypeClass::Interface,
                DefKind::Alias | DefKind::Function => TypeClass::Unknown,
            },
        }
    }

    /// Display name of a type.
    pub fn type_name(&self, ty: &Ty) -> String {
        match ty {
            Ty::Elem(e) => e.name().to_string(),
            Ty::String { wide, len } => {
                let base = if *wide { "WSTRING" } else { "STRING" };
                match len {
                    Some(l) => format!("{base}({l})"),
                    None => base.to_string(),
                }
            }
            Ty::Array { dims, elem } => {
                let d: Vec<String> = dims
                    .iter()
                    .map(|d| match (d.lo, d.hi) {
                        (Some(l), Some(h)) => format!("{l}..{h}"),
                        (None, None) => "*".to_string(),
                        (l, h) => format!(
                            "{}..{}",
                            l.map_or("?".into(), |v| v.to_string()),
                            h.map_or("?".into(), |v| v.to_string())
                        ),
                    })
                    .collect();
                format!("ARRAY[{}] OF {}", d.join(", "), self.type_name(elem))
            }
            Ty::Pointer(t) => format!("POINTER TO {}", self.type_name(t)),
            Ty::Reference(t) => format!("REFERENCE TO {}", self.type_name(t)),
            Ty::Subrange { base, lo, hi } => format!(
                "{}({}..{})",
                base.name(),
                lo.map_or("?".into(), |v| v.to_string()),
                hi.map_or("?".into(), |v| v.to_string())
            ),
            Ty::Def(id) => self.registry.get(*id).qualified_name(),
            Ty::Opaque { name, .. } => name.clone(),
        }
    }

    /// Names a value of this type can be referred to by (declared name, alias names, base).
    pub fn type_names(&self, ty: &Ty) -> Vec<String> {
        let mut v = Vec::new();
        let mut cur = ty;
        for _ in 0..8 {
            match cur {
                Ty::Def(id) => {
                    let d = self.registry.get(*id);
                    v.push(d.name.clone());
                    v.push(d.qualified_name());
                    match (&d.kind, &d.alias) {
                        (DefKind::Alias, Some(t)) => cur = t,
                        _ => break,
                    }
                }
                Ty::Reference(t) => cur = t,
                other => {
                    v.push(self.type_name(other));
                    if let Ty::String { wide, .. } = other {
                        v.push(if *wide { "WSTRING" } else { "STRING" }.into());
                    }
                    break;
                }
            }
        }
        v
    }

    /// Looks up a member along the `EXTENDS` chain (cycle-safe). Returns the member and the
    /// type that declares it.
    pub fn find_member(&self, id: TypeId, name: &str) -> Option<(&Member, TypeId)> {
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        while let Some(t) = stack.pop() {
            if !seen.insert(t) {
                continue;
            }
            let d = self.registry.get(t);
            if let Some(m) = d.members.iter().find(|m| m.name.eq_ignore_ascii_case(name)) {
                return Some((m, t));
            }
            for b in d.extends.iter().rev() {
                stack.push(*b);
            }
        }
        None
    }

    /// All members of a type including inherited ones (base first, overridden names once).
    pub fn all_members(&self, id: TypeId) -> Vec<&Member> {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        fn walk(app: &AppModel, id: TypeId, seen: &mut HashSet<TypeId>, chain: &mut Vec<TypeId>) {
            if !seen.insert(id) {
                return;
            }
            for b in &app.registry.get(id).extends {
                walk(app, *b, seen, chain);
            }
            chain.push(id);
        }
        walk(self, id, &mut seen, &mut chain);
        let mut out: Vec<&Member> = Vec::new();
        for t in chain {
            for m in &self.registry.get(t).members {
                if let Some(pos) = out
                    .iter()
                    .position(|x| x.name.eq_ignore_ascii_case(&m.name))
                {
                    out[pos] = m;
                } else {
                    out.push(m);
                }
            }
        }
        out
    }

    /// Visu by name.
    pub fn visu(&self, name: &str) -> Option<&VisuModel> {
        self.visus
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(name))
    }

    /// GVL by name.
    pub fn gvl(&self, name: &str) -> Option<&Gvl> {
        self.gvls.iter().find(|g| g.name.eq_ignore_ascii_case(name))
    }
}

// ---------------------------------------------------------------------------
// building

struct ObjEntry<'s> {
    src: &'s ObjectSource,
    parsed: Arc<ParsedDecl>,
    kind: ObjectKind,
}

/// Pending conversion of a unit's members into a type definition.
struct PendingDef<'s> {
    id: TypeId,
    obj: usize,
    unit: &'s DeclUnit,
}

struct Builder<'c> {
    app_name: String,
    catalog: &'c Catalog,
    reg: TypeRegistry,
    libs: Vec<LibraryInfo>,
    consts: HashMap<String, Expr>,
    /// raw enum value expressions per enum def
    enum_exprs: HashMap<TypeId, Vec<Option<Expr>>>,
    diags: Vec<ObjectDiagnostic>,
    stats_resolved: usize,
    stats_lib: usize,
    stats_unresolved: usize,
}

#[allow(clippy::too_many_arguments)]
fn build_app(
    app: &ApplicationSource,
    pool: &PoolSource,
    catalog: &Catalog,
    cache: &mut ParseCache,
    opts: &BuildOptions,
    stats: &mut BuildStats,
    diagnostics: &mut Vec<ObjectDiagnostic>,
    seen_objects: &mut HashSet<String>,
    first: bool,
) -> AppModel {
    // ---- libraries
    let mut libs: Vec<LibraryInfo> = Vec::new();
    for r in app.libraries.iter().chain(pool.libraries.iter()) {
        let ns = r.effective_namespace();
        if ns.is_empty() || libs.iter().any(|l| l.namespace.eq_ignore_ascii_case(&ns)) {
            continue;
        }
        let title = r.title();
        let cat = catalog.libraries.iter().position(|l| {
            l.title.eq_ignore_ascii_case(&title)
                || r.placeholder
                    .as_deref()
                    .is_some_and(|p| l.title.eq_ignore_ascii_case(p))
                || l.namespace.eq_ignore_ascii_case(&ns)
        });
        libs.push(LibraryInfo {
            title,
            namespace: ns,
            placeholder: r.placeholder.clone(),
            qualified_only: r.qualified_only,
            catalog: cat,
            referenced: true,
            globals: Vec::new(),
        });
    }
    for (i, l) in catalog.libraries.iter().enumerate() {
        if l.always_available && !libs.iter().any(|x| x.catalog == Some(i)) {
            libs.push(LibraryInfo {
                title: l.title.clone(),
                namespace: l.namespace.clone(),
                placeholder: None,
                qualified_only: false,
                catalog: Some(i),
                referenced: false,
                globals: Vec::new(),
            });
        }
    }

    let mut b = Builder {
        app_name: app.name.clone(),
        catalog,
        reg: TypeRegistry::default(),
        libs,
        consts: HashMap::new(),
        enum_exprs: HashMap::new(),
        diags: Vec::new(),
        stats_resolved: 0,
        stats_lib: 0,
        stats_unresolved: 0,
    };

    // ---- parse objects
    let mut objs: Vec<ObjEntry> = Vec::new();
    for o in app.objects.iter().chain(pool.objects.iter()) {
        if o.excluded_from_build && !opts.include_excluded {
            continue;
        }
        let Some(text) = o.declaration.as_deref() else {
            continue;
        };
        let mut kind = o.kind;
        if kind == ObjectKind::Other
            && let Some(tg) = &o.type_guid
        {
            kind = ObjectKind::from_type_guid(tg);
        }
        if !kind.has_declaration() {
            continue;
        }
        let parsed = cache.get_or_parse(o.decl_sha1.as_deref(), text, &opts.parse);
        let count_obj = seen_objects.insert(o.guid.clone()) || o.guid.is_empty() && first;
        if count_obj {
            stats.objects += 1;
            stats.declarations += parsed.declaration_count();
            for d in &parsed.diagnostics {
                diagnostics.push(ObjectDiagnostic {
                    app: app.name.clone(),
                    object: o.name.clone(),
                    guid: o.guid.clone(),
                    diagnostic: d.clone(),
                });
            }
        }
        objs.push(ObjEntry {
            src: o,
            parsed,
            kind,
        });
    }
    let guid_index: HashMap<&str, usize> = objs
        .iter()
        .enumerate()
        .filter(|(_, o)| !o.src.guid.is_empty())
        .map(|(i, o)| (o.src.guid.as_str(), i))
        .collect();

    // ---- declare catalogue types
    let mut cat_pending: Vec<(TypeId, &CatalogType)> = Vec::new();
    for li in 0..b.libs.len() {
        let Some(ci) = b.libs[li].catalog else {
            continue;
        };
        let lib = &catalog.libraries[ci];
        for t in &lib.types {
            let kind = match t.kind {
                CatalogTypeKind::FunctionBlock => DefKind::FunctionBlock,
                CatalogTypeKind::Struct => DefKind::Struct,
                CatalogTypeKind::Union => DefKind::Union,
                CatalogTypeKind::Enum => DefKind::Enum,
                CatalogTypeKind::Alias => DefKind::Alias,
                CatalogTypeKind::Interface => DefKind::Interface,
                CatalogTypeKind::Program => DefKind::Program,
            };
            let mut d = TypeDef::new(
                &t.name,
                kind,
                Origin::Library {
                    title: lib.title.clone(),
                },
            );
            d.namespace = Some(b.libs[li].namespace.clone());
            d.doc = t.doc.clone();
            d.extends_names = t.extends.iter().cloned().collect();
            d.enum_values = t
                .values
                .iter()
                .map(|v| EnumValueDef {
                    name: v.name.clone(),
                    value: v.value,
                    doc: v.doc.clone(),
                })
                .collect();
            let id = b.reg.add(d);
            cat_pending.push((id, t));
        }
    }

    // ---- declare project types (pass 1)
    let mut pending: Vec<PendingDef> = Vec::new();
    let mut members_pending: Vec<(usize, &DeclUnit)> = Vec::new();
    let mut gvl_units: Vec<(usize, &DeclUnit)> = Vec::new();
    for (oi, o) in objs.iter().enumerate() {
        for u in &o.parsed.units {
            match u.kind {
                UnitKind::Program
                | UnitKind::FunctionBlock
                | UnitKind::Interface
                | UnitKind::Function => {
                    let kind = match u.kind {
                        UnitKind::Program => DefKind::Program,
                        UnitKind::FunctionBlock => DefKind::FunctionBlock,
                        UnitKind::Interface => DefKind::Interface,
                        _ => DefKind::Function,
                    };
                    let name = if u.name_text().is_empty() {
                        o.src.name.as_str()
                    } else {
                        u.name_text()
                    };
                    let id = b.declare(name, kind, o, u.doc.clone(), u.attributes.clone());
                    pending.push(PendingDef {
                        id,
                        obj: oi,
                        unit: u,
                    });
                }
                UnitKind::Types => {
                    for t in &u.types {
                        let kind = match &t.body {
                            TypeBody::Struct { .. } => DefKind::Struct,
                            TypeBody::Union { .. } => DefKind::Union,
                            TypeBody::Enum { .. } => DefKind::Enum,
                            TypeBody::Alias { .. } => DefKind::Alias,
                        };
                        b.declare(&t.name.text, kind, o, t.doc.clone(), t.attributes.clone());
                    }
                }
                UnitKind::Method
                | UnitKind::Property
                | UnitKind::Action
                | UnitKind::Getter
                | UnitKind::Setter => members_pending.push((oi, u)),
                UnitKind::Variables => {
                    if matches!(
                        o.kind,
                        ObjectKind::Accessor | ObjectKind::Method | ObjectKind::Action
                    ) {
                        // header-less accessor/method text: nothing to bind
                        continue;
                    }
                    gvl_units.push((oi, u));
                }
            }
        }
    }

    // ---- constants (global CONSTANT sections, catalogue globals)
    for (oi, u) in &gvl_units {
        let o = &objs[*oi];
        let qualified = u.has_attr("qualified_only");
        for (s, v) in u.vars() {
            if !s.constant || v.path.len() > 1 {
                continue;
            }
            if let Some(e) = &v.init_expr {
                b.consts.insert(
                    format!("{}.{}", o.src.name, v.name.text).to_ascii_lowercase(),
                    e.clone(),
                );
                if !qualified {
                    b.consts
                        .entry(v.name.text.to_ascii_lowercase())
                        .or_insert_with(|| e.clone());
                }
            }
        }
    }
    for li in 0..b.libs.len() {
        let Some(ci) = b.libs[li].catalog else {
            continue;
        };
        for g in &catalog.libraries[ci].globals {
            if let Some(v) = &g.value {
                let e = parse_expression(v).expr;
                b.consts.insert(
                    format!("{}.{}", b.libs[li].namespace, g.name).to_ascii_lowercase(),
                    e.clone(),
                );
                if !b.libs[li].qualified_only {
                    b.consts.entry(g.name.to_ascii_lowercase()).or_insert(e);
                }
            }
        }
    }

    // ---- enum value expressions (needed for folding before members are converted)
    for o in &objs {
        for u in &o.parsed.units {
            for t in &u.types {
                if let TypeBody::Enum { values, .. } = &t.body
                    && let Some(id) = b.project_def(&t.name.text, &o.src.guid)
                {
                    b.reg.defs[id].enum_values = values
                        .iter()
                        .map(|v| EnumValueDef {
                            name: v.name.text.clone(),
                            value: None,
                            doc: v.doc.clone(),
                        })
                        .collect();
                    b.enum_exprs
                        .insert(id, values.iter().map(|v| v.value.clone()).collect());
                }
            }
        }
    }
    b.fold_enums();

    // ---- convert catalogue types
    for (id, t) in cat_pending {
        let ctx = ObjCtx::library();
        let mut members = Vec::new();
        for m in &t.members {
            let te = parse_type_text(&m.ty);
            let ty = b.convert(&te, &HashMap::new(), &ctx);
            members.push(Member {
                name: m.name.clone(),
                ty,
                type_text: m.ty.clone(),
                section: m.section,
                constant: m.constant,
                retain: false,
                persistent: false,
                property: None,
                attributes: Vec::new(),
                doc: m.doc.clone(),
                address: None,
                init: m.value.clone(),
                hidden: false,
            });
        }
        b.reg.defs[id].members = members;
        if let Some(base) = &t.base {
            b.reg.defs[id].enum_base = Elementary::from_name(base);
        }
        if let Some(target) = &t.target {
            let te = parse_type_text(target);
            let ty = b.convert(&te, &HashMap::new(), &ctx);
            b.reg.defs[id].alias = Some(ty);
        }
    }

    // ---- catalogue globals
    for li in 0..b.libs.len() {
        let Some(ci) = b.libs[li].catalog else {
            continue;
        };
        let mut globals = Vec::new();
        for g in &catalog.libraries[ci].globals {
            let ty = b.convert(&parse_type_text(&g.ty), &HashMap::new(), &ObjCtx::library());
            globals.push(Member {
                name: g.name.clone(),
                ty,
                type_text: g.ty.clone(),
                section: VarKind::Global,
                constant: g.constant,
                retain: false,
                persistent: false,
                property: None,
                attributes: Vec::new(),
                doc: g.doc.clone(),
                address: None,
                init: g.value.clone(),
                hidden: false,
            });
        }
        b.libs[li].globals = globals;
    }

    // ---- convert project DUTs
    for (oi, o) in objs.iter().enumerate() {
        for u in &o.parsed.units {
            if u.kind != UnitKind::Types {
                continue;
            }
            for t in &u.types {
                let Some(id) = b.project_def(&t.name.text, &o.src.guid) else {
                    continue;
                };
                let ctx = ObjCtx::of(&objs[oi]);
                b.reg.defs[id].extends_names = t.extends.iter().map(|q| q.text()).collect();
                match &t.body {
                    TypeBody::Struct { members } | TypeBody::Union { members } => {
                        let m = b.convert_vars(
                            members
                                .iter()
                                .map(|v| (VarKind::Var, false, false, false, v)),
                            &HashMap::new(),
                            &ctx,
                            false,
                        );
                        b.reg.defs[id].members = m;
                    }
                    TypeBody::Enum { base, .. } => {
                        b.reg.defs[id].enum_base = base.as_ref().and_then(|te| match te {
                            TypeExpr::Named { name, .. } => Elementary::from_name(&name.text()),
                            _ => None,
                        });
                    }
                    TypeBody::Alias { ty, .. } => {
                        let t = b.convert(ty, &HashMap::new(), &ctx);
                        b.reg.defs[id].alias = Some(t);
                    }
                }
            }
        }
    }

    // ---- convert POUs
    for p in &pending {
        let o = &objs[p.obj];
        let ctx = ObjCtx::of(o);
        let locals = local_consts(p.unit);
        let hide_locals =
            p.unit.has_attr("hide_all_locals") || p.unit.has_attr("conditionalshow_all_locals");
        let vars: Vec<_> = p
            .unit
            .sections
            .iter()
            .flat_map(|s| {
                s.vars
                    .iter()
                    .map(move |v| (s.kind, s.constant, s.retain, s.persistent, v))
            })
            .collect();
        let members = b.convert_vars(vars.into_iter(), &locals, &ctx, hide_locals);
        let ret = p
            .unit
            .return_type
            .as_ref()
            .map(|t| b.convert(t, &locals, &ctx));
        let d = &mut b.reg.defs[p.id];
        d.members = members;
        d.return_type = ret;
        d.extends_names = p.unit.extends.iter().map(|q| q.text()).collect();
        d.implements = p.unit.implements.iter().map(|q| q.text()).collect();
    }

    // ---- methods, properties, actions, accessors
    // accessors first: (owner fb lower, property lower) -> (get, set)
    let mut accessors: HashMap<(String, String), (bool, bool)> = HashMap::new();
    for (oi, u) in &members_pending {
        if !matches!(u.kind, UnitKind::Getter | UnitKind::Setter) {
            continue;
        }
        let o = &objs[*oi];
        // owner chain: accessor -> property -> FB
        let (prop, fb) = match (
            &u.owner,
            o.src.parent_guid.as_deref().and_then(|g| guid_index.get(g)),
        ) {
            (Some(p), _) if o.parsed.units.iter().any(|x| x.kind == UnitKind::Property) => {
                let fb = o
                    .parsed
                    .units
                    .iter()
                    .find(|x| x.kind == UnitKind::Property)
                    .and_then(|x| x.owner.clone())
                    .unwrap_or_default();
                (p.clone(), fb)
            }
            (_, Some(pi)) => {
                let pobj = &objs[*pi];
                let fb = pobj
                    .src
                    .parent_guid
                    .as_deref()
                    .and_then(|g| guid_index.get(g))
                    .map(|i| objs[*i].src.name.clone())
                    .or_else(|| pobj.src.owner.clone())
                    .unwrap_or_default();
                (pobj.src.name.clone(), fb)
            }
            (Some(p), None) => (p.clone(), o.src.owner.clone().unwrap_or_default()),
            _ => continue,
        };
        let e = accessors
            .entry((fb.to_ascii_lowercase(), prop.to_ascii_lowercase()))
            .or_insert((false, false));
        if u.kind == UnitKind::Getter {
            e.0 = true;
        } else {
            e.1 = true;
        }
    }
    // also accessor objects whose text is header-less (kind Accessor, name Get/Set)
    for o in &objs {
        if o.kind != ObjectKind::Accessor {
            continue;
        }
        if o.parsed
            .units
            .iter()
            .any(|u| matches!(u.kind, UnitKind::Getter | UnitKind::Setter))
        {
            continue;
        }
        let Some(pi) = o.src.parent_guid.as_deref().and_then(|g| guid_index.get(g)) else {
            continue;
        };
        let pobj = &objs[*pi];
        let fb = pobj
            .src
            .parent_guid
            .as_deref()
            .and_then(|g| guid_index.get(g))
            .map(|i| objs[*i].src.name.clone())
            .or_else(|| pobj.src.owner.clone())
            .unwrap_or_default();
        let e = accessors
            .entry((fb.to_ascii_lowercase(), pobj.src.name.to_ascii_lowercase()))
            .or_insert((false, false));
        if o.src.name.eq_ignore_ascii_case("get") {
            e.0 = true;
        } else if o.src.name.eq_ignore_ascii_case("set") {
            e.1 = true;
        }
    }
    for (oi, u) in &members_pending {
        let o = &objs[*oi];
        if matches!(u.kind, UnitKind::Getter | UnitKind::Setter) {
            continue;
        }
        let owner_name = u
            .owner
            .clone()
            .or_else(|| {
                o.src
                    .parent_guid
                    .as_deref()
                    .and_then(|g| guid_index.get(g))
                    .map(|i| objs[*i].src.name.clone())
            })
            .or_else(|| o.src.owner.clone());
        let Some(owner_name) = owner_name else {
            b.diag(
                o,
                Diagnostic::warning(
                    DiagCode::OrphanMember,
                    u.span,
                    format!("{} '{}' has no owner POU", kind_word(u.kind), u.name_text()),
                ),
            );
            continue;
        };
        let owner_id = b
            .reg
            .by_name(&owner_name)
            .iter()
            .copied()
            .find(|id| matches!(b.reg.defs[*id].origin, Origin::Project { .. }));
        let Some(owner_id) = owner_id else {
            b.diag(
                o,
                Diagnostic::warning(
                    DiagCode::OrphanMember,
                    u.span,
                    format!(
                        "owner '{owner_name}' of {} '{}' not found",
                        kind_word(u.kind),
                        u.name_text()
                    ),
                ),
            );
            continue;
        };
        let name = if u.name_text().is_empty() {
            o.src.name.clone()
        } else {
            u.name_text().to_string()
        };
        match u.kind {
            UnitKind::Method => b.reg.defs[owner_id].methods.push(name),
            UnitKind::Action => b.reg.defs[owner_id].actions.push(name),
            UnitKind::Property => {
                let ctx = ObjCtx::of(o);
                let ty = match &u.return_type {
                    Some(t) => b.convert(t, &HashMap::new(), &ctx),
                    None => Ty::Opaque {
                        name: "?".into(),
                        library: None,
                    },
                };
                let type_text = u
                    .return_type
                    .as_ref()
                    .map(|t| t.to_string())
                    .unwrap_or_default();
                let acc = accessors
                    .get(&(owner_name.to_ascii_lowercase(), name.to_ascii_lowercase()))
                    .copied();
                let (get, set) = acc.unwrap_or((true, true));
                let monitoring = find_attr(&u.attributes, "monitoring")
                    .map(|a| a.value.clone().unwrap_or_default());
                let hidden = find_attr(&u.attributes, "hide").is_some();
                b.reg.defs[owner_id].members.push(Member {
                    name,
                    ty,
                    type_text,
                    section: VarKind::Var,
                    constant: false,
                    retain: false,
                    persistent: false,
                    property: Some(PropertyInfo {
                        get,
                        set,
                        monitoring,
                    }),
                    attributes: u.attributes.clone(),
                    doc: u.doc.clone(),
                    address: None,
                    init: None,
                    hidden,
                });
            }
            _ => {}
        }
    }

    // ---- GVLs
    let mut gvls: Vec<Gvl> = Vec::new();
    for (oi, u) in &gvl_units {
        let o = &objs[*oi];
        let ctx = ObjCtx::of(o);
        let qualified_only = u.has_attr("qualified_only");
        let vars: Vec<_> = u
            .sections
            .iter()
            .flat_map(|s| {
                s.vars
                    .iter()
                    // persistent lists hold instance paths: they are not new symbols
                    .filter(|v| v.path.len() == 1)
                    .map(move |v| (s.kind, s.constant, s.retain, s.persistent, v))
            })
            .collect();
        // constants of the same GVL are visible unqualified inside it (even if qualified_only)
        let members = b.convert_vars(vars.into_iter(), &local_consts(u), &ctx, false);
        let mut attributes = u.attributes.clone();
        for s in &u.sections {
            attributes.extend(s.attributes.iter().cloned());
        }
        match gvls
            .iter_mut()
            .find(|g| g.guid == o.src.guid && !g.guid.is_empty())
        {
            Some(g) => g.vars.extend(members),
            None => gvls.push(Gvl {
                name: o.src.name.clone(),
                guid: o.src.guid.clone(),
                kind: o.kind,
                qualified_only,
                vars: members,
                attributes,
                synthetic: false,
            }),
        }
    }
    // IO-created variables
    let mut io_vars = Vec::new();
    for io in &app.io {
        if !io.creates_variable || io.variable.trim().is_empty() || io.variable.contains('.') {
            continue;
        }
        let ty_text = io.iec_type.clone().unwrap_or_default();
        let ty = if ty_text.is_empty() {
            Ty::Opaque {
                name: "?".into(),
                library: None,
            }
        } else {
            let te = parse_type_text(&ty_text);
            b.convert(&te, &HashMap::new(), &ObjCtx::library())
        };
        io_vars.push(Member {
            name: io.variable.trim().to_string(),
            ty,
            type_text: ty_text,
            section: VarKind::Global,
            constant: false,
            retain: false,
            persistent: false,
            property: None,
            attributes: Vec::new(),
            doc: io
                .description
                .clone()
                .filter(|d| !d.is_empty())
                .or_else(|| {
                    (!io.device_path.is_empty()).then(|| {
                        format!(
                            "IO {} {}",
                            io.device_path.join("/"),
                            io.parameter.clone().unwrap_or_default()
                        )
                    })
                }),
            address: io.iec_address.clone(),
            init: None,
            hidden: false,
        });
    }
    if !io_vars.is_empty() {
        gvls.push(Gvl {
            name: IO_GVL_NAME.into(),
            guid: String::new(),
            kind: ObjectKind::Gvl,
            qualified_only: false,
            vars: io_vars,
            attributes: Vec::new(),
            synthetic: true,
        });
    }

    // ---- visus
    let mut visus = Vec::new();
    for v in &app.visus {
        let mut interface = Vec::new();
        if let Some(text) = v.interface.as_deref().filter(|t| !t.trim().is_empty()) {
            let parsed = cache.get_or_parse(None, text, &opts.parse);
            if seen_objects.insert(format!("visu:{}", v.guid)) || v.guid.is_empty() {
                stats.objects += 1;
                stats.declarations += parsed.declaration_count();
                for d in &parsed.diagnostics {
                    diagnostics.push(ObjectDiagnostic {
                        app: app.name.clone(),
                        object: v.name.clone(),
                        guid: v.guid.clone(),
                        diagnostic: d.clone(),
                    });
                }
            }
            let ctx = ObjCtx {
                guid: v.guid.clone(),
                name: v.name.clone(),
            };
            for u in &parsed.units {
                let vars: Vec<_> = u
                    .sections
                    .iter()
                    .flat_map(|s| {
                        s.vars
                            .iter()
                            .map(move |x| (s.kind, s.constant, s.retain, s.persistent, x))
                    })
                    .collect();
                interface.extend(b.convert_vars(vars.into_iter(), &HashMap::new(), &ctx, false));
            }
        }
        visus.push(VisuModel {
            name: v.name.clone(),
            guid: v.guid.clone(),
            size: v.size,
            is_start: v.is_start,
            interface,
        });
    }

    // ---- EXTENDS resolution with cycle detection
    b.resolve_extends();

    // ---- functions
    let mut functions = HashMap::new();
    for li in 0..b.libs.len() {
        let Some(ci) = b.libs[li].catalog else {
            continue;
        };
        for f in &catalog.libraries[ci].functions {
            let ctx = ObjCtx::library();
            let rt = b.convert(&parse_type_text(&f.return_type), &HashMap::new(), &ctx);
            let params = f
                .params
                .iter()
                .map(|p| {
                    let t = b.convert(&parse_type_text(&p.ty), &HashMap::new(), &ctx);
                    (p.name.clone(), t)
                })
                .collect();
            let sig = FunctionSig {
                name: f.name.clone(),
                return_type: rt,
                params,
                doc: f.doc.clone(),
            };
            functions.insert(
                format!("{}.{}", b.libs[li].namespace, f.name).to_ascii_lowercase(),
                sig.clone(),
            );
            if !b.libs[li].qualified_only {
                functions.insert(f.name.to_ascii_lowercase(), sig);
            }
        }
    }
    for d in &b.reg.defs {
        if d.kind == DefKind::Function
            && let Origin::Project { .. } = d.origin
        {
            functions.insert(
                d.name.to_ascii_lowercase(),
                FunctionSig {
                    name: d.name.clone(),
                    return_type: d.return_type.clone().unwrap_or(Ty::Opaque {
                        name: "?".into(),
                        library: None,
                    }),
                    params: d
                        .members
                        .iter()
                        .filter(|m| m.section == VarKind::Input)
                        .map(|m| (m.name.clone(), m.ty.clone()))
                        .collect(),
                    doc: d.doc.clone(),
                },
            );
        }
    }

    // ---- roots
    let programs: Vec<TypeId> = (0..b.reg.defs.len())
        .filter(|i| b.reg.defs[*i].kind == DefKind::Program)
        .collect();
    let mut roots: HashMap<String, Vec<RootRef>> = HashMap::new();
    let mut add = |name: &str, r: RootRef| {
        let v = roots.entry(name.to_ascii_lowercase()).or_default();
        if !v.contains(&r) {
            v.push(r);
        }
    };
    for p in &programs {
        add(&b.reg.defs[*p].name, RootRef::Program(*p));
    }
    for (gi, g) in gvls.iter().enumerate() {
        add(&g.name, RootRef::Gvl(gi));
    }
    for (gi, g) in gvls.iter().enumerate() {
        if g.qualified_only {
            continue;
        }
        for (vi, v) in g.vars.iter().enumerate() {
            add(&v.name, RootRef::GlobalVar(gi, vi));
        }
    }
    for (li, l) in b.libs.iter().enumerate() {
        add(&l.namespace, RootRef::Library(li));
        if let Some(p) = &l.placeholder
            && !p.eq_ignore_ascii_case(&l.namespace)
        {
            add(p, RootRef::Library(li));
        }
    }
    for (id, d) in b.reg.defs.iter().enumerate() {
        if d.origin == Origin::Inline || d.kind == DefKind::Program {
            continue;
        }
        let lib_qualified = d.namespace.as_ref().is_some_and(|ns| {
            b.libs
                .iter()
                .any(|l| l.namespace == *ns && l.qualified_only)
        });
        if !lib_qualified {
            add(&d.name, RootRef::Type(id));
        }
        if d.kind == DefKind::Enum && !d.qualified_only() && !lib_qualified {
            for (vi, v) in d.enum_values.iter().enumerate() {
                add(&v.name, RootRef::EnumValue(id, vi));
            }
        }
    }

    stats.types_resolved += b.stats_resolved;
    stats.types_library_opaque += b.stats_lib;
    stats.types_unresolved += b.stats_unresolved;
    diagnostics.append(&mut b.diags);

    AppModel {
        name: app.name.clone(),
        guid: app.guid.clone(),
        tree_path: app.tree_path.clone(),
        active: app.active,
        registry: b.reg,
        programs,
        gvls,
        visus,
        libraries: b.libs,
        functions,
        roots,
    }
}

fn kind_word(k: UnitKind) -> &'static str {
    match k {
        UnitKind::Method => "METHOD",
        UnitKind::Property => "PROPERTY",
        UnitKind::Action => "ACTION",
        UnitKind::Getter => "GET",
        UnitKind::Setter => "SET",
        _ => "declaration",
    }
}

/// `VAR CONSTANT` values of a unit, for array bounds inside the same POU.
fn local_consts(u: &DeclUnit) -> HashMap<String, Expr> {
    let mut m = HashMap::new();
    for (s, v) in u.vars() {
        if s.constant
            && let Some(e) = &v.init_expr
        {
            m.insert(v.name.text.to_ascii_lowercase(), e.clone());
        }
    }
    m
}

/// Parses a type text such as `ARRAY[1..3] OF INT` (used for catalogue entries and IO types).
pub fn parse_type_text(text: &str) -> TypeExpr {
    let decl = format!("VAR x : {text}; END_VAR");
    let p = crate::parser::parse_declaration(&decl);
    p.units
        .first()
        .and_then(|u| u.sections.first())
        .and_then(|s| s.vars.first())
        .map(|v| v.ty.clone())
        .unwrap_or(TypeExpr::Error(Span::default()))
}

/// Context for diagnostics while converting an object's types.
struct ObjCtx {
    guid: String,
    name: String,
}

impl ObjCtx {
    fn of(o: &ObjEntry) -> Self {
        ObjCtx {
            guid: o.src.guid.clone(),
            name: o.src.name.clone(),
        }
    }
    fn library() -> Self {
        ObjCtx {
            guid: String::new(),
            name: "<catalogue>".into(),
        }
    }
}

const GENERIC_TYPES: &[&str] = &[
    "ANY",
    "ANY_NUM",
    "ANY_INT",
    "ANY_REAL",
    "ANY_BIT",
    "ANY_STRING",
    "ANY_DATE",
    "ANY_ELEMENTARY",
    "ANY_DERIVED",
    "ANY_MAGNITUDE",
    "ANY_SIGNED",
    "ANY_UNSIGNED",
    "ANY_DURATION",
    "ANY_CHAR",
    "ANY_CHARS",
    "ANY_TYPE",
    "CHAR",
    "WCHAR",
];

impl Builder<'_> {
    fn diag(&mut self, o: &ObjEntry, d: Diagnostic) {
        self.diags.push(ObjectDiagnostic {
            app: self.app_name.clone(),
            object: o.src.name.clone(),
            guid: o.src.guid.clone(),
            diagnostic: d,
        });
    }

    fn diag_ctx(&mut self, ctx: &ObjCtx, d: Diagnostic) {
        self.diags.push(ObjectDiagnostic {
            app: self.app_name.clone(),
            object: ctx.name.clone(),
            guid: ctx.guid.clone(),
            diagnostic: d,
        });
    }

    fn declare(
        &mut self,
        name: &str,
        kind: DefKind,
        o: &ObjEntry,
        doc: Option<String>,
        attributes: Vec<Attribute>,
    ) -> TypeId {
        if let Some(existing) = self
            .reg
            .by_name(name)
            .iter()
            .copied()
            .find(|id| matches!(self.reg.defs[*id].origin, Origin::Project { .. }))
        {
            let same_obj = matches!(&self.reg.defs[existing].origin, Origin::Project { guid, .. } if *guid == o.src.guid && !guid.is_empty());
            if !same_obj {
                self.diag(
                    o,
                    Diagnostic::warning(
                        DiagCode::DuplicateDefinition,
                        Span::default(),
                        format!("'{name}' is defined more than once; the first definition is used"),
                    ),
                );
            }
        }
        let mut d = TypeDef::new(
            name,
            kind,
            Origin::Project {
                guid: o.src.guid.clone(),
                path: o.src.tree_path.join("/"),
            },
        );
        d.doc = doc;
        d.attributes = attributes;
        let id = self.reg.add(d);
        // project types are looked up before library types
        let TypeRegistry { defs, by_name, .. } = &mut self.reg;
        if let Some(v) = by_name.get_mut(&name.to_ascii_lowercase()) {
            v.sort_by_key(|i| (!matches!(defs[*i].origin, Origin::Project { .. }), *i));
        }
        id
    }

    /// The project definition named `name` declared by object `guid` (or the first one).
    fn project_def(&self, name: &str, guid: &str) -> Option<TypeId> {
        let ids = self.reg.by_name(name);
        ids.iter()
            .copied()
            .find(|id| matches!(&self.reg.defs[*id].origin, Origin::Project { guid: g, .. } if g == guid))
            .or_else(|| {
                ids.iter()
                    .copied()
                    .find(|id| matches!(self.reg.defs[*id].origin, Origin::Project { .. }))
            })
    }

    fn fold_enums(&mut self) {
        let ids: Vec<TypeId> = self.enum_exprs.keys().copied().collect();
        for id in ids {
            let exprs = self.enum_exprs[&id].clone();
            let mut prev: Option<i64> = None;
            for (i, e) in exprs.iter().enumerate() {
                let v = match e {
                    Some(e) => self.fold(e, &HashMap::new(), 0),
                    None => Some(prev.map_or(0, |p| p + 1)),
                };
                self.reg.defs[id].enum_values[i].value = v;
                prev = v.or(prev.map(|p| p + 1));
            }
        }
    }

    /// Folds a constant integer expression.
    fn fold(&self, e: &Expr, locals: &HashMap<String, Expr>, depth: usize) -> Option<i64> {
        fold_int(e, depth, &|path, d| self.lookup_const(path, locals, d))
    }

    fn lookup_const(
        &self,
        path: &str,
        locals: &HashMap<String, Expr>,
        depth: usize,
    ) -> Option<i64> {
        let key = path.to_ascii_lowercase();
        if let Some(e) = locals.get(&key) {
            return self.fold(e, locals, depth);
        }
        if let Some(e) = self.consts.get(&key) {
            return self.fold(e, &HashMap::new(), depth);
        }
        // enum value `E.A`
        if let Some((ty, val)) = key.rsplit_once('.') {
            let ty_name = ty.rsplit('.').next().unwrap_or(ty);
            for id in self.reg.by_name(ty_name) {
                let d = &self.reg.defs[*id];
                if d.kind != DefKind::Enum {
                    continue;
                }
                if let Some(v) = d
                    .enum_values
                    .iter()
                    .position(|v| v.name.eq_ignore_ascii_case(val))
                {
                    if let Some(x) = d.enum_values[v].value {
                        return Some(x);
                    }
                    let exprs = self.enum_exprs.get(id)?;
                    // value not folded yet: fold it now (previous implicit values count up)
                    let mut prev = None;
                    for (i, ex) in exprs.iter().enumerate().take(v + 1) {
                        let cur = match ex {
                            Some(ex) => self.fold(ex, &HashMap::new(), depth + 1),
                            None => Some(prev.map_or(0, |p: i64| p + 1)),
                        };
                        if i == v {
                            return cur;
                        }
                        prev = cur.or(prev.map(|p| p + 1));
                    }
                }
            }
        }
        None
    }

    fn lib_by_namespace(&self, ns: &str) -> Option<usize> {
        self.libs.iter().position(|l| {
            l.namespace.eq_ignore_ascii_case(ns)
                || l.placeholder
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(ns))
                || l.title.eq_ignore_ascii_case(ns)
        })
    }

    fn convert_vars<'v>(
        &mut self,
        vars: impl Iterator<Item = (VarKind, bool, bool, bool, &'v VarDecl)>,
        locals: &HashMap<String, Expr>,
        ctx: &ObjCtx,
        hide_locals: bool,
    ) -> Vec<Member> {
        let mut out = Vec::new();
        for (section, constant, retain, persistent, v) in vars {
            let ty = self.convert(&v.ty, locals, ctx);
            let hidden = find_attr(&v.attributes, "hide").is_some()
                || find_attr(&v.attributes, "conditionalshow").is_some()
                || (hide_locals && matches!(section, VarKind::Var | VarKind::Stat | VarKind::Temp));
            out.push(Member {
                name: v.name.text.clone(),
                ty,
                type_text: v.ty.to_string(),
                section,
                constant,
                retain,
                persistent,
                property: None,
                attributes: v.attributes.clone(),
                doc: v.doc.clone(),
                address: v.address.clone(),
                init: v.init.clone(),
                hidden,
            });
        }
        out
    }

    fn convert(&mut self, te: &TypeExpr, locals: &HashMap<String, Expr>, ctx: &ObjCtx) -> Ty {
        match te {
            TypeExpr::Named { name, .. } => self.convert_named(name, ctx),
            TypeExpr::String { wide, len, span } => {
                let len = len.as_ref().and_then(|e| {
                    let v = self.fold(e, locals, 0);
                    if v.is_none() {
                        self.diag_ctx(
                            ctx,
                            Diagnostic::info(
                                DiagCode::NonConstantBound,
                                *span,
                                format!(
                                    "string length '{}' could not be evaluated",
                                    ast::expr_text(e)
                                ),
                            ),
                        );
                    }
                    v.and_then(|v| u32::try_from(v).ok())
                });
                Ty::String { wide: *wide, len }
            }
            TypeExpr::Array { dims, elem, span } => {
                let mut ds = Vec::new();
                for d in dims {
                    match d {
                        ArrayDim::Star(_) => ds.push(Dim { lo: None, hi: None }),
                        ArrayDim::Range { lo, hi } => {
                            let l = self.fold(lo, locals, 0);
                            let h = self.fold(hi, locals, 0);
                            if l.is_none() || h.is_none() {
                                self.diag_ctx(
                                    ctx,
                                    Diagnostic::info(
                                        DiagCode::NonConstantBound,
                                        *span,
                                        format!(
                                            "array bound '{}..{}' could not be evaluated",
                                            ast::expr_text(lo),
                                            ast::expr_text(hi)
                                        ),
                                    ),
                                );
                            }
                            ds.push(Dim { lo: l, hi: h });
                        }
                    }
                }
                let e = self.convert(elem, locals, ctx);
                Ty::Array {
                    dims: ds,
                    elem: Box::new(e),
                }
            }
            TypeExpr::Pointer(t, _) => Ty::Pointer(Box::new(self.convert(t, locals, ctx))),
            TypeExpr::Reference(t, _) => Ty::Reference(Box::new(self.convert(t, locals, ctx))),
            TypeExpr::Subrange { base, lo, hi, .. } => {
                let b = Elementary::from_name(&base.text()).unwrap_or(Elementary::Dint);
                Ty::Subrange {
                    base: b,
                    lo: self.fold(lo, locals, 0),
                    hi: self.fold(hi, locals, 0),
                }
            }
            TypeExpr::Enum { values, base, .. } => {
                let mut d = TypeDef::new("<enum>", DefKind::Enum, Origin::Inline);
                d.enum_base = base.as_ref().and_then(|b| match b.as_ref() {
                    TypeExpr::Named { name, .. } => Elementary::from_name(&name.text()),
                    _ => None,
                });
                let mut prev: Option<i64> = None;
                for v in values {
                    let val = match &v.value {
                        Some(e) => self.fold(e, locals, 0),
                        None => Some(prev.map_or(0, |p| p + 1)),
                    };
                    prev = val.or(prev.map(|p| p + 1));
                    d.enum_values.push(EnumValueDef {
                        name: v.name.text.clone(),
                        value: val,
                        doc: v.doc.clone(),
                    });
                }
                self.stats_resolved += 1;
                Ty::Def(self.reg.add(d))
            }
            TypeExpr::Error(_) => Ty::Opaque {
                name: "?".into(),
                library: None,
            },
        }
    }

    fn convert_named(&mut self, name: &QualName, ctx: &ObjCtx) -> Ty {
        let parts: Vec<&str> = name.parts.iter().map(|p| p.text.as_str()).collect();
        if parts.len() == 1 {
            let n = parts[0];
            if let Some(e) = Elementary::from_name(n) {
                self.stats_resolved += 1;
                return Ty::Elem(e);
            }
            if n.eq_ignore_ascii_case("STRING") {
                return Ty::String {
                    wide: false,
                    len: None,
                };
            }
            if n.eq_ignore_ascii_case("WSTRING") {
                return Ty::String {
                    wide: true,
                    len: None,
                };
            }
            if GENERIC_TYPES.iter().any(|g| g.eq_ignore_ascii_case(n)) {
                self.stats_resolved += 1;
                return Ty::Opaque {
                    name: n.to_ascii_uppercase(),
                    library: None,
                };
            }
            let ids = self.reg.by_name(n);
            // project types first, then libraries that are not qualified-only
            let pick = ids
                .iter()
                .copied()
                .find(|id| matches!(self.reg.defs[*id].origin, Origin::Project { .. }))
                .or_else(|| {
                    ids.iter().copied().find(|id| {
                        let d = &self.reg.defs[*id];
                        d.namespace.as_ref().is_some_and(|ns| {
                            self.libs
                                .iter()
                                .any(|l| l.namespace == *ns && !l.qualified_only)
                        })
                    })
                })
                .or_else(|| ids.first().copied());
            if let Some(id) = pick {
                self.stats_resolved += 1;
                return Ty::Def(id);
            }
            // a referenced, non-qualified-only library without catalogue entry may provide it
            if self
                .libs
                .iter()
                .any(|l| l.referenced && l.catalog.is_none() && !l.qualified_only)
            {
                self.stats_lib += 1;
                self.diag_ctx(
                    ctx,
                    Diagnostic::info(
                        DiagCode::LibraryTypeOpaque,
                        name.span,
                        format!("type '{n}' is not declared in the project; assumed to come from a library without catalogue entry (opaque)"),
                    ),
                );
                return Ty::Opaque {
                    name: n.to_string(),
                    library: None,
                };
            }
            self.stats_unresolved += 1;
            self.diag_ctx(
                ctx,
                Diagnostic::warning(
                    DiagCode::UnresolvedType,
                    name.span,
                    format!("unknown type '{n}' (treated as opaque)"),
                ),
            );
            return Ty::Opaque {
                name: n.to_string(),
                library: None,
            };
        }
        // qualified: namespace.Type (possibly nested namespaces: take the first as library)
        let ns = parts[0];
        let tname = parts[parts.len() - 1];
        if let Some(li) = self.lib_by_namespace(ns) {
            let lib_ns = self.libs[li].namespace.clone();
            if let Some(id) = self.reg.by_qualified(&lib_ns, tname) {
                self.stats_resolved += 1;
                return Ty::Def(id);
            }
            self.stats_lib += 1;
            return Ty::Opaque {
                name: name.text(),
                library: Some(lib_ns),
            };
        }
        // `Application.TypeName` or other qualification of a project type
        if let Some(id) = self
            .reg
            .by_name(tname)
            .iter()
            .copied()
            .find(|id| matches!(self.reg.defs[*id].origin, Origin::Project { .. }))
            && (ns.eq_ignore_ascii_case(&self.app_name) || parts.len() == 2 && self.libs.is_empty())
        {
            self.stats_resolved += 1;
            return Ty::Def(id);
        }
        // namespace of a transitive library dependency (not in the Library Manager)
        if self
            .libs
            .iter()
            .any(|l| l.referenced && l.catalog.is_none())
        {
            self.stats_lib += 1;
            self.diag_ctx(
                ctx,
                Diagnostic::info(
                    DiagCode::LibraryTypeOpaque,
                    name.span,
                    format!(
                        "'{ns}' is not a referenced library namespace; '{}' is assumed to come from a library dependency (opaque)",
                        name.text()
                    ),
                ),
            );
            return Ty::Opaque {
                name: name.text(),
                library: Some(ns.to_string()),
            };
        }
        self.stats_unresolved += 1;
        self.diag_ctx(
            ctx,
            Diagnostic::warning(
                DiagCode::UnresolvedType,
                name.span,
                format!(
                    "unknown type '{}': '{ns}' is not a referenced library (treated as opaque)",
                    name.text()
                ),
            ),
        );
        Ty::Opaque {
            name: name.text(),
            library: None,
        }
    }

    fn resolve_extends(&mut self) {
        let n = self.reg.defs.len();
        for id in 0..n {
            let names = self.reg.defs[id].extends_names.clone();
            let mut bases = Vec::new();
            for bn in names {
                let parts: Vec<&str> = bn.split('.').collect();
                let found = if parts.len() == 1 {
                    let ids = self.reg.by_name(parts[0]);
                    ids.iter()
                        .copied()
                        .find(|i| {
                            *i != id && matches!(self.reg.defs[*i].origin, Origin::Project { .. })
                        })
                        .or_else(|| ids.iter().copied().find(|i| *i != id))
                } else {
                    self.lib_by_namespace(parts[0]).and_then(|li| {
                        self.reg
                            .by_qualified(&self.libs[li].namespace.clone(), parts[parts.len() - 1])
                    })
                };
                if let Some(b) = found {
                    bases.push(b);
                }
            }
            self.reg.defs[id].extends = bases;
        }
        // cycle detection: drop the back edge
        for id in 0..n {
            let mut seen = HashSet::new();
            let mut cur = vec![id];
            let mut cyclic = false;
            while let Some(t) = cur.pop() {
                if !seen.insert(t) {
                    continue;
                }
                for b in &self.reg.defs[t].extends {
                    if *b == id {
                        cyclic = true;
                    } else {
                        cur.push(*b);
                    }
                }
            }
            if cyclic {
                let name = self.reg.defs[id].name.clone();
                let (guid, path) = match &self.reg.defs[id].origin {
                    Origin::Project { guid, path } => (guid.clone(), path.clone()),
                    _ => (String::new(), String::new()),
                };
                self.diags.push(ObjectDiagnostic {
                    app: self.app_name.clone(),
                    object: if path.is_empty() { name.clone() } else { path },
                    guid,
                    diagnostic: Diagnostic::error(
                        DiagCode::InheritanceCycle,
                        Span::default(),
                        format!("EXTENDS chain of '{name}' is cyclic"),
                    ),
                });
                self.reg.defs[id].extends.clear();
            }
        }
        let _ = self.catalog;
    }
}
