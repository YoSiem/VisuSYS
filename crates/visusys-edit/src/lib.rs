//! # visusys-edit
//!
//! The productivity layer of VisuSYS: pure, UI-independent editing
//! algorithms over the [`visusys_model`] document. The GUI and the CLI call
//! them; nothing here draws, reads input devices or touches files.
//!
//! **Plans.** Every command is a pure function of the document, a
//! selection and its parameters that returns a [`Plan`]: a list of model
//! operations ([`Op`]) applied by [`Plan::apply`] as **one undo step**. The
//! plan itself is the preview: [`Plan::geometry_preview`] gives the
//! would-be frames, [`Plan::summary`] the "N elements, M bindings will
//! change" counts, without mutating anything. A command that would change
//! nothing returns [`EditError::NoOp`] with a human-readable reason.
//!
//! Modules:
//!
//! * [`arrange`] — align, distribute, spacing, same size, grid pack, centre,
//!   flip, swap, tidy-up, z-order.
//! * [`snap`] — the interactive snapping engine (edges, centres, page,
//!   guides, grid, equal spacing, same size) with guide lines and distance
//!   labels.
//! * [`duplicate`] — duplicate with offset and array/grid duplicate with
//!   per-copy binding and text rewriting, preview table and validation.
//! * [`find`] — find & replace in bindings (symbol-aware, plain, regex),
//!   texts, names, image ids and style names.
//! * [`lint`] — the binding validation / lint engine with stable rule ids
//!   and auto-fixes.
//! * [`generate`] — faceplates from FB/STRUCT types, value rows, button and
//!   navigation bars, array grids, composite buttons.
//! * [`responsive`], [`style`], [`text`] — anchoring expressions, style
//!   tokens and format painter, text extraction/re-application.
//! * [`bindings`] — enumerating and rewriting every expression of an
//!   element (members, frame parameters, input actions, Tap/Toggle).
//!
//! Conventions: integer pixel geometry exactly like CODESYS (the frame
//! centre is `x + w/2`), deterministic tie-breaking (position, then
//! z-order), rotation-aware bounds for arranging, group children handled
//! through the model's coordinate rules, and locked or hidden elements
//! (editor metadata) are never touched. No function panics on any input.
//!
//! See `docs/editing-tools.md` for the user-facing description of every
//! command, generator and lint rule.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod arrange;
pub mod bindings;
pub mod duplicate;
mod error;
pub mod find;
pub mod generate;
pub mod lint;
mod plan;
pub mod responsive;
pub mod scope;
pub mod scoped;
pub mod snap;
pub mod style;
pub mod text;

pub use error::{EditError, EditResult};
pub use plan::{Applied, GeometryChange, Op, Plan, Summary};
pub use scope::Scope;

pub use visusys_model;
pub use visusys_symbols;
