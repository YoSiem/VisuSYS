//! Rasterises the logo masters into the committed binary icons.
//!
//! ```text
//! cargo run -p visusys-assets --example make_icons
//! ```
//!
//! Writes (paths relative to the repository root):
//! * `assets/visusys.ico`         16/20/24/32/40/48/64 (32-bit BMP) + 256 (PNG)
//! * `assets/visusys-command.ico` 16/32 (32-bit BMP), toolbar variant
//! * `assets/logo/visusys-256.png`
//! * `assets/logo/banner.png`     1280x320 README banner (needs system fonts)
//!
//! Small frames are BMP (not PNG) on purpose: older .NET `System.Drawing.Icon`
//! loaders used by CODESYS script commands reject PNG-compressed small frames.

use std::path::{Path, PathBuf};

use visusys_assets::app_icon::{COMMAND_16_SVG, mark_svg_for};
use visusys_assets::{Rgba8, RgbaImage, rasterize, rasterize_with_system_fonts};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn png_bytes(img: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let buf =
        image::RgbaImage::from_raw(img.width, img.height, img.pixels.clone()).expect("buffer size");
    buf.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("png encode");
    out
}

fn bmp_frame(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = (img.width, img.height);
    let mut out = Vec::new();
    // BITMAPINFOHEADER; height is doubled (XOR bitmap + AND mask).
    for v in [40u32, w, h * 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bpp
    out.extend_from_slice(&[0u8; 24]); // compression, size, ppm x/y, clr used/important
    for y in (0..h).rev() {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let p = &img.pixels[i..i + 4];
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    let mask_row = w.div_ceil(32) * 4;
    out.extend(std::iter::repeat_n(0u8, (mask_row * h) as usize));
    out
}

fn ico(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * frames.len() as u32;
    for (size, data) in frames {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in frames {
        out.extend_from_slice(data);
    }
    out
}

fn main() {
    let root = repo_root();
    let assets = root.join("assets");

    let mut app = Vec::new();
    for size in [16u32, 20, 24, 32, 40, 48, 64, 256] {
        let img = rasterize(mark_svg_for(size), size, Rgba8::WHITE).expect("mark renders");
        let data = if size >= 256 {
            png_bytes(&img)
        } else {
            bmp_frame(&img)
        };
        app.push((size, data));
        if size == 256 {
            std::fs::write(assets.join("logo").join("visusys-256.png"), png_bytes(&img))
                .expect("write png");
        }
    }
    std::fs::write(assets.join("visusys.ico"), ico(&app)).expect("write visusys.ico");

    let command = [(16u32, COMMAND_16_SVG), (32, mark_svg_for(32))]
        .into_iter()
        .map(|(size, svg)| {
            (
                size,
                bmp_frame(&rasterize(svg, size, Rgba8::WHITE).expect("command renders")),
            )
        })
        .collect::<Vec<_>>();
    std::fs::write(assets.join("visusys-command.ico"), ico(&command))
        .expect("write visusys-command.ico");

    let banner_svg =
        std::fs::read_to_string(assets.join("logo").join("banner.svg")).expect("read banner.svg");
    let banner = rasterize_with_system_fonts(&banner_svg, 1280, 320).expect("banner renders");
    std::fs::write(assets.join("logo").join("banner.png"), png_bytes(&banner))
        .expect("write banner.png");

    println!(
        "wrote visusys.ico, visusys-command.ico, logo/visusys-256.png, logo/banner.png under {}",
        assets.display()
    );
}
