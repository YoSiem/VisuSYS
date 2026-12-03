//! The `PageRenderer` service: full renders, dirty-rect repaints that equal
//! a full render, superseded jobs, the drag layer, panning, and model pages.

#![cfg(windows)]

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use visusys_render::images::NoImages;
use visusys_render::scene::{ElementKey, Scene, SceneBuilder, StyleContext};
use visusys_render::service::RegionKind;
use visusys_render::service::{PageRenderer, RenderJob, Viewport, render_page_bgra};
use visusys_render::source::PageSource;
use visusys_render::{Affine, Rect};

fn b7() -> Scene {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/inputs/B7_HMI.xml.gz");
    let mut gz = flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap());
    let mut xml = Vec::new();
    gz.read_to_end(&mut xml).unwrap();
    let schema = visusys_schema::Schema::builtin().unwrap();
    let mut s = SceneBuilder::new(StyleContext::named(&schema, "Flat style"))
        .build_page(&PageSource::from_xml(&xml).unwrap(), 1);
    // the minimised fragment carries no page meta data (SizeX/SizeY)
    s.size = (1024, 768);
    s
}

fn wait(r: &PageRenderer) -> visusys_render::RenderedRegion {
    r.recv_timeout(Duration::from_secs(20))
        .expect("render result")
}

#[test]
fn dirty_repaint_equals_full_render() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let w2 = wakes.clone();
    let r = PageRenderer::new(
        Arc::new(NoImages),
        Some(Box::new(move || {
            w2.fetch_add(1, Ordering::SeqCst);
        })),
    );
    let scene = Arc::new(b7());
    let vp = Viewport::page(&scene);
    r.submit(RenderJob {
        scene: scene.clone(),
        viewport: vp,
        dirty: None,
        exclude: vec![],
    });
    let full = wait(&r);
    assert!(full.full);
    assert_eq!(full.rect, (0, 0, 1024, 768));

    // move the third element by 37 px and repaint old ∪ new bounds
    let mut moved = (*scene).clone();
    moved.revision = 2;
    let old = moved.items[2].bounds;
    let it = &mut moved.items[2];
    it.transform = Affine::translate(37.0, 5.0).then_after(&it.transform);
    it.bounds.x += 37.0;
    it.bounds.y += 5.0;
    let new = it.bounds;
    let moved = Arc::new(moved);
    r.submit(RenderJob {
        scene: moved.clone(),
        viewport: vp,
        dirty: Some(vec![old, new]),
        exclude: vec![],
    });
    let mut surface = full.bgra.clone();
    loop {
        let reg = wait(&r);
        assert!(!reg.full);
        assert_eq!(reg.revision, 2);
        let (x, y, w, h) = reg.rect;
        assert!(
            w * h < 1024 * 768 / 4,
            "dirty region too large: {:?}",
            reg.rect
        );
        for row in 0..h {
            let d = (((y as u32 + row) * 1024 + x as u32) * 4) as usize;
            let s = (row * w * 4) as usize;
            surface[d..d + (w * 4) as usize].copy_from_slice(&reg.bgra[s..s + (w * 4) as usize]);
        }
        if r.recv_timeout(Duration::from_millis(200))
            .map(|extra| {
                let (x, y, w, h) = extra.rect;
                for row in 0..h {
                    let d = (((y as u32 + row) * 1024 + x as u32) * 4) as usize;
                    let s = (row * w * 4) as usize;
                    surface[d..d + (w * 4) as usize]
                        .copy_from_slice(&extra.bgra[s..s + (w * 4) as usize]);
                }
            })
            .is_none()
        {
            break;
        }
    }
    let (expected, ..) = render_page_bgra(&moved, &vp, None).unwrap();
    let diff = surface
        .iter()
        .zip(expected.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        diff, 0,
        "patched surface differs from a full render in {diff} bytes"
    );
    assert!(wakes.load(Ordering::SeqCst) >= 2);
    let st = r.stats();
    assert!(st.full_repaints >= 1 && st.partial_repaints >= 1, "{st:?}");
}

#[test]
fn superseded_jobs_are_cancelled_and_drag_layer_is_small() {
    let r = PageRenderer::new(Arc::new(NoImages), None);
    let scene = Arc::new(b7());
    let vp = Viewport::page(&scene);
    let mut last = 0;
    for i in 0..20 {
        let mut v = vp;
        v.world.x = i as f64; // pans: each job supersedes the previous one
        last = r.submit(RenderJob {
            scene: scene.clone(),
            viewport: v,
            dirty: None,
            exclude: vec![ElementKey::top(17)],
        });
    }
    let mut got = Vec::new();
    while let Some(reg) = r.recv_timeout(Duration::from_millis(1500)) {
        got.push(reg.job);
    }
    assert!(got.contains(&last), "newest job rendered");
    assert!(
        got.len() < 20,
        "stale jobs were dropped ({} rendered)",
        got.len()
    );
    assert!(r.stats().cancelled > 0);

    // drag layer with one button
    let id = r.submit_drag_layer(scene.clone(), vec![ElementKey::top(17)], (12.0, 3.0), vp);
    let reg = wait(&r);
    assert_eq!(reg.job, id);
    assert_eq!(reg.kind, RegionKind::DragLayer);
    let (x, y, w, h) = reg.rect;
    let b = scene.items[17].bounds;
    assert!(
        (x as f64 - (b.x + 12.0)).abs() <= 1.0 && (y as f64 - (b.y + 3.0)).abs() <= 1.0,
        "{:?} vs {b:?}",
        reg.rect
    );
    assert!(w <= b.w as u32 + 2 && h <= b.h as u32 + 2);
    assert!(
        reg.bgra.chunks_exact(4).any(|p| p[3] == 255),
        "layer has content"
    );
    assert!(
        reg.bgra
            .chunks_exact(4)
            .all(|p| p[3] == 0 || p[3] == 255 || p[0] <= p[3]),
        "premultiplied"
    );
    eprintln!("drag layer paint time {:?}", reg.paint_time);
}

#[test]
fn model_page_scene_matches_export_scene() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/inputs/B5_Rotation.xml.gz");
    let mut gz = flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap());
    let mut xml = Vec::new();
    gz.read_to_end(&mut xml).unwrap();
    let page_src = PageSource::from_xml(&xml).unwrap();
    let schema = Arc::new(visusys_schema::Schema::builtin().unwrap());
    let mut doc = visusys_model::Document::new(schema.clone());
    let (pid, _) = doc.add_page("T", (1024, 768)).unwrap();
    for (i, n) in page_src.elements.iter().enumerate() {
        let e = visusys_model::Element::from_node(n.clone()).unwrap();
        doc.insert_elements(pid, vec![e], None, Some(i)).unwrap();
    }
    let b = SceneBuilder::new(StyleContext::named(&schema, "Flat style"));
    let from_model = b.build_model_page(doc.page(pid).unwrap(), 1);
    let from_xml = b.build_page(&page_src, 1);
    assert_eq!(from_model.items.len(), from_xml.items.len());
    for (a, m) in from_xml.items.iter().zip(&from_model.items) {
        assert_eq!(a.ops, m.ops);
        assert_eq!(a.bounds, m.bounds);
        assert!(m.source_id.is_some());
    }
    let r = render_page_bgra(&from_model, &Viewport::page(&from_model), None).unwrap();
    assert_eq!(r.1, from_model.size.0);
    let _ = Rect::default();
}
