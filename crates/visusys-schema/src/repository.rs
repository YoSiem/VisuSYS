//! The visual element repository of a CODESYS installation.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use visusys_archive::Node;
use visusys_archive::binary::BinaryArchive;

use crate::SchemaError;
use crate::descriptor::{self, LibraryInfo};
use crate::id::{MemberPath, property_id};
use crate::model::{
    CategoryInfo, ComplexInput, ElementSource, ElementType, EnumDef, Member, MemberKind, MemberRole,
};
use crate::panel::{self, PanelNode};
use crate::texts::TextCatalog;

/// A dotted version number (`4.10.0.0`), ordered numerically.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Version(pub Vec<u32>);

impl Version {
    /// Parses `4.10.0.0`; `None` if a part is not a number.
    pub fn parse(s: &str) -> Option<Version> {
        s.split('.')
            .map(|p| p.trim().parse().ok())
            .collect::<Option<Vec<u32>>>()
            .filter(|v| !v.is_empty())
            .map(Version)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.0.len().max(other.0.len());
        for i in 0..n {
            let a = self.0.get(i).copied().unwrap_or(0);
            let b = other.0.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        Ordering::Equal
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

/// An installed visualization profile directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInfo {
    /// Directory name (`CODESYS Visualization 4.10.0.0`).
    pub name: String,
    /// Version parsed from the last word of the name.
    pub version: Option<Version>,
    /// Directory (empty for the bundled snapshot).
    pub path: PathBuf,
}

/// The default repository root: `%ProgramData%\CODESYS\Visual Elements`.
pub fn default_visual_elements_root() -> Option<PathBuf> {
    let pd = std::env::var_os("ProgramData")?;
    Some(Path::new(&pd).join("CODESYS").join("Visual Elements"))
}

/// Lists the profiles below `<root>\profiles`, oldest first.
pub fn discover_profiles(root: &Path) -> Result<Vec<ProfileInfo>, SchemaError> {
    let dir = root.join("profiles");
    let rd = std::fs::read_dir(&dir).map_err(|e| SchemaError::io(&dir, e))?;
    let mut v: Vec<ProfileInfo> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            ProfileInfo {
                version: name.rsplit(' ').next().and_then(Version::parse),
                name,
                path: e.path(),
            }
        })
        .collect();
    v.sort_by(|a, b| a.version.cmp(&b.version).then(a.name.cmp(&b.name)));
    Ok(v)
}

/// Which profile to load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProfileSelector {
    /// The highest version (default).
    #[default]
    Newest,
    /// Exact directory name (case-insensitive).
    Name(String),
    /// Version, e.g. `4.10.0.0`.
    Version(String),
}

/// Options for [`Repository::load`].
#[derive(Clone, Debug)]
pub struct RepositoryOptions {
    /// The `Visual Elements` directory.
    pub root: PathBuf,
    /// Profile choice.
    pub profile: ProfileSelector,
    /// Also load HTML5 controls from `<root>\html5controls` (newest version
    /// of each control).
    pub html5: bool,
}

impl RepositoryOptions {
    /// Options for the default root (`None` if `%ProgramData%` is unset).
    pub fn installed() -> Option<Self> {
        Some(RepositoryOptions {
            root: default_visual_elements_root()?,
            profile: ProfileSelector::Newest,
            html5: true,
        })
    }
}

/// How an id was resolved by [`Repository::resolve`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// A member of the element type's own descriptor.
    Descriptor,
    /// An element of a dynamic array of the element type.
    ArrayElement {
        /// Array index.
        index: u32,
    },
    /// One of the synthetic members CODESYS adds to every element
    /// (see [`SYNTHETIC_MEMBERS`]).
    Synthetic,
    /// A member that only another element type's descriptor declares
    /// (legacy members kept in projects after library changes).
    OtherType {
        /// The declaring type.
        type_name: String,
    },
}

/// Result of [`Repository::resolve`].
#[derive(Clone, Debug)]
pub struct Resolved<'a> {
    /// The member (for array elements: the template member).
    pub member: &'a Member,
    /// The element type declaring the member (`None` for synthetic ones).
    pub element: Option<&'a ElementType>,
    /// Concrete path (array index substituted).
    pub path: MemberPath,
    /// How the id was found.
    pub how: Resolution,
}

/// Members that appear in projects but in no descriptor: their ids are the
/// CRC-32 of names found in the visualization plug-in.
/// `(path, IEC type, element type it was observed on or "" for all)`.
pub const SYNTHETIC_MEMBERS: &[(&str, &str, &str)] = &[
    ("__StaticElementMember", "BOOL", ""),
    (
        "__StaticElementFrameDeactivateBackgroundDrawing",
        "BOOL",
        "VisuFbFrame",
    ),
    ("m_bHeadline", "BOOL", "VisuFbGroupBox"),
    ("FirstRowIndex", "INT", "VisuFbElemTable"),
    ("@@IVisualElemDelegate", "STRING", "VisuFbElemAlarmTable"),
];

fn synthetic_members() -> Vec<Member> {
    SYNTHETIC_MEMBERS
        .iter()
        .map(|(path, ty, _)| Member {
            name: (*path).to_string(),
            path: path.parse().unwrap_or_default(),
            id: property_id(path),
            node_number: 0,
            kind: MemberKind::Leaf,
            role: MemberRole::Normal,
            iec_type: (*ty).to_string(),
            qualified_type: (*ty).to_string(),
            type_class: String::new(),
            parent: None,
            children: Vec::new(),
            label_id: None,
            description_id: None,
            category: Vec::new(),
            accepts_expression: false,
            editor_type: None,
            enum_values: Vec::new(),
            enum_label_ids: Vec::new(),
            default: None,
            visible: false,
            flags: 0,
            attributes: Vec::new(),
            library: None,
            in_template: false,
            crc_consistent: true,
        })
        .collect()
}

/// A loaded repository: all element types of one profile (plus HTML5
/// controls), complex inputs, texts, enumerations and the category map.
#[derive(Clone, Debug)]
pub struct Repository {
    /// The profile.
    pub profile: ProfileInfo,
    /// Libraries listed in `profileinfo`.
    pub libraries: Vec<LibraryInfo>,
    /// Element type names in repository order (`repositoryinfo`).
    pub element_index: Vec<String>,
    /// The category map (`repositoryinfo`).
    pub categories: Vec<CategoryInfo>,
    /// Complex inputs (`Tap`, `Toggle`).
    pub complex_inputs: Vec<ComplexInput>,
    /// All localized texts.
    pub texts: TextCatalog,
    pub(crate) elements: Vec<ElementType>,
    pub(crate) by_name: HashMap<String, usize>,
    pub(crate) enums: BTreeMap<String, EnumDef>,
    pub(crate) synthetic: Vec<Member>,
    pub(crate) global_ids: HashMap<u32, (usize, usize)>,
}

fn read_archive(path: &Path) -> Result<Node, SchemaError> {
    let bytes = std::fs::read(path).map_err(|e| SchemaError::io(path, e))?;
    BinaryArchive::parse(&bytes)
        .map(|a| a.root)
        .map_err(|source| SchemaError::Binary {
            path: path.to_path_buf(),
            source,
        })
}

impl Repository {
    /// Loads a profile from an installation.
    pub fn load(opts: &RepositoryOptions) -> Result<Self, SchemaError> {
        let profiles = discover_profiles(&opts.root)?;
        let chosen = match &opts.profile {
            ProfileSelector::Newest => profiles.last(),
            ProfileSelector::Name(n) => profiles.iter().find(|p| p.name.eq_ignore_ascii_case(n)),
            ProfileSelector::Version(v) => {
                let v = Version::parse(v);
                profiles
                    .iter()
                    .find(|p| p.version.is_some() && p.version == v)
            }
        }
        .ok_or_else(|| {
            SchemaError::Missing(format!(
                "profile {:?} in {}",
                opts.profile,
                opts.root.display()
            ))
        })?;
        let html5 = opts.html5.then(|| opts.root.join("html5controls"));
        Self::load_profile_dir(chosen.clone(), html5.as_deref())
    }

    /// Loads the newest installed profile (with HTML5 controls).
    pub fn load_installed() -> Result<Self, SchemaError> {
        let opts = RepositoryOptions::installed()
            .ok_or_else(|| SchemaError::Missing("%ProgramData% is not set".into()))?;
        Self::load(&opts)
    }

    /// Loads one profile directory and, optionally, the HTML5 controls below
    /// `html5_root`.
    pub fn load_profile_dir(
        profile: ProfileInfo,
        html5_root: Option<&Path>,
    ) -> Result<Self, SchemaError> {
        let dir = profile.path.clone();
        let mut texts = TextCatalog::new();
        let tt = dir.join("translatedtexts");
        if tt.is_file() {
            texts.add_archive(&read_archive(&tt)?);
        }
        // descriptors, decoded in parallel
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| SchemaError::io(&dir, e))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("description").is_file())
            .collect();
        dirs.sort();
        let mut elements = load_parallel(&dirs, |d| {
            let root = read_archive(&d.join("description"))?;
            Ok(descriptor::parse_element(
                &root,
                ElementSource::Profile {
                    directory: d
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                },
            ))
        })?;
        if let Some(h5) = html5_root
            && h5.is_dir()
        {
            for (company, control, version, d) in discover_html5(h5) {
                let root = read_archive(&d.join("description"))?;
                let tt = d.join("translatedtexts");
                if tt.is_file() {
                    texts.add_archive(&read_archive(&tt)?);
                }
                elements.push(descriptor::parse_element(
                    &root,
                    ElementSource::Html5 {
                        company,
                        control,
                        version,
                    },
                ));
            }
        }
        let complex_inputs = if dir.join("inputs").is_file() {
            descriptor::parse_inputs(&read_archive(&dir.join("inputs"))?)
        } else {
            Vec::new()
        };
        let (element_index, categories) = if dir.join("repositoryinfo").is_file() {
            descriptor::parse_repository_info(&read_archive(&dir.join("repositoryinfo"))?)
        } else {
            (Vec::new(), Vec::new())
        };
        let libraries = if dir.join("profileinfo").is_file() {
            descriptor::parse_profile_info(&read_archive(&dir.join("profileinfo"))?)
        } else {
            Vec::new()
        };
        Ok(Self::assemble(
            profile,
            libraries,
            element_index,
            categories,
            complex_inputs,
            texts,
            elements,
        ))
    }

    pub(crate) fn assemble(
        profile: ProfileInfo,
        libraries: Vec<LibraryInfo>,
        element_index: Vec<String>,
        categories: Vec<CategoryInfo>,
        complex_inputs: Vec<ComplexInput>,
        texts: TextCatalog,
        elements: Vec<ElementType>,
    ) -> Self {
        let mut by_name = HashMap::new();
        let mut enums = BTreeMap::new();
        let mut global_ids = HashMap::new();
        for (ei, e) in elements.iter().enumerate() {
            by_name
                .entry(e.type_name.to_ascii_lowercase())
                .or_insert(ei);
            for (mi, m) in e.members.iter().enumerate() {
                if !m.in_template && m.role != MemberRole::ArrayTemplate {
                    global_ids.entry(m.id).or_insert((ei, mi));
                }
                if m.is_enum() && !m.iec_type.is_empty() {
                    enums.entry(m.iec_type.clone()).or_insert_with(|| EnumDef {
                        name: m.iec_type.clone(),
                        values: m.enum_values.clone(),
                        label_ids: m.enum_label_ids.clone(),
                    });
                }
            }
        }
        for ci in &complex_inputs {
            for m in &ci.members {
                if m.is_enum() && !m.iec_type.is_empty() {
                    enums.entry(m.iec_type.clone()).or_insert_with(|| EnumDef {
                        name: m.iec_type.clone(),
                        values: m.enum_values.clone(),
                        label_ids: m.enum_label_ids.clone(),
                    });
                }
            }
        }
        Repository {
            profile,
            libraries,
            element_index,
            categories,
            complex_inputs,
            texts,
            elements,
            by_name,
            enums,
            synthetic: synthetic_members(),
            global_ids,
        }
    }

    /// All element types (profile elements sorted by directory, then HTML5
    /// controls).
    pub fn elements(&self) -> &[ElementType] {
        &self.elements
    }

    /// Element type by type name (`VisuFbElemButton`), case-insensitive (the
    /// corpus contains upper-case spellings such as `VISUFBELEMSIMPLE`).
    pub fn element(&self, type_name: &str) -> Option<&ElementType> {
        self.by_name
            .get(&type_name.to_ascii_lowercase())
            .map(|&i| &self.elements[i])
    }

    /// Element type by toolbox name (`Button`), case-insensitive.
    pub fn element_by_toolbox_name(&self, name: &str) -> Option<&ElementType> {
        self.elements
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// All enumerations used by members, by IEC type name.
    pub fn enums(&self) -> &BTreeMap<String, EnumDef> {
        &self.enums
    }

    /// One enumeration.
    pub fn enum_def(&self, name: &str) -> Option<&EnumDef> {
        self.enums.get(name)
    }

    /// Localized label of an enumeration value.
    pub fn enum_value_label(&self, enum_name: &str, value: &str, lang: &str) -> Option<&str> {
        let e = self.enums.get(enum_name)?;
        let i = e.values.iter().position(|v| v == value)?;
        self.texts.get(e.label_ids.get(i)?.as_deref()?, lang)
    }

    /// Complex input by name (`Tap`, `Toggle`).
    pub fn complex_input(&self, name: &str) -> Option<&ComplexInput> {
        self.complex_inputs
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// The synthetic members (see [`SYNTHETIC_MEMBERS`]).
    pub fn synthetic_members(&self) -> &[Member] {
        &self.synthetic
    }

    /// Localized label of a member.
    pub fn label(&self, member: &Member, lang: &str) -> Option<&str> {
        self.texts.get(member.label_id.as_deref()?, lang)
    }

    /// Localized description of a member.
    pub fn description(&self, member: &Member, lang: &str) -> Option<&str> {
        self.texts.get(member.description_id.as_deref()?, lang)
    }

    /// Localized label of a view category (`Simple`, `Standard`, `Expert`,
    /// `Animation`, `Colors`, …).
    pub fn category_label(&self, category: &str, lang: &str) -> Option<&str> {
        self.texts
            .get(&format!("TL_ElementProperties.{category}"), lang)
    }

    /// Resolves a property id found in a project for an element type.
    ///
    /// Order: own descriptor (including the deliberate id re-uses), dynamic
    /// array elements (`pPoints.[n].iX`, indexes below
    /// [`crate::MAX_ARRAY_INDEX`]), synthetic members, members declared only
    /// by other element types. Unknown ids return `None`; callers should
    /// keep such members verbatim.
    pub fn resolve(&self, type_name: &str, id: u32) -> Option<Resolved<'_>> {
        let elem = self.element(type_name);
        if let Some(e) = elem {
            if let Some(m) = e.member_by_id(id) {
                return Some(Resolved {
                    member: m,
                    element: Some(e),
                    path: m.path.clone(),
                    how: Resolution::Descriptor,
                });
            }
            if let Some((m, k)) = e.template_member_by_id(id) {
                return Some(Resolved {
                    member: m,
                    element: Some(e),
                    path: m.path.instantiate(&[k]).unwrap_or_else(|| m.path.clone()),
                    how: Resolution::ArrayElement { index: k },
                });
            }
        }
        if let Some(m) = self.synthetic.iter().find(|m| m.id == id) {
            return Some(Resolved {
                member: m,
                element: None,
                path: m.path.clone(),
                how: Resolution::Synthetic,
            });
        }
        let &(ei, mi) = self.global_ids.get(&id)?;
        let other = &self.elements[ei];
        let m = &other.members[mi];
        Some(Resolved {
            member: m,
            element: Some(other),
            path: m.path.clone(),
            how: Resolution::OtherType {
                type_name: other.type_name.clone(),
            },
        })
    }

    /// Id of a frame/tab-control parameter
    /// `m_References.pReferences.[k].<param>` (parameter names come from the
    /// referenced visualization's interface, not from the descriptor).
    pub fn frame_parameter_id(index: u32, param: &str) -> u32 {
        property_id(&format!("m_References.pReferences.[{index}].{param}"))
    }

    /// The Properties-panel label path of a member (ancestor labels with
    /// repeated pointer/dereference labels collapsed), e.g.
    /// `["Colors", "Normal state", "Fill color"]`.
    pub fn label_path(&self, type_name: &str, id: u32, lang: &str) -> Option<Vec<String>> {
        let r = self.resolve(type_name, id)?;
        let e = r.element?;
        let idx = e.index_of(r.member)?;
        Some(panel::label_path(e, &self.texts, idx, lang))
    }

    /// The Properties-panel tree of an element type in `lang`.
    pub fn panel(&self, type_name: &str, lang: &str) -> Option<Vec<PanelNode>> {
        Some(panel::build(self.element(type_name)?, &self.texts, lang))
    }
}

fn load_parallel<T: Send>(
    dirs: &[PathBuf],
    f: impl Fn(&Path) -> Result<T, SchemaError> + Sync,
) -> Result<Vec<T>, SchemaError> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let chunk = dirs.len().div_ceil(threads).max(1);
    let results: Vec<Result<Vec<T>, SchemaError>> = std::thread::scope(|s| {
        let handles: Vec<_> = dirs
            .chunks(chunk)
            .map(|c| s.spawn(|| c.iter().map(|d| f(d)).collect::<Result<Vec<T>, _>>()))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(SchemaError::Missing("loader thread panicked".into())))
            })
            .collect()
    });
    let mut out = Vec::with_capacity(dirs.len());
    for r in results {
        out.extend(r?);
    }
    Ok(out)
}

/// `html5controls\<company>\<control>\<version>\description`, newest version
/// per control.
fn discover_html5(root: &Path) -> Vec<(String, String, String, PathBuf)> {
    let mut out = Vec::new();
    let list = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    };
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    for company in list(root) {
        for control in list(&company) {
            let best = list(&control)
                .into_iter()
                .filter(|v| v.join("description").is_file())
                .max_by_key(|v| Version::parse(&name(v)));
            if let Some(v) = best {
                out.push((name(&company), name(&control), name(&v), v));
            }
        }
    }
    out
}
