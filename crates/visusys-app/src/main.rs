//! `visusys.exe`: window, single instance + IPC, logging, panic hook,
//! renderer selection (glow → wgpu/DX12 fallback).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use visusys_app::app::{LinkState, NativeDialogs};
use visusys_app::clip::WinClipboard;
use visusys_app::dialogs::{Modal, Then};
use visusys_app::settings::AppPaths;
use visusys_app::{AppState, StartOptions};

/// Parsed command line.
#[derive(Debug, Default, Clone)]
struct Args {
    file: Option<PathBuf>,
    project: Option<String>,
    symbols: Option<PathBuf>,
    ide_pid: Option<u32>,
    demo: bool,
    renderer: Option<String>,
    screenshot: Option<PathBuf>,
    size: Option<(f32, f32)>,
    theme: Option<String>,
    smoke: bool,
}

fn parse_args(raw: &[String]) -> Args {
    let mut a = Args::default();
    let mut i = 0;
    while i < raw.len() {
        let arg = &raw[i];
        let (k, inline) = match arg.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut val = || {
            inline.clone().or_else(|| {
                i += 1;
                raw.get(i).cloned()
            })
        };
        match k.as_str() {
            "--demo" => a.demo = true,
            "--smoke" => a.smoke = true,
            "--project" => a.project = val(),
            "--symbols" => a.symbols = val().map(PathBuf::from),
            "--ide-pid" => a.ide_pid = val().and_then(|v| v.parse().ok()),
            "--renderer" => a.renderer = val(),
            "--screenshot" => a.screenshot = val().map(PathBuf::from),
            "--theme" => a.theme = val(),
            "--size" => {
                a.size = val().and_then(|v| {
                    let (w, h) = v.split_once(['x', 'X'])?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                });
            }
            s if !s.starts_with("--") => a.file = Some(PathBuf::from(s)),
            _ => {}
        }
        i += 1;
    }
    a
}

fn init_logging(paths: &AppPaths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::prelude::*;
    let dir = paths.log_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("visusys")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&dir)
        .ok()?;
    let (nb, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("VISUSYS_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu=warn,naga=warn"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(nb)
                .with_ansi(false),
        )
        .try_init();
    Some(guard)
}

fn install_panic_hook(paths: &AppPaths) {
    let recovery = paths.recovery_dir();
    let logs = paths.log_dir();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let copy = visusys_app::recovery::write_crash_copy(&recovery);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let report = format!(
            "VisuSYS {} crashed.\n\n{info}\n\nBacktrace:\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::create_dir_all(&logs);
        let crash = logs.join(format!("crash-{ts}.txt"));
        let _ = std::fs::write(&crash, &report);
        tracing::error!("{report}");
        let mut text = format!(
            "VisuSYS stopped because of an internal error.\n\nA report was written to\n{}",
            crash.display()
        );
        if let Some(c) = copy {
            text.push_str(&format!(
                "\n\nYour unsaved work was saved to\n{}\nand will be offered for recovery at the next start.",
                c.display()
            ));
        }
        text.push_str(&format!(
            "\n\nPlease report the problem at {}/issues (attach the report).",
            visusys_app::REPO
        ));
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("VisuSYS")
            .set_description(text)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
        default(info);
    }));
}

struct VisusysApp {
    state: AppState,
    ipc_rx: Option<Receiver<visusys_platform::ipc::IncomingRequest>>,
    _ipc: Option<visusys_platform::ipc::IpcServer>,
    _watch: Option<visusys_platform::clipboard::ClipboardWatcher>,
    hwnd: Option<isize>,
    started: Instant,
    first_frame: bool,
    args: Args,
    frames: u32,
    shot_requested: bool,
    shot: Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>,
}

fn hwnd_of(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

impl VisusysApp {
    fn handle_ipc(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.ipc_rx else { return };
        let mut reqs = Vec::new();
        while let Ok(r) = rx.try_recv() {
            reqs.push(r);
        }
        for r in reqs {
            use visusys_platform::ipc::Command;
            tracing::info!("IPC request: {:?}", r.request.command.name());
            match r.request.command {
                Command::Open(o) => {
                    // paths of a forwarded command line are relative to the client's cwd
                    let base = o.cwd.clone().map(PathBuf::from);
                    let abs = |p: PathBuf| match &base {
                        Some(b) if p.is_relative() => b.join(p),
                        _ => p,
                    };
                    let parsed = parse_args(&o.argv);
                    let args = Args {
                        file: parsed.file.map(abs),
                        project: o.project,
                        symbols: o.symbols.map(PathBuf::from).map(abs),
                        ide_pid: o.ide_pid,
                        ..Args::default()
                    };
                    apply_open_args(&mut self.state, &args);
                }
                Command::Focus | Command::Ping => {}
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let Some(h) = self.hwnd {
                visusys_platform::single_instance::bring_window_to_foreground(h);
            }
        }
    }
}

/// Applies `--project/--symbols/<file>` (start-up and forwarded launches).
fn apply_open_args(state: &mut AppState, a: &Args) {
    if let Some(pid) = a.ide_pid {
        state.link = LinkState::StartedFromIde(pid);
    }
    let mut target = a.file.clone();
    if target.is_none()
        && let Some(p) = &a.project
    {
        let path = PathBuf::from(p);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "project" {
            // a CODESYS project: the saved VisuSYS project for it, else
            // the export the toolbar button wrote
            let export = visusys_app::docio::codesys_handover_export(p);
            state.start_from_codesys(p, export);
        } else {
            target = Some(path);
        }
    }
    if let Some(t) = target {
        state.open_queue.push(t);
    }
    if let Some(s) = &a.symbols {
        tracing::info!("symbols file from CODESYS: {}", s.display());
        state.pending_symbols = Some(s.clone());
    }
}

impl eframe::App for VisusysApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.hwnd.is_none() {
            self.hwnd = hwnd_of(frame);
        }
        self.handle_ipc(&ctx);
        // close request → unsaved check
        if ctx.input(|i| i.viewport().close_requested()) && !self.state.close_confirmed {
            if self
                .state
                .project
                .as_ref()
                .is_some_and(visusys_app::project::Project::is_dirty)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.state.modal.is_none() {
                    self.state.modal = Some(Modal::Unsaved { then: Then::Exit });
                }
            } else {
                self.state.continue_with(Then::Exit);
            }
        }
        self.state.ui(ui);
        if self.state.exit_requested {
            if self.state.close_confirmed {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.state.exit_requested = false;
                self.state.guard_unsaved(Then::Exit);
            }
        }
        self.frames += 1;
        if self.first_frame {
            self.first_frame = false;
            let ms = self.started.elapsed().as_secs_f64() * 1000.0;
            tracing::info!(
                "first frame after {ms:.0} ms (renderer {})",
                self.state.renderer
            );
            println!(
                "visusys: first frame after {ms:.0} ms (renderer {})",
                self.state.renderer
            );
            visusys_app::icons::warm_up(&ctx);
        }
        // deterministic capture: --screenshot out.png (after the canvas settled)
        if let Some(path) = self.args.screenshot.clone() {
            let shot = self.shot.lock().ok().and_then(|mut g| g.take());
            if let Some(img) = shot {
                let [w, h] = img.size;
                let px: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, px) {
                    let _ = buf.save(&path);
                    println!("visusys: screenshot written to {}", path.display());
                }
                self.state.close_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.frames > 20
                && !self.shot_requested
                && !self.state.backend.as_ref().is_some_and(|b| b.busy())
            {
                self.shot_requested = true;
                let slot = self.shot.clone();
                let c2 = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |img| {
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(img);
                        }
                        c2.request_repaint();
                    }),
                ));
            }
            ctx.request_repaint();
        }
        if self.args.smoke && self.frames >= 5 {
            let ms = self.started.elapsed().as_secs_f64() * 1000.0;
            println!(
                "visusys: smoke run rendered {} frames in {ms:.0} ms, exiting",
                self.frames
            );
            self.state.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.args.smoke {
            ctx.request_repaint();
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Clipboard shortcuts arrive as plain key events (NativeOptions::clipboard_shortcuts
        // = false) so the canvas can bind Ctrl+C / Ctrl+V to the CODESYS clipboard even when
        // the clipboard holds no text. Text fields still get their copy/paste events here.
        if !visusys_app::app::text_input_focused(ctx) {
            return;
        }
        let mut out = Vec::with_capacity(raw.events.len());
        for e in raw.events.drain(..) {
            match &e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.ctrl || modifiers.command)
                    && !modifiers.alt
                    && !modifiers.shift =>
                {
                    match key {
                        egui::Key::C => out.push(egui::Event::Copy),
                        egui::Key::X => out.push(egui::Event::Cut),
                        egui::Key::V => {
                            if let Some(t) = self.state.clipboard.read_text() {
                                out.push(egui::Event::Paste(t.replace("\r\n", "\n")));
                            }
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(e),
            }
        }
        raw.events = out;
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        visusys_app::shell::dock::save_layout(
            &self.state.paths,
            &self.state.dock,
            &self.state.auto_hidden,
        );
        self.state.paths.save_settings(&self.state.settings);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.state.pal.chrome.to_normalized_gamma_f32()
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn native_options(renderer: eframe::Renderer, args: &Args) -> eframe::NativeOptions {
    let icon = image::load_from_memory(visusys_assets::app_icon::APP_PNG_256)
        .ok()
        .map(|i| {
            let i = i.to_rgba8();
            let (w, h) = i.dimensions();
            egui::IconData {
                rgba: i.into_raw(),
                width: w,
                height: h,
            }
        });
    let (w, h) = args.size.unwrap_or((1600.0, 960.0));
    let mut vp = egui::ViewportBuilder::default()
        .with_title("VisuSYS")
        .with_app_id("VisuSYS")
        .with_inner_size([w, h])
        .with_min_inner_size([1024.0, 640.0])
        .with_drag_and_drop(true);
    if args.size.is_none() && args.screenshot.is_none() {
        vp = vp.with_maximized(true);
    }
    if let Some(i) = icon {
        vp = vp.with_icon(Arc::new(i));
    }
    eframe::NativeOptions {
        viewport: vp,
        renderer,
        clipboard_shortcuts: false,
        persist_window: args.screenshot.is_none() && args.size.is_none(),
        ..Default::default()
    }
}

/// The element schema, loaded on a worker thread at start-up (~90 ms with
/// an installed CODESYS) and joined when the app state is created.
#[derive(Clone)]
struct SchemaJob(Arc<(SchemaThread, OnceLock<SharedSchema>)>);

type SharedSchema = Arc<visusys_schema::Schema>;
type SchemaThread = std::sync::Mutex<Option<std::thread::JoinHandle<SharedSchema>>>;

impl SchemaJob {
    fn start() -> Self {
        let h = std::thread::Builder::new()
            .name("visusys-schema".into())
            .spawn(|| Arc::new(visusys_schema::Schema::load_installed_or_builtin()))
            .ok();
        SchemaJob(Arc::new((std::sync::Mutex::new(h), OnceLock::new())))
    }

    fn get(&self) -> Arc<visusys_schema::Schema> {
        self.0
            .1
            .get_or_init(|| {
                let h = self.0.0.lock().ok().and_then(|mut g| g.take());
                let s = h.and_then(|h| h.join().ok()).unwrap_or_else(|| {
                    Arc::new(visusys_schema::Schema::load_installed_or_builtin())
                });
                tracing::info!(
                    "schema: {:?}, {} element types",
                    s.source,
                    s.repository.elements().len()
                );
                s
            })
            .clone()
    }
}

fn main() {
    let started = Instant::now();
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = parse_args(&raw);
    let paths = AppPaths::user();
    let _log_guard = init_logging(&paths);
    install_panic_hook(&paths);
    tracing::info!(
        "VisuSYS {} starting, args {:?}",
        env!("CARGO_PKG_VERSION"),
        raw
    );

    // the element schema loads while the window and GPU context are created
    let schema = SchemaJob::start();

    // single instance: forward to the running instance
    let mut guard = None;
    if args.screenshot.is_none() && !args.smoke {
        match visusys_platform::single_instance::startup(&raw) {
            Ok(visusys_platform::single_instance::Startup::Forwarded(r)) => {
                tracing::info!("forwarded to the running instance: ok={}", r.ok);
                return;
            }
            Ok(visusys_platform::single_instance::Startup::Primary(g)) => guard = Some(g),
            Err(e) => tracing::warn!("single-instance check failed ({e}); continuing standalone"),
        }
    }

    let ctx_cell: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    let wake = {
        let c = ctx_cell.clone();
        move || {
            if let Some(ctx) = c.get() {
                ctx.request_repaint();
            }
        }
    };
    let (ipc, ipc_rx) = match guard.as_ref() {
        Some(g) => {
            match visusys_platform::ipc::IpcServer::start(g.pipe_name(), Arc::new(wake.clone())) {
                Ok((s, rx)) => (Some(s), Some(rx)),
                Err(e) => {
                    tracing::warn!("IPC server failed: {e}");
                    (None, None)
                }
            }
        }
        None => (None, None),
    };
    let watch = visusys_platform::clipboard::ClipboardWatcher::start(wake.clone())
        .map(|(w, _rx)| w)
        .ok();

    let mut settings = paths.load_settings();
    let first = match args.renderer.as_deref() {
        Some("wgpu") => eframe::Renderer::Wgpu,
        Some("glow") => eframe::Renderer::Glow,
        _ if settings.renderer == "wgpu" => eframe::Renderer::Wgpu,
        _ => eframe::Renderer::Glow,
    };

    let session = format!(
        "session-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let renderers = [
        first,
        if first == eframe::Renderer::Glow {
            eframe::Renderer::Wgpu
        } else {
            eframe::Renderer::Glow
        },
    ];
    // the IPC server and the clipboard watcher survive a failed renderer:
    // the creation closure takes them only when it runs
    let result =
        visusys_app::startup::with_fallback(&renderers, (ipc, ipc_rx, watch), |renderer, parts| {
            let opts = native_options(renderer, &args);
            let cell = ctx_cell.clone();
            let args2 = args.clone();
            let paths2 = paths.clone();
            let schema2 = schema.clone();
            let session2 = session.clone();
            let name = match renderer {
                eframe::Renderer::Glow => "glow",
                eframe::Renderer::Wgpu => "wgpu",
            };
            let r = eframe::run_native(
                "VisuSYS",
                opts,
                Box::new(move |cc| {
                    let (ipc, ipc_rx, watch) = parts.take().unwrap_or((None, None, None));
                    let _ = cell.set(cc.egui_ctx.clone());
                    let mut state = AppState::new(StartOptions {
                        schema: schema2.get(),
                        paths: paths2.clone(),
                        clipboard: Box::new(WinClipboard),
                        dialogs: Box::new(NativeDialogs),
                        sync_render: args2.screenshot.is_some(),
                        system_fonts: true,
                        session: session2.clone(),
                    });
                    state.renderer = name.to_string();
                    state.system_dark = cc.egui_ctx.system_theme().map(|t| t == egui::Theme::Dark);
                    match args2.theme.as_deref() {
                        Some("dark") => state.settings.theme = visusys_app::theme::ThemePref::Dark,
                        Some("light") => {
                            state.settings.theme = visusys_app::theme::ThemePref::Light
                        }
                        _ => {}
                    }
                    // recovery from a previous session
                    let rec = visusys_app::docio::list_recovery(&paths2.recovery_dir(), &session2);
                    if args2.demo {
                        state.continue_with(Then::Demo);
                    } else if !rec.is_empty() && args2.screenshot.is_none() {
                        state.modal = Some(Modal::Recovery { files: rec });
                    }
                    apply_open_args(&mut state, &args2);
                    if args2.screenshot.is_some() {
                        state.paths.persist = false;
                    }
                    Ok(Box::new(VisusysApp {
                        state,
                        ipc_rx,
                        _ipc: ipc,
                        _watch: watch,
                        hwnd: None,
                        started,
                        first_frame: true,
                        args: args2,
                        frames: 0,
                        shot_requested: false,
                        shot: Arc::default(),
                    }))
                }),
            );
            match &r {
                Ok(()) => {
                    // remember the renderer that worked (not when forced / scripted)
                    let scripted =
                        args.renderer.is_some() || args.smoke || args.screenshot.is_some();
                    if !scripted && settings.renderer != name {
                        settings = paths.load_settings();
                        settings.renderer = name.into();
                        paths.save_settings(&settings);
                    }
                }
                Err(e) => tracing::error!("renderer {name} failed: {e}; trying the other one"),
            }
            r
        });
    if let Err(e) = result {
        let e = e.map_or_else(|| "no renderer".to_string(), |e| e.to_string());
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("VisuSYS")
            .set_description(format!(
                "VisuSYS could not open its window with OpenGL nor with DirectX 12.\n\n{e}\n\nOn a machine without GPU, install the WARP software renderer (see scripts/install-warp.ps1)."
            ))
            .show();
    }
    drop(guard);
}
