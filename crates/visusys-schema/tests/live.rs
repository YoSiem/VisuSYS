//! Tests against the CODESYS installation on this machine; skipped (with a
//! note) when `%ProgramData%\CODESYS\Visual Elements` or the 4.10.0.0
//! profile is missing. `VISUSYS_VISUAL_ELEMENTS` / `VISUSYS_STYLES` override
//! the directories.

use std::path::PathBuf;
use std::time::Instant;

use visusys_schema::snapshot::{Snapshot, StyleSnapshot, builtin_snapshot, builtin_styles};
use visusys_schema::styles::StyleCatalog;
use visusys_schema::{
    MemberRole, ProfileSelector, Repository, RepositoryOptions, Resolution, StyleRef, property_id,
};

fn root() -> Option<PathBuf> {
    let r = std::env::var_os("VISUSYS_VISUAL_ELEMENTS")
        .map(PathBuf::from)
        .or_else(visusys_schema::default_visual_elements_root)?;
    r.join("profiles")
        .join("CODESYS Visualization 4.10.0.0")
        .is_dir()
        .then_some(r)
}

fn load(html5: bool) -> Option<Repository> {
    let Some(root) = root() else {
        eprintln!("NOTE: CODESYS Visualization 4.10.0.0 profile not installed; skipping");
        return None;
    };
    let t = Instant::now();
    let r = Repository::load(&RepositoryOptions {
        root,
        profile: ProfileSelector::Version("4.10.0.0".into()),
        html5,
    })
    .unwrap();
    eprintln!(
        "loaded profile 4.10.0.0 (html5: {html5}): {} element types, {} texts in {:.0} ms",
        r.elements().len(),
        r.texts.len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    Some(r)
}

#[test]
fn profile_4_10_matches_the_research_catalog() {
    let Some(repo) = load(false) else { return };
    assert_eq!(repo.elements().len(), 59);
    // nodes of the descriptor trees (array templates and counters excluded)
    let mut total = 0;
    let mut consistent = 0;
    for e in repo.elements() {
        for m in &e.members {
            if m.in_template
                || matches!(m.role, MemberRole::ArrayTemplate | MemberRole::ArrayCounter)
            {
                continue;
            }
            total += 1;
            consistent += usize::from(m.crc_consistent);
        }
    }
    eprintln!("{consistent} of {total} descriptor nodes have id == CRC-32(path)");
    assert_eq!((consistent, total), (4685, 4700));
    // array templates (`a.pPoints..iX`) and counters (sibling of the array)
    let extra: Vec<_> = repo
        .elements()
        .iter()
        .flat_map(|e| &e.members)
        .filter(|m| {
            m.in_template || matches!(m.role, MemberRole::ArrayTemplate | MemberRole::ArrayCounter)
        })
        .collect();
    let ok = extra.iter().filter(|m| m.crc_consistent).count();
    eprintln!(
        "{ok} of {} array template/counter nodes consistent",
        extra.len()
    );
    let polygon = repo.element("VisuFbElemPolygon").unwrap();
    let counter = polygon.member_by_id(2567711679).unwrap();
    assert_eq!(counter.role, MemberRole::ArrayCounter);
    assert_eq!(counter.path.to_string(), "m_StaticPosition.iPointCount");
    assert!(counter.crc_consistent);

    let button = repo.element("VisuFbElemButton").unwrap();
    assert_eq!(button.name, "Button");
    assert_eq!(button.geometry, "Rectangle");
    assert!(button.supports_tap() && button.supports_toggle());
    assert!(button.events.iter().any(|e| e.name == "OnMouseClick"));
    assert_eq!(
        button.member_by_id(1649127785).unwrap().path.to_string(),
        "m_StaticPosition.iX"
    );
    assert_eq!(
        button.member_by_id(390574330).unwrap().path.to_string(),
        "m_StaticTexts.pstText"
    );
    // case-insensitive type names (upper-case spellings occur in projects)
    assert!(repo.element("VISUFBELEMSIMPLE").is_some());

    for lang_labels in [
        ("en", ["Colors", "Normal state", "Fill color"]),
        ("de", ["Farben", "Normalzustand", "Füllfarbe"]),
    ] {
        assert_eq!(
            repo.label_path("VisuFbElemSimple", 2812299069, lang_labels.0)
                .unwrap(),
            lang_labels.1
        );
    }
    assert_eq!(
        repo.label_path("VisuFbElemTextfield", 2477733581, "de")
            .unwrap(),
        ["Textvariablen", "Textvariable"]
    );
    assert_eq!(
        repo.label_path("VisuFbElemSimple", 2422045748, "de")
            .unwrap(),
        ["Position", "Breite"]
    );

    // enum member, editor type, defaults
    let simple = repo.element("VisuFbElemSimple").unwrap();
    let shape = simple.member_by_id(564465120).unwrap();
    assert!(shape.enum_values.iter().any(|v| v == "VISU_ST_ROUNDRECT"));
    assert!(repo.enum_def(&shape.iec_type).is_some());
    let fill = simple.member_by_id(2812299069).unwrap();
    assert_eq!(fill.editor_type.as_deref(), Some("Color"));
    assert!(
        simple
            .members
            .iter()
            .filter(|m| m.default.is_some())
            .count()
            >= 10
    );
    let halign = simple.member_by_id(2340015797).unwrap();
    let centered = repo.enum_value_label(&halign.iec_type, "HCENTER", "de");
    eprintln!("HCENTER (de): {centered:?}");
    assert!(centered.is_some());

    // complex inputs
    let tap = repo.complex_input("Tap").unwrap();
    assert_eq!(tap.type_name, "Visu_TapInput");
    assert!(tap.members.iter().any(|m| m.id == 1186196937));
}

#[test]
fn id_resolution() {
    let Some(repo) = load(true) else { return };
    // own descriptor
    let r = repo.resolve("VisuFbElemButton", 1649127785).unwrap();
    assert_eq!(r.how, Resolution::Descriptor);
    // dynamic array element
    let r = repo.resolve("VisuFbElemPolygon", 1697884386).unwrap();
    assert_eq!(r.how, Resolution::ArrayElement { index: 0 });
    assert_eq!(r.path.to_string(), "m_StaticPosition.pPoints.[0].iX");
    let id7 = property_id("m_StaticPosition.pPoints.[7].iY");
    assert_eq!(
        repo.resolve("VisuFbElemPolygon", id7).unwrap().how,
        Resolution::ArrayElement { index: 7 }
    );
    // synthetic
    for (path, _, _) in visusys_schema::SYNTHETIC_MEMBERS {
        assert_eq!(
            repo.resolve("VisuFbElemSimple", property_id(path))
                .unwrap()
                .how,
            Resolution::Synthetic
        );
    }
    // legacy member declared only by another type
    let pie_only = repo
        .element("VisuFbElemPie")
        .unwrap()
        .members
        .iter()
        .find(|m| {
            !m.in_template
                && repo
                    .element("VisuFbElemLine")
                    .unwrap()
                    .member_by_id(m.id)
                    .is_none()
        })
        .unwrap();
    let r = repo.resolve("VisuFbElemLine", pie_only.id).unwrap();
    assert!(matches!(r.how, Resolution::OtherType { .. }));
    // unknown
    assert!(repo.resolve("VisuFbElemButton", 12345).is_none());
    // frame parameters
    assert_eq!(Repository::frame_parameter_id(0, "IEventList"), 2047142152);
    // HTML5 controls are loaded and resolvable
    let html5: Vec<_> = repo
        .elements()
        .iter()
        .filter(|e| matches!(e.source, visusys_schema::ElementSource::Html5 { .. }))
        .collect();
    eprintln!("{} HTML5 controls, {} texts", html5.len(), repo.texts.len());
    if let Some(h) = html5.first() {
        // HTML5 control text lists are merged into the catalog
        assert!(repo.texts.len() > 1486);
        assert!(!repo.panel(&h.type_name, "en").unwrap().is_empty());
        assert!(repo.resolve(&h.type_name, 1649127785).is_some());
    }
}

#[test]
fn properties_panel() {
    let Some(repo) = load(false) else { return };
    let panel = repo.panel("VisuFbElemButton", "en").unwrap();
    let labels: Vec<&str> = panel.iter().map(|n| n.label.as_str()).collect();
    eprintln!("Button panel (top level): {labels:?}");
    let pos = panel.iter().find(|n| n.label == "Position").unwrap();
    let kids: Vec<&str> = pos.children.iter().map(|n| n.label.as_str()).collect();
    assert!(kids.starts_with(&["X", "Y", "Width", "Height"]), "{kids:?}");
    let de = repo.panel("VisuFbElemButton", "de").unwrap();
    assert!(de.iter().any(|n| n.label == "Position"));
    // hidden/internal members are still reachable through the raw API
    let button = repo.element("VisuFbElemButton").unwrap();
    let hidden = button
        .members
        .iter()
        .filter(|m| m.label_id.is_none() || !m.visible)
        .count();
    assert!(hidden > 0);
    assert!(panel.iter().all(|n| n.find(2597686782).is_none()));
}

#[test]
fn builtin_snapshot_equals_live_profile() {
    let Some(repo) = load(false) else { return };
    let live = Snapshot::from_repository(&repo);
    let builtin = builtin_snapshot().unwrap();
    assert_eq!(live.elements.len(), builtin.elements.len());
    for (a, b) in live.elements.iter().zip(&builtin.elements) {
        assert_eq!(a, b, "{}", a.type_name);
    }
    assert_eq!(live, builtin);
    // the repository rebuilt from the snapshot answers like the live one
    let from_snap = builtin.to_repository();
    assert_eq!(
        from_snap
            .label_path("VisuFbElemSimple", 2812299069, "en")
            .unwrap(),
        repo.label_path("VisuFbElemSimple", 2812299069, "en")
            .unwrap()
    );
    assert_eq!(
        from_snap.panel("VisuFbElemButton", "en"),
        repo.panel("VisuFbElemButton", "en")
    );
}

#[test]
fn installed_styles() {
    let root = std::env::var_os("VISUSYS_STYLES")
        .map(PathBuf::from)
        .or_else(visusys_schema::styles::default_styles_root);
    let Some(root) = root.filter(|r| r.is_dir()) else {
        eprintln!("NOTE: no Visualization Styles directory; skipping");
        return;
    };
    let t = Instant::now();
    let (cat, errors) = StyleCatalog::discover(&root).unwrap();
    eprintln!(
        "{} style definitions ({} selectable), {} errors, {:.0} ms",
        cat.definitions().len(),
        cat.list().len(),
        errors.len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    assert!(errors.is_empty(), "{errors:?}");
    let flat = StyleRef::new("Flat style", "4.10.0.0", "CODESYS");
    if cat.get(&flat).is_none() {
        eprintln!("NOTE: Flat style 4.10.0.0 not installed; skipping");
        return;
    }
    let r = cat.resolve(&flat).unwrap();
    assert_eq!(
        r.chain,
        [
            flat.clone(),
            StyleRef::new("FlatCommon", "4.10.0.0", "CODESYS"),
            StyleRef::new("FlatImages", "4.9.0.0", "CODESYS")
        ]
    );
    let f = r.font("Font-Standard").unwrap();
    assert_eq!((f.family.as_str(), f.size), ("Segoe UI", 12.0));
    assert!(r.font("Font-HeadingLarge").unwrap().style.bold());
    assert_eq!(r.colors.len(), 153);
    assert_eq!(r.fonts.len(), 6);
    assert!(r.color("Element-Frame-Color").is_some());
    assert!(r.value("Style").is_some());
    // builtin tables equal the live ones
    let default = cat
        .resolve(&StyleRef::new("Default", "4.10.0.0", "CODESYS"))
        .unwrap();
    assert_eq!(builtin_styles().unwrap(), StyleSnapshot::new(&[r, default]));
}
