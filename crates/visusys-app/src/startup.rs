//! Renderer fallback at start-up (glow → wgpu/DX12) without losing the
//! single-instance IPC server and the clipboard watcher.
//!
//! `eframe::run_native` consumes its app-creation closure even when the
//! window or GPU context cannot be created, so parts moved into the closure
//! would be dropped with a failed attempt. [`Handover`] keeps them in a
//! shared slot instead: the closure takes them only when it actually runs.

use std::sync::{Arc, Mutex};

/// A shared slot for start-up parts handed to the app-creation closure.
pub struct Handover<T>(Arc<Mutex<Option<T>>>);

impl<T> Clone for Handover<T> {
    fn clone(&self) -> Self {
        Handover(self.0.clone())
    }
}

impl<T> Handover<T> {
    /// A slot holding `parts`.
    pub fn new(parts: T) -> Self {
        Handover(Arc::new(Mutex::new(Some(parts))))
    }

    /// Takes the parts (once); `None` when an earlier attempt took them.
    pub fn take(&self) -> Option<T> {
        self.0.lock().ok().and_then(|mut g| g.take())
    }

    /// `true` while nobody took the parts.
    pub fn is_available(&self) -> bool {
        self.0.lock().is_ok_and(|g| g.is_some())
    }
}

/// Tries `attempt` for each renderer in order until one succeeds; every
/// attempt gets the same [`Handover`]. Returns the renderer that worked,
/// or the last error.
pub fn with_fallback<R: Copy, T, E>(
    renderers: &[R],
    parts: T,
    mut attempt: impl FnMut(R, Handover<T>) -> Result<(), E>,
) -> Result<R, Option<E>> {
    let slot = Handover::new(parts);
    let mut last = None;
    for &r in renderers {
        match attempt(r, slot.clone()) {
            Ok(()) => return Ok(r),
            Err(e) => last = Some(e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renderer_failing_before_app_creation_leaves_the_parts_for_the_retry() {
        let mut got = Vec::new();
        let ok = with_fallback(&["glow", "wgpu"], ("ipc", "watcher"), |r, h| {
            if r == "glow" {
                // window / GL context creation failed: the closure never ran
                return Err("no OpenGL");
            }
            got.push(h.take());
            Ok(())
        });
        assert_eq!(ok, Ok("wgpu"));
        assert_eq!(
            got,
            vec![Some(("ipc", "watcher"))],
            "IPC and watcher kept alive"
        );
    }

    #[test]
    fn the_first_renderer_that_works_takes_the_parts() {
        let mut tried = Vec::new();
        let ok = with_fallback(&["glow", "wgpu"], 7, |r, h| {
            tried.push(r);
            assert_eq!(h.take(), Some(7));
            Ok::<(), ()>(())
        });
        assert_eq!(ok, Ok("glow"));
        assert_eq!(tried, vec!["glow"], "no second attempt");
    }

    #[test]
    fn all_renderers_failing_returns_the_last_error() {
        let r = with_fallback(&[1, 2], (), |k, _| Err(k));
        assert_eq!(r, Err(Some(2)));
    }

    #[test]
    fn parts_are_handed_out_once() {
        let h = Handover::new(1);
        assert!(h.is_available());
        assert_eq!(h.clone().take(), Some(1));
        assert!(!h.is_available());
        assert_eq!(h.take(), None);
    }
}
