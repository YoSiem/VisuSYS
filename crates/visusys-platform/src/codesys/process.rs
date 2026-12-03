//! Detection of running CODESYS processes.

use std::path::PathBuf;

use serde::Serialize;

/// A running `CODESYS.exe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunningIde {
    pub pid: u32,
    /// Full image path when the process could be queried.
    pub exe: Option<PathBuf>,
}

/// All running `CODESYS.exe` processes of any user/session visible to us.
#[cfg(windows)]
pub fn running_codesys() -> Vec<RunningIde> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    use crate::win::OwnedHandle;

    let mut out = Vec::new();
    // SAFETY: snapshot of the process list; the handle is owned below.
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return out;
    };
    let snap = OwnedHandle(snap);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: `entry` has dwSize set and is a valid out structure.
    let mut ok = unsafe { Process32FirstW(snap.raw(), &mut entry) }.is_ok();
    while ok {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.eq_ignore_ascii_case("CODESYS.exe") {
            let pid = entry.th32ProcessID;
            // SAFETY: query-only access; the handle is owned and closed.
            let exe = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                .ok()
                .and_then(|h| {
                    let h = OwnedHandle(h);
                    let mut buf = [0u16; 1024];
                    let mut size = buf.len() as u32;
                    // SAFETY: `buf` holds `size` u16s; `size` is updated in place.
                    unsafe {
                        QueryFullProcessImageNameW(
                            h.raw(),
                            PROCESS_NAME_WIN32,
                            PWSTR(buf.as_mut_ptr()),
                            &mut size,
                        )
                    }
                    .ok()
                    .map(|_| PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
                });
            out.push(RunningIde { pid, exe });
        }
        // SAFETY: as for Process32FirstW.
        ok = unsafe { Process32NextW(snap.raw(), &mut entry) }.is_ok();
    }
    out
}

/// Not Windows: nothing runs.
#[cfg(not(windows))]
pub fn running_codesys() -> Vec<RunningIde> {
    Vec::new()
}

/// Whether any `CODESYS.exe` runs (toolbar files must not be patched then:
/// CODESYS rewrites them on exit).
pub fn is_codesys_running() -> bool {
    !running_codesys().is_empty()
}
