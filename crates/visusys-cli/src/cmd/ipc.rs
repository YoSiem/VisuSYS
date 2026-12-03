//! `ipc listen|send|ping`.

use crate::cli::IpcCmd;
use crate::ctx::Ctx;

#[cfg(not(windows))]
pub fn run(_ctx: &Ctx, _c: IpcCmd) -> anyhow::Result<()> {
    Err(crate::errors::unavailable(
        "the IPC commands need Windows",
        "run visusys-cli on Windows",
    ))
}

#[cfg(windows)]
pub use imp::run;

#[cfg(windows)]
mod imp {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use visusys_platform::ipc::{
        Command, IpcClient, IpcServer, OpenArgs, Request, Response, default_pipe_name,
    };

    use super::*;
    use crate::cli::{IpcSendCmd, PipeArg};
    use crate::errors;
    use crate::output::style;

    pub fn run(ctx: &Ctx, c: IpcCmd) -> anyhow::Result<()> {
        match c {
            IpcCmd::Listen {
                pipe,
                count,
                idle_exit,
            } => listen(ctx, pipe, count, idle_exit),
            IpcCmd::Ping { pipe } => send(ctx, &pipe, Request::new(Command::Ping)),
            IpcCmd::Send(s) => match s {
                IpcSendCmd::Open {
                    project,
                    symbols,
                    ide_pid,
                    pipe,
                } => send(
                    ctx,
                    &pipe,
                    Request::new(Command::Open(OpenArgs {
                        project,
                        symbols,
                        ide_pid,
                        ..Default::default()
                    })),
                ),
                IpcSendCmd::Focus { pipe } => send(ctx, &pipe, Request::new(Command::Focus)),
                IpcSendCmd::Raw { line, pipe } => raw(ctx, &pipe, &line),
            },
        }
    }

    /// Full pipe name (`\\.\pipe\` prefix added to bare names).
    pub fn pipe_name(p: Option<&str>) -> anyhow::Result<String> {
        match p {
            None => Ok(default_pipe_name()?),
            Some(n) if n.starts_with(r"\\") => Ok(n.to_string()),
            Some(n) => Ok(format!(r"\\.\pipe\{n}")),
        }
    }

    fn timeout(p: &PipeArg) -> Duration {
        Duration::from_secs_f64(p.timeout.clamp(0.05, 600.0))
    }

    fn connect(name: &str, p: &PipeArg) -> anyhow::Result<IpcClient> {
        IpcClient::connect(name, timeout(p)).map_err(|e| match e {
            visusys_platform::Error::NotRunning(_) => errors::unavailable(
                format!("nobody is listening on {name}"),
                "start VisuSYS, or `visusys-cli ipc listen` as a stand-in",
            ),
            other => anyhow::Error::new(other).context(format!("cannot connect to {name}")),
        })
    }

    fn response_json(r: &Response) -> Value {
        serde_json::to_value(r).unwrap_or(Value::Null)
    }

    fn send(ctx: &Ctx, p: &PipeArg, req: Request) -> anyhow::Result<()> {
        let name = pipe_name(p.pipe.as_deref())?;
        let t = Instant::now();
        let mut c = connect(&name, p)?;
        let server_pid = c.server_pid();
        let r = c.request(&req, timeout(p))?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let v = json!({
            "pipe": name,
            "request": serde_json::from_str::<Value>(req.to_line().trim()).unwrap_or(Value::Null),
            "response": response_json(&r),
            "server_pid": server_pid,
            "ms": (ms * 10.0).round() / 10.0,
        });
        ctx.out.emit(&v, || {
            format!(
                "{} {} -> {} (server pid {}, app {}, version {}, {:.1} ms)\n{}",
                if r.ok {
                    style::ok("ok")
                } else {
                    style::err("rejected")
                },
                req.command.name(),
                name,
                server_pid.map_or("?".into(), |p| p.to_string()),
                r.app.as_deref().unwrap_or("?"),
                r.version.as_deref().unwrap_or("?"),
                ms,
                r.error
                    .as_ref()
                    .map(|e| format!("  {}: {}\n", e.code, e.message))
                    .unwrap_or_default()
            )
        });
        if !r.ok {
            return Err(errors::check(format!(
                "the server rejected the request: {}",
                r.error.map(|e| e.code).unwrap_or_default()
            )));
        }
        Ok(())
    }

    fn raw(ctx: &Ctx, p: &PipeArg, line: &str) -> anyhow::Result<()> {
        let name = pipe_name(p.pipe.as_deref())?;
        let mut c = connect(&name, p)?;
        let reply = c.send_line(line, timeout(p))?;
        let reply = reply.trim_end().to_string();
        let v = json!({
            "pipe": name,
            "sent": line,
            "reply": serde_json::from_str::<Value>(&reply).unwrap_or(Value::String(reply.clone())),
        });
        ctx.out.emit(&v, || format!("{reply}\n"));
        Ok(())
    }

    fn listen(
        ctx: &Ctx,
        pipe: Option<String>,
        count: Option<usize>,
        idle_exit: Option<f64>,
    ) -> anyhow::Result<()> {
        let name = pipe_name(pipe.as_deref())?;
        let (server, rx) = IpcServer::start(&name, Arc::new(|| {})).map_err(|e| {
            errors::unavailable(
                format!("cannot serve {name}: {e}"),
                "another VisuSYS (or `ipc listen`) already owns the pipe; close it or use --pipe",
            )
        })?;
        if ctx.out.json {
            ctx.out.json_line(&json!({
                "event": "listening", "pipe": name, "pid": std::process::id(),
            }));
        } else {
            ctx.out.stream_text(format!(
                "listening on {name} (pid {}); Ctrl+C to stop",
                std::process::id()
            ));
        }
        let idle = idle_exit.map(|s| Duration::from_secs_f64(s.max(0.01)));
        let mut n = 0usize;
        loop {
            let msg = match idle {
                Some(d) => match rx.recv_timeout(d) {
                    Ok(m) => m,
                    Err(_) => break,
                },
                None => match rx.recv() {
                    Ok(m) => m,
                    Err(_) => break,
                },
            };
            n += 1;
            let line = msg.request.to_line();
            let req: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            if ctx.out.json {
                ctx.out.json_line(&json!({
                    "event": "request",
                    "n": n,
                    "time_utc": visusys_platform::utc_now(),
                    "client_pid": msg.client_pid,
                    "request": req,
                }));
            } else {
                let mut s = format!(
                    "{} #{n} {} from pid {}",
                    visusys_platform::utc_now(),
                    style::bold(msg.request.command.name()),
                    msg.client_pid.map_or("?".into(), |p| p.to_string())
                );
                if let Command::Open(a) = &msg.request.command {
                    for (k, v) in [
                        ("project", a.project.clone()),
                        ("symbols", a.symbols.clone()),
                        ("ide_pid", a.ide_pid.map(|p| p.to_string())),
                        ("cwd", a.cwd.clone()),
                    ] {
                        if let Some(v) = v {
                            s.push_str(&format!("\n    {k}: {v}"));
                            if k == "symbols" && !std::path::Path::new(&v).is_file() {
                                s.push_str(&style::warn("  (file not found)"));
                            }
                        }
                    }
                    if !a.argv.is_empty() {
                        s.push_str(&format!("\n    argv: {:?}", a.argv));
                    }
                }
                ctx.out.stream_text(s);
            }
            if count.is_some_and(|c| n >= c) {
                break;
            }
        }
        server.stop();
        if ctx.out.json {
            ctx.out
                .json_line(&json!({ "event": "stopped", "requests": n }));
        }
        Ok(())
    }
}
