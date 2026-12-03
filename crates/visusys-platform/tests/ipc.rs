//! Named-pipe server/client and single-instance tests (unique pipe and
//! mutex names per test, so they run in parallel and never meet a real
//! VisuSYS).
#![cfg(windows)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use visusys_platform::Error;
use visusys_platform::ipc::protocol::codes;
use visusys_platform::ipc::{Command, IpcClient, IpcServer, OpenArgs, Request, WakeFn};
use visusys_platform::single_instance::{Startup, startup_with};

const T: Duration = Duration::from_secs(3);

fn unique(tag: &str) -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    format!(
        "visusys-test-{}-{}-{}",
        std::process::id(),
        tag,
        N.fetch_add(1, Ordering::SeqCst)
    )
}

fn pipe(tag: &str) -> String {
    format!(r"\\.\pipe\{}", unique(tag))
}

fn counter() -> (WakeFn, Arc<AtomicUsize>) {
    let n = Arc::new(AtomicUsize::new(0));
    let n2 = n.clone();
    (
        Arc::new(move || {
            n2.fetch_add(1, Ordering::SeqCst);
        }),
        n,
    )
}

#[test]
fn ping_open_focus_roundtrip() {
    let name = pipe("basic");
    let (wake, woke) = counter();
    let (_server, rx) = IpcServer::start(&name, wake).unwrap();

    let mut c = IpcClient::connect(&name, T).unwrap();
    assert_eq!(c.server_pid(), Some(std::process::id()));

    let r = c.request(&Request::new(Command::Ping), T).unwrap();
    assert!(r.ok);
    assert_eq!(r.pid, Some(std::process::id()));
    assert_eq!(r.app.as_deref(), Some("visusys"));

    let open = Request {
        id: Some(serde_json::json!("req-1")),
        command: Command::Open(OpenArgs {
            project: Some(r"C:\Projects\Demo.project".into()),
            symbols: Some(r"C:\Users\x\AppData\Local\VisuSYS\exports\k\symbols.json".into()),
            ide_pid: Some(4242),
            ..OpenArgs::default()
        }),
    };
    let r = c.request(&open, T).unwrap();
    assert!(r.ok);
    assert_eq!(r.id, Some(serde_json::json!("req-1")));
    c.request(&Request::new(Command::Focus), T).unwrap();

    let got: Vec<_> = (0..3).map(|_| rx.recv_timeout(T).unwrap()).collect();
    assert_eq!(got[0].request.command, Command::Ping);
    assert_eq!(got[1].request, open);
    assert_eq!(got[1].client_pid, Some(std::process::id()));
    assert_eq!(got[2].request.command, Command::Focus);
    assert_eq!(woke.load(Ordering::SeqCst), 3);
}

#[test]
fn errors_keep_the_connection_usable() {
    let name = pipe("errors");
    let (wake, woke) = counter();
    let (_server, rx) = IpcServer::start(&name, wake).unwrap();
    let mut c = IpcClient::connect(&name, T).unwrap();

    let line = c
        .send_line(r#"{"v":1,"cmd":"self_destruct","id":9}"#, T)
        .unwrap();
    let r = visusys_platform::ipc::Response::from_line(&line).unwrap();
    assert!(!r.ok);
    assert_eq!(r.id, Some(serde_json::json!(9)));
    assert_eq!(r.error.unwrap().code, codes::UNKNOWN_COMMAND);

    for (bad, code) in [
        ("{nope", codes::BAD_JSON),
        (r#"{"v":7,"cmd":"ping"}"#, codes::UNSUPPORTED_VERSION),
        (r#"{"v":1}"#, codes::BAD_REQUEST),
    ] {
        let line = c.send_line(bad, T).unwrap();
        let r = visusys_platform::ipc::Response::from_line(&line).unwrap();
        assert_eq!(r.error.unwrap().code, code, "{bad}");
    }
    // still works
    assert!(c.request(&Request::new(Command::Ping), T).unwrap().ok);
    assert_eq!(rx.recv_timeout(T).unwrap().request.command, Command::Ping);
    assert!(
        rx.try_recv().is_err(),
        "rejected requests are not delivered"
    );
    assert_eq!(woke.load(Ordering::SeqCst), 1);
}

#[test]
fn script_style_line_with_crlf() {
    // What visusys_open.py writes (spaces, CRLF tolerated).
    let name = pipe("script");
    let (wake, _) = counter();
    let (_server, rx) = IpcServer::start(&name, wake).unwrap();
    let mut c = IpcClient::connect(&name, T).unwrap();
    let line = "{\"v\":1,\"cmd\":\"open\",\"project\":\"C:\\\\P\\\\a.project\",\"symbols\":\"C:\\\\s.json\",\"ide_pid\":12}\r\n";
    let reply = c.send_line(line, T).unwrap();
    assert!(reply.contains("\"ok\":true"));
    match rx.recv_timeout(T).unwrap().request.command {
        Command::Open(a) => assert_eq!(a.project.as_deref(), Some(r"C:\P\a.project")),
        c => panic!("{c:?}"),
    }
}

#[test]
fn many_sequential_and_parallel_clients() {
    let name = pipe("many");
    let (wake, woke) = counter();
    let (_server, rx) = IpcServer::start(&name, wake).unwrap();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let name = name.clone();
            std::thread::spawn(move || {
                for _ in 0..5 {
                    let mut c = IpcClient::connect(&name, T).unwrap();
                    assert!(c.request(&Request::new(Command::Ping), T).unwrap().ok);
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    for _ in 0..40 {
        rx.recv_timeout(T).unwrap();
    }
    assert_eq!(woke.load(Ordering::SeqCst), 40);
}

#[test]
fn no_server_means_not_running() {
    let name = pipe("absent");
    let t0 = Instant::now();
    match IpcClient::connect(&name, Duration::from_millis(200)) {
        Err(Error::NotRunning(n)) => assert_eq!(n, name),
        Err(e) => panic!("unexpected {e}"),
        Ok(_) => panic!("connected to nothing"),
    }
    assert!(t0.elapsed() < Duration::from_secs(2));
}

#[test]
fn second_server_on_same_name_fails_and_stop_frees_it() {
    let name = pipe("dup");
    let (wake, _) = counter();
    let (server, _rx) = IpcServer::start(&name, wake.clone()).unwrap();
    assert!(IpcServer::start(&name, wake.clone()).is_err());
    let t0 = Instant::now();
    server.stop();
    assert!(t0.elapsed() < Duration::from_secs(2), "stop is prompt");
    let (_again, _rx) = IpcServer::start(&name, wake).expect("name free after stop");
}

#[test]
fn idle_client_is_dropped() {
    let name = pipe("idle");
    let (wake, _) = counter();
    let (_server, _rx) = IpcServer::start_with(&name, wake, Duration::from_millis(200)).unwrap();
    let mut c = IpcClient::connect(&name, T).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    assert!(
        c.request(&Request::new(Command::Ping), Duration::from_millis(500))
            .is_err()
    );
}

#[test]
fn single_instance_forwards_args() {
    let mutex = format!(r"Local\{}", unique("mutex"));
    let name = pipe("si");
    let Startup::Primary(guard) = startup_with(&mutex, &name, &[], None, T).unwrap() else {
        panic!("first instance must be primary");
    };
    assert_eq!(guard.pipe_name(), name);
    let (wake, _) = counter();
    let (_server, rx) = IpcServer::start(guard.pipe_name(), wake).unwrap();

    let args: Vec<String> = ["--project", r"C:\P\x.project", "--ide-pid", "77"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    match startup_with(&mutex, &name, &args, Some(r"C:\work".into()), T).unwrap() {
        Startup::Forwarded(r) => assert!(r.ok),
        Startup::Primary(_) => panic!("second instance must forward"),
    }
    match rx.recv_timeout(T).unwrap().request.command {
        Command::Open(o) => {
            assert_eq!(o.project.as_deref(), Some(r"C:\P\x.project"));
            assert_eq!(o.ide_pid, Some(77));
            assert_eq!(o.cwd.as_deref(), Some(r"C:\work"));
            assert_eq!(o.argv, args);
        }
        c => panic!("{c:?}"),
    }
    // no args => focus
    match startup_with(&mutex, &name, &[], None, T).unwrap() {
        Startup::Forwarded(r) => assert!(r.ok),
        Startup::Primary(_) => panic!(),
    }
    assert_eq!(rx.recv_timeout(T).unwrap().request.command, Command::Focus);

    drop(guard);
    assert!(matches!(
        startup_with(&mutex, &name, &[], None, T).unwrap(),
        Startup::Primary(_)
    ));
}

#[test]
fn default_names_are_per_user() {
    let p = visusys_platform::ipc::default_pipe_name().unwrap();
    let m = visusys_platform::ipc::default_mutex_name().unwrap();
    assert!(p.starts_with(r"\\.\pipe\visusys-") && p.len() == r"\\.\pipe\visusys-".len() + 16);
    assert!(m.starts_with(r"Local\VisuSYS-"));
    assert_eq!(&p[p.len() - 16..], &m[m.len() - 16..]);
}

#[test]
fn foreground_helper_rejects_null() {
    assert!(!visusys_platform::single_instance::bring_window_to_foreground(0));
}
