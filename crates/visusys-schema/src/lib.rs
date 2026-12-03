//! # visusys-schema
//!
//! Knowledge about CODESYS visualization element types and their
//! properties, read live from the CODESYS installation with a bundled
//! fallback for machines without CODESYS.
//!
//! * [`property_id`] / [`MemberPath`] — property ids are the CRC-32 of the
//!   IEC member path (`m_StaticPosition.iX` → 1649127785).
//! * [`Repository`] — the visual element repository
//!   (`%ProgramData%\CODESYS\Visual Elements\profiles\<profile>`): every
//!   element type with its member tree, labels in all installed languages,
//!   enumerations, defaults, complex inputs, categories; id resolution
//!   ([`Repository::resolve`]) and the Properties-panel view
//!   ([`Repository::panel`]).
//! * [`styles`] — installed visualization styles with base-style
//!   inheritance (colours, fonts, images, values by canonical name).
//! * [`snapshot`] — compact snapshots; profile 4.10.0.0 (English labels)
//!   and the Flat/Default style tables are embedded in the crate.
//! * [`Schema`] — convenience facade: installed data if present, else the
//!   builtin snapshot.
//!
//! Everything was learned from data files written by CODESYS (binary
//! descriptor archives, XML style definitions, project exports); nothing was
//! decompiled.
//!
//! ## Example
//!
//! ```
//! use visusys_schema::{property_id, Schema};
//!
//! let schema = Schema::load_installed_or_builtin();
//! let repo = &schema.repository;
//! let button = repo.element("VisuFbElemButton").unwrap();
//! assert_eq!(button.name, "Button");
//! let x = button.member_by_id(property_id("m_StaticPosition.iX")).unwrap();
//! assert_eq!(x.iec_type, "INT");
//! assert_eq!(repo.label_path("VisuFbElemSimple", 2812299069, "en").unwrap(),
//!            ["Colors", "Normal state", "Fill color"]);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod descriptor;
mod id;
mod model;
pub mod panel;
mod repository;
pub mod snapshot;
pub mod styles;
mod texts;

use std::path::{Path, PathBuf};

pub use descriptor::LibraryInfo;
pub use id::{MemberPath, Segment, property_id};
pub use model::{
    CategoryInfo, ComplexInput, DefaultValue, ElementSource, ElementType, EnumDef, EventInfo,
    Localized, MAX_ARRAY_INDEX, Member, MemberKind, MemberRole, localized,
};
pub use panel::PanelNode;
pub use repository::{
    ProfileInfo, ProfileSelector, Repository, RepositoryOptions, Resolution, Resolved,
    SYNTHETIC_MEMBERS, Version, default_visual_elements_root, discover_profiles,
};
pub use styles::{ResolvedStyle, StyleCatalog, StyleRef};
pub use texts::{TextCatalog, TextEntry};

/// Errors of this crate.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    /// File system error.
    #[error("{}: {source}", path.display())]
    Io {
        /// File or directory.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// A binary archive could not be decoded.
    #[error("{}: {source}", path.display())]
    Binary {
        /// File.
        path: PathBuf,
        /// Cause.
        source: visusys_archive::binary::BinaryError,
    },
    /// An XML file could not be parsed.
    #[error("{}: {source}", path.display())]
    Xml {
        /// File.
        path: PathBuf,
        /// Cause.
        source: visusys_archive::xml::XmlError,
    },
    /// Something expected was not found.
    #[error("not found: {0}")]
    Missing(String),
    /// A snapshot could not be read or written.
    #[error("snapshot: {0}")]
    Snapshot(String),
}

impl SchemaError {
    pub(crate) fn io(path: &Path, source: std::io::Error) -> Self {
        SchemaError::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

/// Where a [`Schema`] came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaSource {
    /// The CODESYS installation on this machine.
    Installed,
    /// The snapshot embedded in this crate.
    Builtin,
}

/// Element repository plus styles.
#[derive(Clone, Debug)]
pub struct Schema {
    /// The element repository.
    pub repository: Repository,
    /// Installed styles (`None` for the builtin schema or when no style
    /// directory exists).
    pub styles: Option<StyleCatalog>,
    /// Builtin resolved styles (Flat style and Default 4.10.0.0; colours and
    /// fonts only).
    pub builtin_styles: Vec<ResolvedStyle>,
    /// Origin of [`repository`](Self::repository).
    pub source: SchemaSource,
}

impl Schema {
    /// Loads the newest installed profile (with HTML5 controls) and the
    /// installed styles.
    pub fn load_installed() -> Result<Schema, SchemaError> {
        let repository = Repository::load_installed()?;
        Ok(Schema {
            repository,
            styles: StyleCatalog::installed().ok(),
            builtin_styles: snapshot::builtin_styles()?.styles,
            source: SchemaSource::Installed,
        })
    }

    /// The schema embedded in the crate (profile 4.10.0.0, English labels).
    pub fn builtin() -> Result<Schema, SchemaError> {
        Ok(Schema {
            repository: snapshot::builtin_snapshot()?.to_repository(),
            styles: None,
            builtin_styles: snapshot::builtin_styles()?.styles,
            source: SchemaSource::Builtin,
        })
    }

    /// The installed schema if CODESYS is installed, else the builtin one.
    ///
    /// # Panics
    ///
    /// Only if the embedded snapshot is corrupt, which the crate's tests
    /// rule out.
    pub fn load_installed_or_builtin() -> Schema {
        Self::load_installed()
            .or_else(|_| Self::builtin())
            .expect("the embedded schema snapshot is valid")
    }

    /// Resolves a style by name (`Flat style`) or full reference
    /// (`Flat style, 4.10.0.0 (CODESYS)`): from the installed styles if
    /// available, else from the builtin tables.
    pub fn style(&self, name_or_ref: &str) -> Option<ResolvedStyle> {
        let r = StyleRef::parse(name_or_ref);
        if let Some(cat) = &self.styles {
            let def = match &r {
                Some(r) => cat.get(r),
                None => cat.find(name_or_ref),
            };
            if let Some(d) = def {
                return cat.resolve(&d.id.clone()).ok();
            }
        }
        self.builtin_styles
            .iter()
            .find(|s| match &r {
                Some(r) => &s.id == r,
                None => s.id.name.eq_ignore_ascii_case(name_or_ref),
            })
            .cloned()
    }
}
