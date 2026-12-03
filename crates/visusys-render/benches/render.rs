//! Render benchmarks (`cargo bench -p visusys-render`).
//!
//! * synthetic page: 3000 shapes (rounded rectangles, ellipses, polygons)
//!   and 1000 texts on 1920×1200 — full repaint, dirty-rect repaint of a
//!   moved selection, drag layer;
//! * B7_HMI (golden input) — full repaint and the same dirty / drag cases.
//!
//! Plain `Instant` timing (median of N runs), no external harness.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::io::Read;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use visusys_render::Fidelity;
    use visusys_render::geom::{Affine, Argb, Point, Rect};
    use visusys_render::images::NoImages;
    use visusys_render::scene::*;
    use visusys_render::service::{PageRenderer, RenderJob, Viewport, render_page_bgra};
    use visusys_render::source::PageSource;

    fn median(mut v: Vec<Duration>) -> Duration {
        v.sort();
        v[v.len() / 2]
    }

    fn item(i: usize, ops: Vec<DrawOp>, bounds: Rect) -> DrawItem {
        DrawItem {
            key: ElementKey::top(i as u32),
            source_id: None,
            type_name: "Synthetic".into(),
            identifier: String::new(),
            transform: Affine::IDENTITY,
            bounds: bounds.inflate(3.0),
            frame: bounds,
            ops,
            children: Vec::new(),
            fidelity: Fidelity::Exact,
        }
    }

    fn synthetic() -> Scene {
        let mut items = Vec::new();
        for i in 0..3000 {
            let x = (i % 60) as f64 * 32.0;
            let y = (i / 60) as f64 * 24.0;
            let r = Rect::new(x, y, 28.0, 20.0);
            let geom = match i % 3 {
                0 => Geom::RoundRect {
                    rect: r,
                    rx: 5.0,
                    ry: 5.0,
                },
                1 => Geom::Ellipse(r),
                _ => Geom::Polygon(vec![
                    Point::new(x, y + 20.0),
                    Point::new(x + 14.0, y),
                    Point::new(x + 28.0, y + 20.0),
                ]),
            };
            items.push(item(
                i,
                vec![DrawOp::Shape(ShapeOp {
                    geom,
                    fill: Some(Fill::Solid(Argb(0xFFFF_DD80))),
                    stroke: Some(Stroke {
                        color: Argb(0xFF20_3060),
                        width: 1.0,
                        dash: LineDash::Solid,
                    }),
                })],
                r,
            ));
        }
        for i in 0..1000 {
            let r = Rect::new((i % 20) as f64 * 96.0, (i / 20) as f64 * 24.0, 90.0, 20.0);
            items.push(item(
                3000 + i,
                vec![DrawOp::Text(TextOp {
                    text: format!("Value {i}"),
                    rect: r,
                    font: FontSpec {
                        family: "Arial".into(),
                        size_px: 12.0,
                        style: 0,
                    },
                    color: Argb::BLACK,
                    h: HAlign::Center,
                    v: VAlign::Center,
                    format: TextFormat::Clip,
                })],
                r,
            ));
        }
        Scene {
            size: (1920, 1200),
            items,
            ..Scene::default()
        }
    }

    fn b7() -> Scene {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden/inputs/B7_HMI.xml.gz");
        let mut gz = flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap());
        let mut xml = Vec::new();
        gz.read_to_end(&mut xml).unwrap();
        let mut s =
            SceneBuilder::flat_default().build_page(&PageSource::from_xml(&xml).unwrap(), 1);
        s.size = (1024, 768);
        s
    }

    fn bench(name: &str, scene: Scene, moved: &[usize]) {
        let vp = Viewport::page(&scene);
        let full = median(
            (0..7)
                .map(|_| {
                    let t = Instant::now();
                    render_page_bgra(&scene, &vp, None).unwrap();
                    t.elapsed()
                })
                .collect(),
        );
        // service: full, then dirty repaints of a moved selection, then drag layer
        let r = PageRenderer::new(Arc::new(NoImages), None);
        let scene = Arc::new(scene);
        r.submit(RenderJob {
            scene: scene.clone(),
            viewport: vp,
            dirty: None,
            exclude: vec![],
        });
        r.recv_timeout(Duration::from_secs(30)).unwrap();
        let keys: Vec<ElementKey> = moved.iter().map(|&i| ElementKey::top(i as u32)).collect();
        let mut dirty_t = Vec::new();
        let mut drag_t = Vec::new();
        for step in 1..=20 {
            let mut s2 = (*scene).clone();
            s2.revision = step;
            let mut rects = Vec::new();
            for &i in moved {
                let it = &mut s2.items[i];
                rects.push(it.bounds);
                it.transform = Affine::translate(3.0, 2.0).then_after(&it.transform);
                it.bounds.x += 3.0;
                it.bounds.y += 2.0;
                rects.push(it.bounds);
            }
            let t = Instant::now();
            r.submit(RenderJob {
                scene: Arc::new(s2),
                viewport: vp,
                dirty: Some(rects),
                exclude: vec![],
            });
            let mut paint = Duration::ZERO;
            while let Some(reg) = r.recv_timeout(Duration::from_millis(30)) {
                paint = paint.max(reg.paint_time);
            }
            let _ = t;
            dirty_t.push(paint);
            r.submit_drag_layer(scene.clone(), keys.clone(), (step as f64 * 3.0, 2.0), vp);
            let reg = r.recv_timeout(Duration::from_secs(5)).unwrap();
            drag_t.push(reg.paint_time);
        }
        println!(
            "{name:<10} full repaint {:>7.2} ms | dirty repaint ({} moved) {:>6.2} ms | drag layer {:>6.2} ms",
            full.as_secs_f64() * 1e3,
            moved.len(),
            median(dirty_t).as_secs_f64() * 1e3,
            median(drag_t).as_secs_f64() * 1e3,
        );
    }

    bench("synthetic", synthetic(), &[10, 11, 12, 3005, 3006]);
    bench("B7_HMI", b7(), &[17, 18, 19]);
}
