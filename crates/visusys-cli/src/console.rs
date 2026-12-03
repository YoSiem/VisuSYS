//! UTF-8 console on Windows.
//!
//! Rust writes to a real console with `WriteConsoleW`, so text shows
//! correctly whatever the code page is. When stdout is redirected, though,
//! the bytes are UTF-8 and readers such as PowerShell decode them with the
//! console output code page. The guard switches it to UTF-8 (65001) for
//! the lifetime of the process and restores the previous one on drop.

/// Restores the console output code page on drop.
pub struct Utf8Console {
    #[cfg(windows)]
    previous: u32,
}

impl Utf8Console {
    /// Switches the console output code page to UTF-8 (no-op without a
    /// console or on other platforms).
    pub fn enable() -> Self {
        #[cfg(windows)]
        {
            use windows::Win32::System::Console::{GetConsoleOutputCP, SetConsoleOutputCP};
            // SAFETY: plain Win32 calls without pointers; failure (no console)
            // is reported through the return value and ignored.
            #[allow(unsafe_code)]
            let previous = unsafe {
                let p = GetConsoleOutputCP();
                if p != 0 && p != 65001 {
                    let _ = SetConsoleOutputCP(65001);
                }
                p
            };
            Utf8Console { previous }
        }
        #[cfg(not(windows))]
        {
            Utf8Console {}
        }
    }
}

impl Drop for Utf8Console {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.previous != 0 && self.previous != 65001 {
            use windows::Win32::System::Console::SetConsoleOutputCP;
            // SAFETY: see `enable`.
            #[allow(unsafe_code)]
            unsafe {
                let _ = SetConsoleOutputCP(self.previous);
            }
        }
    }
}
