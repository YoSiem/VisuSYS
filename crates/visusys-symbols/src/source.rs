//! Raw project description — the in-memory form of `symbols.json` (schema `visusys.symbols/1`).
//!
//! Both loaders ([`crate::load_symbols_json`] and [`crate::load_cts_folder`]) produce a
//! [`ProjectSource`]; [`crate::SymbolModel::build`] turns it into a typed model.
//! See `docs/symbols-json.md` for the field-by-field specification.
//!
//! Deserialisation is lenient: unknown fields are ignored, every field except `schema`
//! is optional, and `null` is accepted wherever a default exists.

use serde::{Deserialize, Deserializer, Serialize};

/// The schema identifier this crate reads and writes.
pub const SCHEMA_ID: &str = "visusys.symbols/1";

fn nd<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Root of `symbols.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProjectSource {
    /// Must be `"visusys.symbols/1"`.
    #[serde(default, deserialize_with = "nd")]
    pub schema: String,
    /// Producer of the file.
    #[serde(default)]
    pub generator: Option<Generator>,
    /// UTC timestamp, ISO 8601.
    #[serde(default)]
    pub generated_utc: Option<String>,
    /// IDE that produced the file.
    #[serde(default)]
    pub ide: Option<IdeInfo>,
    /// Project file information.
    #[serde(default, deserialize_with = "nd")]
    pub project: ProjectInfo,
    /// Applications (each PLC application of the project).
    #[serde(default, deserialize_with = "nd")]
    pub applications: Vec<ApplicationSource>,
    /// Objects of the POUs view (project-level, visible in every application).
    #[serde(default, deserialize_with = "nd")]
    pub project_pool: PoolSource,
    /// Problems the producer ran into.
    #[serde(default, deserialize_with = "nd")]
    pub diagnostics: Vec<SourceDiagnostic>,
}

/// `generator` object.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Generator {
    /// Producer name, e.g. `visusys-codesys`.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// Producer version.
    #[serde(default, deserialize_with = "nd")]
    pub version: String,
}

/// `ide` object.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct IdeInfo {
    /// Path of `CODESYS.exe`.
    #[serde(default)]
    pub exe: Option<String>,
    /// IDE version, e.g. `3.5.22.30`.
    #[serde(default)]
    pub version: Option<String>,
    /// Process id.
    #[serde(default)]
    pub pid: Option<u64>,
    /// UI language, e.g. `de-DE`.
    #[serde(default)]
    pub ui_language: Option<String>,
}

/// `project` object.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProjectInfo {
    /// Project file path.
    #[serde(default)]
    pub path: Option<String>,
    /// Project name.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// Unsaved changes in the IDE.
    #[serde(default, deserialize_with = "nd")]
    pub dirty: bool,
}

/// One application.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ApplicationSource {
    /// Object GUID.
    #[serde(default, deserialize_with = "nd")]
    pub guid: String,
    /// Application name.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// Path in the device tree.
    #[serde(default, deserialize_with = "nd")]
    pub tree_path: Vec<String>,
    /// Active application.
    #[serde(default, deserialize_with = "nd")]
    pub active: bool,
    /// Library references of the application's Library Manager.
    #[serde(default, deserialize_with = "nd")]
    pub libraries: Vec<LibraryRef>,
    /// Text-bearing objects (POUs, GVLs, DUTs, …).
    #[serde(default, deserialize_with = "nd")]
    pub objects: Vec<ObjectSource>,
    /// Visualizations with their interface declaration.
    #[serde(default, deserialize_with = "nd")]
    pub visus: Vec<VisuSource>,
    /// IO mappings.
    #[serde(default, deserialize_with = "nd")]
    pub io: Vec<IoEntry>,
    /// Tasks.
    #[serde(default, deserialize_with = "nd")]
    pub tasks: Vec<TaskSource>,
}

/// One library reference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LibraryRef {
    /// As shown in the Library Manager, e.g. `Standard, * (System)`.
    #[serde(default, deserialize_with = "nd")]
    pub display: String,
    /// Placeholder name, if referenced through a placeholder.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Effective resolution, e.g. `Standard, 3.5.17.0 (System)`.
    #[serde(default)]
    pub resolved: Option<String>,
    /// Namespace used to qualify the library's symbols.
    #[serde(default)]
    pub namespace: Option<String>,
    /// Symbols must be qualified with the namespace.
    #[serde(default, deserialize_with = "nd")]
    pub qualified_only: bool,
    /// System library (added automatically).
    #[serde(default, deserialize_with = "nd")]
    pub system: bool,
}

impl LibraryRef {
    /// Library title: the part before the first `,` of `resolved`, `display` or the placeholder.
    pub fn title(&self) -> String {
        let src = self
            .resolved
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(Some(self.display.as_str()).filter(|s| !s.is_empty()))
            .or(self.placeholder.as_deref())
            .unwrap_or("");
        src.split(',').next().unwrap_or("").trim().to_string()
    }

    /// Namespace, defaulting to the placeholder or the title.
    pub fn effective_namespace(&self) -> String {
        self.namespace
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| self.placeholder.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| self.title())
    }
}

/// Object kind (derived from the type GUID by the producer).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum ObjectKind {
    PouProgram,
    PouFb,
    PouFunction,
    Method,
    Property,
    Accessor,
    Action,
    Transition,
    Itf,
    ItfMethod,
    ItfProperty,
    Gvl,
    PersistentGvl,
    TaskLocalGvl,
    Nvl,
    Dut,
    Visu,
    Folder,
    Device,
    Task,
    Libman,
    TextList,
    ImagePool,
    /// Anything else, including kinds added in later producer versions.
    #[default]
    #[serde(other)]
    Other,
}

impl ObjectKind {
    /// Maps a CODESYS object type GUID to a kind (POU subkind needs the declaration).
    pub fn from_type_guid(guid: &str) -> ObjectKind {
        let g = guid
            .trim_matches(|c| c == '{' || c == '}')
            .to_ascii_lowercase();
        match g.as_str() {
            "6f9dac99-8de1-4efc-8465-68ac443b7d08" => ObjectKind::PouProgram, // refined later
            "f8a58466-d7f6-439f-bbb8-d4600e41d099" | "62ebfd1c-d342-43e5-8efb-f22b6d8e4a04" => {
                ObjectKind::Method
            }
            "5a3b8626-d3e9-4f37-98b5-66420063d91e" => ObjectKind::Property,
            "792f2eb6-721e-4e64-ba20-bc98351056db" | "28747452-a93d-4b34-8d05-d2c6018edd7d" => {
                ObjectKind::Accessor
            }
            "8ac092e5-3128-4e26-9e7e-11016c6684f2" => ObjectKind::Action,
            "a10c6218-cb94-436f-91c6-e1652575253d" => ObjectKind::Transition,
            "6654496c-404d-479a-aad2-8551054e5f1e" => ObjectKind::Itf,
            "f89f7675-27f1-46b3-8abb-b7da8e774ffd" => ObjectKind::ItfMethod,
            "ffbfa93a-b94d-45fc-a329-229860183b1d" => ObjectKind::Gvl,
            "261bd6e6-249c-4232-bb6f-84c2fbeef430" => ObjectKind::PersistentGvl,
            "c2cda7a9-0ba4-4146-b563-22a42fa0eb72" => ObjectKind::TaskLocalGvl,
            "722bc402-e00b-490a-8138-0a7d01b3426e" => ObjectKind::Nvl,
            "2db5746d-d284-4425-9f7f-2663a34b0ebc" => ObjectKind::Dut,
            "f18bec89-9fef-401d-9953-2f11739a6808" => ObjectKind::Visu,
            "738bea1e-99bb-4f04-90bb-a7a567e74e3a" => ObjectKind::Folder,
            "225bfe47-7336-4dbc-9419-4105a7c831fa" | "085766fd-043e-4545-8e8d-d651d56d5d3b" => {
                ObjectKind::Device
            }
            "98a2708a-9b18-4f31-82ed-a1465b24fa2d" => ObjectKind::Task,
            "adb5cb65-8e1d-4a00-b70a-375ea27582f3" => ObjectKind::Libman,
            "2bef0454-1bd3-412a-ac2c-af0f31dbc40f" | "63784cbb-9ba0-45e6-9d69-babf3f040511" => {
                ObjectKind::TextList
            }
            "bb0b9044-714e-4614-ad3e-33cbdf34d16b" => ObjectKind::ImagePool,
            _ => ObjectKind::Other,
        }
    }

    /// True for kinds whose declaration contributes symbols or types.
    pub fn has_declaration(self) -> bool {
        matches!(
            self,
            ObjectKind::PouProgram
                | ObjectKind::PouFb
                | ObjectKind::PouFunction
                | ObjectKind::Method
                | ObjectKind::Property
                | ObjectKind::Accessor
                | ObjectKind::Action
                | ObjectKind::Itf
                | ObjectKind::ItfMethod
                | ObjectKind::ItfProperty
                | ObjectKind::Gvl
                | ObjectKind::PersistentGvl
                | ObjectKind::TaskLocalGvl
                | ObjectKind::Nvl
                | ObjectKind::Dut
                | ObjectKind::Other
        )
    }
}

/// One text-bearing object.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ObjectSource {
    /// Object GUID.
    #[serde(default, deserialize_with = "nd")]
    pub guid: String,
    /// Parent object GUID (owner POU for methods/properties/actions).
    #[serde(default)]
    pub parent_guid: Option<String>,
    /// CODESYS object type GUID.
    #[serde(default)]
    pub type_guid: Option<String>,
    /// Kind.
    #[serde(default, deserialize_with = "nd")]
    pub kind: ObjectKind,
    /// Object name.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// Path in the project tree (including the object name).
    #[serde(default, deserialize_with = "nd")]
    pub tree_path: Vec<String>,
    /// Owner POU name for methods/properties/actions/accessors.
    #[serde(default)]
    pub owner: Option<String>,
    /// Implementation language (`ST`, `CFC`, …).
    #[serde(default)]
    pub language: Option<String>,
    /// Object is excluded from the build.
    #[serde(default, deserialize_with = "nd")]
    pub excluded_from_build: bool,
    /// Declaration text (no implementation).
    #[serde(default)]
    pub declaration: Option<String>,
    /// Lowercase hex SHA-1 of the UTF-8 bytes of `declaration`.
    #[serde(default)]
    pub decl_sha1: Option<String>,
}

/// One visualization.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VisuSource {
    /// Object GUID.
    #[serde(default, deserialize_with = "nd")]
    pub guid: String,
    /// Visu name.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// `[width, height]` in pixels.
    #[serde(default)]
    pub size: Option<[f64; 2]>,
    /// Start visualization.
    #[serde(default, deserialize_with = "nd")]
    pub is_start: bool,
    /// Interface declaration text (`VAR_INPUT … END_VAR VAR_IN_OUT … END_VAR`).
    #[serde(default)]
    pub interface: Option<String>,
    /// File name of the native export containing the visu (relative to `symbols.json`).
    #[serde(default)]
    pub native_export: Option<String>,
}

/// One IO channel mapping.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct IoEntry {
    /// Device tree path of the module.
    #[serde(default, deserialize_with = "nd")]
    pub device_path: Vec<String>,
    /// Channel/parameter name.
    #[serde(default)]
    pub parameter: Option<String>,
    /// Mapped variable (new name or existing path).
    #[serde(default, deserialize_with = "nd")]
    pub variable: String,
    /// True if the mapping creates a new global variable.
    #[serde(default, deserialize_with = "nd")]
    pub creates_variable: bool,
    /// IEC address, e.g. `%IX2.0`.
    #[serde(default)]
    pub iec_address: Option<String>,
    /// IEC type, e.g. `BOOL`.
    #[serde(default)]
    pub iec_type: Option<String>,
    /// Channel description.
    #[serde(default)]
    pub description: Option<String>,
}

/// One task.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TaskSource {
    /// Task name.
    #[serde(default, deserialize_with = "nd")]
    pub name: String,
    /// Interval text, e.g. `t#10ms`.
    #[serde(default)]
    pub interval: Option<String>,
    /// Called POUs.
    #[serde(default, deserialize_with = "nd")]
    pub pous: Vec<String>,
}

/// `project_pool` object.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PoolSource {
    /// Objects of the POUs view.
    #[serde(default, deserialize_with = "nd")]
    pub objects: Vec<ObjectSource>,
    /// Library references of the project-level Library Manager.
    ///
    /// Optional extension (see "Deviations" in `docs/symbols-json.md`).
    #[serde(
        default,
        deserialize_with = "nd",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub libraries: Vec<LibraryRef>,
}

/// A problem reported by the producer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SourceDiagnostic {
    /// Affected object, if any.
    #[serde(default)]
    pub guid: Option<String>,
    /// Message.
    #[serde(default, deserialize_with = "nd")]
    pub message: String,
}

/// Lowercase hex SHA-1 of a declaration text (the `decl_sha1` value).
pub fn decl_sha1(text: &str) -> String {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(text.as_bytes());
    let mut s = String::with_capacity(40);
    for b in digest {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
