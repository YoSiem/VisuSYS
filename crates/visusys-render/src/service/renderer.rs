//! [`PageRenderer`]: a worker thread with its own GDI+ context.
//!
//! * Jobs are submitted with [`PageRenderer::submit`]; results arrive as
//!   [`RenderedRegion`]s over a channel, and an optional wake callback is
//!   invoked after each result (e.g. `egui::Context::request_repaint`).
//! * Only the newest page job is rendered: older queued page jobs are
//!   dropped, and dirty rectangles of dropped jobs with the same viewport are
//!   merged into the newest job so nothing is lost.
//! * The worker keeps the last page surface. A job with the same viewport
//!   and dirty rectangles repaints only those rectangles and returns just
//!   those pixels; a pure pan reuses the overlapping part of the surface.
//! * [`PageRenderer::submit_drag_layer`] renders only the dragged items,
//!   translated, on a transparent layer (the static page is rendered once
//!   with [`RenderJob::exclude`] set to the dragged items).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{MAX_SIDE, Viewport};
use crate::gdip::Gdip;
use crate::geom::{Affine, Rect};
use crate::images::ImageProvider;
use crate::paint::{PaintParams, Painter};
use crate::scene::{DrawItem, ElementKey, Scene};

/// A page render request.
#[derive(Clone, Debug)]
pub struct RenderJob {
    /// The scene (shared, immutable).
    pub scene: Arc<Scene>,
    /// Viewport.
    pub viewport: Viewport,
    /// Changed world rectangles; `None` = repaint everything.
    pub dirty: Option<Vec<Rect>>,
    /// Top-level elements to leave out (the selection while it is dragged).
    pub exclude: Vec<ElementKey>,
}

/// What a region contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionKind {
    /// Page pixels; `rect` is inside the viewport bitmap.
    Page,
    /// Transparent layer with the dragged items; `rect` is relative to the
    /// viewport bitmap and may extend outside it.
    DragLayer,
}

/// Rendered pixels.
#[derive(Clone, Debug)]
pub struct RenderedRegion {
    /// Id returned by `submit*`.
    pub job: u64,
    /// Scene revision.
    pub revision: u64,
    /// Kind.
    pub kind: RegionKind,
    /// Viewport the pixels belong to.
    pub viewport: Viewport,
    /// Full viewport bitmap size.
    pub viewport_size: (u32, u32),
    /// Device rectangle `(x, y, w, h)` of `bgra`.
    pub rect: (i32, i32, u32, u32),
    /// `true` if this region replaces the whole viewport bitmap.
    pub full: bool,
    /// Premultiplied BGRA, `w × h`.
    pub bgra: Vec<u8>,
    /// Time spent painting.
    pub paint_time: Duration,
}

/// Counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RendererStats {
    /// Jobs received.
    pub submitted: u64,
    /// Jobs rendered.
    pub rendered: u64,
    /// Jobs dropped because a newer one arrived.
    pub cancelled: u64,
    /// Full repaints.
    pub full_repaints: u64,
    /// Dirty-rectangle repaints.
    pub partial_repaints: u64,
    /// GDI+ operations that failed (skipped).
    pub op_errors: u64,
}

/// A queued drag-layer job: id, scene, dragged keys, offset, viewport.
type DragJob = (u64, Arc<Scene>, Vec<ElementKey>, (f64, f64), Viewport);
/// Stats updater passed to the job functions.
type Bump<'a> = &'a dyn Fn(&dyn Fn(&mut RendererStats));

enum Msg {
    Page(u64, RenderJob),
    Drag(u64, Arc<Scene>, Vec<ElementKey>, (f64, f64), Viewport),
    Quit,
}

/// The rendering service (see the module docs).
pub struct PageRenderer {
    tx: Sender<Msg>,
    rx: Receiver<RenderedRegion>,
    next: AtomicU64,
    latest_page: Arc<AtomicU64>,
    latest_drag: Arc<AtomicU64>,
    stats: Arc<Mutex<RendererStats>>,
    thread: Option<JoinHandle<()>>,
}

/// Wake callback type.
pub type Wake = Box<dyn Fn() + Send + 'static>;

impl PageRenderer {
    /// Starts the worker thread.
    pub fn new(images: Arc<dyn ImageProvider>, wake: Option<Wake>) -> Self {
        let (tx, jobs) = mpsc::channel::<Msg>();
        let (out, rx) = mpsc::channel::<RenderedRegion>();
        let latest_page = Arc::new(AtomicU64::new(0));
        let latest_drag = Arc::new(AtomicU64::new(0));
        let stats = Arc::new(Mutex::new(RendererStats::default()));
        let (lp, ld, st) = (latest_page.clone(), latest_drag.clone(), stats.clone());
        let thread = std::thread::Builder::new()
            .name("visusys-render".into())
            .spawn(move || worker(jobs, out, images, wake, lp, ld, st))
            .ok();
        PageRenderer {
            tx,
            rx,
            next: AtomicU64::new(1),
            latest_page,
            latest_drag,
            stats,
            thread,
        }
    }

    /// Queues a page job; returns its id. Older queued page jobs are
    /// superseded.
    pub fn submit(&self, job: RenderJob) -> u64 {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.latest_page.store(id, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Page(id, job));
        id
    }

    /// Queues a drag-layer job: `keys` (top-level items) of `scene`, moved by
    /// `offset` world pixels. Older queued drag jobs are superseded.
    pub fn submit_drag_layer(
        &self,
        scene: Arc<Scene>,
        keys: Vec<ElementKey>,
        offset: (f64, f64),
        viewport: Viewport,
    ) -> u64 {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.latest_drag.store(id, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Drag(id, scene, keys, offset, viewport));
        id
    }

    /// A finished region, if any.
    pub fn try_recv(&self) -> Option<RenderedRegion> {
        self.rx.try_recv().ok()
    }

    /// Waits up to `timeout` for a finished region.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<RenderedRegion> {
        self.rx.recv_timeout(timeout).ok()
    }

    /// Counters.
    pub fn stats(&self) -> RendererStats {
        self.stats.lock().map(|s| *s).unwrap_or_default()
    }
}

impl Drop for PageRenderer {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The cached page surface of the worker.
struct Surface {
    revision: u64,
    scene_ptr: usize,
    viewport: Viewport,
    exclude: Vec<ElementKey>,
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

fn same_view(a: &Viewport, b: &Viewport) -> bool {
    a.world == b.world && a.scale() == b.scale()
}

fn excluded(item: &DrawItem, exclude: &[ElementKey]) -> bool {
    exclude.iter().any(|k| k == &item.key)
}

#[allow(clippy::too_many_arguments)]
fn worker(
    jobs: Receiver<Msg>,
    out: Sender<RenderedRegion>,
    images: Arc<dyn ImageProvider>,
    wake: Option<Wake>,
    latest_page: Arc<AtomicU64>,
    latest_drag: Arc<AtomicU64>,
    stats: Arc<Mutex<RendererStats>>,
) {
    let Ok(g) = Gdip::new() else { return };
    let mut painter = Painter::with_images(&g, images);
    let mut surface: Option<Surface> = None;
    let bump = |f: &dyn Fn(&mut RendererStats)| {
        if let Ok(mut s) = stats.lock() {
            f(&mut s);
        }
    };
    let send = |r: RenderedRegion| {
        let _ = out.send(r);
        if let Some(w) = &wake {
            w();
        }
    };
    'outer: while let Ok(first) = jobs.recv() {
        // drain the queue; keep the newest page and drag job
        let mut pending = vec![first];
        while let Ok(m) = jobs.try_recv() {
            pending.push(m);
        }
        let mut page: Option<(u64, RenderJob)> = None;
        let mut drag: Option<DragJob> = None;
        for m in pending {
            match m {
                Msg::Quit => break 'outer,
                Msg::Page(id, job) => {
                    bump(&|s| s.submitted += 1);
                    if let Some((_, old)) = page.take() {
                        bump(&|s| s.cancelled += 1);
                        page = Some((id, merge(old, job)));
                    } else {
                        page = Some((id, job));
                    }
                }
                Msg::Drag(id, sc, k, o, v) => {
                    bump(&|s| s.submitted += 1);
                    if drag.is_some() {
                        bump(&|s| s.cancelled += 1);
                    }
                    drag = Some((id, sc, k, o, v));
                }
            }
        }
        if let Some((id, job)) = page
            && id >= latest_page.load(Ordering::SeqCst)
        {
            let t0 = Instant::now();
            let regions = render_page_job(&mut painter, &mut surface, id, &job, &bump);
            let dt = t0.elapsed();
            bump(&|s| s.rendered += 1);
            for mut r in regions {
                r.paint_time = dt;
                send(r);
            }
        }
        if let Some((id, scene, keys, offset, vp)) = drag
            && id >= latest_drag.load(Ordering::SeqCst)
        {
            let t0 = Instant::now();
            if let Some(mut r) = render_drag(&mut painter, id, &scene, &keys, offset, &vp) {
                r.paint_time = t0.elapsed();
                bump(&|s| s.rendered += 1);
                send(r);
            }
        }
    }
}

/// Merges a superseded job into the newer one: dirty rectangles accumulate
/// while the viewport stays the same; any full job makes the result full.
fn merge(old: RenderJob, mut new: RenderJob) -> RenderJob {
    if !same_view(&old.viewport, &new.viewport) || old.exclude != new.exclude {
        return new;
    }
    match (old.dirty, &mut new.dirty) {
        (Some(o), Some(n)) => n.extend(o),
        _ => new.dirty = None,
    }
    new
}

fn render_page_job(
    painter: &mut Painter<'_>,
    surface: &mut Option<Surface>,
    id: u64,
    job: &RenderJob,
    bump: Bump<'_>,
) -> Vec<RenderedRegion> {
    let vp = job.viewport;
    let (w, h) = vp.pixel_size();
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Vec::new();
    }
    let scene = &job.scene;
    let items: Vec<&DrawItem> = scene
        .items
        .iter()
        .filter(|i| !excluded(i, &job.exclude))
        .collect();
    let params: PaintParams = vp.params(true);
    let scene_ptr = Arc::as_ptr(&job.scene) as usize;
    let reusable = surface.as_ref().is_some_and(|s| {
        s.w == w && s.h == h && same_view(&s.viewport, &vp) && s.exclude == job.exclude
    });
    let full_bitmap = |bgra: Vec<u8>| RenderedRegion {
        job: id,
        revision: scene.revision,
        kind: RegionKind::Page,
        viewport: vp,
        viewport_size: (w, h),
        rect: (0, 0, w, h),
        full: true,
        bgra,
        paint_time: Duration::ZERO,
    };
    // dirty repaint on the cached surface
    if reusable && let Some(dirty) = &job.dirty {
        let s = surface.as_mut().expect("checked");
        let dev: Vec<Rect> = dirty
            .iter()
            .filter(|r| r.is_finite())
            .filter_map(|r| {
                vp.to_device(&r.inflate(1.0))
                    .round_out()
                    .intersect(&Rect::new(0.0, 0.0, w as f64, h as f64))
            })
            .collect();
        let dev = coalesce(dev);
        if let Ok(st) = painter.paint_items(
            &items,
            Some(&scene.background),
            &mut s.bgra,
            w,
            h,
            &params,
            Some(&dev),
        ) {
            bump(&|x| x.op_errors += st.errors as u64);
        }
        s.revision = scene.revision;
        s.scene_ptr = scene_ptr;
        bump(&|x| x.partial_repaints += 1);
        return dev
            .iter()
            .map(|r| {
                let (x, y, rw, rh) = (r.x as u32, r.y as u32, r.w as u32, r.h as u32);
                let mut px = Vec::with_capacity((rw * rh * 4) as usize);
                for row in y..y + rh {
                    let a = ((row * w + x) * 4) as usize;
                    px.extend_from_slice(&s.bgra[a..a + (rw * 4) as usize]);
                }
                RenderedRegion {
                    job: id,
                    revision: scene.revision,
                    kind: RegionKind::Page,
                    viewport: vp,
                    viewport_size: (w, h),
                    rect: (x as i32, y as i32, rw, rh),
                    full: false,
                    bgra: px,
                    paint_time: Duration::ZERO,
                }
            })
            .collect();
    }
    // pan: same scene and scale, shifted by whole device pixels
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let mut dirty_dev: Option<Vec<Rect>> = None;
    if let Some(s) = surface.as_ref()
        && s.scene_ptr == scene_ptr
        && s.revision == scene.revision
        && s.exclude == job.exclude
        && s.viewport.scale() == vp.scale()
        && job.dirty.is_none()
    {
        let sc = vp.scale();
        let dx = (vp.world.x - s.viewport.world.x) * sc;
        let dy = (vp.world.y - s.viewport.world.y) * sc;
        if dx.fract() == 0.0 && dy.fract() == 0.0 && dx.abs() < w as f64 && dy.abs() < h as f64 {
            let (dx, dy) = (dx as i64, dy as i64);
            for y in 0..h as i64 {
                let sy = y + dy;
                if sy < 0 || sy >= s.h as i64 {
                    continue;
                }
                let x0 = 0.max(-dx);
                let x1 = (w as i64).min(s.w as i64 - dx);
                if x1 <= x0 {
                    continue;
                }
                let d = ((y * w as i64 + x0) * 4) as usize;
                let a = ((sy * s.w as i64 + x0 + dx) * 4) as usize;
                let n = ((x1 - x0) * 4) as usize;
                bgra[d..d + n].copy_from_slice(&s.bgra[a..a + n]);
            }
            let mut v = Vec::new();
            let (wf, hf) = (w as f64, h as f64);
            if dx > 0 {
                v.push(Rect::new(wf - dx as f64, 0.0, dx as f64, hf));
            } else if dx < 0 {
                v.push(Rect::new(0.0, 0.0, -dx as f64, hf));
            }
            if dy > 0 {
                v.push(Rect::new(0.0, hf - dy as f64, wf, dy as f64));
            } else if dy < 0 {
                v.push(Rect::new(0.0, 0.0, wf, -dy as f64));
            }
            dirty_dev = Some(v);
        }
    }
    match &dirty_dev {
        Some(d) if !d.is_empty() => {
            if let Ok(st) = painter.paint_items(
                &items,
                Some(&scene.background),
                &mut bgra,
                w,
                h,
                &params,
                Some(d),
            ) {
                bump(&|x| x.op_errors += st.errors as u64);
            }
            bump(&|x| x.partial_repaints += 1);
        }
        Some(_) => {}
        None => {
            if let Ok(st) = painter.paint_items(
                &items,
                Some(&scene.background),
                &mut bgra,
                w,
                h,
                &params,
                None,
            ) {
                bump(&|x| x.op_errors += st.errors as u64);
            }
            bump(&|x| x.full_repaints += 1);
        }
    }
    *surface = Some(Surface {
        revision: scene.revision,
        scene_ptr,
        viewport: vp,
        exclude: job.exclude.clone(),
        w,
        h,
        bgra: bgra.clone(),
    });
    vec![full_bitmap(bgra)]
}

/// Merges overlapping device rectangles (keeps the list short).
fn coalesce(mut v: Vec<Rect>) -> Vec<Rect> {
    let mut changed = true;
    while changed {
        changed = false;
        'scan: for i in 0..v.len() {
            for j in i + 1..v.len() {
                if v[i].inflate(2.0).intersects(&v[j]) {
                    let u = v[i].union(&v[j]);
                    v.swap_remove(j);
                    v[i] = u;
                    changed = true;
                    break 'scan;
                }
            }
        }
    }
    if v.len() > 16 {
        let u = v
            .iter()
            .copied()
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
        return vec![u];
    }
    v
}

fn render_drag(
    painter: &mut Painter<'_>,
    id: u64,
    scene: &Scene,
    keys: &[ElementKey],
    offset: (f64, f64),
    vp: &Viewport,
) -> Option<RenderedRegion> {
    let shift = Affine::translate(offset.0, offset.1);
    let moved: Vec<DrawItem> = scene
        .items
        .iter()
        .filter(|i| excluded(i, keys))
        .map(|i| translate_item(i, &shift, offset))
        .collect();
    let bounds = moved.iter().map(|i| i.bounds).reduce(|a, b| a.union(&b))?;
    let dev = vp.to_device(&bounds).round_out();
    let (w, h) = (dev.w.max(1.0) as u32, dev.h.max(1.0) as u32);
    if w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let s = vp.scale();
    let params = PaintParams {
        origin: crate::geom::Point::new(vp.world.x + dev.x / s, vp.world.y + dev.y / s),
        scale: s,
        background: false,
    };
    let refs: Vec<&DrawItem> = moved.iter().collect();
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    painter
        .paint_items(&refs, None, &mut bgra, w, h, &params, None)
        .ok()?;
    Some(RenderedRegion {
        job: id,
        revision: scene.revision,
        kind: RegionKind::DragLayer,
        viewport: *vp,
        viewport_size: vp.pixel_size(),
        rect: (dev.x as i32, dev.y as i32, w, h),
        full: false,
        bgra,
        paint_time: Duration::ZERO,
    })
}

fn translate_item(i: &DrawItem, shift: &Affine, offset: (f64, f64)) -> DrawItem {
    let mut c = i.clone();
    fn go(it: &mut DrawItem, shift: &Affine, off: (f64, f64)) {
        it.transform = shift.then_after(&it.transform);
        it.bounds.x += off.0;
        it.bounds.y += off.1;
        it.frame.x += off.0;
        it.frame.y += off.1;
        for ch in &mut it.children {
            go(ch, shift, off);
        }
    }
    go(&mut c, shift, offset);
    c
}
