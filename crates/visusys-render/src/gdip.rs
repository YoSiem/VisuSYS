//! Safe RAII wrappers over the GDI+ flat API (`gdiplus.dll`).
//!
//! This is the only module of the crate that contains `unsafe` code.
//!
//! # Threading rules
//!
//! GDI+ objects may be used from any thread, but never from two threads at
//! the same time, and none may outlive `GdiplusShutdown`. The wrappers
//! enforce both statically:
//!
//! * [`Gdip`] is the startup token. It is `!Send` and `!Sync`, so it lives on
//!   the thread that created it. The first token starts GDI+ for the process
//!   (`GdiplusStartup`, once); GDI+ is deliberately **never shut down** by a
//!   dropped token: tokens live in thread-locals of worker/test threads, and
//!   `GdiplusShutdown` from a thread-exit (TLS) destructor runs under the
//!   loader lock and deadlocks with GDI+'s own background thread (observed in
//!   the test suite). The process exit releases GDI+.
//! * Every object ([`Pen`], [`Brush`], [`Path`], [`Font`], …) borrows the
//!   token (`'g`) and holds a raw pointer, which makes it `!Send + !Sync`. It
//!   therefore cannot outlive the token nor be moved to another thread.
//! * A [`Bitmap`] borrows the caller's pixel buffer mutably for its lifetime;
//!   a [`Graphics`] borrows the bitmap mutably, so the buffer cannot be read
//!   while GDI+ may still write to it.
//!
//! The renderer's worker thread creates its own [`Gdip`] and keeps every GDI+
//! object on that thread; only plain pixel buffers cross threads.
//!
//! [`live_objects`] counts live wrapper objects (for leak tests).

#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Graphics::GdiPlus as gp;
use windows::core::PCWSTR;

use crate::geom::{Affine, Argb, Point, Rect};

/// `PixelFormat32bppPARGB` (premultiplied BGRA in memory).
const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;

static LIVE: AtomicIsize = AtomicIsize::new(0);

/// Number of live GDI+ wrapper objects in the process (bitmaps, graphics,
/// pens, brushes, paths, fonts, families, formats, images). Used by the
/// leak tests.
pub fn live_objects() -> isize {
    LIVE.load(Ordering::SeqCst)
}

/// Number of GDI objects owned by this process (`GetGuiResources`), for
/// leak tests. GDI+ creates GDI objects internally (fonts, DCs).
pub fn gdi_handle_count() -> u32 {
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources};
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no
    // closing; GetGuiResources only reads counters.
    unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
}

fn inc() {
    LIVE.fetch_add(1, Ordering::SeqCst);
}
fn dec() {
    LIVE.fetch_sub(1, Ordering::SeqCst);
}

/// A failed GDI+ call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GdipError {
    /// The flat API returned a non-`Ok` status.
    #[error("GDI+ {call} failed with status {status}")]
    Status {
        /// Function name.
        call: &'static str,
        /// `Gdiplus::Status` value.
        status: i32,
    },
    /// An argument was rejected before calling GDI+.
    #[error("invalid argument: {0}")]
    Invalid(&'static str),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, GdipError>;

fn check(call: &'static str, st: gp::Status) -> Result<()> {
    if st == gp::Ok {
        Ok(())
    } else {
        Err(GdipError::Status { call, status: st.0 })
    }
}

static STARTED: OnceLock<std::result::Result<usize, GdipError>> = OnceLock::new();

/// GDI+ startup token for the current thread (see the module docs).
pub struct Gdip {
    _not_send: PhantomData<*const ()>,
}

impl Gdip {
    /// Starts GDI+ for the process (first call only) and returns a
    /// thread-bound token.
    pub fn new() -> Result<Gdip> {
        STARTED
            .get_or_init(|| {
                let input = gp::GdiplusStartupInput {
                    GdiplusVersion: 1,
                    ..Default::default()
                };
                let mut token = 0usize;
                // SAFETY: `input` and `token` are valid for the call; a null
                // output pointer is allowed when SuppressBackgroundThread is
                // false. Runs once per process (OnceLock).
                let st = unsafe { gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
                check("GdiplusStartup", st).map(|_| token)
            })
            .clone()?;
        Ok(Gdip {
            _not_send: PhantomData,
        })
    }
}

/// Anti-aliasing mode for shapes (`SmoothingMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smoothing {
    /// No anti-aliasing.
    None,
    /// 8×4 box filter anti-aliasing.
    AntiAlias,
    /// High quality (same as AntiAlias on GDI+ 1.0).
    HighQuality,
}

/// Pixel centre convention (`PixelOffsetMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOffset {
    /// Pixel centres on integer coordinates.
    None,
    /// Pixel centres on half coordinates.
    Half,
}

/// Text rasterisation (`TextRenderingHint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextHint {
    /// The system setting.
    SystemDefault,
    /// Grey-scale anti-aliasing with hinting.
    AntiAliasGridFit,
    /// Grey-scale anti-aliasing without hinting.
    AntiAlias,
    /// ClearType with hinting.
    ClearTypeGridFit,
    /// Bi-level with hinting.
    SingleBitPerPixelGridFit,
}

/// Dash style of a pen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dash {
    /// Solid.
    Solid,
    /// `DashStyleDash`.
    Dash,
    /// `DashStyleDot`.
    Dot,
    /// `DashStyleDashDot`.
    DashDot,
    /// `DashStyleDashDotDot`.
    DashDotDot,
}

/// Line cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// Flat.
    Flat,
    /// Square.
    Square,
    /// Round.
    Round,
}

/// Line join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Miter.
    Miter,
    /// Bevel.
    Bevel,
    /// Round.
    Round,
}

/// Clip combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    /// Replace the clip.
    Replace,
    /// Intersect with the clip.
    Intersect,
}

/// String alignment (horizontal or line alignment).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Near (left/top).
    Near,
    /// Center.
    Center,
    /// Far (right/bottom).
    Far,
}

/// String trimming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trimming {
    /// None.
    None,
    /// At a character.
    Character,
    /// At a word.
    Word,
    /// Ellipsis after a character.
    EllipsisCharacter,
    /// Ellipsis after a word.
    EllipsisWord,
}

/// `StringFormatFlags` bits.
pub mod format_flags {
    /// `StringFormatFlagsNoFitBlackBox`.
    pub const NO_FIT_BLACK_BOX: i32 = 0x0004;
    /// `StringFormatFlagsMeasureTrailingSpaces`.
    pub const MEASURE_TRAILING_SPACES: i32 = 0x0800;
    /// `StringFormatFlagsNoWrap`.
    pub const NO_WRAP: i32 = 0x1000;
    /// `StringFormatFlagsLineLimit`.
    pub const LINE_LIMIT: i32 = 0x2000;
    /// `StringFormatFlagsNoClip`.
    pub const NO_CLIP: i32 = 0x4000;
}

/// Image interpolation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// Nearest neighbour.
    NearestNeighbor,
    /// Bilinear.
    Bilinear,
    /// High quality bicubic.
    HighQualityBicubic,
}

fn rectf(r: &Rect) -> gp::RectF {
    gp::RectF {
        X: r.x as f32,
        Y: r.y as f32,
        Width: r.w as f32,
        Height: r.h as f32,
    }
}

fn pointf(p: &Point) -> gp::PointF {
    gp::PointF {
        X: p.x as f32,
        Y: p.y as f32,
    }
}

fn finite_points(pts: &[Point]) -> Result<Vec<gp::PointF>> {
    if pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(GdipError::Invalid("non-finite point"));
    }
    Ok(pts.iter().map(pointf).collect())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A GDI+ bitmap over a caller-owned 32bpp premultiplied BGRA buffer.
pub struct Bitmap<'a> {
    ptr: *mut gp::GpBitmap,
    width: u32,
    height: u32,
    _buf: PhantomData<&'a mut [u8]>,
    _g: PhantomData<&'a Gdip>,
}

impl<'a> Bitmap<'a> {
    /// Wraps `buf` (`width * height * 4` bytes, rows top-down, no padding,
    /// premultiplied B,G,R,A per pixel).
    pub fn from_pargb(_g: &'a Gdip, buf: &'a mut [u8], width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 || width > 1 << 16 || height > 1 << 16 {
            return Err(GdipError::Invalid("bitmap size"));
        }
        let need = width as usize * height as usize * 4;
        if buf.len() < need {
            return Err(GdipError::Invalid("buffer too small"));
        }
        let mut ptr = std::ptr::null_mut();
        // SAFETY: `buf` holds at least `stride * height` bytes and outlives the
        // bitmap (`'a`, borrowed mutably), the stride is a multiple of 4.
        let st = unsafe {
            gp::GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                width as i32 * 4,
                PIXEL_FORMAT_32BPP_PARGB,
                Some(buf.as_mut_ptr()),
                &mut ptr,
            )
        };
        check("GdipCreateBitmapFromScan0", st)?;
        inc();
        Ok(Bitmap {
            ptr,
            width,
            height,
            _buf: PhantomData,
            _g: PhantomData,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }
}

impl Drop for Bitmap<'_> {
    fn drop(&mut self) {
        // SAFETY: `ptr` is a live bitmap created by GdipCreateBitmapFromScan0;
        // no Graphics can exist (it would borrow `self`).
        unsafe {
            gp::GdipDisposeImage(self.ptr as *mut gp::GpImage);
        }
        dec();
    }
}

/// An image owned by GDI+ (pixels copied in), for `DrawImage`.
pub struct Image<'g> {
    ptr: *mut gp::GpBitmap,
    width: u32,
    height: u32,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> Image<'g> {
    /// Creates an image from straight (non-premultiplied) RGBA8 pixels.
    pub fn from_rgba(_g: &'g Gdip, rgba: &[u8], width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 || width > 1 << 15 || height > 1 << 15 {
            return Err(GdipError::Invalid("image size"));
        }
        let n = width as usize * height as usize;
        if rgba.len() < n * 4 {
            return Err(GdipError::Invalid("image buffer too small"));
        }
        let mut ptr = std::ptr::null_mut();
        // SAFETY: scan0 = None lets GDI+ allocate and own the pixel memory.
        let st = unsafe {
            gp::GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                0,
                PIXEL_FORMAT_32BPP_PARGB,
                None,
                &mut ptr,
            )
        };
        check("GdipCreateBitmapFromScan0", st)?;
        inc();
        let img = Image {
            ptr,
            width,
            height,
            _g: PhantomData,
        };
        let rect = gp::Rect {
            X: 0,
            Y: 0,
            Width: width as i32,
            Height: height as i32,
        };
        let mut data = gp::BitmapData::default();
        // SAFETY: the image is live, `rect` is inside it, `data` receives the
        // locked buffer description.
        let st = unsafe {
            gp::GdipBitmapLockBits(
                img.ptr,
                &rect,
                gp::ImageLockModeWrite.0 as u32,
                PIXEL_FORMAT_32BPP_PARGB,
                &mut data,
            )
        };
        check("GdipBitmapLockBits", st)?;
        for y in 0..height as usize {
            // SAFETY: Scan0 + y*Stride points at a locked row of `width` PARGB
            // pixels (4 bytes each) that we are allowed to write.
            let row = unsafe {
                std::slice::from_raw_parts_mut(
                    (data.Scan0 as *mut u8).offset(y as isize * data.Stride as isize),
                    width as usize * 4,
                )
            };
            for x in 0..width as usize {
                let s = &rgba[(y * width as usize + x) * 4..][..4];
                let a = s[3] as u32;
                let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
                row[x * 4] = pm(s[2]);
                row[x * 4 + 1] = pm(s[1]);
                row[x * 4 + 2] = pm(s[0]);
                row[x * 4 + 3] = s[3];
            }
        }
        // SAFETY: unlocks the lock taken above.
        let st = unsafe { gp::GdipBitmapUnlockBits(img.ptr, &mut data) };
        check("GdipBitmapUnlockBits", st)?;
        Ok(img)
    }

    /// Width.
    pub fn width(&self) -> u32 {
        self.width
    }
    /// Height.
    pub fn height(&self) -> u32 {
        self.height
    }
}

impl Drop for Image<'_> {
    fn drop(&mut self) {
        // SAFETY: live bitmap owned by this wrapper.
        unsafe {
            gp::GdipDisposeImage(self.ptr as *mut gp::GpImage);
        }
        dec();
    }
}

/// A drawing surface on a [`Bitmap`].
pub struct Graphics<'b> {
    ptr: *mut gp::GpGraphics,
    _b: PhantomData<&'b mut ()>,
}

impl<'b> Graphics<'b> {
    /// Creates a graphics context drawing into `bitmap`.
    pub fn new<'a: 'b>(bitmap: &'b mut Bitmap<'a>) -> Result<Self> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: the bitmap is live and exclusively borrowed for 'b.
        let st =
            unsafe { gp::GdipGetImageGraphicsContext(bitmap.ptr as *mut gp::GpImage, &mut ptr) };
        check("GdipGetImageGraphicsContext", st)?;
        inc();
        Ok(Graphics {
            ptr,
            _b: PhantomData,
        })
    }

    /// Sets the shape anti-aliasing mode.
    pub fn set_smoothing(&mut self, m: Smoothing) -> Result<()> {
        let v = match m {
            Smoothing::None => gp::SmoothingModeNone,
            Smoothing::AntiAlias => gp::SmoothingModeAntiAlias,
            Smoothing::HighQuality => gp::SmoothingModeHighQuality,
        };
        // SAFETY: live graphics.
        check("GdipSetSmoothingMode", unsafe {
            gp::GdipSetSmoothingMode(self.ptr, v)
        })
    }

    /// Sets the pixel offset mode.
    pub fn set_pixel_offset(&mut self, m: PixelOffset) -> Result<()> {
        let v = match m {
            PixelOffset::None => gp::PixelOffsetModeNone,
            PixelOffset::Half => gp::PixelOffsetModeHalf,
        };
        // SAFETY: live graphics.
        check("GdipSetPixelOffsetMode", unsafe {
            gp::GdipSetPixelOffsetMode(self.ptr, v)
        })
    }

    /// Sets the text rendering hint.
    pub fn set_text_hint(&mut self, h: TextHint) -> Result<()> {
        let v = match h {
            TextHint::SystemDefault => gp::TextRenderingHintSystemDefault,
            TextHint::AntiAliasGridFit => gp::TextRenderingHintAntiAliasGridFit,
            TextHint::AntiAlias => gp::TextRenderingHintAntiAlias,
            TextHint::ClearTypeGridFit => gp::TextRenderingHintClearTypeGridFit,
            TextHint::SingleBitPerPixelGridFit => gp::TextRenderingHintSingleBitPerPixelGridFit,
        };
        // SAFETY: live graphics.
        check("GdipSetTextRenderingHint", unsafe {
            gp::GdipSetTextRenderingHint(self.ptr, v)
        })
    }

    /// Sets the text gamma (`0..=12`, GDI+ default 4).
    pub fn set_text_contrast(&mut self, c: u32) -> Result<()> {
        // SAFETY: live graphics.
        check("GdipSetTextContrast", unsafe {
            gp::GdipSetTextContrast(self.ptr, c.min(12))
        })
    }

    /// `true`: source-copy compositing, `false`: source-over.
    pub fn set_compositing_copy(&mut self, copy: bool) -> Result<()> {
        let v = if copy {
            gp::CompositingModeSourceCopy
        } else {
            gp::CompositingModeSourceOver
        };
        // SAFETY: live graphics.
        check("GdipSetCompositingMode", unsafe {
            gp::GdipSetCompositingMode(self.ptr, v)
        })
    }

    /// Sets image interpolation.
    pub fn set_interpolation(&mut self, i: Interpolation) -> Result<()> {
        let v = match i {
            Interpolation::NearestNeighbor => gp::InterpolationMode(5),
            Interpolation::Bilinear => gp::InterpolationModeBilinear,
            Interpolation::HighQualityBicubic => gp::InterpolationModeHighQualityBicubic,
        };
        // SAFETY: live graphics.
        check("GdipSetInterpolationMode", unsafe {
            gp::GdipSetInterpolationMode(self.ptr, v)
        })
    }

    /// Fills the whole surface (ignores clip and transform).
    pub fn clear(&mut self, c: Argb) -> Result<()> {
        // SAFETY: live graphics.
        check("GdipGraphicsClear", unsafe {
            gp::GdipGraphicsClear(self.ptr, c.0)
        })
    }

    /// Replaces the world transform.
    pub fn set_transform(&mut self, t: &Affine) -> Result<()> {
        let vals = [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy];
        if vals.iter().any(|v| !v.is_finite()) {
            return Err(GdipError::Invalid("non-finite transform"));
        }
        let mut m = std::ptr::null_mut();
        // SAFETY: creates a matrix object owned by this function.
        let st = unsafe {
            gp::GdipCreateMatrix2(
                t.m11 as f32,
                t.m12 as f32,
                t.m21 as f32,
                t.m22 as f32,
                t.dx as f32,
                t.dy as f32,
                &mut m,
            )
        };
        check("GdipCreateMatrix2", st)?;
        // SAFETY: live graphics and matrix; GDI+ copies the matrix.
        let st = unsafe { gp::GdipSetWorldTransform(self.ptr, m) };
        // SAFETY: the matrix was created above and is no longer referenced.
        unsafe {
            gp::GdipDeleteMatrix(m);
        }
        check("GdipSetWorldTransform", st)
    }

    /// Resets the world transform to identity.
    pub fn reset_transform(&mut self) -> Result<()> {
        // SAFETY: live graphics.
        check("GdipResetWorldTransform", unsafe {
            gp::GdipResetWorldTransform(self.ptr)
        })
    }

    /// Sets/intersects the clip with a rectangle (world coordinates).
    pub fn set_clip_rect(&mut self, r: &Rect, mode: Combine) -> Result<()> {
        if !r.is_finite() {
            return Err(GdipError::Invalid("non-finite clip"));
        }
        let m = match mode {
            Combine::Replace => gp::CombineModeReplace,
            Combine::Intersect => gp::CombineModeIntersect,
        };
        // SAFETY: live graphics.
        check("GdipSetClipRect", unsafe {
            gp::GdipSetClipRect(self.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32, m)
        })
    }

    /// Sets/intersects the clip with a path.
    pub fn set_clip_path(&mut self, p: &Path<'_>, mode: Combine) -> Result<()> {
        let m = match mode {
            Combine::Replace => gp::CombineModeReplace,
            Combine::Intersect => gp::CombineModeIntersect,
        };
        // SAFETY: live graphics and path.
        check("GdipSetClipPath", unsafe {
            gp::GdipSetClipPath(self.ptr, p.ptr, m)
        })
    }

    /// Removes the clip.
    pub fn reset_clip(&mut self) -> Result<()> {
        // SAFETY: live graphics.
        check("GdipResetClip", unsafe { gp::GdipResetClip(self.ptr) })
    }

    /// Saves transform, clip and modes; returns a state for [`Self::restore`].
    pub fn save(&mut self) -> Result<u32> {
        let mut s = 0u32;
        // SAFETY: live graphics, `s` receives the state.
        check("GdipSaveGraphics", unsafe {
            gp::GdipSaveGraphics(self.ptr, &mut s)
        })?;
        Ok(s)
    }

    /// Restores a saved state.
    pub fn restore(&mut self, state: u32) -> Result<()> {
        // SAFETY: live graphics; unknown states are rejected by GDI+.
        check("GdipRestoreGraphics", unsafe {
            gp::GdipRestoreGraphics(self.ptr, state)
        })
    }

    /// Fills a path.
    pub fn fill_path(&mut self, b: &Brush<'_>, p: &Path<'_>) -> Result<()> {
        // SAFETY: live graphics, brush and path.
        check("GdipFillPath", unsafe {
            gp::GdipFillPath(self.ptr, b.ptr, p.ptr)
        })
    }

    /// Strokes a path.
    pub fn draw_path(&mut self, pen: &Pen<'_>, p: &Path<'_>) -> Result<()> {
        // SAFETY: live graphics, pen and path.
        check("GdipDrawPath", unsafe {
            gp::GdipDrawPath(self.ptr, pen.ptr, p.ptr)
        })
    }

    /// Fills a rectangle.
    pub fn fill_rect(&mut self, b: &Brush<'_>, r: &Rect) -> Result<()> {
        if !r.is_finite() {
            return Err(GdipError::Invalid("non-finite rect"));
        }
        // SAFETY: live graphics and brush.
        check("GdipFillRectangle", unsafe {
            gp::GdipFillRectangle(
                self.ptr, b.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32,
            )
        })
    }

    /// Draws a line.
    pub fn draw_line(&mut self, pen: &Pen<'_>, a: Point, b: Point) -> Result<()> {
        if ![a.x, a.y, b.x, b.y].iter().all(|v| v.is_finite()) {
            return Err(GdipError::Invalid("non-finite line"));
        }
        // SAFETY: live graphics and pen.
        check("GdipDrawLine", unsafe {
            gp::GdipDrawLine(
                self.ptr, pen.ptr, a.x as f32, a.y as f32, b.x as f32, b.y as f32,
            )
        })
    }

    /// Draws `text` into `layout` (`DrawString`).
    pub fn draw_string(
        &mut self,
        text: &str,
        font: &Font<'_>,
        layout: &Rect,
        format: &StringFormat<'_>,
        brush: &Brush<'_>,
    ) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if !layout.is_finite() {
            return Err(GdipError::Invalid("non-finite layout"));
        }
        let w = wide(text);
        let r = rectf(layout);
        // SAFETY: `w` is NUL-terminated UTF-16 of length w.len()-1, all
        // objects are live.
        check("GdipDrawString", unsafe {
            gp::GdipDrawString(
                self.ptr,
                PCWSTR(w.as_ptr()),
                (w.len() - 1) as i32,
                font.ptr,
                &r,
                format.ptr,
                brush.ptr,
            )
        })
    }

    /// Measures `text` laid out in `layout` (`MeasureString`): bounding box,
    /// code points fitted, lines filled.
    pub fn measure_string(
        &mut self,
        text: &str,
        font: &Font<'_>,
        layout: &Rect,
        format: &StringFormat<'_>,
    ) -> Result<(Rect, i32, i32)> {
        if !layout.is_finite() {
            return Err(GdipError::Invalid("non-finite layout"));
        }
        let w = wide(text);
        let r = rectf(layout);
        let mut out = gp::RectF::default();
        let (mut cps, mut lines) = (0i32, 0i32);
        // SAFETY: as in draw_string; out-params are valid.
        check("GdipMeasureString", unsafe {
            gp::GdipMeasureString(
                self.ptr,
                PCWSTR(w.as_ptr()),
                (w.len() - 1) as i32,
                font.ptr,
                &r,
                format.ptr,
                &mut out,
                &mut cps,
                &mut lines,
            )
        })?;
        Ok((
            Rect::new(
                out.X as f64,
                out.Y as f64,
                out.Width as f64,
                out.Height as f64,
            ),
            cps,
            lines,
        ))
    }

    /// Bounds of the character ranges set on `format`
    /// ([`StringFormat::set_measurable_ranges`]) for `text` in `layout`.
    pub fn measure_character_ranges(
        &mut self,
        text: &str,
        font: &Font<'_>,
        layout: &Rect,
        format: &StringFormat<'_>,
        count: usize,
    ) -> Result<Vec<Rect>> {
        if count == 0 || text.is_empty() {
            return Ok(Vec::new());
        }
        let w = wide(text);
        let r = rectf(layout);
        let mut regions: Vec<*mut gp::GpRegion> = Vec::with_capacity(count);
        for _ in 0..count {
            let mut rg = std::ptr::null_mut();
            // SAFETY: creates an infinite region owned by this function.
            let st = unsafe { gp::GdipCreateRegion(&mut rg) };
            if st != gp::Ok {
                for r in regions {
                    // SAFETY: created above.
                    unsafe { gp::GdipDeleteRegion(r) };
                }
                return check("GdipCreateRegion", st).map(|_| Vec::new());
            }
            regions.push(rg);
        }
        // SAFETY: `regions` holds `count` live regions; the format's range
        // count must equal `count` (GDI+ validates it).
        let st = unsafe {
            gp::GdipMeasureCharacterRanges(
                self.ptr,
                PCWSTR(w.as_ptr()),
                (w.len() - 1) as i32,
                font.ptr,
                &r,
                format.ptr,
                count as i32,
                regions.as_mut_ptr(),
            )
        };
        let mut out = Vec::with_capacity(count);
        for &rg in &regions {
            let mut b = gp::RectF::default();
            if st == gp::Ok {
                // SAFETY: live region and graphics.
                unsafe { gp::GdipGetRegionBounds(rg, self.ptr, &mut b) };
                out.push(Rect::new(
                    b.X as f64,
                    b.Y as f64,
                    b.Width as f64,
                    b.Height as f64,
                ));
            }
            // SAFETY: created above, deleted once.
            unsafe { gp::GdipDeleteRegion(rg) };
        }
        check("GdipMeasureCharacterRanges", st)?;
        Ok(out)
    }

    /// Draws (part of) an image into a destination rectangle.
    pub fn draw_image(&mut self, img: &Image<'_>, dst: &Rect, src: &Rect) -> Result<()> {
        if !dst.is_finite() || !src.is_finite() {
            return Err(GdipError::Invalid("non-finite image rect"));
        }
        // SAFETY: live graphics and image; no attributes, no callback.
        check("GdipDrawImageRectRect", unsafe {
            gp::GdipDrawImageRectRect(
                self.ptr,
                img.ptr as *mut gp::GpImage,
                dst.x as f32,
                dst.y as f32,
                dst.w as f32,
                dst.h as f32,
                src.x as f32,
                src.y as f32,
                src.w as f32,
                src.h as f32,
                gp::UnitPixel,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
            )
        })
    }
}

impl Drop for Graphics<'_> {
    fn drop(&mut self) {
        // SAFETY: live graphics owned by this wrapper.
        unsafe {
            gp::GdipDeleteGraphics(self.ptr);
        }
        dec();
    }
}

/// A pen.
pub struct Pen<'g> {
    ptr: *mut gp::GpPen,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> Pen<'g> {
    /// Solid pen of `width` pixels (world units).
    pub fn new(_g: &'g Gdip, color: Argb, width: f32) -> Result<Self> {
        if !width.is_finite() || width < 0.0 {
            return Err(GdipError::Invalid("pen width"));
        }
        let mut ptr = std::ptr::null_mut();
        // SAFETY: creates a pen owned by the wrapper.
        check("GdipCreatePen1", unsafe {
            gp::GdipCreatePen1(color.0, width, gp::UnitWorld, &mut ptr)
        })?;
        inc();
        Ok(Pen {
            ptr,
            _g: PhantomData,
        })
    }

    /// Dash style.
    pub fn set_dash(&mut self, d: Dash) -> Result<()> {
        let v = match d {
            Dash::Solid => gp::DashStyleSolid,
            Dash::Dash => gp::DashStyleDash,
            Dash::Dot => gp::DashStyleDot,
            Dash::DashDot => gp::DashStyleDashDot,
            Dash::DashDotDot => gp::DashStyleDashDotDot,
        };
        // SAFETY: live pen.
        check("GdipSetPenDashStyle", unsafe {
            gp::GdipSetPenDashStyle(self.ptr, v)
        })
    }

    /// Custom dash pattern (lengths in multiples of the pen width).
    pub fn set_dash_pattern(&mut self, pattern: &[f32]) -> Result<()> {
        if pattern.is_empty() || pattern.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Err(GdipError::Invalid("dash pattern"));
        }
        // SAFETY: live pen, pattern pointer/len valid for the call.
        check("GdipSetPenDashArray", unsafe {
            gp::GdipSetPenDashArray(self.ptr, pattern.as_ptr(), pattern.len() as i32)
        })
    }

    /// Start, end and dash caps.
    pub fn set_caps(&mut self, start: Cap, end: Cap, dash: Cap) -> Result<()> {
        let c = |c: Cap| match c {
            Cap::Flat => gp::LineCapFlat,
            Cap::Square => gp::LineCap(1),
            Cap::Round => gp::LineCapRound,
        };
        let dc = match dash {
            Cap::Round => gp::DashCap(2),
            _ => gp::DashCap(0),
        };
        // SAFETY: live pen.
        unsafe {
            check(
                "GdipSetPenStartCap",
                gp::GdipSetPenStartCap(self.ptr, c(start)),
            )?;
            check("GdipSetPenEndCap", gp::GdipSetPenEndCap(self.ptr, c(end)))?;
            check(
                "GdipSetPenDashCap197819",
                gp::GdipSetPenDashCap197819(self.ptr, dc),
            )
        }
    }

    /// Line join.
    pub fn set_join(&mut self, j: Join) -> Result<()> {
        let v = match j {
            Join::Miter => gp::LineJoinMiter,
            Join::Bevel => gp::LineJoinBevel,
            Join::Round => gp::LineJoinRound,
        };
        // SAFETY: live pen.
        check("GdipSetPenLineJoin", unsafe {
            gp::GdipSetPenLineJoin(self.ptr, v)
        })
    }

    /// Miter limit (ratio of miter length to half the pen width; beyond it
    /// a miter join becomes a bevel). GDI+ default: 10.
    pub fn set_miter_limit(&mut self, limit: f32) -> Result<()> {
        if !limit.is_finite() || limit < 1.0 {
            return Err(GdipError::Invalid("miter limit"));
        }
        // SAFETY: live pen.
        check("GdipSetPenMiterLimit", unsafe {
            gp::GdipSetPenMiterLimit(self.ptr, limit)
        })
    }

    /// `true` = inset alignment, `false` = centred.
    pub fn set_inset(&mut self, inset: bool) -> Result<()> {
        let v = if inset {
            gp::PenAlignmentInset
        } else {
            gp::PenAlignmentCenter
        };
        // SAFETY: live pen.
        check("GdipSetPenMode", unsafe { gp::GdipSetPenMode(self.ptr, v) })
    }
}

impl Drop for Pen<'_> {
    fn drop(&mut self) {
        // SAFETY: live pen owned by the wrapper.
        unsafe {
            gp::GdipDeletePen(self.ptr);
        }
        dec();
    }
}

/// A brush (solid, linear gradient or path gradient).
pub struct Brush<'g> {
    ptr: *mut gp::GpBrush,
    kind: BrushKind,
    _g: PhantomData<&'g Gdip>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BrushKind {
    Solid,
    Linear,
    PathGradient,
}

impl<'g> Brush<'g> {
    fn wrap(ptr: *mut gp::GpBrush, kind: BrushKind) -> Self {
        inc();
        Brush {
            ptr,
            kind,
            _g: PhantomData,
        }
    }

    /// Solid colour.
    pub fn solid(_g: &'g Gdip, c: Argb) -> Result<Self> {
        let mut p = std::ptr::null_mut();
        // SAFETY: creates a brush owned by the wrapper.
        check("GdipCreateSolidFill", unsafe {
            gp::GdipCreateSolidFill(c.0, &mut p)
        })?;
        Ok(Self::wrap(p as *mut gp::GpBrush, BrushKind::Solid))
    }

    /// Linear gradient from `p1` (colour `c1`) to `p2` (colour `c2`).
    pub fn linear(
        _g: &'g Gdip,
        p1: Point,
        p2: Point,
        c1: Argb,
        c2: Argb,
        flip_tile: bool,
    ) -> Result<Self> {
        let a = finite_points(&[p1, p2])?;
        if a[0] == a[1] {
            return Err(GdipError::Invalid("degenerate gradient"));
        }
        let mut p = std::ptr::null_mut();
        let wrap = if flip_tile {
            gp::WrapModeTileFlipXY
        } else {
            gp::WrapModeTile
        };
        // SAFETY: points valid for the call; brush owned by the wrapper.
        check("GdipCreateLineBrush", unsafe {
            gp::GdipCreateLineBrush(&a[0], &a[1], c1.0, c2.0, wrap, &mut p)
        })?;
        Ok(Self::wrap(p as *mut gp::GpBrush, BrushKind::Linear))
    }

    /// Linear gradient across `rect` at `angle` degrees (`LinearGradientBrush(rect, c1, c2, angle, scalable)`).
    pub fn linear_rect_angle(
        _g: &'g Gdip,
        rect: &Rect,
        c1: Argb,
        c2: Argb,
        angle: f32,
        scalable: bool,
    ) -> Result<Self> {
        if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 || !angle.is_finite() {
            return Err(GdipError::Invalid("gradient rect"));
        }
        let r = rectf(rect);
        let mut p = std::ptr::null_mut();
        // SAFETY: rect valid for the call; brush owned by the wrapper.
        check("GdipCreateLineBrushFromRectWithAngle", unsafe {
            gp::GdipCreateLineBrushFromRectWithAngle(
                &r,
                c1.0,
                c2.0,
                angle,
                scalable,
                gp::WrapModeTile,
                &mut p,
            )
        })?;
        Ok(Self::wrap(p as *mut gp::GpBrush, BrushKind::Linear))
    }

    /// Multi-stop colours for a linear gradient (`SetInterpolationColors`).
    pub fn set_linear_stops(&mut self, colors: &[Argb], positions: &[f32]) -> Result<()> {
        if self.kind != BrushKind::Linear || colors.len() != positions.len() || colors.len() < 2 {
            return Err(GdipError::Invalid("linear stops"));
        }
        let c: Vec<u32> = colors.iter().map(|c| c.0).collect();
        // SAFETY: live linear brush; arrays of equal length.
        check("GdipSetLinePresetBlend", unsafe {
            gp::GdipSetLinePresetBlend(
                self.ptr as *mut gp::GpLineGradient,
                c.as_ptr(),
                positions.as_ptr(),
                c.len() as i32,
            )
        })
    }

    /// Gamma correction of a linear gradient.
    pub fn set_linear_gamma(&mut self, on: bool) -> Result<()> {
        if self.kind != BrushKind::Linear {
            return Err(GdipError::Invalid("not a linear brush"));
        }
        // SAFETY: live linear brush.
        check("GdipSetLineGammaCorrection", unsafe {
            gp::GdipSetLineGammaCorrection(self.ptr as *mut gp::GpLineGradient, on)
        })
    }

    /// Path gradient over `path` with a centre colour, one surround colour and
    /// a centre point.
    pub fn path_gradient(
        _g: &'g Gdip,
        path: &Path<'_>,
        center_color: Argb,
        surround: Argb,
        center: Option<Point>,
    ) -> Result<Self> {
        let mut p = std::ptr::null_mut();
        // SAFETY: live path; brush owned by the wrapper.
        check("GdipCreatePathGradientFromPath", unsafe {
            gp::GdipCreatePathGradientFromPath(path.ptr, &mut p)
        })?;
        let b = Self::wrap(p as *mut gp::GpBrush, BrushKind::PathGradient);
        // SAFETY: live path gradient brush; one surround colour.
        unsafe {
            check(
                "GdipSetPathGradientCenterColor",
                gp::GdipSetPathGradientCenterColor(p, center_color.0),
            )?;
            let mut n = 1i32;
            let s = surround.0;
            check(
                "GdipSetPathGradientSurroundColorsWithCount",
                gp::GdipSetPathGradientSurroundColorsWithCount(p, &s, &mut n),
            )?;
            if let Some(c) = center {
                let c = finite_points(&[c])?;
                check(
                    "GdipSetPathGradientCenterPoint",
                    gp::GdipSetPathGradientCenterPoint(p, &c[0]),
                )?;
            }
        }
        Ok(b)
    }
}

impl Drop for Brush<'_> {
    fn drop(&mut self) {
        // SAFETY: live brush owned by the wrapper.
        unsafe {
            gp::GdipDeleteBrush(self.ptr);
        }
        dec();
    }
}

/// A graphics path.
pub struct Path<'g> {
    ptr: *mut gp::GpPath,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> Path<'g> {
    /// Empty path; `winding` selects the non-zero fill rule (else alternate).
    pub fn new(_g: &'g Gdip, winding: bool) -> Result<Self> {
        let mut ptr = std::ptr::null_mut();
        let m = if winding {
            gp::FillModeWinding
        } else {
            gp::FillModeAlternate
        };
        // SAFETY: creates a path owned by the wrapper.
        check("GdipCreatePath", unsafe { gp::GdipCreatePath(m, &mut ptr) })?;
        inc();
        Ok(Path {
            ptr,
            _g: PhantomData,
        })
    }

    fn rect_ok(r: &Rect) -> Result<()> {
        if r.is_finite() {
            Ok(())
        } else {
            Err(GdipError::Invalid("non-finite rect"))
        }
    }

    /// Adds a rectangle figure.
    pub fn add_rect(&mut self, r: &Rect) -> Result<()> {
        Self::rect_ok(r)?;
        // SAFETY: live path.
        check("GdipAddPathRectangle", unsafe {
            gp::GdipAddPathRectangle(self.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32)
        })
    }

    /// Adds an ellipse figure.
    pub fn add_ellipse(&mut self, r: &Rect) -> Result<()> {
        Self::rect_ok(r)?;
        // SAFETY: live path.
        check("GdipAddPathEllipse", unsafe {
            gp::GdipAddPathEllipse(self.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32)
        })
    }

    /// Adds an elliptic arc (angles in degrees, clockwise).
    pub fn add_arc(&mut self, r: &Rect, start: f32, sweep: f32) -> Result<()> {
        Self::rect_ok(r)?;
        // SAFETY: live path.
        check("GdipAddPathArc", unsafe {
            gp::GdipAddPathArc(
                self.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32, start, sweep,
            )
        })
    }

    /// Adds a pie figure.
    pub fn add_pie(&mut self, r: &Rect, start: f32, sweep: f32) -> Result<()> {
        Self::rect_ok(r)?;
        // SAFETY: live path.
        check("GdipAddPathPie", unsafe {
            gp::GdipAddPathPie(
                self.ptr, r.x as f32, r.y as f32, r.w as f32, r.h as f32, start, sweep,
            )
        })
    }

    /// Adds a line segment to the current figure.
    pub fn add_line(&mut self, a: Point, b: Point) -> Result<()> {
        let p = finite_points(&[a, b])?;
        // SAFETY: live path.
        check("GdipAddPathLine", unsafe {
            gp::GdipAddPathLine(self.ptr, p[0].X, p[0].Y, p[1].X, p[1].Y)
        })
    }

    /// Adds a polygon figure (closed).
    pub fn add_polygon(&mut self, pts: &[Point]) -> Result<()> {
        let p = finite_points(pts)?;
        if p.len() < 2 {
            return Err(GdipError::Invalid("polygon needs 2 points"));
        }
        // SAFETY: live path, `p` valid for the call.
        check("GdipAddPathPolygon", unsafe {
            gp::GdipAddPathPolygon(self.ptr, p.as_ptr(), p.len() as i32)
        })
    }

    /// Adds connected cubic Béziers (`1 + 3n` points).
    pub fn add_beziers(&mut self, pts: &[Point]) -> Result<()> {
        let p = finite_points(pts)?;
        if p.len() < 4 || (p.len() - 1) % 3 != 0 {
            return Err(GdipError::Invalid("bezier point count"));
        }
        // SAFETY: live path, `p` valid for the call.
        check("GdipAddPathBeziers", unsafe {
            gp::GdipAddPathBeziers(self.ptr, p.as_ptr(), p.len() as i32)
        })
    }

    /// Starts a new figure.
    pub fn start_figure(&mut self) -> Result<()> {
        // SAFETY: live path.
        check("GdipStartPathFigure", unsafe {
            gp::GdipStartPathFigure(self.ptr)
        })
    }

    /// Closes the current figure.
    pub fn close_figure(&mut self) -> Result<()> {
        // SAFETY: live path.
        check("GdipClosePathFigure", unsafe {
            gp::GdipClosePathFigure(self.ptr)
        })
    }

    /// Bounds of the path (without pen).
    pub fn bounds(&self) -> Result<Rect> {
        let mut r = gp::RectF::default();
        // SAFETY: live path; null matrix and pen are allowed.
        check("GdipGetPathWorldBounds", unsafe {
            gp::GdipGetPathWorldBounds(self.ptr, &mut r, std::ptr::null(), std::ptr::null())
        })?;
        Ok(Rect::new(
            r.X as f64,
            r.Y as f64,
            r.Width as f64,
            r.Height as f64,
        ))
    }
}

impl Drop for Path<'_> {
    fn drop(&mut self) {
        // SAFETY: live path owned by the wrapper.
        unsafe {
            gp::GdipDeletePath(self.ptr);
        }
        dec();
    }
}

/// A font family.
pub struct FontFamily<'g> {
    ptr: *mut gp::GpFontFamily,
    name: String,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> FontFamily<'g> {
    /// Looks up an installed family by name (`FontFamilyNotFound` → error).
    pub fn from_name(_g: &'g Gdip, name: &str) -> Result<Self> {
        if name.is_empty() || name.len() > 256 {
            return Err(GdipError::Invalid("font family name"));
        }
        let w = wide(name);
        let mut ptr = std::ptr::null_mut();
        // SAFETY: NUL-terminated name; null collection = installed fonts.
        check("GdipCreateFontFamilyFromName", unsafe {
            gp::GdipCreateFontFamilyFromName(PCWSTR(w.as_ptr()), std::ptr::null_mut(), &mut ptr)
        })?;
        inc();
        Ok(FontFamily {
            ptr,
            name: name.to_string(),
            _g: PhantomData,
        })
    }

    /// The name used to create the family.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Design metrics `(em height, cell ascent, cell descent, line spacing)`
    /// in design units for a style.
    pub fn metrics(&self, style: i32) -> Result<(u16, u16, u16, u16)> {
        let (mut em, mut asc, mut desc, mut ls) = (0u16, 0u16, 0u16, 0u16);
        // SAFETY: live family, out-params valid.
        unsafe {
            check(
                "GdipGetEmHeight",
                gp::GdipGetEmHeight(self.ptr, style, &mut em),
            )?;
            check(
                "GdipGetCellAscent",
                gp::GdipGetCellAscent(self.ptr, style, &mut asc),
            )?;
            check(
                "GdipGetCellDescent",
                gp::GdipGetCellDescent(self.ptr, style, &mut desc),
            )?;
            check(
                "GdipGetLineSpacing",
                gp::GdipGetLineSpacing(self.ptr, style, &mut ls),
            )?;
        }
        Ok((em, asc, desc, ls))
    }
}

impl Drop for FontFamily<'_> {
    fn drop(&mut self) {
        // SAFETY: live family owned by the wrapper.
        unsafe {
            gp::GdipDeleteFontFamily(self.ptr);
        }
        dec();
    }
}

/// A font (size in pixels).
pub struct Font<'g> {
    ptr: *mut gp::GpFont,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> Font<'g> {
    /// Creates a font of `size_px` pixels (em size) with `System.Drawing`
    /// style bits (1 bold, 2 italic, 4 underline, 8 strikeout).
    pub fn new(family: &FontFamily<'g>, size_px: f32, style: i32) -> Result<Self> {
        if !size_px.is_finite() || size_px <= 0.0 || size_px > 4096.0 {
            return Err(GdipError::Invalid("font size"));
        }
        let mut ptr = std::ptr::null_mut();
        // SAFETY: live family; font owned by the wrapper.
        check("GdipCreateFont", unsafe {
            gp::GdipCreateFont(family.ptr, size_px, style & 0xF, gp::UnitPixel, &mut ptr)
        })?;
        inc();
        Ok(Font {
            ptr,
            _g: PhantomData,
        })
    }
}

impl Drop for Font<'_> {
    fn drop(&mut self) {
        // SAFETY: live font owned by the wrapper.
        unsafe {
            gp::GdipDeleteFont(self.ptr);
        }
        dec();
    }
}

/// A string format.
pub struct StringFormat<'g> {
    ptr: *mut gp::GpStringFormat,
    _g: PhantomData<&'g Gdip>,
}

impl<'g> StringFormat<'g> {
    fn clone_of(src: *mut gp::GpStringFormat) -> Result<Self> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: `src` is a GDI+-owned generic format; the clone is ours.
        check("GdipCloneStringFormat", unsafe {
            gp::GdipCloneStringFormat(src, &mut ptr)
        })?;
        inc();
        Ok(StringFormat {
            ptr,
            _g: PhantomData,
        })
    }

    /// A copy of `StringFormat.GenericDefault` (1/6 em side padding).
    pub fn generic_default(_g: &'g Gdip) -> Result<Self> {
        let mut src = std::ptr::null_mut();
        // SAFETY: returns a GDI+-owned static format (not deleted by us).
        check("GdipStringFormatGetGenericDefault", unsafe {
            gp::GdipStringFormatGetGenericDefault(&mut src)
        })?;
        Self::clone_of(src)
    }

    /// A copy of `StringFormat.GenericTypographic` (no padding).
    pub fn generic_typographic(_g: &'g Gdip) -> Result<Self> {
        let mut src = std::ptr::null_mut();
        // SAFETY: returns a GDI+-owned static format (not deleted by us).
        check("GdipStringFormatGetGenericTypographic", unsafe {
            gp::GdipStringFormatGetGenericTypographic(&mut src)
        })?;
        Self::clone_of(src)
    }

    /// `new StringFormat(flags)`.
    pub fn new(_g: &'g Gdip, flags: i32) -> Result<Self> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: creates a format owned by the wrapper (language neutral).
        check("GdipCreateStringFormat", unsafe {
            gp::GdipCreateStringFormat(flags, 0, &mut ptr)
        })?;
        inc();
        Ok(StringFormat {
            ptr,
            _g: PhantomData,
        })
    }

    /// Replaces the format flags.
    pub fn set_flags(&mut self, flags: i32) -> Result<()> {
        // SAFETY: live format.
        check("GdipSetStringFormatFlags", unsafe {
            gp::GdipSetStringFormatFlags(self.ptr, flags)
        })
    }

    /// Horizontal and vertical alignment.
    pub fn set_align(&mut self, h: Align, v: Align) -> Result<()> {
        let a = |a: Align| match a {
            Align::Near => gp::StringAlignmentNear,
            Align::Center => gp::StringAlignmentCenter,
            Align::Far => gp::StringAlignmentFar,
        };
        // SAFETY: live format.
        unsafe {
            check(
                "GdipSetStringFormatAlign",
                gp::GdipSetStringFormatAlign(self.ptr, a(h)),
            )?;
            check(
                "GdipSetStringFormatLineAlign",
                gp::GdipSetStringFormatLineAlign(self.ptr, a(v)),
            )
        }
    }

    /// Trimming.
    pub fn set_trimming(&mut self, t: Trimming) -> Result<()> {
        let v = match t {
            Trimming::None => gp::StringTrimmingNone,
            Trimming::Character => gp::StringTrimmingCharacter,
            Trimming::Word => gp::StringTrimmingWord,
            Trimming::EllipsisCharacter => gp::StringTrimmingEllipsisCharacter,
            Trimming::EllipsisWord => gp::StringTrimmingEllipsisWord,
        };
        // SAFETY: live format.
        check("GdipSetStringFormatTrimming", unsafe {
            gp::GdipSetStringFormatTrimming(self.ptr, v)
        })
    }

    /// Disables `&` hotkey prefix processing.
    pub fn set_no_hotkey_prefix(&mut self) -> Result<()> {
        // SAFETY: live format; 0 = HotkeyPrefixNone.
        check("GdipSetStringFormatHotkeyPrefix", unsafe {
            gp::GdipSetStringFormatHotkeyPrefix(self.ptr, 0)
        })
    }

    /// Character ranges `(first, length)` in UTF-16 units for
    /// [`Graphics::measure_character_ranges`] (max 32).
    pub fn set_measurable_ranges(&mut self, ranges: &[(i32, i32)]) -> Result<()> {
        if ranges.len() > 32 {
            return Err(GdipError::Invalid("more than 32 ranges"));
        }
        let r: Vec<gp::CharacterRange> = ranges
            .iter()
            .map(|&(f, l)| gp::CharacterRange {
                First: f,
                Length: l,
            })
            .collect();
        // SAFETY: live format, `r` valid for the call.
        check("GdipSetStringFormatMeasurableCharacterRanges", unsafe {
            gp::GdipSetStringFormatMeasurableCharacterRanges(self.ptr, r.len() as i32, r.as_ptr())
        })
    }
}

impl Drop for StringFormat<'_> {
    fn drop(&mut self) {
        // SAFETY: live format owned by the wrapper (always a clone or new).
        unsafe {
            gp::GdipDeleteStringFormat(self.ptr);
        }
        dec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_into_caller_buffer() {
        let g = Gdip::new().unwrap();
        let before = live_objects();
        let mut buf = vec![0u8; 16 * 8 * 4];
        {
            let mut bmp = Bitmap::from_pargb(&g, &mut buf, 16, 8).unwrap();
            let mut gr = Graphics::new(&mut bmp).unwrap();
            gr.clear(Argb(0xFF102030)).unwrap();
            let b = Brush::solid(&g, Argb(0xFFFF0000)).unwrap();
            gr.fill_rect(&b, &Rect::new(0.0, 0.0, 4.0, 4.0)).unwrap();
        }
        assert_eq!(&buf[0..4], &[0, 0, 255, 255]);
        let px = (7 * 16 + 15) * 4;
        assert_eq!(&buf[px..px + 4], &[0x30, 0x20, 0x10, 255]);
        assert_eq!(live_objects(), before);
    }

    #[test]
    fn rejects_bad_input() {
        let g = Gdip::new().unwrap();
        let mut buf = vec![0u8; 4];
        assert!(Bitmap::from_pargb(&g, &mut buf, 2, 2).is_err());
        assert!(Pen::new(&g, Argb::BLACK, f32::NAN).is_err());
        assert!(FontFamily::from_name(&g, "No Such Font Family 123").is_err());
    }
}
