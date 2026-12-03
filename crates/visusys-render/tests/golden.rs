//! Golden tests (Windows + required fonts only).
//!
//! * `ours_matches_goldens` — our render of each calibration page equals the
//!   committed golden (`tests/golden/ours/`) within a small tolerance; on
//!   failure `<page>.new.png` is written next to the golden.
//! * `exact_tier_matches_codesys` — the exact-tier elements match the
//!   CODESYS editor screenshots (`tests/golden/reference/`).
//! * `text_ink_within_one_pixel` — every text element of B1/B2 has the same
//!   ink box as CODESYS within ±1 px (position and advance width).
//!
//! Inputs are the minimised page exports in `tests/golden/inputs/`
//! (regenerate everything with `cargo run --example make_goldens`).

#![cfg(windows)]

use std::io::Read;
use std::path::PathBuf;

use visusys_render::compare::{PxRect, compare, compare_masked, ink_bounds};
use visusys_render::gdip::{FontFamily, Gdip};
use visusys_render::scene::{DrawItem, Scene, SceneBuilder, StyleContext};
use visusys_render::service::{Viewport, render_page_to_image};
use visusys_render::source::PageSource;
use visusys_render::{Fidelity, Rect};

const PAGES: &[&str] = &[
    "B1_Fonts",
    "B2_TextLayout",
    "B3_Shapes",
    "B3b_Lines",
    "B4_Gradient",
    "B5_Rotation",
    "B6_Controls",
    "B7_HMI",
];

fn golden() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn fonts_available() -> bool {
    let Ok(g) = Gdip::new() else { return false };
    let ok = ["Arial", "Segoe UI", "Tahoma", "Courier New"]
        .iter()
        .all(|f| FontFamily::from_name(&g, f).is_ok());
    if !ok {
        eprintln!(
            "skipping: required fonts (Arial, Segoe UI, Tahoma, Courier New) are not installed"
        );
    }
    ok
}

fn load(page: &str) -> (Scene, Vec<u8>, u32, u32) {
    let mut gz = flate2::read::GzDecoder::new(
        std::fs::File::open(golden().join("inputs").join(format!("{page}.xml.gz"))).unwrap(),
    );
    let mut xml = Vec::new();
    gz.read_to_end(&mut xml).unwrap();
    let schema = visusys_schema::Schema::builtin().unwrap();
    let builder = SceneBuilder::new(StyleContext::named(&schema, "Flat style"));
    let mut scene = builder.build_page(&PageSource::from_xml(&xml).unwrap(), 1);
    let reference = image::open(golden().join("reference").join(format!("{page}.png")))
        .unwrap()
        .to_rgba8();
    let (w, h) = reference.dimensions();
    scene.size = (w, h);
    (scene, reference.into_raw(), w, h)
}

fn render(scene: &Scene) -> Vec<u8> {
    render_page_to_image(scene, &Viewport::page(scene), None)
        .unwrap()
        .pixels
}

fn flatten<'a>(items: &'a [DrawItem], out: &mut Vec<&'a DrawItem>) {
    for i in items {
        out.push(i);
        flatten(&i.children, out);
    }
}

fn px(r: &Rect) -> PxRect {
    let r = r.round_out();
    (
        r.x.max(0.0) as u32,
        r.y.max(0.0) as u32,
        r.w.max(0.0) as u32,
        r.h.max(0.0) as u32,
    )
}

#[test]
fn ours_matches_goldens() {
    if !fonts_available() {
        return;
    }
    let mut failures = Vec::new();
    for page in PAGES {
        let (scene, _, w, h) = load(page);
        let ours = render(&scene);
        let path = golden().join("ours").join(format!("{page}.png"));
        let expected = image::open(&path).unwrap().to_rgba8().into_raw();
        let m = compare(&expected, &ours, w, h, None, 24);
        if m.mae > 0.25 || m.pct_over > 0.05 {
            let rgb: Vec<u8> = ours
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let new = path.with_extension("new.png");
            image::save_buffer(&new, &rgb, w, h, image::ExtendedColorType::Rgb8).unwrap();
            failures.push(format!(
                "{page}: MAE {:.3}, {:.3}% > 24 (wrote {})",
                m.mae,
                m.pct_over,
                new.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn exact_tier_matches_codesys() {
    if !fonts_available() {
        return;
    }
    let mut report = Vec::new();
    for page in PAGES {
        let (scene, reference, w, h) = load(page);
        let ours = render(&scene);
        let mut flat = Vec::new();
        flatten(&scene.items, &mut flat);
        let include: Vec<PxRect> = flat
            .iter()
            .filter(|i| i.fidelity == Fidelity::Exact && i.children.is_empty())
            .map(|i| px(&i.bounds))
            .collect();
        let exclude: Vec<PxRect> = flat
            .iter()
            .filter(|i| i.fidelity != Fidelity::Exact)
            .map(|i| px(&i.bounds))
            .collect();
        let m = compare_masked(&reference, &ours, w, h, &include, &exclude, 24);
        report.push(format!(
            "{page}: MAE {:.3} >24 {:.3}% SSIM {:.4}",
            m.mae, m.pct_over, m.ssim
        ));
        // Thresholds: anti-aliasing noise. B5 keeps a known residual in
        // rotated text (docs/rendering.md).
        let (mae, pct) = if *page == "B5_Rotation" {
            (0.3, 0.3)
        } else {
            (0.3, 0.05)
        };
        assert!(
            m.mae <= mae && m.pct_over <= pct,
            "{page}: {m:?}\n{report:#?}"
        );
        assert!(m.ssim >= 0.995, "{page}: {m:?}");
    }
    eprintln!("{report:#?}");
}

#[test]
fn text_ink_within_one_pixel() {
    if !fonts_available() {
        return;
    }
    for page in ["B1_Fonts", "B2_TextLayout"] {
        let (scene, reference, w, h) = load(page);
        let ours = render(&scene);
        for it in &scene.items {
            let f = it.frame;
            let inner = px(&Rect::new(f.x + 2.0, f.y + 2.0, f.w - 3.0, f.h - 3.0));
            let a = ink_bounds(&reference, w, h, inner, [255, 255, 255], 60);
            let b = ink_bounds(&ours, w, h, inner, [255, 255, 255], 60);
            match (a, b) {
                (Some(a), Some(b)) => {
                    let d = |x: u32, y: u32| (x as i64 - y as i64).abs();
                    assert!(
                        d(a.0, b.0) <= 1
                            && d(a.1, b.1) <= 1
                            && d(a.2, b.2) <= 1
                            && d(a.3, b.3) <= 1,
                        "{page} {}: ink ref {a:?} ours {b:?}",
                        it.identifier
                    );
                }
                (None, None) => {}
                other => panic!("{page} {}: ink {other:?}", it.identifier),
            }
        }
    }
}
