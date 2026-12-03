//! Library catalogue: interface descriptions of library types that are not part of a
//! project's sources (CODESYS exports only library *references*).
//!
//! The built-in catalogue ([`Catalog::builtin`]) covers the IEC 61131-3 standard function
//! blocks and string functions. More libraries can be added at runtime from JSON files with
//! the same format ([`Catalog::extend_from_json`], [`Catalog::load_file`]):
//!
//! ```json
//! { "schema": "visusys.catalog/1",
//!   "libraries": [{
//!     "title": "WagoAppBuilding", "namespace": "WagoAppBuilding", "always_available": false,
//!     "types": [
//!       { "name": "FbDimmer", "kind": "function_block", "doc": "…", "extends": null,
//!         "members": [ { "name": "xOn", "type": "BOOL", "section": "input", "doc": "…" } ] },
//!       { "name": "eMode", "kind": "enum", "base": "INT",
//!         "values": [ { "name": "Off", "value": 0 }, { "name": "On" } ] },
//!       { "name": "typAlias", "kind": "alias", "target": "ARRAY[1..4] OF REAL" }
//!     ],
//!     "functions": [ { "name": "F", "return_type": "INT", "params": [] } ],
//!     "globals": [ { "name": "cMax", "type": "INT", "constant": true, "value": "10" } ] }] }
//! ```
//!
//! A catalogue library applies to a project when a library reference's title, placeholder
//! or namespace matches its `title` or `namespace` (case-insensitive), or when
//! `always_available` is set.

use crate::ast::VarKind;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Schema identifier of catalogue files.
pub const CATALOG_SCHEMA: &str = "visusys.catalog/1";

const BUILTIN_JSON: &str = include_str!("../data/iec_standard.json");

/// Kinds of catalogue types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CatalogTypeKind {
    FunctionBlock,
    Struct,
    Union,
    Enum,
    Alias,
    Interface,
    Program,
}

/// A variable/member/parameter in a catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogVar {
    /// Name.
    pub name: String,
    /// ST type text (parsed with the declaration parser, e.g. `ARRAY[1..3] OF INT`).
    #[serde(rename = "type")]
    pub ty: String,
    /// Section (`input`, `output`, `in_out`, `var`, …). Defaults to `var`.
    #[serde(default = "default_section")]
    pub section: VarKind,
    /// Documentation.
    #[serde(default)]
    pub doc: Option<String>,
    /// Read-only constant.
    #[serde(default)]
    pub constant: bool,
    /// Constant value text.
    #[serde(default)]
    pub value: Option<String>,
}

fn default_section() -> VarKind {
    VarKind::Var
}

/// An enum value in a catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogEnumValue {
    /// Name.
    pub name: String,
    /// Numeric value.
    #[serde(default)]
    pub value: Option<i64>,
    /// Documentation.
    #[serde(default)]
    pub doc: Option<String>,
}

/// A type in a catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogType {
    /// Name (unqualified).
    pub name: String,
    /// Kind.
    pub kind: CatalogTypeKind,
    /// Documentation.
    #[serde(default)]
    pub doc: Option<String>,
    /// Base type name for FBs/structs/interfaces.
    #[serde(default)]
    pub extends: Option<String>,
    /// Members (FB variables, struct fields, interface properties).
    #[serde(default)]
    pub members: Vec<CatalogVar>,
    /// Enum values.
    #[serde(default)]
    pub values: Vec<CatalogEnumValue>,
    /// Enum base type.
    #[serde(default)]
    pub base: Option<String>,
    /// Alias target type text.
    #[serde(default)]
    pub target: Option<String>,
}

/// A function in a catalogue (used for expression type inference).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogFunction {
    /// Name.
    pub name: String,
    /// Return type text.
    pub return_type: String,
    /// Parameters.
    #[serde(default)]
    pub params: Vec<CatalogVar>,
    /// Documentation.
    #[serde(default)]
    pub doc: Option<String>,
}

/// One library in a catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogLibrary {
    /// Library title as in `Title, Version (Vendor)`.
    pub title: String,
    /// Default namespace.
    pub namespace: String,
    /// Available even when the project does not reference it.
    #[serde(default)]
    pub always_available: bool,
    /// Free-text provenance.
    #[serde(default)]
    pub source: Option<String>,
    /// Types.
    #[serde(default)]
    pub types: Vec<CatalogType>,
    /// Functions.
    #[serde(default)]
    pub functions: Vec<CatalogFunction>,
    /// Global variables and constants.
    #[serde(default)]
    pub globals: Vec<CatalogVar>,
}

/// Documentation of an elementary type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElementaryDoc {
    /// Type name.
    pub name: String,
    /// Documentation.
    pub doc: String,
}

/// A catalogue file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogFile {
    /// Must be `visusys.catalog/1`.
    pub schema: String,
    /// Libraries.
    #[serde(default)]
    pub libraries: Vec<CatalogLibrary>,
    /// Elementary type docs.
    #[serde(default)]
    pub elementary: Vec<ElementaryDoc>,
}

/// Errors loading a catalogue.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    /// File could not be read.
    #[error("cannot read catalogue {path}: {source}")]
    Io {
        /// Path.
        path: String,
        /// Cause.
        source: std::io::Error,
    },
    /// JSON is malformed.
    #[error("catalogue is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Wrong schema.
    #[error("catalogue schema '{0}' is not supported (expected '{CATALOG_SCHEMA}')")]
    Schema(String),
}

/// A set of library descriptions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    /// Libraries (later entries override earlier ones with the same title).
    pub libraries: Vec<CatalogLibrary>,
    /// Elementary type documentation.
    pub elementary: Vec<ElementaryDoc>,
}

impl Catalog {
    /// Empty catalogue (no standard library!).
    pub fn empty() -> Self {
        Catalog::default()
    }

    /// The built-in catalogue (IEC standard FBs and string functions).
    pub fn builtin() -> Self {
        let mut c = Catalog::empty();
        c.extend_from_json(BUILTIN_JSON)
            .expect("built-in catalogue is valid");
        c
    }

    /// Adds the libraries of a catalogue JSON text. A library with an existing title replaces it.
    pub fn extend_from_json(&mut self, json: &str) -> Result<(), CatalogError> {
        let file: CatalogFile = serde_json::from_str(json)?;
        if file.schema != CATALOG_SCHEMA {
            return Err(CatalogError::Schema(file.schema));
        }
        for lib in file.libraries {
            self.libraries
                .retain(|l| !l.title.eq_ignore_ascii_case(&lib.title));
            self.libraries.push(lib);
        }
        for e in file.elementary {
            self.elementary
                .retain(|x| !x.name.eq_ignore_ascii_case(&e.name));
            self.elementary.push(e);
        }
        Ok(())
    }

    /// Loads and adds a catalogue file.
    pub fn load_file(&mut self, path: &Path) -> Result<(), CatalogError> {
        let text = std::fs::read_to_string(path).map_err(|e| CatalogError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        self.extend_from_json(&text)
    }

    /// Finds a library by title or namespace.
    pub fn library(&self, name: &str) -> Option<&CatalogLibrary> {
        self.libraries
            .iter()
            .find(|l| l.title.eq_ignore_ascii_case(name) || l.namespace.eq_ignore_ascii_case(name))
    }

    /// Documentation of an elementary type.
    pub fn elementary_doc(&self, name: &str) -> Option<&str> {
        self.elementary
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .map(|e| e.doc.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_has_standard_fbs() {
        let c = Catalog::builtin();
        let std = c.library("Standard").unwrap();
        for n in [
            "TON", "TOF", "TP", "RTC", "R_TRIG", "F_TRIG", "CTU", "CTD", "CTUD", "SR", "RS",
        ] {
            assert!(std.types.iter().any(|t| t.name == n), "{n}");
        }
        assert!(std.functions.iter().any(|f| f.name == "LEN"));
        assert!(c.elementary_doc("time").is_some());
    }

    #[test]
    fn extension_replaces_and_checks_schema() {
        let mut c = Catalog::builtin();
        let err = c.extend_from_json(r#"{"schema":"other/1"}"#).unwrap_err();
        assert!(matches!(err, CatalogError::Schema(_)));
        c.extend_from_json(
            r#"{"schema":"visusys.catalog/1","libraries":[{"title":"WagoAppBuilding","namespace":"WagoAppBuilding",
               "types":[{"name":"FbX","kind":"function_block","members":[{"name":"xOn","type":"BOOL","section":"input"}]}]}]}"#,
        )
        .unwrap();
        assert!(c.library("wagoappbuilding").is_some());
        assert_eq!(c.libraries.len(), 2);
    }
}
