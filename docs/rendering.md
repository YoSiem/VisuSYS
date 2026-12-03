# Rendering (`crates/visusys-render`)

VisuSYS draws pages the way the **CODESYS 3.5.22.30 visualization editor**
draws them. CODESYS uses GDI+, so VisuSYS does too: pages are rendered with
GDI+ (flat API through `windows-rs` 0.62) into an off-screen premultiplied
BGRA bitmap. The GUI shows that bitmap and draws selection overlays itself.
Fidelity means fidelity to the IDE editor (and TargetVisu on Windows) at
100 % / 96 DPI with the *Flat style 4.10*; WebVisu renders through HTML5
canvas and differs anyway.

## 1. Pipeline

```
archive tree ─┐                       ┌─ paint (GDI+, worker thread) ─► BGRA region ─► GUI texture
(export XML,  ├─► SceneBuilder ─► Scene ┤
 clipboard,   │   (CODESYS rules,       └─ render_page_to_image / render_to_png / thumbnails (CLI, tests)
 model Page) ─┘    styles, defaults)
```

| module | role |
|---|---|
| `source` | finds pages/elements in export / project-view XML (`PageSource::from_xml`) and clipboard payloads (`from_clipboard`); typed member access (`ElementNode`), colour and font decoding |
| `scene` | the **display list**: `Scene { size, background, items, revision }`, `DrawItem { key, source_id, type_name, transform, bounds, frame, ops, children, fidelity }`, `DrawOp` = `Shape` / `Text` / `CaptionFrame` / `Image` / `Placeholder` / `PushClip` / `PopClip`. Pure Rust, no GDI+ types. `SceneBuilder::build_page` (archive trees), `build_model_page` (`visusys_model::Page`, items carry the model `ElemId` in `source_id`) |
| `scene::StyleContext` | the active style: colours, fonts, values and image files (`flat_default()` = installed *Flat style 4.10*, else the builtin table) |
| `calibration` | every constant determined against CODESYS screenshots, with its evidence |
| `fidelity` | `fidelity(type) -> Exact / Approximate / Placeholder` |
| `images` | `ImageProvider` trait; `StyleImageProvider` decodes style images (PNG/BMP/JPEG via `image`, SVG via `resvg`, rasterised at device size) and image-pool pixels registered by the app |
| `gdip` (Windows) | safe RAII wrappers over the GDI+ flat API; **the only module with `unsafe`**, every block has a `// SAFETY:` comment |
| `paint` (Windows) | `Painter`: draws a scene, or only dirty device rectangles of it, for an origin and scale; font and image caches |
| `service` (Windows) | `PageRenderer` worker, `Viewport`, `render_page_to_image`, `render_to_png`, `render_element_thumbnail` |
| `compare` | MAE, % pixels over a threshold, SSIM, mismatch box, ink box, heat maps, masked comparison |

### GDI+ threading rules (enforced by the types)

* `Gdip` (startup token) is `!Send + !Sync`; the first token starts GDI+
  once per process. GDI+ is never shut down by a dropped token: tokens live
  in thread-locals, and `GdiplusShutdown` from a thread-exit destructor runs
  under the loader lock and deadlocked the test suite.
* Every GDI+ object borrows the token (`'g`) and holds a raw pointer, so it is
  `!Send + !Sync` and cannot outlive the token.
* `Bitmap` borrows the caller's pixel buffer mutably; `Graphics` borrows the
  bitmap mutably — the buffer cannot be read while GDI+ may write to it.
* The `PageRenderer` worker thread creates its own `Gdip`; only plain pixel
  buffers and `Arc<Scene>` cross threads. `gdip::live_objects()` counts live
  wrappers, `gdip::gdi_handle_count()` the process's GDI objects (leak tests).

### Viewport, zoom, crisp lines

`device = (world − origin) · zoom · device_scale`, zoom clamped to 0.1–32×.
At 100 % with an integer origin a page pixel is a device pixel, and GDI+'s
`PixelOffsetModeNone` puts pixel centres on integer coordinates — a 1-px frame
at `x` lies exactly on pixel column `x`, as in CODESYS. At other zooms GDI+
scales the same geometry (lines become anti-aliased like in the CODESYS
editor at that zoom; the editor's own zoom rendering was not captured).

### `PageRenderer` (app API)

```rust
let r = PageRenderer::new(Arc::new(StyleImageProvider::new()), Some(Box::new(move || ctx.request_repaint())));
r.submit(RenderJob { scene: Arc::new(scene), viewport, dirty: None, exclude: vec![] });   // full
r.submit(RenderJob { scene, viewport, dirty: Some(vec![old_bounds, new_bounds]), exclude: vec![] }); // incremental
r.submit(RenderJob { .., exclude: dragged_keys.clone() });           // static layer while dragging
r.submit_drag_layer(scene, dragged_keys, (dx, dy), viewport);        // per frame
while let Some(region) = r.try_recv() { /* region.rect, region.bgra, region.full, region.kind */ }
```

* Only the newest page job is rendered; superseded queued jobs are dropped
  and their dirty rectangles are merged into the newest one if the viewport
  is unchanged (`RendererStats::cancelled`).
* The worker keeps the last page surface: a dirty job repaints only the
  (coalesced) dirty device rectangles and returns just those pixels
  (`full = false`), ready for `TextureHandle::set_partial`; a pure pan reuses
  the overlapping part and paints only the exposed strips.
* The drag layer contains only the dragged items, translated, on a
  transparent bitmap the size of their bounds (`RegionKind::DragLayer`).
* Synchronous helpers for CLI/tests: `render_page_to_image`,
  `render_page_bgra`, `render_to_png`, `render_element_thumbnail(item, size,
  max_zoom, images)` (transparent background, aspect kept).

## 2. Element tiers

`fidelity(type_name)` (case-insensitive) returns the tier; the GUI badges
non-exact elements.

| tier | element types | how they are drawn |
|---|---|---|
| **Exact** | `VisuFbElemSimple` (rectangle, rounded rectangle, ellipse), `VisuFbElemLine`, `VisuFbElemPolygon` (polygon, polyline, Bézier), `VisuFbElemPie`, `VisuFbLabel`, `VisuFbElemTextfield`, `VisuFbElemButton`, `VisuFbGroupBox`, `VisuFbFrame` (unreferenced: "Will be a Frame" box), `VisuFbElemImage`, `VisuFbGroup` | calibrated against the reference screenshots (§4) |
| **Approximate** | check box, radio buttons, combo boxes (integer/array), spin box, slider, scroll bar, progress bar, tab control, table (background), lamp, dip/power/push/push-LED/rocker/rotary switches, invisible input (dotted outline), bar display (incl. image variant), meters 90/180/360 (and the free meter), potentiometer, image switcher | style colours (`Element-Control-Color`, `…-BrightColor`, `…-HighlightColor`, …), style fonts, and the style's **SVG images** for lamps, switches, meters, potentiometer, check box and radio button; scale labels and needle approximated at mid-scale |
| **Placeholder** | trend, trace, XY chart, histogram, donut chart, round slider, alarm table/banner, legend, date/time controls, calendar, clock, text editor, web browser, ActiveX, 3D path, camera, waiting symbols, HTML5 controls, unknown types | light grey box, dashed border, glyph (chart / table / banner / clock / web / unknown) and the type name |

Rules the builder applies (CODESYS editor behaviour):

* Geometry from `m_StaticPosition`; points-based elements from their
  `pPoints.[k]` members; group children relative to the parent group.
* Rotation (`m_iAngle`) clockwise about `m_StaticCenter`; text rotates with
  the element.
* Named style colours/fonts are resolved through the active style (the cached
  value in the element is the fallback); a font's `NamedColor` wins over its
  `ExplicitColor` (B7 title stays black).
* Line elements use `_StaticLineWidth` / `_StaticPenStyle` / `dwNormalColor`.
* The editor shows the **normal state**: alarm colours, colour/visibility
  variables, animations and input configuration are ignored; text
  placeholders (`%s`, `%2.1f`) are displayed literally.
* `PS_HOLLOW` = no frame, `BS_HOLLOW` = no fill, width 0 = width 1.
* Gradients: type 0 linear, 1 radial, 2 axial; one-colour mode is drawn as
  the flat colour (B4 row 4).
* Pie: the sector runs counter-clockwise (screen) from `m_AngleEnd` to
  `m_AngleBegin`.
* Flat-style buttons ignore their fill/frame members (format notes, trap 4).
* Images whose pixels are unavailable (pool image not supplied, no id) are
  not drawn — the B6 image element without an id shows nothing in CODESYS.
* Font fallback chain when a family is missing: requested family →
  Arial → Segoe UI → Tahoma → Microsoft Sans Serif; a missing style variant
  falls back to the regular face.
* Hostile input: coordinates clamped to ±10⁶, ≤ 4096 points, ≤ 4096 text
  characters, group depth ≤ 32, non-finite values rejected before GDI+;
  a failing GDI+ call skips that operation (`PaintStats::errors`) and never
  aborts the page.

## 3. Text

Text is drawn with `GdipDrawString`, i.e. by the same engine as CODESYS:

| setting | value | evidence |
|---|---|---|
| `TextRenderingHint` | `ClearTypeGridFit` | colour fringes in `zoom_details/B2_TextLayout__text_LT_box` |
| `StringFormat` | copy of `GenericDefault` (1/6 em side padding), hotkey prefix none | B2 LEFT ink at x+3, RIGHT ink at x+w−4 (Arial 16) |
| layout box | the element rectangle `(x, y, w, h)`, no extra insets; buttons `(x, y, w−1, h)` | B2 all nine alignments pixel-identical; B7 buttons |
| `NONE` | `NoWrap`, no trimming, clipped at the box (centred text clipped on both sides) | B2 element 10 |
| `LINEBREAK` | word wrap | B2 elements 12/13 |
| `ELLIPSIS` | `NoWrap` + `EllipsisCharacter` | B2 elements 14/15 |
| font unit | pixels (`UnitPixel`), style bits 1/2/4/8 | findings C3; B1 |
| text contrast | GDI+ default 4 | B1/B2 pixel-identical |

Measured: on B1 (28 strings, 4 families × 5 sizes, 8 style combinations)
and B2 (20 layouts) every string's ink box equals CODESYS's in position and
size (Δ = 0 px; the test asserts ±1 px), i.e. advance widths match exactly.
`Painter::measure_text` / `measure_chars` (`MeasureString` /
`MeasureCharacterRanges`) give the same metrics for carets and hit tests.

## 4. Calibration

Ground truth: `research/06-ide-experiments/render-reference/` — 8 pages, 245
elements, screenshots of the CODESYS editor canvas (pixel (0,0) = page
(0,0), so no alignment search is needed; the harness confirms the best
integer shift is (0,0) on every page except B6 before the controls were
drawn).

Harness: `cargo run -p visusys-render --example compare -- <reference dir>
[--page NAME] [--elements]` (or set `VISUSYS_RENDER_REFERENCE`). It renders
each page from its XML export at 100 %, prints per page MAE (0–255), % pixels
whose largest channel differs by > 24 levels, SSIM, the best shift, the same
metrics for the **exact-tier mask** (exact elements minus overlapping
approximate/placeholder ones), and with `--elements` per element MAE, %,
SSIM, mismatch box relative to the element and the ink box delta. It writes
`<page>_side.png` (reference | ours | heat map), `_ours.png`, `_heat.png` to
`target/render-compare/`.

The reference screenshots have an editor tint of up to 4 levels in the top
≈ 40 rows; the > 24 threshold ignores it, the MAE does not (≈ 0.03 of every
page's MAE).

### Iterations (page: MAE / % > 24 / SSIM; exact-tier mask in brackets)

| step | change | B1 | B2 | B3 | B3b | B4 | B5 | B6 | B7 |
|---|---|---|---|---|---|---|---|---|---|
| 0 | initial: AA, `PixelOffsetModeNone`, ClearTypeGridFit, GenericDefault, no insets, radius 5 | 0.077 / 0.019 / 0.9999 | 0.106 / 0.124 / 0.9998 | 0.525 / 0.426 / 0.9928 | 0.148 / 0.089 / 0.9984 | 3.687 / 7.894 / 0.9948 | 0.566 / 0.710 / 0.9889 | 35.64 / 25.37 / 0.677 [0.710 / 0.694] | 5.836 / 4.855 / 0.939 |
| 1 | radial = circle to farthest corner, axial flat band 0.45–0.55 | | | | | 0.377 / 0.221 / 0.9998 | | | |
| 2 | `isAngleScalable = false` | | | | | 0.234 / 0.000 / 0.9999 | | | |
| 3 | non-solid strokes aliased; pie box (x−1, y−1, w+1, h+1) | | | 0.069 / 0.003 / 0.9998 | | | 0.389 / 0.488 / 0.9945 | | |
| 4 | bevel joins for polygon-family strokes | | | 0.068 / 0.001 / 0.9998 | | | | | |
| 5 | rotated rectangles: rounded rotated corners | | | | | | 0.173 / 0.181 / 0.9980 | | |
| 6 | multi-line texts black (the "dark red" was ClearType fringing) | | 0.072 / 0.001 / 0.9999 | | | | | | |
| 7 | frame hint in the flat font (Arial 12); button fill (w+1)×(h+1); group box frame/caption geometry; button text box | | | | | | | [0.487 / 0.396] | |
| 8 | approximate tier (controls, style SVGs, meters) | | | | | | | 9.70 / 7.03 / 0.878 | 2.275 / 2.280 / 0.971 |
| 9 | 180° meter image in the half box; exact-tier mask excludes approximate items; potentiometer ticks inside | | | | | | | 8.04 / 5.52 / 0.899 [0.017 / 0.001 / 1.0000] | 0.311 / 0.407 / 0.996 [0.044 / 0.000 / 1.0000] |

### Final numbers

| page | page MAE | page % > 24 | page SSIM | exact-tier MAE | exact-tier % > 24 | exact-tier SSIM |
|---|---|---|---|---|---|---|
| B1_Fonts | 0.077 | 0.019 | 0.9999 | 0.061 | 0.019 | 0.9999 |
| B2_TextLayout | 0.072 | 0.001 | 0.9999 | 0.048 | 0.001 | 0.9999 |
| B3_Shapes | 0.068 | 0.001 | 0.9998 | 0.055 | 0.001 | 0.9998 |
| B3b_Lines | 0.035 | 0.000 | 1.0000 | 0.011 | 0.000 | 1.0000 |
| B4_Gradient | 0.234 | 0.000 | 0.9999 | 0.212 | 0.000 | 1.0000 |
| B5_Rotation | 0.173 | 0.181 | 0.9980 | 0.116 | 0.181 | 0.9981 |
| B6_Controls | 8.04 | 5.52 | 0.899 | 0.017 | 0.001 | 1.0000 |
| B7_HMI | 0.311 | 0.407 | 0.996 | 0.044 | 0.000 | 1.0000 |

Most exact-tier elements are pixel-identical (MAE 0.00); the residuals are
listed in §6. The approximate tier dominates the B6/B7 page numbers (meters,
potentiometer, histogram/donut/round-slider placeholders).

### Calibrated constants (`src/calibration.rs`)

Each constant carries its evidence in the source. Summary:

| constant | value | decided by |
|---|---|---|
| `SHAPE_ANTIALIAS` | on | B3b diagonal ramps, ellipse edges |
| `PIXEL_OFFSET_HALF` | off | B1/B2 1-px frames on columns x and x+w |
| `TEXT_CLEARTYPE`, `TEXT_CONTRAST`, `TEXT_GENERIC_DEFAULT`, `TEXT_INSET` | ClearTypeGridFit, 4, GenericDefault, 0 | B1/B2 pixel-identical, ink boxes Δ 0 |
| `STYLE_CORNER_RADIUS` | 5 | B3 row 2 MAE 0.00 |
| `RADIAL_BOX_GROW` | 1 | B4 radial profiles (R 73.4 / 145.5 px) |
| `AXIAL_BAND` | 0.45–0.55 | B4 axial 0° profile |
| `LINEAR_ANGLE_SCALABLE` | false | B4 45° MAE 4.64 → 0.58 |
| `DASHED_ALIASED` | true | B3 dash phases 80/80 probe pixels |
| `PIE_RECT_ADJUST` | (−1, −1, +1) | B3 pies MAE → 0.00 |
| `POLY_JOIN` | bevel | B3 3-px vertices (sweep in source) |
| `ROTATED_RECT_INTEGER_CORNERS` | true | B5 0.488 % → 0.181 % |
| `FRAME_HINT_*` | "Will be a Frame", 0xBEBEBE border, flat font | B6 frame MAE 0.00 |
| `GROUPBOX_*` | 2-px 0x969696 frame at x+1…x+w, top at half caption line, caption at x+13 / y−1, gap (4.5, −1.5) | B6 group box 0.02 % |
| `BUTTON_FILL_GROW`, `BUTTON_TEXT_RECT_ADJUST` | 1; (0, 0, −1, 0) | B6/B7 buttons MAE 0.01 |

Corrections to the research notes found by calibration: texts with line
feeds are **not** coloured dark red (B2: black renders pixel-identical; the
impression comes from ClearType fringes); the frame hint uses the element's
flat font members, not its style font.

## 5. Tests, goldens, benchmarks

* `tests/golden/inputs/*.xml.gz` — the reference page exports, minimised by
  `examples/make_goldens.rs` (members holding large embedded type-node
  trees, never read by the renderer, are dropped; the tool asserts the scene
  is unchanged). ≈ 81 KB for all eight pages.
* `tests/golden/reference/*.png` — the CODESYS canvas crops (page content
  only, no window chrome, no PNG text chunks; checked for personal data).
* `tests/golden/ours/*.png` — our renders with the builtin Flat style table
  (no installed style or images needed, deterministic on any Windows).
* `tests/golden.rs` (Windows, skipped without Arial/Segoe UI/Tahoma/Courier
  New): ours vs goldens (MAE ≤ 0.25, ≤ 0.05 % > 24, writes `<page>.new.png`
  on failure); exact tier vs CODESYS (MAE ≤ 0.3, ≤ 0.05 % > 24, B5 ≤ 0.3 %,
  SSIM ≥ 0.995); every B1/B2 text ink box within ±1 px.
* `tests/robustness.rs` (Windows): all toolbox templates of
  `visusys_model::TemplateStore` at zoom 0.1/0.5/1/2.5/8/32 plus thumbnails
  without a single GDI+ error; degenerate/hostile members (zero/negative
  sizes, ±2·10⁹ coordinates, garbage numbers, empty/long text, missing font,
  100 000-px font, unknown enums); hand-made NaN/empty ops; seeded random
  member mutations of every template; 10 000-element page; leak loop (40
  page renders + thumbnails: wrapper objects back to baseline, GDI handles
  stable).
* `tests/service.rs` (Windows): a dirty-rect repaint patched into the cached
  surface is byte-identical to a full render; superseded jobs are dropped;
  the drag layer has the dragged item's size and position; a
  `visusys_model` page yields the same ops as the export.
* `tests/scene.rs` (any OS): builder rules on the golden inputs.
* `benches/render.rs`: see §7.

Regenerate goldens after an intended rendering change:
`cargo run -p visusys-render --example make_goldens -- <reference dir>`.

## 6. Known deviations from CODESYS

* **Rotated text** (B5): rotated strings differ by up to one pixel row in
  places (0.18 % of the page; GDI+ cannot apply ClearType to rotated text and
  the exact origin rounding CODESYS uses for rotated text was not found by
  ±0.5/±1 px sweeps).
* **Polygon joins** (B3): ≤ 9 pixels at obtuse vertices of 3-px polygon
  strokes (bevel is the best of the joins tried).
* **B1**: a few isolated pixels inside glyphs of the smallest sizes (≤ 0.3 %
  per element, ink boxes identical).
* **Rotation of other shapes**: only rectangles use the rounded-corner rule
  (only rectangles are in the reference); rotated ellipses, rounded
  rectangles and polygons are rotated exactly.
* **Approximate tier**: meter scales (tick lengths, label radii, needle
  shape), potentiometer knob, progress-bar segments, slider, scroll bar and
  spin box details are read off B6 by eye; check box / radio buttons use the
  style SVGs. Styles other than Flat are untested.
* **Placeholders**: trend, trace, charts, alarm table/banner, date/time,
  web/ActiveX/HTML5 controls are not rendered.
* **Frames and tabs** with referenced visualizations: drawn as the editor's
  "Will be a Frame" box; the referenced page content is not drawn.
* **Image pool** contents must be supplied through an `ImageProvider`;
  missing images draw nothing (as observed for an element without an id;
  the look of an id that cannot be resolved was not captured).
* **Zoom ≠ 100 %, other DPI**: geometry scales exactly, but the CODESYS
  editor at other zoom levels was not captured.
* SVG style images are rasterised by `resvg`, not by CODESYS's SVG renderer;
  small anti-aliasing differences are expected (approximate tier only).

## 7. Performance

`cargo bench -p visusys-render` (release, `lto = thin`; Windows 11, measured
2026-12-02 on the development laptop; medians):

| case | full repaint | dirty repaint of a moved selection | drag layer |
|---|---|---|---|
| synthetic 3000 shapes + 1000 texts, 1920×1200 | 25.5 ms | 0.38 ms (5 elements moved by 3/2 px, worker paint time) | 0.27 ms |
| B7_HMI 1024×768 (28 elements) | 1.6 ms | 0.22 ms (3 buttons) | 0.25 ms |

The research measurement for a comparable synthetic page was 51–58 ms per
full frame; 60 fps dragging needs < 16 ms per frame, and the drag layer plus
the drop-time dirty repaint stay below 1 ms. A 10 000-element page renders in
the debug test build without errors (`tests/robustness.rs` prints the time).
The full repaint is the only case that scales with the page; the GUI should
use dirty rectangles and the drag layer during interaction.
