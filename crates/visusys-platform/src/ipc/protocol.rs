//! JSON-lines protocol v1 between the CODESYS script / a second VisuSYS
//! process (clients) and the running VisuSYS (server).
//!
//! One UTF-8 JSON object per line (`\n`, a preceding `\r` is ignored).
//!
//! Requests: `{"v":1,"cmd":"open"|"ping"|"focus", "id":<any, optional>, …}`
//! * `open`: `project`, `symbols` (paths, optional), `ide_pid` (optional),
//!   `argv` (raw forwarded arguments, optional), `cwd` (optional).
//! * `ping`, `focus`: no arguments.
//!
//! Replies: `{"v":1,"id":…,"ok":true,"pid":<server pid>,"app":"visusys","version":"x.y.z"}`
//! or `{"v":1,"id":…,"ok":false,"error":{"code":"…","message":"…"}}`.
//! A request without `v` is treated as v1; any other major version, an
//! unknown `cmd` or malformed JSON is answered with an error object and the
//! connection stays usable.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};

/// Protocol major version spoken by this crate.
pub const PROTOCOL_VERSION: u64 = 1;
/// Longest accepted request line (bytes, without the newline).
pub const MAX_LINE_BYTES: usize = 1 << 20;
/// Application id sent in replies.
pub const APP_ID: &str = "visusys";

/// Error codes of error replies.
pub mod codes {
    pub const BAD_JSON: &str = "bad_json";
    pub const BAD_REQUEST: &str = "bad_request";
    pub const UNSUPPORTED_VERSION: &str = "unsupported_version";
    pub const UNKNOWN_COMMAND: &str = "unknown_command";
    pub const TOO_LARGE: &str = "too_large";
    pub const SHUTTING_DOWN: &str = "shutting_down";
}

/// Arguments of `open`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OpenArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ide_pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub argv: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// A decoded command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Open(OpenArgs),
    Ping,
    Focus,
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::Open(_) => "open",
            Command::Ping => "ping",
            Command::Focus => "focus",
        }
    }
}

/// A request line.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Client-chosen correlation id, echoed in the reply.
    pub id: Option<Value>,
    pub command: Command,
}

impl Request {
    pub fn new(command: Command) -> Self {
        Self { id: None, command }
    }

    /// The request as one JSON line including the trailing `\n`.
    pub fn to_line(&self) -> String {
        let mut m = Map::new();
        m.insert("v".into(), Value::from(PROTOCOL_VERSION));
        m.insert("cmd".into(), Value::from(self.command.name()));
        if let Some(id) = &self.id {
            m.insert("id".into(), id.clone());
        }
        if let Command::Open(args) = &self.command
            && let Ok(Value::Object(extra)) = serde_json::to_value(args)
        {
            m.extend(extra);
        }
        let mut s = Value::Object(m).to_string();
        s.push('\n');
        s
    }
}

/// Error object of a failed request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorObject {
    pub code: String,
    pub message: String,
}

/// A reply line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub v: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorObject>,
}

impl Response {
    pub fn success(id: Option<Value>, pid: u32) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id,
            ok: true,
            pid: Some(pid),
            app: Some(APP_ID.into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            error: None,
        }
    }

    pub fn failure(id: Option<Value>, code: &str, message: impl Into<String>) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            id,
            ok: false,
            pid: None,
            app: Some(APP_ID.into()),
            version: None,
            error: Some(ErrorObject {
                code: code.into(),
                message: message.into(),
            }),
        }
    }

    pub fn to_line(&self) -> String {
        let mut s = serde_json::to_string(self).unwrap_or_else(|_| {
            r#"{"v":1,"ok":false,"error":{"code":"internal","message":"encode"}}"#.into()
        });
        s.push('\n');
        s
    }

    pub fn from_line(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line.trim_end_matches(['\r', '\n']))
    }
}

/// A request that could not be decoded, with the reply to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Rejected(pub Box<Response>);

fn reject(id: Option<Value>, code: &str, message: impl Into<String>) -> Rejected {
    Rejected(Box::new(Response::failure(id, code, message)))
}

/// Decodes one request line (without or with its line ending).
pub fn decode_request(line: &str) -> Result<Request, Rejected> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.len() > MAX_LINE_BYTES {
        return Err(reject(
            None,
            codes::TOO_LARGE,
            format!("request longer than {MAX_LINE_BYTES} bytes"),
        ));
    }
    let value: Value =
        serde_json::from_str(line).map_err(|e| reject(None, codes::BAD_JSON, e.to_string()))?;
    let Value::Object(map) = value else {
        return Err(reject(
            None,
            codes::BAD_REQUEST,
            "a request must be a JSON object",
        ));
    };
    let id = map.get("id").cloned();
    let fail = |code: &str, msg: String| reject(id.clone(), code, msg);

    match map.get("v") {
        None => {}
        Some(v) if v.as_u64() == Some(PROTOCOL_VERSION) => {}
        Some(v) => {
            return Err(fail(
                codes::UNSUPPORTED_VERSION,
                format!(
                    "protocol version {v} not supported; this server speaks v{PROTOCOL_VERSION}"
                ),
            ));
        }
    }
    let cmd = match map.get("cmd") {
        Some(Value::String(s)) => s.as_str(),
        _ => {
            return Err(fail(
                codes::BAD_REQUEST,
                "missing string field \"cmd\"".into(),
            ));
        }
    };
    let command = match cmd {
        "ping" => Command::Ping,
        "focus" => Command::Focus,
        "open" => {
            let args: OpenArgs = serde_json::from_value(Value::Object(map.clone()))
                .map_err(|e| fail(codes::BAD_REQUEST, format!("bad open arguments: {e}")))?;
            Command::Open(args)
        }
        other => {
            return Err(fail(
                codes::UNKNOWN_COMMAND,
                format!("unknown command {other:?} (known: open, ping, focus)"),
            ));
        }
    };
    Ok(Request { id, command })
}

/// Parses the command line of `visusys.exe` (without the program name) into
/// the request a second instance forwards: `open` when any argument is given
/// (recognising `--project`, `--symbols`, `--ide-pid`, also as `--x=value`),
/// `focus` otherwise.
pub fn request_from_args(args: &[String], cwd: Option<String>) -> Request {
    if args.is_empty() {
        return Request::new(Command::Focus);
    }
    let mut open = OpenArgs {
        argv: args.to_vec(),
        cwd,
        ..OpenArgs::default()
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let (key, inline) = match a.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut take = || {
            inline.clone().or_else(|| {
                i += 1;
                args.get(i).cloned()
            })
        };
        match key {
            "--project" => open.project = take(),
            "--symbols" => open.symbols = take(),
            "--ide-pid" => open.ide_pid = take().and_then(|v| v.parse().ok()),
            _ => {}
        }
        i += 1;
    }
    Request::new(Command::Open(open))
}

/// 16 hex chars identifying the user: SHA-1 of the string SID. Identical to
/// `user_key()` in `visusys_open.py`.
pub fn user_key(sid: &str) -> String {
    crate::paths::hex(&Sha1::digest(sid.as_bytes()))[..16].to_string()
}

/// `\\.\pipe\visusys-<user key>`.
pub fn pipe_name_for_sid(sid: &str) -> String {
    format!(r"\\.\pipe\visusys-{}", user_key(sid))
}

/// `Local\VisuSYS-<user key>` (session-local named mutex).
pub fn mutex_name_for_sid(sid: &str) -> String {
    format!(r"Local\VisuSYS-{}", user_key(sid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_roundtrip() {
        let req = Request {
            id: Some(Value::from(7)),
            command: Command::Open(OpenArgs {
                project: Some(r"C:\P\x.project".into()),
                symbols: Some(r"C:\L\symbols.json".into()),
                ide_pid: Some(42),
                ..OpenArgs::default()
            }),
        };
        let line = req.to_line();
        assert!(line.ends_with('\n'));
        assert!(line.contains(r#""v":1"#) && line.contains(r#""cmd":"open""#));
        assert_eq!(line.matches('\n').count(), 1, "one line");
        assert_eq!(decode_request(&line).unwrap(), req);
    }

    #[test]
    fn script_line_is_accepted() {
        // Exactly what visusys_open.py's build_open_message() produces.
        let line = "{\"v\": 1, \"cmd\": \"open\", \"project\": \"C:\\\\P\\\\a.project\", \"symbols\": \"C:\\\\s.json\", \"ide_pid\": 12}\r\n";
        let r = decode_request(line).unwrap();
        match r.command {
            Command::Open(a) => {
                assert_eq!(a.project.as_deref(), Some(r"C:\P\a.project"));
                assert_eq!(a.ide_pid, Some(12));
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn errors() {
        let e = decode_request(r#"{"v":1,"cmd":"explode","id":"a"}"#)
            .unwrap_err()
            .0;
        assert!(!e.ok);
        assert_eq!(e.id, Some(Value::from("a")));
        assert_eq!(e.error.unwrap().code, codes::UNKNOWN_COMMAND);
        let e = decode_request(r#"{"v":2,"cmd":"ping"}"#).unwrap_err().0;
        assert_eq!(e.error.unwrap().code, codes::UNSUPPORTED_VERSION);
        let e = decode_request("not json").unwrap_err().0;
        assert_eq!(e.error.unwrap().code, codes::BAD_JSON);
        let e = decode_request("[1]").unwrap_err().0;
        assert_eq!(e.error.unwrap().code, codes::BAD_REQUEST);
        let e = decode_request(r#"{"cmd":"open","ide_pid":"x"}"#)
            .unwrap_err()
            .0;
        assert_eq!(e.error.unwrap().code, codes::BAD_REQUEST);
        assert_eq!(
            decode_request(r#"{"cmd":"ping"}"#).unwrap().command,
            Command::Ping
        );
    }

    #[test]
    fn response_roundtrip() {
        let r = Response::success(Some(Value::from(1)), 99);
        assert_eq!(Response::from_line(&r.to_line()).unwrap(), r);
        let r = Response::failure(None, codes::BAD_JSON, "x");
        assert_eq!(Response::from_line(&r.to_line()).unwrap(), r);
    }

    #[test]
    fn args_forwarding() {
        let a: Vec<String> = [
            "--project",
            "p.project",
            "--ide-pid=5",
            "--symbols",
            "s.json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        match request_from_args(&a, Some("C:\\".into())).command {
            Command::Open(o) => {
                assert_eq!(o.project.as_deref(), Some("p.project"));
                assert_eq!(o.symbols.as_deref(), Some("s.json"));
                assert_eq!(o.ide_pid, Some(5));
                assert_eq!(o.argv, a);
            }
            c => panic!("{c:?}"),
        }
        assert_eq!(request_from_args(&[], None).command, Command::Focus);
    }

    #[test]
    fn names_match_python_vector() {
        // Same vector as integration/codesys/tests/test_visusys_open.py.
        let sid = "S-1-5-21-1000-2000-3000-1001";
        assert_eq!(user_key(sid), "99a8c946a1e8728f");
        assert_eq!(pipe_name_for_sid(sid), r"\\.\pipe\visusys-99a8c946a1e8728f");
        assert_eq!(mutex_name_for_sid(sid), r"Local\VisuSYS-99a8c946a1e8728f");
    }
}
