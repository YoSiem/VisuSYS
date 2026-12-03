//! Image comparison metrics for the calibration harness and golden tests.
//!
//! All functions take straight RGBA8 buffers of equal size.

/// A pixel rectangle `(x, y, w, h)`.
pub type PxRect = (u32, u32, u32, u32);

/// Comparison of two images (or a region of them).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    /// Mean absolute error over R, G, B (0–255).
    pub mae: f64,
    /// Percentage of pixels whose largest channel difference exceeds the
    /// threshold.
    pub pct_over: f64,
    /// Structural similarity of the luma (8×8 windows, 1 = identical).
    pub ssim: f64,
    /// Bounding box of the differing pixels (absolute coordinates).
    pub mismatch: Option<PxRect>,
    /// Number of pixels compared.
    pub pixels: u64,
}

fn clip_region(w: u32, h: u32, region: Option<PxRect>) -> PxRect {
    let (x, y, rw, rh) = region.unwrap_or((0, 0, w, h));
    let x = x.min(w);
    let y = y.min(h);
    (x, y, rw.min(w - x), rh.min(h - y))
}

fn luma(p: &[u8]) -> f64 {
    0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
}

/// Compares `a` and `b` (both `w × h` RGBA) inside `region`.
pub fn compare(
    a: &[u8],
    b: &[u8],
    w: u32,
    h: u32,
    region: Option<PxRect>,
    threshold: u8,
) -> Metrics {
    let (rx, ry, rw, rh) = clip_region(w, h, region);
    let mut sum = 0u64;
    let mut over = 0u64;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in ry..ry + rh {
        for x in rx..rx + rw {
            let i = ((y * w + x) * 4) as usize;
            let mut mx = 0u8;
            for c in 0..3 {
                let d = a[i + c].abs_diff(b[i + c]);
                sum += d as u64;
                mx = mx.max(d);
            }
            if mx > threshold {
                over += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let n = (rw as u64 * rh as u64).max(1);
    Metrics {
        mae: sum as f64 / (n as f64 * 3.0),
        pct_over: over as f64 * 100.0 / n as f64,
        ssim: ssim(a, b, w, h, (rx, ry, rw, rh)),
        mismatch: (over > 0).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1)),
        pixels: rw as u64 * rh as u64,
    }
}

/// Compares only the pixels inside `include` rectangles that are not inside
/// any `exclude` rectangle (e.g. exact-tier elements minus overlapping
/// approximate ones); other pixels count as identical.
pub fn compare_masked(
    a: &[u8],
    b: &[u8],
    w: u32,
    h: u32,
    include: &[PxRect],
    exclude: &[PxRect],
    threshold: u8,
) -> Metrics {
    let mut ma = vec![255u8; a.len()];
    let mut mb = vec![255u8; b.len()];
    let mut set = |r: &PxRect, from: bool| {
        let (x, y, rw, rh) = clip_region(w, h, Some(*r));
        for yy in y..y + rh {
            let s = ((yy * w + x) * 4) as usize;
            let e = s + (rw * 4) as usize;
            if from {
                ma[s..e].copy_from_slice(&a[s..e]);
                mb[s..e].copy_from_slice(&b[s..e]);
            } else {
                ma[s..e].fill(255);
                mb[s..e].fill(255);
            }
        }
    };
    for r in include {
        set(r, true);
    }
    for r in exclude {
        set(r, false);
    }
    compare(&ma, &mb, w, h, None, threshold)
}

/// Mean SSIM of the luma over 8×8 windows (step 4) inside `region`.
pub fn ssim(a: &[u8], b: &[u8], w: u32, _h: u32, region: PxRect) -> f64 {
    let (rx, ry, rw, rh) = region;
    if rw < 8 || rh < 8 {
        // tiny regions: fall back to 1 - normalised MAE of the luma
        let mut s = 0.0;
        let mut n = 0.0;
        for y in ry..ry + rh {
            for x in rx..rx + rw {
                let i = ((y * w + x) * 4) as usize;
                s += (luma(&a[i..]) - luma(&b[i..])).abs();
                n += 1.0;
            }
        }
        return if n > 0.0 { 1.0 - s / n / 255.0 } else { 1.0 };
    }
    const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
    const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);
    let mut total = 0.0;
    let mut count = 0.0;
    let mut y = ry;
    while y + 8 <= ry + rh {
        let mut x = rx;
        while x + 8 <= rx + rw {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for yy in y..y + 8 {
                for xx in x..x + 8 {
                    let i = ((yy * w + xx) * 4) as usize;
                    let la = luma(&a[i..]);
                    let lb = luma(&b[i..]);
                    sa += la;
                    sb += lb;
                    saa += la * la;
                    sbb += lb * lb;
                    sab += la * lb;
                }
            }
            let n = 64.0;
            let ma = sa / n;
            let mb = sb / n;
            let va = saa / n - ma * ma;
            let vb = sbb / n - mb * mb;
            let cov = sab / n - ma * mb;
            total += ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
            count += 1.0;
            x += 4;
        }
        y += 4;
    }
    if count > 0.0 { total / count } else { 1.0 }
}

/// Bounding box of "ink" inside `region`: pixels whose largest channel
/// differs from `bg` by more than `threshold`.
pub fn ink_bounds(
    img: &[u8],
    w: u32,
    h: u32,
    region: PxRect,
    bg: [u8; 3],
    threshold: u8,
) -> Option<PxRect> {
    let (rx, ry, rw, rh) = clip_region(w, h, Some(region));
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut any = false;
    for y in ry..ry + rh {
        for x in rx..rx + rw {
            let i = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| img[i + c].abs_diff(bg[c]))
                .max()
                .unwrap_or(0);
            if d > threshold {
                any = true;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    any.then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// A heat map: grey copy of `a` with differences in red (amplified ×4).
pub fn heatmap(a: &[u8], b: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for i in (0..out.len()).step_by(4) {
        let d = (0..3)
            .map(|c| a[i + c].abs_diff(b[i + c]))
            .max()
            .unwrap_or(0) as u32;
        let g = (luma(&a[i..]) * 0.35 + 165.0) as u8;
        if d > 2 {
            let v = (d * 4).min(255) as u8;
            out[i] = 255;
            out[i + 1] = 255 - v;
            out[i + 2] = 255 - v;
        } else {
            out[i] = g;
            out[i + 1] = g;
            out[i + 2] = g;
        }
        out[i + 3] = 255;
    }
    out
}

/// Places images side by side (all `w × h`) with a 4-px separator.
pub fn side_by_side(images: &[&[u8]], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let n = images.len() as u32;
    let gap = 4;
    let tw = w * n + gap * n.saturating_sub(1);
    let mut out = vec![0u8; (tw * h * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    for (k, img) in images.iter().enumerate() {
        let ox = k as u32 * (w + gap);
        for y in 0..h {
            let src = &img[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let d = ((y * tw + ox) * 4) as usize;
            out[d..d + src.len()].copy_from_slice(src);
        }
    }
    (out, tw, h)
}

/// Converts premultiplied BGRA (renderer output) to straight RGBA over an
/// opaque `bg` (alpha is flattened).
pub fn bgra_to_rgba(bgra: &[u8], bg: [u8; 3]) -> Vec<u8> {
    let mut out = vec![0u8; bgra.len()];
    for (s, d) in bgra.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        let a = s[3] as u32;
        let inv = 255 - a;
        d[0] = (s[2] as u32 + (bg[0] as u32 * inv + 127) / 255).min(255) as u8;
        d[1] = (s[1] as u32 + (bg[1] as u32 * inv + 127) / 255).min(255) as u8;
        d[2] = (s[0] as u32 + (bg[2] as u32 * inv + 127) / 255).min(255) as u8;
        d[3] = 255;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_and_different() {
        let a = vec![200u8; 16 * 16 * 4];
        let mut b = a.clone();
        let m = compare(&a, &b, 16, 16, None, 8);
        assert_eq!(m.mae, 0.0);
        assert!((m.ssim - 1.0).abs() < 1e-9);
        assert!(m.mismatch.is_none());
        let i = ((3 * 16 + 5) * 4) as usize;
        b[i] = 0;
        let m = compare(&a, &b, 16, 16, None, 8);
        assert_eq!(m.mismatch, Some((5, 3, 1, 1)));
        assert!(m.pct_over > 0.0);
        assert_eq!(
            ink_bounds(&b, 16, 16, (0, 0, 16, 16), [200, 200, 200], 8),
            Some((5, 3, 1, 1))
        );
    }
}
