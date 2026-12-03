//! # visusys-symbols
//!
//! Turns the raw declarations of a CODESYS 3.5 project into a typed, searchable symbol
//! index and validates visualization binding expressions.
//!
//! Pipeline:
//!
//! 1. **Load** a [`ProjectSource`]: from `symbols.json` (schema `visusys.symbols/1`,
//!    [`load_symbols_json`]) written by the VisuSYS CODESYS script, or from a
//!    cds-text-sync folder ([`load_cts_folder`]).
//! 2. **Build** a [`SymbolModel`]: every declaration is parsed by the error-tolerant ST
//!    declaration parser ([`parser`]), types are resolved (project types, then library
//!    types from the [`Catalog`], else *opaque*), `EXTENDS` chains are followed, array
//!    bounds are constant-folded. A [`ParseCache`] keyed by `decl_sha1` makes a refresh
//!    re-parse only changed objects.
//! 3. **Index** one application ([`SymbolIndex`]): flat and hierarchical symbol list,
//!    fuzzy and member completion ([`SymbolIndex::complete`]).
//! 4. **Analyse** binding expressions ([`analyze_expression`]), **rewrite** references
//!    ([`rewrite`]) and **check format strings** ([`format`](mod@format)).
//!
//! ## Example
//!
//! ```
//! use std::sync::Arc;
//! use visusys_symbols::*;
//!
//! // A project as the CODESYS script would describe it (normally read with
//! // `load_symbols_json(path)` or `load_cts_folder(path)`).
//! let json = r#"{
//!   "schema": "visusys.symbols/1",
//!   "project": { "name": "Demo" },
//!   "applications": [{
//!     "name": "Application", "active": true,
//!     "objects": [
//!       { "guid": "1", "kind": "gvl", "name": "GVL_Visu",
//!         "declaration": "{attribute 'qualified_only'}\nVAR_GLOBAL\n  visu_rPumpeSoll : REAL; // pump setpoint\nEND_VAR\nVAR_GLOBAL CONSTANT\n  cMax : INT := 3;\nEND_VAR" },
//!       { "guid": "2", "kind": "dut", "name": "ST_Pump",
//!         "declaration": "TYPE ST_Pump : STRUCT\n  xRun : BOOL;\n  rTemp : REAL;\nEND_STRUCT\nEND_TYPE" },
//!       { "guid": "3", "kind": "pou_program", "name": "PLC_PRG",
//!         "declaration": "PROGRAM PLC_PRG\nVAR\n  aPumps : ARRAY[1..GVL_Visu.cMax] OF ST_Pump;\n  fbDelay : TON;\nEND_VAR" }
//!     ]
//!   }]
//! }"#;
//! let source = parse_symbols_json(json)?;
//!
//! let mut cache = ParseCache::default();
//! let model = Arc::new(SymbolModel::build_with(
//!     &source, &Catalog::builtin(), &mut cache, &BuildOptions::default()));
//! let index = SymbolIndex::build(model.clone(), model.active_app(), &IndexOptions::default());
//!
//! // fuzzy global search
//! let hits = index.complete(&CompletionContext::default(), "pumpsoll", 5);
//! assert_eq!(hits[0].insert_text, "GVL_Visu.visu_rPumpeSoll");
//!
//! // member completion after a dot (library FB from the built-in catalogue)
//! let members = index.complete(&CompletionContext::default(), "PLC_PRG.fbDelay.", 10);
//! assert!(members.iter().any(|c| c.label == "ET" && c.detail == "TIME"));
//!
//! // binding expression analysis
//! let a = index.analyze("PLC_PRG.aPumps[2].rTemp > 25.0", &ExprContext::read(TypeFilter::Bool));
//! assert!(a.is_ok());
//! assert_eq!(a.references[0].resolved.as_ref().unwrap().type_name, "REAL");
//! let bad = index.analyze("PLC_PRG.aPumps[4].xRun", &ExprContext::read(TypeFilter::Bool));
//! assert_eq!(bad.diagnostics[0].code, DiagCode::IndexOutOfBounds);
//!
//! // rewriting for "duplicate with increment"
//! let r = rewrite::increment_indices("PLC_PRG.aPumps[1].xRun", Some("PLC_PRG.aPumps"),
//!                                     rewrite::Occurrence::First, None, 1);
//! assert_eq!(r.text, "PLC_PRG.aPumps[2].xRun");
//!
//! // format strings
//! assert_eq!(format::default_format(
//!     format::VarTypeInfo { class: TypeClass::Real, elementary: Some(Elementary::Real) }, false), "%.1f");
//! # Ok::<(), LoadError>(())
//! ```
//!
//! Everything is pure Rust without platform dependencies; no function panics on malformed
//! input (lexer, parsers and loaders report diagnostics instead).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod analysis;
pub mod ast;
pub mod catalog;
pub mod consteval;
pub mod diag;
pub mod expr;
pub mod format;
pub mod index;
pub mod lexer;
pub mod load;
pub mod model;
pub mod parser;
pub mod resolve;
pub mod rewrite;
pub mod source;
pub mod types;
pub mod xmlscan;

pub use analysis::{ExprAnalysis, ExprContext, Reference, ValueType, analyze_expression};
pub use catalog::Catalog;
pub use diag::{DiagCode, Diagnostic, Severity, Span};
pub use index::{
    Completion, CompletionContext, CompletionKind, IndexOptions, MatchTier, Purpose, SymbolEntry,
    SymbolIndex, SymbolKind,
};
pub use load::{
    LoadError, load_cts_folder, load_symbols_json, parse_symbols_json, to_symbols_json,
};
pub use model::{AppModel, BuildOptions, ParseCache, SymbolModel};
pub use parser::{ParseOptions, parse_declaration, parse_declaration_with};
pub use resolve::{Access, ResolveContext, Resolved, resolve_str};
pub use source::ProjectSource;
pub use types::{Elementary, Ty, TypeClass, TypeFilter};
