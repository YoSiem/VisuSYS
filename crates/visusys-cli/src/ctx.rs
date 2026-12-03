//! Run context: output settings, language and the lazily loaded schema.

use std::sync::{Arc, OnceLock};

use visusys_schema::{Schema, SchemaSource};

use crate::cli::{GlobalArgs, SchemaChoice};
use crate::output::Out;

pub struct Ctx {
    pub out: Out,
    pub lang: String,
    schema_choice: SchemaChoice,
    schema: OnceLock<Arc<Schema>>,
}

impl Ctx {
    pub fn new(g: &GlobalArgs) -> Self {
        Ctx {
            out: Out {
                json: g.json,
                quiet: g.quiet,
            },
            lang: g.lang.clone(),
            schema_choice: g.schema,
            schema: OnceLock::new(),
        }
    }

    /// The element schema (loaded on first use).
    pub fn schema(&self) -> anyhow::Result<Arc<Schema>> {
        if let Some(s) = self.schema.get() {
            return Ok(s.clone());
        }
        let t = std::time::Instant::now();
        let s = match self.schema_choice {
            SchemaChoice::Auto => Schema::load_installed_or_builtin(),
            SchemaChoice::Installed => Schema::load_installed().map_err(|e| {
                crate::errors::unavailable(
                    format!("no installed CODESYS visualization profile: {e}"),
                    "use --schema builtin or --schema auto",
                )
            })?,
            SchemaChoice::Builtin => Schema::builtin()?,
        };
        tracing::debug!(
            source = ?s.source,
            profile = %s.repository.profile.name,
            ms = t.elapsed().as_millis() as u64,
            "schema loaded"
        );
        let s = Arc::new(s);
        let _ = self.schema.set(s.clone());
        Ok(s)
    }
}

/// "installed" / "builtin".
pub fn source_name(s: &SchemaSource) -> &'static str {
    match s {
        SchemaSource::Installed => "installed",
        SchemaSource::Builtin => "builtin",
    }
}
