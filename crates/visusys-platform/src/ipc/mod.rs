//! Single-instance IPC: per-user named pipe carrying JSON-lines protocol v1.
//!
//! See [`protocol`] for the wire format (shared with
//! `integration/codesys/visusys_open.py`) and, on Windows, [`pipe`] for the
//! thread-based server and the client.

pub mod protocol;

#[cfg(windows)]
pub mod pipe;

pub use protocol::{
    Command, ErrorObject, OpenArgs, PROTOCOL_VERSION, Request, Response, decode_request,
    mutex_name_for_sid, pipe_name_for_sid, request_from_args,
};

#[cfg(windows)]
pub use pipe::{
    IncomingRequest, IpcClient, IpcServer, WakeFn, default_mutex_name, default_pipe_name,
};
