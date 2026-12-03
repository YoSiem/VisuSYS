//! Regenerates the golden test data in `tests/golden/`:
//!
//! * `inputs/<page>.xml.gz` — the reference page export, minimised: element
//!   members whose value is a large embedded type-node tree (never read by
//!   the renderer) are dropped; the tool checks that the scene built from
//!   the minimised file equals the scene of the original.
//! * `reference/<page>.png` — the CODESYS editor screenshot (canvas crop).
//! * `ours/<page>.png` — VisuSYS's render with the builtin Flat style.
//!
//! ```text
//! cargo run -p visusys-render --example make_goldens -- <reference dir>
//! ```
//! (`<reference dir>` defaults to `VISUSYS_RENDER_REFERENCE`.)

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::io::Write;
    use std::path::PathBuf;

    use visusys_archive::Node;
    use visusys_archive::xml::XmlDocument;
    use visusys_render::scene::{SceneBuilder, StyleContext};
    use visusys_render::service::{Viewport, render_page_to_image};
    use visusys_render::source::{ELEMENT_CLASS, PageSource};

    fn minimise(n: &mut Node, dropped: &mut usize) {
        if let Node::Object(o) = n
            && o.ty.eq_ignore_ascii_case(ELEMENT_CLASS)
            && let Some(list) = n
                .field_mut("VisualElemMemberList")
                .and_then(|l| l.field_mut("VisualElemMemberList"))
            && let Some(items) = list.children_mut()
        {
            let before = items.len();
            items.retain(|m| m.field("Value").is_none_or(|v| v.count_nodes() <= 40));
            *dropped += before - items.len();
        }
        if let Some(c) = n.children_mut() {
            for x in c {
                minimise(x, dropped);
            }
        }
    }

    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("VISUSYS_RENDER_REFERENCE").map(PathBuf::from))
        .expect("reference dir");
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for sub in ["inputs", "reference", "ours"] {
        std::fs::create_dir_all(golden.join(sub)).unwrap();
    }
    let schema = visusys_schema::Schema::builtin().expect("builtin schema");
    let builder = SceneBuilder::new(StyleContext::named(&schema, "Flat style"));
    for page in [
        "B1_Fonts",
        "B2_TextLayout",
        "B3_Shapes",
        "B3b_Lines",
        "B4_Gradient",
        "B5_Rotation",
        "B6_Controls",
        "B7_HMI",
    ] {
        let src = std::fs::read(dir.join(page).join(format!("{page}.export.xml"))).expect("xml");
        let mut doc = XmlDocument::parse(&src).expect("parse");
        let mut dropped = 0;
        minimise(&mut doc.root, &mut dropped);
        let min = doc.to_bytes();
        let full_scene = builder.build_page(&PageSource::from_xml(&src).unwrap(), 1);
        let min_scene = builder.build_page(&PageSource::from_xml(&min).unwrap(), 1);
        assert_eq!(
            full_scene, min_scene,
            "{page}: minimised input changes the scene"
        );
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&min).unwrap();
        let gz = gz.finish().unwrap();
        std::fs::write(golden.join("inputs").join(format!("{page}.xml.gz")), &gz).unwrap();
        let png = dir.join(page).join(format!("{page}.png"));
        std::fs::copy(&png, golden.join("reference").join(format!("{page}.png"))).unwrap();
        let (w, h) = image::image_dimensions(&png).unwrap();
        let mut scene = min_scene;
        scene.size = (w, h);
        let img = render_page_to_image(&scene, &Viewport::page(&scene), None).unwrap();
        let rgb: Vec<u8> = img
            .pixels
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        image::save_buffer(
            golden.join("ours").join(format!("{page}.png")),
            &rgb,
            w,
            h,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
        println!(
            "{page}: {} -> {} bytes (gz), {dropped} members dropped",
            src.len(),
            gz.len()
        );
    }
}
