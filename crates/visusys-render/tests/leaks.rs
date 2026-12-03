//! Leak check: GDI+ wrapper objects and process GDI handles stay constant
//! over repeated renders. The only test in this binary, because the
//! counters are process-wide and other tests would run concurrently.

#![cfg(windows)]

use visusys_archive::Node;
use visusys_model::TemplateStore;
use visusys_render::Affine;
use visusys_render::gdip;
use visusys_render::scene::*;
use visusys_render::service::{Viewport, render_element_thumbnail, render_page_bgra};
use visusys_render::source::ElementNode;

#[test]
fn no_gdiplus_or_gdi_leaks() {
    let schema = visusys_schema::Schema::builtin().unwrap();
    let b = SceneBuilder::new(StyleContext::named(&schema, "Flat style"));
    // one item per toolbox template, spread over the page
    let items: Vec<DrawItem> = TemplateStore::builtin()
        .entries()
        .iter()
        .filter_map(|e| e.element().ok())
        .enumerate()
        .filter_map(|(i, e)| {
            let n: Node = e.node().clone();
            ElementNode::new(&n)?;
            let mut it = b.build_element(&n, ElementKey::top(i as u32), &Affine::IDENTITY, 0)?;
            let (dx, dy) = (
                (i % 8) as f64 * 120.0 - it.frame.x,
                (i / 8) as f64 * 90.0 - it.frame.y,
            );
            it.transform = Affine::translate(dx, dy).then_after(&it.transform);
            it.bounds.x += dx;
            it.bounds.y += dy;
            Some(it)
        })
        .collect();
    let scene = Scene {
        size: (1024, 768),
        items,
        ..Scene::default()
    };
    let vp = Viewport::page(&scene);
    for _ in 0..3 {
        render_page_bgra(&scene, &vp, None).unwrap();
    }
    let objects = gdip::live_objects();
    let handles = gdip::gdi_handle_count();
    for _ in 0..40 {
        render_page_bgra(&scene, &vp, None).unwrap();
        for it in scene.items.iter().take(10) {
            render_element_thumbnail(it, (32, 32), 4.0, None).unwrap();
        }
    }
    assert_eq!(gdip::live_objects(), objects, "GDI+ wrapper objects leaked");
    let after = gdip::gdi_handle_count();
    assert!(
        after <= handles + 8,
        "GDI handles grew from {handles} to {after}"
    );
}
