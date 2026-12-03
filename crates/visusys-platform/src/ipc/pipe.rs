//! Named-pipe transport (Win32, overlapped I/O, no async runtime).

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    GetLastError, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT, WriteFile,
};
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::Threading::SetEvent;
use windows::core::PCWSTR;

use super::protocol::{
    MAX_LINE_BYTES, Rejected, Request, Response, codes, decode_request, mutex_name_for_sid,
    pipe_name_for_sid,
};
use crate::error::{Error, Result};
use crate::win::{
    IoWait, OwnedHandle, SecurityDescriptor, current_user_sid_string, new_event, overlapped_wait,
    wide,
};

/// How long a connected client may stay silent before the server drops it.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const BUFFER_SIZE: u32 = 64 * 1024;

/// `\\.\pipe\visusys-<hash of the current user's SID>`.
pub fn default_pipe_name() -> Result<String> {
    Ok(pipe_name_for_sid(&current_user_sid_string()?))
}

/// `Local\VisuSYS-<hash of the current user's SID>`.
pub fn default_mutex_name() -> Result<String> {
    Ok(mutex_name_for_sid(&current_user_sid_string()?))
}

/// A request received by the server, already answered with `ok`.
#[derive(Debug, Clone, PartialEq)]
pub struct IncomingRequest {
    pub request: Request,
    /// Process id of the client, when the system reports it.
    pub client_pid: Option<u32>,
}

/// Wake-up callback invoked after every delivered request (e.g. egui's
/// `Context::request_repaint`).
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Event handle shared between the server threads.
struct SharedEvent(OwnedHandle);
// SAFETY: an event handle may be signalled and waited on from any thread.
unsafe impl Sync for SharedEvent {}
impl SharedEvent {
    fn raw(&self) -> HANDLE {
        self.0.raw()
    }
}

/// Thread-based pipe server; stops (and joins the accept thread) on drop.
pub struct IpcServer {
    pipe_name: String,
    stop: Arc<SharedEvent>,
    thread: Option<JoinHandle<()>>,
}

impl IpcServer {
    /// Starts serving `pipe_name`. Fails when another process already owns a
    /// pipe of that name (`FILE_FLAG_FIRST_PIPE_INSTANCE`). The pipe's DACL
    /// grants access to the current user only; remote clients are rejected.
    pub fn start(pipe_name: &str, wake: WakeFn) -> Result<(Self, Receiver<IncomingRequest>)> {
        Self::start_with(pipe_name, wake, DEFAULT_IDLE_TIMEOUT)
    }

    /// [`IpcServer::start`] with an explicit idle timeout per connection.
    pub fn start_with(
        pipe_name: &str,
        wake: WakeFn,
        idle_timeout: Duration,
    ) -> Result<(Self, Receiver<IncomingRequest>)> {
        let sid = current_user_sid_string()?;
        // Protected DACL, one ACE: GENERIC_ALL for the current user.
        let sd = SecurityDescriptor::from_sddl(&format!("D:P(A;;GA;;;{sid})"))?;
        let first = create_instance(pipe_name, true, &sd)?;
        let stop = Arc::new(SharedEvent(new_event()?));
        let (tx, rx) = channel();
        let name = pipe_name.to_string();
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new()
            .name("visusys-ipc-accept".into())
            .spawn(move || accept_loop(name, sd, first, stop2, tx, wake, idle_timeout))
            .map_err(|e| Error::io("spawn IPC thread", e))?;
        Ok((
            Self {
                pipe_name: pipe_name.to_string(),
                stop,
                thread: Some(thread),
            },
            rx,
        ))
    }

    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Stops accepting; open connections end at their next I/O.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        // SAFETY: the event handle is alive (owned by `self.stop`).
        unsafe {
            let _ = SetEvent(self.stop.raw());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn create_instance(name: &str, first: bool, sd: &SecurityDescriptor) -> Result<OwnedHandle> {
    let wname = wide(name);
    let sa = sd.attributes();
    let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    // SAFETY: `wname` and `sa` (and the descriptor it points to) outlive the call.
    let h = unsafe {
        CreateNamedPipeW(
            PCWSTR(wname.as_ptr()),
            open_mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER_SIZE,
            BUFFER_SIZE,
            0,
            Some(&sa),
        )
    };
    if h.is_invalid() {
        // SAFETY: plain thread-local error query.
        let err = unsafe { GetLastError() };
        return Err(Error::os(
            format!("CreateNamedPipeW({name})"),
            windows::core::Error::from(err.to_hresult()),
        ));
    }
    Ok(OwnedHandle(h))
}

fn accept_loop(
    name: String,
    sd: SecurityDescriptor,
    first: OwnedHandle,
    stop: Arc<SharedEvent>,
    tx: Sender<IncomingRequest>,
    wake: WakeFn,
    idle: Duration,
) {
    let mut instance = Some(first);
    loop {
        let pipe = match instance.take() {
            Some(p) => p,
            None => match create_instance(&name, false, &sd) {
                Ok(p) => p,
                Err(_) => {
                    // Transient (e.g. resource shortage): retry unless stopping.
                    if wait_stop(&stop, Duration::from_millis(200)) {
                        return;
                    }
                    continue;
                }
            },
        };
        let Ok(event) = new_event() else { return };
        let mut ov = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        // SAFETY: `ov` and `event` live until overlapped_wait has returned.
        let started = unsafe { ConnectNamedPipe(pipe.raw(), Some(&mut ov)) };
        let connected = match started {
            Ok(()) => true,
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
            // SAFETY: as above; the wait completes or cancels the connect.
            started => match unsafe {
                overlapped_wait(pipe.raw(), &mut ov, started, None, Some(stop.raw()))
            } {
                Ok(IoWait::Done(_)) => true,
                Ok(IoWait::Stopped) => return,
                Ok(IoWait::TimedOut) | Err(_) => false,
            },
        };
        if !connected {
            continue; // drop this instance, make a fresh one
        }
        let (tx, wake, stop) = (tx.clone(), wake.clone(), stop.clone());
        let spawned = std::thread::Builder::new()
            .name("visusys-ipc-conn".into())
            .spawn(move || serve_connection(pipe, tx, wake, stop, idle));
        if spawned.is_err() {
            continue;
        }
    }
}

fn wait_stop(stop: &SharedEvent, d: Duration) -> bool {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::WaitForSingleObject;
    // SAFETY: valid event handle.
    unsafe { WaitForSingleObject(stop.raw(), d.as_millis() as u32) == WAIT_OBJECT_0 }
}

fn serve_connection(
    pipe: OwnedHandle,
    tx: Sender<IncomingRequest>,
    wake: WakeFn,
    stop: Arc<SharedEvent>,
    idle: Duration,
) {
    let mut client_pid = 0u32;
    // SAFETY: valid pipe handle, valid out pointer.
    let client_pid = unsafe { GetNamedPipeClientProcessId(pipe.raw(), &mut client_pid) }
        .ok()
        .map(|_| client_pid);
    let Ok(mut io) = PipeIo::new(pipe) else {
        return;
    };
    let mut pending: Vec<u8> = Vec::new();
    loop {
        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=pos).collect();
            let reply = handle_line(&line, client_pid, &tx, &wake);
            if io
                .write_all(reply.to_line().as_bytes(), idle, Some(stop.raw()))
                .is_err()
            {
                return;
            }
        }
        if pending.len() > MAX_LINE_BYTES {
            let r = Response::failure(None, codes::TOO_LARGE, "request line too long");
            let _ = io.write_all(r.to_line().as_bytes(), idle, Some(stop.raw()));
            return;
        }
        match io.read_some(idle, Some(stop.raw())) {
            Ok(Some(chunk)) if !chunk.is_empty() => pending.extend_from_slice(&chunk),
            // EOF, broken pipe, timeout, stop: done with this client.
            _ => return,
        }
    }
}

fn handle_line(
    line: &[u8],
    client_pid: Option<u32>,
    tx: &Sender<IncomingRequest>,
    wake: &WakeFn,
) -> Response {
    let text = match std::str::from_utf8(line) {
        Ok(t) => t,
        Err(_) => return Response::failure(None, codes::BAD_JSON, "request is not UTF-8"),
    };
    if text.trim().is_empty() {
        return Response::failure(None, codes::BAD_REQUEST, "empty line");
    }
    match decode_request(text) {
        Err(Rejected(r)) => *r,
        Ok(request) => {
            let id = request.id.clone();
            if tx
                .send(IncomingRequest {
                    request,
                    client_pid,
                })
                .is_err()
            {
                return Response::failure(id, codes::SHUTTING_DOWN, "VisuSYS is shutting down");
            }
            wake();
            Response::success(id, std::process::id())
        }
    }
}

/// Overlapped reads/writes with timeouts on one pipe handle.
struct PipeIo {
    handle: OwnedHandle,
    event: OwnedHandle,
}

impl PipeIo {
    fn new(handle: OwnedHandle) -> Result<Self> {
        Ok(Self {
            handle,
            event: new_event()?,
        })
    }

    /// `Ok(None)` on timeout/stop/EOF.
    fn read_some(&mut self, timeout: Duration, stop: Option<HANDLE>) -> Result<Option<Vec<u8>>> {
        let mut buf = vec![0u8; 8192];
        let mut ov = OVERLAPPED {
            hEvent: self.event.raw(),
            ..Default::default()
        };
        // SAFETY: `buf` and `ov` outlive the operation: overlapped_wait only
        // returns once the kernel has finished with them.
        let r = unsafe {
            let started = ReadFile(self.handle.raw(), Some(&mut buf), None, Some(&mut ov));
            overlapped_wait(self.handle.raw(), &mut ov, started, Some(timeout), stop)
        };
        match r {
            Ok(IoWait::Done(n)) => {
                buf.truncate(n as usize);
                Ok(Some(buf))
            }
            Ok(_) => Ok(None),
            Err(_) => Ok(None), // broken pipe = peer closed
        }
    }

    fn write_all(
        &mut self,
        mut data: &[u8],
        timeout: Duration,
        stop: Option<HANDLE>,
    ) -> Result<()> {
        let deadline = Instant::now() + timeout;
        while !data.is_empty() {
            let mut ov = OVERLAPPED {
                hEvent: self.event.raw(),
                ..Default::default()
            };
            let left = deadline.saturating_duration_since(Instant::now());
            // SAFETY: `data` and `ov` outlive the operation (see read_some).
            let r = unsafe {
                let started = WriteFile(self.handle.raw(), Some(data), None, Some(&mut ov));
                overlapped_wait(self.handle.raw(), &mut ov, started, Some(left), stop)
            };
            match r {
                Ok(IoWait::Done(n)) if n > 0 => data = &data[n as usize..],
                Ok(IoWait::Done(_)) => return Err(Error::Protocol("pipe write stalled".into())),
                Ok(IoWait::TimedOut) => return Err(Error::Timeout("pipe write".into())),
                Ok(IoWait::Stopped) => return Err(Error::Protocol("server stopping".into())),
                Err(e) => return Err(Error::os("WriteFile(pipe)", e)),
            }
        }
        Ok(())
    }
}

/// Client side of the VisuSYS pipe.
pub struct IpcClient {
    io: PipeIo,
    pending: Vec<u8>,
    server_pid: Option<u32>,
}

impl IpcClient {
    /// Connects to `pipe_name`, waiting up to `timeout` for the pipe to exist
    /// or for a free instance. [`Error::NotRunning`] when nobody serves it.
    pub fn connect(pipe_name: &str, timeout: Duration) -> Result<Self> {
        let wname = wide(pipe_name);
        let deadline = Instant::now() + timeout;
        let handle = loop {
            // SAFETY: `wname` is NUL-terminated and outlives the call.
            let r = unsafe {
                CreateFileW(
                    PCWSTR(wname.as_ptr()),
                    (GENERIC_READ | GENERIC_WRITE).0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    // Identification-only impersonation level: a rogue
                    // server cannot act as us.
                    FILE_FLAG_OVERLAPPED
                        | FILE_FLAGS_AND_ATTRIBUTES(
                            SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0,
                        ),
                    None,
                )
            };
            match r {
                Ok(h) => break OwnedHandle(h),
                Err(e) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                            Error::NotRunning(pipe_name.to_string())
                        } else if e.code() == ERROR_PIPE_BUSY.to_hresult() {
                            Error::Timeout(format!("all instances of {pipe_name} are busy"))
                        } else {
                            Error::os(format!("CreateFileW({pipe_name})"), e)
                        });
                    }
                    if e.code() == ERROR_PIPE_BUSY.to_hresult() {
                        // SAFETY: `wname` is NUL-terminated.
                        let _ = unsafe {
                            WaitNamedPipeW(PCWSTR(wname.as_ptr()), left.as_millis().max(1) as u32)
                        };
                    } else if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                        std::thread::sleep(left.min(Duration::from_millis(25)));
                    } else {
                        return Err(Error::os(format!("CreateFileW({pipe_name})"), e));
                    }
                }
            }
        };
        let mut pid = 0u32;
        // SAFETY: valid pipe handle and out pointer.
        let server_pid = unsafe { GetNamedPipeServerProcessId(handle.raw(), &mut pid) }
            .ok()
            .map(|_| pid);
        Ok(Self {
            io: PipeIo::new(handle)?,
            pending: Vec::new(),
            server_pid,
        })
    }

    /// Process id of the server (from the kernel, not from the protocol).
    pub fn server_pid(&self) -> Option<u32> {
        self.server_pid
    }

    /// Sends one request and waits up to `timeout` for its reply.
    pub fn request(&mut self, request: &Request, timeout: Duration) -> Result<Response> {
        let line = self.send_line(&request.to_line(), timeout)?;
        Response::from_line(&line).map_err(|e| Error::Protocol(format!("bad reply {line:?}: {e}")))
    }

    /// Sends a raw line (a `\n` is appended when missing) and returns the
    /// reply line. For diagnostics and protocol tests.
    pub fn send_line(&mut self, line: &str, timeout: Duration) -> Result<String> {
        let deadline = Instant::now() + timeout;
        let mut out = line.to_string();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        self.io.write_all(out.as_bytes(), timeout, None)?;
        loop {
            if let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
                let bytes: Vec<u8> = self.pending.drain(..=pos).collect();
                return String::from_utf8(bytes)
                    .map_err(|_| Error::Protocol("reply is not UTF-8".into()));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout("waiting for the VisuSYS reply".into()));
            }
            match self.io.read_some(left, None)? {
                Some(chunk) if !chunk.is_empty() => self.pending.extend_from_slice(&chunk),
                _ => {
                    if Instant::now() >= deadline {
                        return Err(Error::Timeout("waiting for the VisuSYS reply".into()));
                    }
                    return Err(Error::Protocol("server closed the pipe".into()));
                }
            }
        }
    }
}
