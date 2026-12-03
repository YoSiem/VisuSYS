//! Small Win32 helpers shared by the clipboard, IPC and single-instance code.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, HANDLE, HLOCAL, HWND, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcessToken, WaitForMultipleObjects,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::error::{Error, Result};

/// NUL-terminated UTF-16 copy of `s`.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A kernel handle closed on drop.
#[derive(Debug)]
pub(crate) struct OwnedHandle(pub(crate) HANDLE);

// SAFETY: a kernel HANDLE is a process-wide value; using it from another
// thread is allowed by Win32 (we never share one between threads at once).
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: we own the handle and close it exactly once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// A manual-reset, initially non-signalled, unnamed event.
pub(crate) fn new_event() -> Result<OwnedHandle> {
    // SAFETY: no pointers are passed; the returned handle is owned.
    let h = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
        .map_err(|e| Error::os("CreateEventW", e))?;
    Ok(OwnedHandle(h))
}

/// The string SID (`S-1-5-21-…`) of the user running this process.
pub(crate) fn current_user_sid_string() -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a pseudo handle; `token` is a valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(|e| Error::os("OpenProcessToken", e))?;
    let token = OwnedHandle(token);

    let mut needed = 0u32;
    // SAFETY: size query with no buffer; fails with ERROR_INSUFFICIENT_BUFFER by design.
    let _ = unsafe { GetTokenInformation(token.raw(), TokenUser, None, 0, &mut needed) };
    if needed == 0 {
        return Err(Error::Invalid("GetTokenInformation returned size 0".into()));
    }
    // u64 storage keeps the TOKEN_USER properly aligned.
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: `buf` holds at least `needed` bytes and lives across the call.
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenUser,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            needed,
            &mut needed,
        )
    }
    .map_err(|e| Error::os("GetTokenInformation(TokenUser)", e))?;
    // SAFETY: the buffer now starts with an initialised, aligned TOKEN_USER.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };

    let mut sid_text = PWSTR::null();
    // SAFETY: the SID pointer points into `buf`, which is alive; the output
    // string is LocalAlloc'ed by the system and freed below.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid_text) }
        .map_err(|e| Error::os("ConvertSidToStringSidW", e))?;
    // SAFETY: `sid_text` is a valid NUL-terminated wide string from the system.
    let text = unsafe { sid_text.to_string() };
    // SAFETY: the buffer was allocated by the system with LocalAlloc.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sid_text.0.cast())));
    }
    text.map_err(|e| Error::Invalid(format!("SID is not UTF-16: {e}")))
}

/// A security descriptor built from SDDL, freed on drop.
pub(crate) struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is heap memory owned by this value; it is only read
// (by CreateNamedPipeW) and freed once, so moving it to another thread is fine.
unsafe impl Send for SecurityDescriptor {}

impl SecurityDescriptor {
    pub(crate) fn from_sddl(sddl: &str) -> Result<Self> {
        let text = wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `text` is NUL-terminated and outlives the call; `sd` is a valid out pointer.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(text.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(|e| Error::os("ConvertStringSecurityDescriptorToSecurityDescriptorW", e))?;
        Ok(Self(sd))
    }

    /// SECURITY_ATTRIBUTES pointing at this descriptor (valid while `self` lives).
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor was LocalAlloc'ed by the conversion function.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// Owner-less, invisible message-only window of the predefined `STATIC`
/// class (no window procedure of ours), destroyed on drop. Used as clipboard
/// owner.
pub(crate) struct MessageWindow(pub(crate) HWND);

impl MessageWindow {
    pub(crate) fn new() -> Result<Self> {
        // SAFETY: all pointers are static NUL-terminated strings or null.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("VisuSYS clipboard owner"),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .map_err(|e| Error::os("CreateWindowExW(message-only)", e))?;
        Ok(Self(hwnd))
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // SAFETY: the window was created by this thread and is destroyed once.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Outcome of [`overlapped_wait`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum IoWait {
    Done(u32),
    TimedOut,
    Stopped,
}

/// Completes an overlapped operation started on `handle` with `ov`.
///
/// `started` is the result of the call that started the operation. The
/// function returns only when the kernel no longer uses `ov` or the buffer:
/// on timeout or stop it cancels the I/O and waits for the cancellation.
///
/// # Safety
/// `ov` and the buffer passed to the starting call must stay valid until this
/// function returns (guaranteed when both live on the caller's stack/heap
/// across the call), and `ov.hEvent` must be a valid manual-reset event.
pub(crate) unsafe fn overlapped_wait(
    handle: HANDLE,
    ov: &mut OVERLAPPED,
    started: windows::core::Result<()>,
    timeout: Option<Duration>,
    stop: Option<HANDLE>,
) -> windows::core::Result<IoWait> {
    if let Err(e) = started
        && e.code() != ERROR_IO_PENDING.to_hresult()
    {
        return Err(e);
    }
    let mut handles = vec![ov.hEvent];
    if let Some(s) = stop {
        handles.push(s);
    }
    let deadline = timeout.map(|t| Instant::now() + t);
    let ms = match deadline {
        None => u32::MAX, // INFINITE
        Some(d) => d
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u32::MAX as u128 - 1) as u32,
    };
    // SAFETY: all handles are valid events owned by the caller.
    let r = unsafe { WaitForMultipleObjects(&handles, false, ms) };
    if r == WAIT_OBJECT_0 {
        let mut n = 0u32;
        // SAFETY: the operation has signalled completion; `ov` is valid.
        unsafe { GetOverlappedResult(handle, ov, &mut n, false) }?;
        return Ok(IoWait::Done(n));
    }
    let outcome = if r == WAIT_TIMEOUT {
        IoWait::TimedOut
    } else {
        IoWait::Stopped
    };
    // SAFETY: cancel our pending operation, then wait until the kernel is done
    // with `ov` and the buffer (bWait = true) before they can be freed.
    unsafe {
        let _ = CancelIoEx(handle, Some(ov));
        let mut n = 0u32;
        if GetOverlappedResult(handle, ov, &mut n, true).is_ok() {
            // Completed just before the cancel took effect.
            return Ok(IoWait::Done(n));
        }
    }
    Ok(outcome)
}
