//! Prints the Properties-panel tree of an element type and the load time.
//!
//! ```text
//! cargo run --release -p visusys-schema --example panel -- VisuFbElemButton de
//! ```

use std::time::Instant;

use visusys_schema::{PanelNode, Repository, Schema};

fn print(repo: &Repository, type_name: &str, n: &PanelNode, depth: usize) {
    let e = repo.element(type_name).expect("type exists");
    let m = &e.members[n.member];
    println!(
        "{}{}  [{} {} {}]",
        "  ".repeat(depth),
        n.label,
        n.id,
        m.path,
        m.iec_type
    );
    for c in &n.children {
        print(repo, type_name, c, depth + 1);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let type_name = args.next().unwrap_or_else(|| "VisuFbElemButton".into());
    let lang = args.next().unwrap_or_else(|| "en".into());
    let t = Instant::now();
    let schema = Schema::load_installed_or_builtin();
    eprintln!(
        "{:?} schema, profile {}: {} element types loaded in {:.1} ms",
        schema.source,
        schema.repository.profile.name,
        schema.repository.elements().len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    let repo = &schema.repository;
    match repo.panel(&type_name, &lang) {
        Some(p) => {
            for n in &p {
                print(repo, &type_name, n, 0);
            }
        }
        None => eprintln!("unknown element type {type_name}"),
    }
}
