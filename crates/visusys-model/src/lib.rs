//! # visusys-model
//!
//! The document model of VisuSYS, an editor for CODESYS 3.5 visualizations
//! (3.5.22.30+, Visualization profile 4.10).
//!
//! **The archive tree is the source of truth.** Every [`Element`] owns its
//! CODESYS element object (member list + trailer) losslessly; the typed
//! layer ([`props`], [`value`], [`access`]) is a *view* that reads and writes
//! that tree through the schema (`visusys-schema`). Unknown members,
//! element types and action classes survive every operation untouched.
//!
//! * [`Document`] → [`Page`]s → element tree (z-order, stable [`ElemId`]s).
//! * [`props`]: generic `get` / `set` / `reset_to_default` / `is_set`.
//! * [`ops`]: undoable operations (insert, delete, move, resize, rotate,
//!   set property, reorder, group/ungroup, duplicate, rename, pages, paste,
//!   expression rewrite); every change reports its dirty region.
//! * [`clipboard`], [`native`], [`project`]: interchange with the CODESYS
//!   clipboard, native `.export` / project-view XML and the `.visusys`
//!   project file.
//! * [`panel`]: the Properties-panel model for a selection.
//! * [`templates`]: IDE-default elements for every toolbox entry.
//! * [`geometry`]: frames, rotation, hit-testing, picking.
//!
//! See `docs/model.md` for architecture, invariants and coordinate rules.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod access;
pub mod actions;
mod batch;
pub mod clipboard;
pub mod document;
pub mod element;
mod error;
pub mod frames;
pub mod geometry;
pub mod ids;
pub mod jsontree;
pub mod native;
pub mod ops;
pub mod page;
pub mod pages;
pub mod panel;
pub mod project;
pub mod props;
pub mod templates;
pub mod tree;
pub mod value;

pub use document::{ChangeReport, Dirty, Document, NativeSource, ProjectSettings, Tx};
pub use element::{EditorMeta, Element};
pub use error::{ModelError, Result};
pub use geometry::{Point, PointF, Rect, RectF};
pub use ops::ZOrder;
pub use page::{Background, ElemId, Guide, Page, PageId, PageMeta, PickMode, UsageType};
pub use props::{PropKey, PropKind};
pub use templates::{TemplateEntry, TemplateStore};
pub use tree::{Form, GuidGen};
pub use value::{ColorValue, FontValue, Gradient, IntWidth, PropValue};

pub use visusys_archive;
pub use visusys_schema;
