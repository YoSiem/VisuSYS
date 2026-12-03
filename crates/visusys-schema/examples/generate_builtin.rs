//! Regenerates the bundled snapshot in `crates/visusys-schema/data/` from
//! the CODESYS installation on this machine.
//!
//! ```text
//! cargo run -p visusys-schema --example generate_builtin
//! ```
//!
//! Requires profile `CODESYS Visualization 4.10.0.0` and the styles
//! `Flat style` / `Default` 4.10.0.0 (CODESYS).

use std::path::PathBuf;

use visusys_schema::snapshot::{Snapshot, StyleSnapshot};
use visusys_schema::styles::StyleCatalog;
use visusys_schema::{
    ProfileSelector, Repository, RepositoryOptions, StyleRef, default_visual_elements_root,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data");
    let root = default_visual_elements_root().ok_or("ProgramData not set")?;
    let repo = Repository::load(&RepositoryOptions {
        root,
        profile: ProfileSelector::Version("4.10.0.0".into()),
        html5: false,
    })?;
    let snap = Snapshot::from_repository(&repo);
    let bytes = snap.to_gzip_json()?;
    std::fs::write(data.join("profile-4.10.0.0.json.gz"), &bytes)?;
    println!(
        "profile snapshot: {} element types, {} labels, {} bytes",
        snap.elements.len(),
        snap.labels.len(),
        bytes.len()
    );

    let cat = StyleCatalog::installed()?;
    let styles = [
        StyleRef::new("Flat style", "4.10.0.0", "CODESYS"),
        StyleRef::new("Default", "4.10.0.0", "CODESYS"),
    ]
    .iter()
    .map(|r| cat.resolve(r))
    .collect::<Result<Vec<_>, _>>()?;
    let s = StyleSnapshot::new(&styles);
    let bytes = s.to_gzip_json()?;
    std::fs::write(data.join("styles-4.10.0.0.json.gz"), &bytes)?;
    println!(
        "style snapshot: {} styles, {} bytes",
        s.styles.len(),
        bytes.len()
    );
    Ok(())
}
