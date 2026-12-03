//! Windows integration layer of VisuSYS.
//!
//! * [`clipboard`] — raw Win32 clipboard transport (any registered format,
//!   several formats atomically, change notification, dump/restore for
//!   diagnostics). The CODESYS visu payload travels as the registered format
//!   [`clipboard::CODESYS_VISU_FORMAT_NAME`]; its codec lives in
//!   `visusys-archive`.
//! * [`ipc`] — per-user named pipe, JSON-lines protocol v1, thread-based server
//!   and client.
//! * [`single_instance`] — named-mutex guard, argv forwarding, foreground
//!   helper.
//! * [`codesys`] — discovery of installed CODESYS IDEs and install / uninstall /
//!   check of the Script Commands + toolbar integration.
//! * [`paths`] — `%LOCALAPPDATA%\VisuSYS\…` layout shared with the IronPython
//!   scripts.
//!
//! All `unsafe` code of VisuSYS lives in this crate (`clipboard`, `ipc::pipe`,
//! `single_instance`, `codesys::process`, `win`); every block carries a
//! `// SAFETY:` comment. The pure parts (protocol, config/toolbar patching,
//! paths) compile on every platform so they can be unit-tested anywhere.

pub mod codesys;
pub mod error;
pub mod ipc;
pub mod paths;

#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
mod win;

pub use error::{Error, Result};

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since the Unix epoch (UTC, proleptic
/// Gregorian), without a date-time dependency.
pub fn utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

/// [`utc_timestamp`] of now.
pub fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    utc_timestamp(secs)
}

#[cfg(test)]
mod tests {
    #[test]
    fn timestamps() {
        assert_eq!(super::utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(super::utc_timestamp(1_796_206_500), "2026-12-02T10:15:00Z");
    }
}
