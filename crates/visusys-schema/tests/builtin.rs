//! CI-safe tests on the snapshot embedded in the crate.

use visusys_schema::snapshot::{Snapshot, builtin_snapshot, builtin_styles};
use visusys_schema::{MemberRole, Resolution, Schema, SchemaSource, StyleRef, property_id};

#[test]
fn builtin_profile_loads() {
    let snap = builtin_snapshot().unwrap();
    assert_eq!(snap.profile.name, "CODESYS Visualization 4.10.0.0");
    assert_eq!(snap.elements.len(), 59);
    // the snapshot survives a serialization round trip
    let again = Snapshot::from_gzip_json(&snap.to_gzip_json().unwrap()).unwrap();
    assert_eq!(again, snap);

    let schema = Schema::builtin().unwrap();
    assert_eq!(schema.source, SchemaSource::Builtin);
    let repo = &schema.repository;
    let nodes: Vec<_> = repo
        .elements()
        .iter()
        .flat_map(|e| &e.members)
        .filter(|m| {
            !m.in_template
                && !matches!(m.role, MemberRole::ArrayTemplate | MemberRole::ArrayCounter)
        })
        .collect();
    assert_eq!(nodes.len(), 4700);
    assert_eq!(nodes.iter().filter(|m| m.crc_consistent).count(), 4685);

    let button = repo.element("VisuFbElemButton").unwrap();
    assert!(button.member_by_id(1649127785).is_some());
    assert!(button.member_by_id(390574330).is_some());
    assert_eq!(
        repo.label_path("VisuFbElemSimple", 2812299069, "en")
            .unwrap(),
        ["Colors", "Normal state", "Fill color"]
    );
    // other languages fall back to English
    assert_eq!(
        repo.label_path("VisuFbElemSimple", 2422045748, "de")
            .unwrap(),
        ["Position", "Width"]
    );
    assert_eq!(
        repo.resolve(
            "VisuFbElemPolygon",
            property_id("m_StaticPosition.pPoints.[2].iX")
        )
        .unwrap()
        .how,
        Resolution::ArrayElement { index: 2 }
    );
    assert_eq!(
        repo.resolve("VisuFbFrame", 1013868361).unwrap().how,
        Resolution::Synthetic
    );
    let panel = repo.panel("VisuFbElemButton", "en").unwrap();
    assert!(panel.iter().any(|n| n.label == "Position"));
    assert!(repo.enums().len() > 30);
    assert!(repo.complex_input("Toggle").is_some());
}

#[test]
fn builtin_styles_load() {
    let s = builtin_styles().unwrap();
    assert_eq!(s.styles.len(), 2);
    let schema = Schema::builtin().unwrap();
    let flat = schema.style("Flat style").unwrap();
    assert_eq!(flat.id, StyleRef::new("Flat style", "4.10.0.0", "CODESYS"));
    assert_eq!(flat.chain.len(), 3);
    let f = flat.font("Font-Standard").unwrap();
    assert_eq!((f.family.as_str(), f.size), ("Segoe UI", 12.0));
    assert!(flat.colors.len() > 100);
    let default = schema.style("Default, 4.10.0.0 (CODESYS)").unwrap();
    assert!(default.color("Element-Frame-Color").is_some());
}

#[test]
fn installed_or_builtin_always_works() {
    let s = Schema::load_installed_or_builtin();
    assert!(s.repository.element("VisuFbElemSimple").is_some());
}

/// A hidden pointer around a single generic `Variable` leaf lends that row
/// its label, as the IDE shows it (Scrollbar *Minimum value*, *Page size*).
#[test]
fn hidden_pointer_lends_its_label_to_its_single_row() {
    let s = visusys_schema::Schema::builtin().unwrap();
    let repo = &s.repository;
    let panel = repo.panel("VisuFbElemScrollbar", "en").unwrap();
    let top: Vec<&str> = panel.iter().map(|n| n.label.as_str()).collect();
    assert!(
        top.starts_with(&["Value", "Minimum value", "Maximum value", "Page size"]),
        "{top:?}"
    );
    let page_size = panel.iter().find(|n| n.label == "Page size").unwrap();
    assert_eq!(
        repo.label_path("VisuFbElemScrollbar", page_size.id, "en")
            .unwrap(),
        vec!["Page size".to_string()]
    );
    // label paths agree with the panel for every row of every type (ids
    // that a pointer shares with its leaf name two members and are skipped)
    for t in repo.elements() {
        fn walk(
            repo: &visusys_schema::Repository,
            t: &visusys_schema::ElementType,
            nodes: &[visusys_schema::PanelNode],
            prefix: &mut Vec<String>,
        ) {
            for n in nodes {
                prefix.push(n.label.clone());
                if t.members.iter().filter(|m| m.id == n.id).count() == 1 {
                    assert_eq!(
                        repo.label_path(&t.type_name, n.id, "en").as_deref(),
                        Some(prefix.as_slice()),
                        "{} {}",
                        t.type_name,
                        n.id
                    );
                }
                walk(repo, t, &n.children, prefix);
                prefix.pop();
            }
        }
        let panel = repo.panel(&t.type_name, "en").unwrap_or_default();
        walk(repo, t, &panel, &mut Vec::new());
    }
}
