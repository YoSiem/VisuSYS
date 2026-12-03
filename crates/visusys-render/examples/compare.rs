//! Calibration harness: renders every reference page from its XML export at
//! 100 % and compares it with the CODESYS editor screenshot.
//!
//! ```text
//! cargo run -p visusys-render --example compare -- <reference dir> [--page NAME] [--out DIR] [--elements]
//! ```
//!
//! `<reference dir>` contains one folder per page (`B1_Fonts/B1_Fonts.png`,
//! `B1_Fonts/B1_Fonts.export.xml`, …); it defaults to the environment
//! variable `VISUSYS_RENDER_REFERENCE`. The screenshots are canvas crops
//! whose pixel (0, 0) is page coordinate (0, 0) (see the research notes), so
//! no alignment search is needed; the harness still reports the best
//! integer shift in ±2 px as a sanity check.
//!
//! Output: a table per page and per element (MAE, % of pixels differing by
//! more than 24 levels, SSIM, mismatch box relative to the element, ink box
//! delta) and `ref | ours | heat` PNGs in `<out>` (default
//! `target/render-compare`).

#[cfg(not(windows))]
fn main() {
    eprintln!("the comparison harness needs GDI+ (Windows)");
}

#[cfg(windows)]
fn main() {
    win::main();
}

#[cfg(windows)]
mod win {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use visusys_render::compare::{compare, heatmap, ink_bounds, side_by_side};
    use visusys_render::images::StyleImageProvider;
    use visusys_render::scene::{DrawItem, SceneBuilder};
    use visusys_render::service::{Viewport, render_page_to_image};
    use visusys_render::source::PageSource;
    use visusys_render::{Fidelity, Rect};

    const THRESHOLD: u8 = 24;

    fn mode_color(img: &[u8], w: u32, r: (u32, u32, u32, u32)) -> [u8; 3] {
        let mut m: HashMap<[u8; 3], u32> = HashMap::new();
        for y in r.1..r.1 + r.3 {
            for x in r.0..r.0 + r.2 {
                let i = ((y * w + x) * 4) as usize;
                *m.entry([img[i], img[i + 1], img[i + 2]]).or_default() += 1;
            }
        }
        m.into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(c, _)| c)
            .unwrap_or([255, 255, 255])
    }

    fn region(r: &Rect, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        let c = r
            .round_out()
            .intersect(&Rect::new(0.0, 0.0, w as f64, h as f64))?;
        Some((c.x as u32, c.y as u32, c.w as u32, c.h as u32))
    }

    fn flatten<'a>(items: &'a [DrawItem], out: &mut Vec<&'a DrawItem>) {
        for i in items {
            out.push(i);
            flatten(&i.children, out);
        }
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut dir: Option<PathBuf> =
            std::env::var_os("VISUSYS_RENDER_REFERENCE").map(PathBuf::from);
        let mut only: Option<String> = None;
        let mut out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/render-compare");
        let mut per_element = false;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--page" => only = it.next().cloned(),
                "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
                "--elements" => per_element = true,
                other => dir = Some(PathBuf::from(other)),
            }
        }
        let Some(dir) = dir else {
            eprintln!("usage: compare <reference dir> (or set VISUSYS_RENDER_REFERENCE)");
            std::process::exit(2);
        };
        std::fs::create_dir_all(&out).expect("output dir");
        let builder = SceneBuilder::flat_default();
        let images = Arc::new(StyleImageProvider::new());
        let mut pages: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("reference dir")
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join(format!("{}.png", name(p))).is_file())
            .collect();
        pages.sort();
        println!(
            "{:<14} {:>7} {:>8} {:>7} {:>6}  exact-tier: {:>7} {:>8} {:>7}",
            "page", "MAE", "%>24", "SSIM", "shift", "MAE", "%>24", "SSIM"
        );
        for p in pages {
            let n = name(&p);
            if only.as_deref().is_some_and(|o| o != n) {
                continue;
            }
            run_page(&p, &n, &builder, images.clone(), &out, per_element);
        }
    }

    fn name(p: &Path) -> String {
        p.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    }

    fn run_page(
        p: &Path,
        n: &str,
        builder: &SceneBuilder,
        images: Arc<StyleImageProvider>,
        out: &Path,
        per_element: bool,
    ) {
        let refimg = image::open(p.join(format!("{n}.png")))
            .expect("png")
            .to_rgba8();
        let (w, h) = refimg.dimensions();
        let refpx = refimg.into_raw();
        let page = PageSource::from_xml_file(&p.join(format!("{n}.export.xml"))).expect("xml");
        let mut scene = builder.build_page(&page, 1);
        scene.size = (w, h);
        let vp = Viewport {
            world: Rect::new(0.0, 0.0, w as f64, h as f64),
            zoom: 1.0,
            device_scale: 1.0,
        };
        let t0 = std::time::Instant::now();
        let ours = render_page_to_image(&scene, &vp, Some(images)).expect("render");
        let dt = t0.elapsed();
        let m = compare(&refpx, &ours.pixels, w, h, None, THRESHOLD);
        // sanity: best integer shift
        let mut best = (0i32, 0i32, f64::MAX);
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let mut s = 0u64;
                let mut cnt = 0u64;
                for y in 8..h as i32 - 8 {
                    for x in (8..w as i32 - 8).step_by(2) {
                        let i = ((y as u32 * w + x as u32) * 4) as usize;
                        let j = (((y + dy) as u32 * w + (x + dx) as u32) * 4) as usize;
                        s += refpx[i].abs_diff(ours.pixels[j]) as u64;
                        cnt += 1;
                    }
                }
                let v = s as f64 / cnt.max(1) as f64;
                if v < best.2 {
                    best = (dx, dy, v);
                }
            }
        }
        // exact-tier mask: union of exact element regions
        let mut flat = Vec::new();
        flatten(&scene.items, &mut flat);
        let mut mask_ref = vec![255u8; refpx.len()];
        let mut mask_our = vec![255u8; refpx.len()];
        for it in flat
            .iter()
            .filter(|i| i.fidelity == Fidelity::Exact && i.children.is_empty())
        {
            if let Some((x, y, rw, rh)) = region(&it.bounds, w, h) {
                for yy in y..y + rh {
                    let a = ((yy * w + x) * 4) as usize;
                    let b = a + (rw * 4) as usize;
                    mask_ref[a..b].copy_from_slice(&refpx[a..b]);
                    mask_our[a..b].copy_from_slice(&ours.pixels[a..b]);
                }
            }
        }
        // remove the regions of approximate/placeholder elements
        for it in flat.iter().filter(|i| i.fidelity != Fidelity::Exact) {
            if let Some((x, y, rw, rh)) = region(&it.bounds, w, h) {
                for yy in y..y + rh {
                    let a = ((yy * w + x) * 4) as usize;
                    let b = a + (rw * 4) as usize;
                    mask_ref[a..b].fill(255);
                    mask_our[a..b].fill(255);
                }
            }
        }
        let me = compare(&mask_ref, &mask_our, w, h, None, THRESHOLD);
        println!(
            "{:<14} {:>7.3} {:>7.3}% {:>7.4} {:>3},{:<2}  exact-tier: {:>7.3} {:>7.3}% {:>7.4}   ({} items, {:.1} ms)",
            n,
            m.mae,
            m.pct_over,
            m.ssim,
            best.0,
            best.1,
            me.mae,
            me.pct_over,
            me.ssim,
            flat.len(),
            dt.as_secs_f64() * 1000.0
        );
        let heat = heatmap(&refpx, &ours.pixels, w, h);
        let (sbs, sw, sh) = side_by_side(&[&refpx, &ours.pixels, &heat], w, h);
        let _ = image::save_buffer(
            out.join(format!("{n}_side.png")),
            &sbs,
            sw,
            sh,
            image::ExtendedColorType::Rgba8,
        );
        let _ = image::save_buffer(
            out.join(format!("{n}_ours.png")),
            &ours.pixels,
            w,
            h,
            image::ExtendedColorType::Rgba8,
        );
        let _ = image::save_buffer(
            out.join(format!("{n}_heat.png")),
            &heat,
            w,
            h,
            image::ExtendedColorType::Rgba8,
        );
        if per_element {
            for it in &flat {
                let Some(r) = region(&it.bounds, w, h) else {
                    continue;
                };
                let em = compare(&refpx, &ours.pixels, w, h, Some(r), THRESHOLD);
                let f = it.frame;
                let mis = em
                    .mismatch
                    .map(|(x, y, mw, mh)| {
                        format!("({:+},{:+} {}x{})", x as f64 - f.x, y as f64 - f.y, mw, mh)
                    })
                    .unwrap_or_else(|| "-".into());
                // ink box delta inside the frame (2 px inset, skips 1-px frames)
                let inner = Rect::new(f.x + 2.0, f.y + 2.0, f.w - 3.0, f.h - 3.0);
                let ink = region(&inner, w, h).and_then(|ir| {
                    if ir.2 < 2 || ir.3 < 2 {
                        return None;
                    }
                    let bg = mode_color(&refpx, w, ir);
                    let a = ink_bounds(&refpx, w, h, ir, bg, 60)?;
                    let b = ink_bounds(&ours.pixels, w, h, ir, bg, 60)?;
                    Some(format!(
                        "ink d=({:+},{:+}) size ref {}x{} ours {}x{}",
                        b.0 as i64 - a.0 as i64,
                        b.1 as i64 - a.1 as i64,
                        a.2,
                        a.3,
                        b.2,
                        b.3
                    ))
                });
                println!(
                    "    {:<16} {:<28} {:<11} MAE {:>6.2} >24 {:>6.2}% SSIM {:.4} mis {} {}",
                    it.identifier,
                    it.type_name,
                    format!("{:?}", it.fidelity),
                    em.mae,
                    em.pct_over,
                    em.ssim,
                    mis,
                    ink.unwrap_or_default()
                );
            }
        }
    }
}
