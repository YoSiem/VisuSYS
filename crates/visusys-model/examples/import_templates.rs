//! Converts the IDE template harvest (`research/06-ide-experiments`) into
//! the embedded template store `crates/visusys-model/data/templates/` and
//! derives the page-level template `data/page_template.xml`.
//!
//! ```text
//! cargo run -p visusys-model --example import_templates -- <harvest-dir>
//! ```
//!
//! `<harvest-dir>` contains `templates/index.json` (one clipboard payload per
//! toolbox entry) and `experiments/C6_group/nested_group.bin`. Per payload
//! only identity fields are normalised (element GUIDs → deterministic
//! per-template GUIDs, owner/editor GUID → nil, `VisualElementId` → 0,
//! `VisualElementIdentifier` → `GenElemInst_0`); nothing else is stripped.
//! The third-party HTML5 entries (`HVAC_Web_Controls`) are skipped. The
//! group shell (`Intern/Gruppe`, not a toolbox entry) is the outer group of
//! the C6 capture with its children removed.

use std::path::{Path, PathBuf};

use visusys_archive::clipboard;
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Guid, Node};
use visusys_model::ids;
use visusys_model::templates::{TemplateIndex, TemplateRecord};
use visusys_model::tree::GuidGen;
use visusys_schema::Schema;

fn category_en(c: &str) -> &str {
    match c {
        "Basis" => "Basic",
        "Allgemeine_Steuerelemente" => "Common controls",
        "Alarmmanager" => "Alarm manager",
        "Messgeraete" => "Measurement controls",
        "Lampen_Schalter_Bilder" => "Lamps/Switches/Images",
        "Spezielle_Steuerelemente" => "Special controls",
        "Datum_Zeit" => "Date/Time controls",
        "Intern" => "Internal",
        other => other,
    }
}

fn variant_en(v: &str) -> Option<&'static str> {
    Some(match v {
        "VISU_ST_RECTANGLE" => "Rectangle",
        "VISU_ST_ROUNDRECT" => "Rounded rectangle",
        "VISU_ST_CIRCLE" => "Ellipse",
        "VISU_PT_POLYGON" => "Polygon",
        "VISU_PT_POLYLINE" => "Polyline",
        "VISU_PT_POLYBEZIERS" => "Bezier curve",
        _ => return None,
    })
}

fn crc(s: &str) -> u64 {
    u64::from(visusys_schema::property_id(s))
}

/// Normalises the identity fields of an element tree.
fn normalise(n: &mut Node, guidgen: &mut GuidGen) {
    if n.type_name() == Some(ids::class::ELEMENT) {
        if let Some(f) = n.field_mut("VisualElementIdentification") {
            let _ = f.set_guid(guidgen.next_guid());
        }
        if let Some(f) = n.field_mut("VisualElementOwningObjectGuid") {
            let _ = f.set_guid(Guid::NIL);
        }
        if let Some(f) = n.field_mut("VisualElementId") {
            let _ = f.set_i64(0);
        }
        if let Some(f) = n.field_mut("VisualElementIdentifier") {
            let _ = f.set_str("GenElemInst_0");
        }
    }
    if let Some(c) = n.children_mut() {
        for x in c {
            normalise(x, guidgen);
        }
    }
}

fn member_value(elem: &Node, id: u32) -> Option<&Node> {
    elem.at("VisualElemMemberList/VisualElemMemberList")?
        .children()
        .iter()
        .find(|m| m.field("Id").and_then(Node::as_i64) == Some(i64::from(id)))
        .and_then(|m| m.field("Value"))
}

fn frame_size(elem: &Node) -> (i32, i32) {
    let g = |id| member_value(elem, id).and_then(Node::as_i32).unwrap_or(0);
    (g(ids::WIDTH), g(ids::HEIGHT))
}

fn write_payload(out_dir: &Path, rel: &str, mut roots: Vec<Node>, seed: &str) -> Vec<Node> {
    let mut guidgen = GuidGen::seeded(crc(seed));
    for r in &mut roots {
        if let Some(f) = r.field_mut("EditorGuid") {
            let _ = f.set_guid(Guid::NIL);
        }
        if let Some(e) = r.field_mut("Elem") {
            normalise(e, &mut guidgen);
        }
    }
    let bytes = clipboard::encode_clipboard(&roots).expect("encode payload");
    let path = out_dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(&path, bytes).expect("write payload");
    roots
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let harvest = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../../research/06-ide-experiments"));
    let out_dir = manifest.join("data/templates");
    let schema = Schema::load_installed_or_builtin();
    let index: serde_json::Value =
        serde_json::from_slice(&std::fs::read(harvest.join("templates/index.json"))?)?;
    if out_dir.is_dir() {
        std::fs::remove_dir_all(&out_dir)?;
    }
    std::fs::create_dir_all(&out_dir)?;
    let mut records = Vec::new();
    for e in index["entries"].as_array().ok_or("entries")? {
        let category = e["category"].as_str().ok_or("category")?;
        if category == "HVAC_Web_Controls" {
            continue;
        }
        let file = e["files"]["bin"].as_str().ok_or("bin")?;
        let entry_de = e["entry"].as_str().ok_or("entry")?.to_string();
        let blob = std::fs::read(harvest.join("templates").join(file))?;
        let roots = clipboard::decode_clipboard(&blob)?;
        let roots = write_payload(&out_dir, file, roots, file);
        let elem = clipboard::element_of(&roots[0]).ok_or("Elem")?;
        let type_name = elem
            .field("VisualElementTypeName")
            .and_then(Node::as_str)
            .unwrap_or("")
            .to_string();
        let variant = member_value(elem, ids::SHAPE)
            .and_then(Node::as_str)
            .map(str::to_string);
        let multi = matches!(type_name.as_str(), "VisuFbElemSimple" | "VisuFbElemPolygon");
        let entry_en = variant
            .as_deref()
            .filter(|_| multi)
            .and_then(variant_en)
            .map(str::to_string)
            .or_else(|| (entry_de == "ControlPanel").then(|| "ControlPanel".to_string()))
            .or_else(|| {
                schema.repository.element(&type_name).and_then(|t| {
                    visusys_schema::localized(&t.localized_name, "en").map(str::to_string)
                })
            })
            .unwrap_or_else(|| type_name.clone());
        let (w, h) = match (
            e["archives"][0]["w"].as_i64(),
            e["archives"][0]["h"].as_i64(),
        ) {
            (Some(w), Some(h)) => (w as i32, h as i32),
            _ => frame_size(elem),
        };
        records.push(TemplateRecord {
            key: file.trim_end_matches(".bin").to_string(),
            file: file.to_string(),
            category: category.to_string(),
            category_en: category_en(category).to_string(),
            entry_de,
            entry_en,
            type_name,
            variant,
            width: w,
            height: h,
            toolbox: true,
        });
    }
    // the group shell from the C6 capture
    let blob = std::fs::read(harvest.join("experiments/C6_group/nested_group.bin"))?;
    let mut roots = clipboard::decode_clipboard(&blob)?;
    roots.truncate(1);
    if let Some(list) = roots[0]
        .at_mut("Elem/Elements")
        .and_then(Node::children_mut)
    {
        list.clear();
    }
    let roots = write_payload(&out_dir, "Intern/Gruppe.bin", roots, "Intern/Gruppe.bin");
    let (w, h) = frame_size(clipboard::element_of(&roots[0]).ok_or("Elem")?);
    records.push(TemplateRecord {
        key: "Intern/Gruppe".into(),
        file: "Intern/Gruppe.bin".into(),
        category: "Intern".into(),
        category_en: "Internal".into(),
        entry_de: "Gruppe".into(),
        entry_en: "Group".into(),
        type_name: "VisuFbGroup".into(),
        variant: None,
        width: w,
        height: h,
        toolbox: false,
    });
    let idx = TemplateIndex {
        format: "visusys-templates/1".into(),
        source: "CODESYS 3.5.22.30, Visualization 4.10.0.0, toolbox drag-and-drop with IDE defaults; identity normalised".into(),
        entries: records,
    };
    std::fs::write(
        out_dir.join("index.json"),
        serde_json::to_string_pretty(&idx)? + "\n",
    )?;

    // page-level template from the native fixture of visusys-archive
    let src =
        manifest.join("../visusys-archive/tests/fixtures/clipboard/VisuMain_v2_with_group.xml");
    let mut doc = XmlDocument::parse(&std::fs::read(src)?)?;
    if let Some(list) = doc
        .root
        .at_mut("Object/VisualElemList/VisualElementList")
        .and_then(Node::children_mut)
    {
        list.clear();
    }
    if let Some(o) = doc.root.field_mut("Object") {
        if let Some(f) = o.field_mut("UniqueIdGenerator") {
            f.set_str("0")?;
        }
        if let Some(f) = o.field_mut("LastUsedIdForIdentifier") {
            f.set_i64(0)?;
        }
    }
    if let Some(f) = doc.root.at_mut("MetaObject/Name") {
        f.set_str("Visualization")?;
    }
    std::fs::write(manifest.join("data/page_template.xml"), doc.to_bytes())?;
    println!(
        "{} templates written to {}",
        idx.entries.len(),
        out_dir.display()
    );
    Ok(())
}
