//! Single-instance behaviour of `visusys.exe`.
//!
//! ```no_run
//! use visusys_platform::single_instance::{Startup, startup};
//! let args: Vec<String> = std::env::args().skip(1).collect();
//! match startup(&args).expect("startup") {
//!     Startup::Forwarded(_reply) => return, // the running instance took over
//!     Startup::Primary(guard) => {
//!         // keep `guard` alive for the whole process; start the IPC server
//!         // on `guard.pipe_name()` and the GUI.
//!         # drop(guard);
//!     }
//! }
//! ```
//!
//! Foreground hand-over: Windows lets a process take the foreground only when
//! the current foreground process allows it. The forwarding process (just
//! started by the user, so it owns the foreground right) calls
//! `AllowSetForegroundWindow(<server pid>)` with the pid the kernel reports
//! for the pipe server, then sends the request; the primary instance calls
//! [`bring_window_to_foreground`] when it handles `open`/`focus`. The CODESYS
//! script does the same with `ASFW_ANY` before connecting.

use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, FLASHW_ALL, FLASHW_TIMERNOFG, FLASHWINFO,
    FlashWindowEx, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::PCWSTR;

use crate::error::{Error, Result};
use crate::ipc::pipe::{IpcClient, default_mutex_name, default_pipe_name};
use crate::ipc::protocol::{Request, Response, request_from_args};
use crate::win::{OwnedHandle, wide};

/// How long a second instance waits for the first one's pipe.
pub const FORWARD_TIMEOUT: Duration = Duration::from_secs(5);

/// Held by the primary instance for its whole lifetime.
#[derive(Debug)]
pub struct InstanceGuard {
    _mutex: OwnedHandle,
    mutex_name: String,
    pipe_name: String,
}

impl InstanceGuard {
    pub fn mutex_name(&self) -> &str {
        &self.mutex_name
    }
    /// The pipe the primary instance must serve ([`crate::ipc::IpcServer::start`]).
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }
}

/// Result of [`startup`].
#[derive(Debug)]
pub enum Startup {
    /// This process is the first instance.
    Primary(InstanceGuard),
    /// Another instance runs; it acknowledged the forwarded arguments.
    Forwarded(Response),
}

/// Creates (or opens) the named mutex. `Ok(None)` when it already existed,
/// i.e. another instance runs. `pipe_name` is only recorded in the guard.
pub fn acquire(mutex_name: &str, pipe_name: &str) -> Result<Option<InstanceGuard>> {
    let name = wide(mutex_name);
    // SAFETY: `name` is NUL-terminated and outlives the call.
    let h = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
        .map_err(|e| Error::os(format!("CreateMutexW({mutex_name})"), e))?;
    // SAFETY: plain thread-local error query, directly after the call above.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let h = OwnedHandle(h);
    Ok((!existed).then(|| InstanceGuard {
        _mutex: h,
        mutex_name: mutex_name.to_string(),
        pipe_name: pipe_name.to_string(),
    }))
}

/// Default startup: per-user mutex and pipe names, current directory.
pub fn startup(args: &[String]) -> Result<Startup> {
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    startup_with(
        &default_mutex_name()?,
        &default_pipe_name()?,
        args,
        cwd,
        FORWARD_TIMEOUT,
    )
}

/// [`startup`] with explicit names (tests use unique ones).
pub fn startup_with(
    mutex_name: &str,
    pipe_name: &str,
    args: &[String],
    cwd: Option<String>,
    timeout: Duration,
) -> Result<Startup> {
    match acquire(mutex_name, pipe_name)? {
        Some(guard) => Ok(Startup::Primary(guard)),
        None => {
            let request = request_from_args(args, cwd);
            Ok(Startup::Forwarded(forward(pipe_name, &request, timeout)?))
        }
    }
}

/// Connects to the running instance, lets it take the foreground and sends
/// `request`.
pub fn forward(pipe_name: &str, request: &Request, timeout: Duration) -> Result<Response> {
    let mut client = IpcClient::connect(pipe_name, timeout)?;
    if let Some(pid) = client.server_pid() {
        allow_foreground_for(pid);
    }
    client.request(request, timeout)
}

/// `AllowSetForegroundWindow(pid)`; `false` when Windows refused (this
/// process is not in the foreground itself).
pub fn allow_foreground_for(pid: u32) -> bool {
    // SAFETY: no pointers involved.
    unsafe { AllowSetForegroundWindow(pid) }.is_ok()
}

/// Restores (if minimised) and activates the window `hwnd` (raw HWND value,
/// e.g. from `raw-window-handle`'s `Win32WindowHandle::hwnd`). When Windows
/// refuses the activation (no foreground right was granted), the taskbar
/// button flashes instead and `false` is returned.
pub fn bring_window_to_foreground(hwnd: isize) -> bool {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: Win32 validates the window handle; an invalid one only makes
    // the calls fail.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() {
            let _ = BringWindowToTop(hwnd);
            return true;
        }
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
            uCount: 3,
            dwTimeout: 0,
        };
        let _ = FlashWindowEx(&info);
    }
    false
}
