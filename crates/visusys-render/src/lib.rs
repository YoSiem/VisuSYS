//! # visusys-render
//!
//! The page renderer of VisuSYS. CODESYS draws its visualization editor with
//! GDI+, so this crate renders pages with **GDI+ through `windows-rs`** into an
//! off-screen premultiplied BGRA bitmap; the GUI only shows that bitmap and
//! draws selection overlays itself.
//!
//! ## Layers
//!
//! * [`source`] — finds pages/elements in archive trees (export XML,
//!   project-view XML, clipboard payloads) and decodes member values.
//! * [`scene`] — a renderer-independent **display list** ([`scene::Scene`],
//!   [`scene::DrawItem`], [`scene::DrawOp`]) built by
//!   [`scene::SceneBuilder`], which holds the CODESYS knowledge (members per
//!   element type, defaults, styles, editor display rules). Pure Rust.
//! * [`fidelity`](mod@fidelity) — how faithfully each element type is drawn
//!   ([`fidelity::Fidelity`]).
//! * [`calibration`] — every constant that was determined by comparing with
//!   CODESYS screenshots, with its evidence.
//! * [`images`] — the [`images::ImageProvider`] trait and a provider for
//!   style images (PNG/BMP/JPEG via `image`, SVG via `resvg`).
//! * `gdip` (Windows) — safe RAII wrappers over the GDI+ flat API; the only
//!   module with `unsafe`.
//! * `paint` (Windows) — draws a scene (or a dirty region of it) into a BGRA
//!   buffer for a viewport, zoom and device scale.
//! * `service` (Windows) — `PageRenderer` (worker thread, job queue with
//!   cancellation, surface cache, drag layer) and the synchronous helpers
//!   `render_page_to_image`, `render_to_png`, `render_element_thumbnail`.
//! * [`compare`] — image metrics (MAE, % differing, SSIM, mismatch bounds)
//!   for the calibration harness and golden tests.
//!
//! See `docs/rendering.md` for the pipeline, tiers and calibration evidence.
//!
//! ## Example (Windows)
//!
//! ```no_run
//! # #[cfg(windows)] {
//! use visusys_render::{SceneBuilder, source::PageSource, service::{Viewport, render_to_png}};
//! let page = PageSource::from_xml_file("page.export.xml".as_ref()).unwrap();
//! let scene = SceneBuilder::flat_default().build_page(&page, 1);
//! render_to_png("page.png".as_ref(), &scene, &Viewport::page(&scene), None).unwrap();
//! # }
//! ```

#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod calibration;
pub mod compare;
pub mod fidelity;
pub mod geom;
pub mod images;
pub mod scene;
pub mod source;

#[cfg(windows)]
pub mod gdip;
#[cfg(windows)]
pub mod paint;
#[cfg(windows)]
pub mod service;

pub use fidelity::{Fidelity, fidelity};
pub use geom::{Affine, Argb, Point, Rect};
pub use images::ImageProvider;
pub use scene::{DrawItem, DrawOp, ElementKey, Scene, SceneBuilder};
#[cfg(windows)]
pub use service::{
    PageRenderer, RenderJob, RenderedRegion, Viewport, render_element_thumbnail,
    render_page_to_image, render_to_png,
};
