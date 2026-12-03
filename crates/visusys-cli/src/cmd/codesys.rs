//! `codesys list|check|install|uninstall`: thin wrappers over
//! `visusys_platform::codesys` printing its `Report`.

use std::path::PathBuf;

use serde_json::json;
use visusys_platform::codesys::report::Action;
use visusys_platform::codesys::{
    InstallOptions, IntegrationTarget, Report, UninstallOptions, check,
    default_program_files_roots, discover_installations, install, running_codesys, uninstall,
};
use visusys_platform::paths::{CodesysUserDirs, INTEGRATION_STATE_FILE};

use crate::cli::{CodesysCmd, TargetDirs};
use crate::ctx::Ctx;
use crate::errors;
use crate::output::{style, table};

pub fn run(ctx: &Ctx, c: CodesysCmd) -> anyhow::Result<()> {
    match c {
        CodesysCmd::List { program_files } => list(ctx, program_files),
        CodesysCmd::Check { dirs, exe } => {
            let t = target(&dirs)?;
            let exe = exe.map(absolute).transpose()?;
            let r = check(&t, exe.as_deref());
            print_report(ctx, &t, &r);
            fail_on_problems(&r)
        }
        CodesysCmd::Install {
            dirs,
            exe,
            toolbar,
            import,
            dry_run,
        } => {
            let t = target(&dirs)?;
            let exe = match exe {
                Some(e) => absolute(e)?,
                None => default_gui_exe()?,
            };
            let running = codesys_running(&dirs)?;
            if toolbar && running && !dry_run {
                return Err(errors::unavailable(
                    "CODESYS is running: the toolbar files cannot be patched now (CODESYS \
                     rewrites them when it exits)",
                    "close every CODESYS window and run the command again, or install without \
                     --toolbar and add the button by hand (Tools > Customize > Toolbars > \
                     Standard > Add Command > ScriptEngine Commands > VisuSYS)",
                ));
            }
            if !exe.is_file() {
                ctx.out.warn(format!(
                    "{} does not exist (yet); the toolbar button reports it when clicked \
                     unless VisuSYS (or `visusys-cli ipc listen`) is already running",
                    exe.display()
                ));
            }
            let r = install(
                &t,
                &InstallOptions {
                    exe,
                    include_import: import,
                    toolbar,
                    dry_run,
                    codesys_running: running,
                },
            );
            print_report(ctx, &t, &r);
            fail_on_problems(&r)
        }
        CodesysCmd::Uninstall { dirs, dry_run } => {
            let t = target(&dirs)?;
            let running = codesys_running(&dirs)?;
            if running && !dry_run {
                ctx.out.warn(
                    "CODESYS is running: toolbar buttons stay until you close CODESYS and run \
                     uninstall again (they run a harmless placeholder meanwhile)",
                );
            }
            let r = uninstall(
                &t,
                &UninstallOptions {
                    dry_run,
                    codesys_running: running,
                },
            );
            print_report(ctx, &t, &r);
            fail_on_problems(&r)
        }
    }
}

fn absolute(p: PathBuf) -> anyhow::Result<PathBuf> {
    if p.is_absolute() {
        Ok(p)
    } else {
        Ok(std::env::current_dir()?.join(p))
    }
}

/// `visusys.exe` next to this program.
fn default_gui_exe() -> anyhow::Result<PathBuf> {
    super::info::gui_exe_next_to_cli()
        .ok_or_else(|| errors::input("cannot determine the folder of visusys-cli.exe; give --exe"))
}

fn has_override(d: &TargetDirs) -> bool {
    d.user_root.is_some()
        || d.codesys_local.is_some()
        || d.codesys_roaming.is_some()
        || d.state_file.is_some()
}

fn codesys_running(d: &TargetDirs) -> anyhow::Result<bool> {
    if d.ignore_running_codesys {
        if !has_override(d) {
            return Err(errors::input_hint(
                "--ignore-running-codesys is only allowed together with directory overrides",
                "close CODESYS instead; it rewrites its toolbar files when it exits",
            ));
        }
        return Ok(false);
    }
    Ok(!running_codesys().is_empty())
}

/// The real per-user target, or the overridden one.
pub fn target(d: &TargetDirs) -> anyhow::Result<IntegrationTarget> {
    let (local_root, roaming_root, state_default) = match &d.user_root {
        Some(r) => (
            Some(r.join("Local").join("CODESYS")),
            Some(r.join("Roaming").join("CODESYS")),
            Some(r.join("Local").join("VisuSYS").join(INTEGRATION_STATE_FILE)),
        ),
        None => (None, None, None),
    };
    let needs_env = d.codesys_local.is_none() && local_root.is_none()
        || d.codesys_roaming.is_none() && roaming_root.is_none()
        || d.state_file.is_none() && state_default.is_none();
    let real = if needs_env {
        Some(IntegrationTarget::for_current_user()?)
    } else {
        None
    };
    let pick = |o: &Option<PathBuf>, root: Option<PathBuf>, real: Option<PathBuf>| {
        o.clone().or(root).or(real).unwrap_or_default()
    };
    Ok(IntegrationTarget {
        codesys: CodesysUserDirs {
            local: pick(
                &d.codesys_local,
                local_root,
                real.as_ref().map(|r| r.codesys.local.clone()),
            ),
            roaming: pick(
                &d.codesys_roaming,
                roaming_root,
                real.as_ref().map(|r| r.codesys.roaming.clone()),
            ),
        },
        state_file: pick(
            &d.state_file,
            state_default,
            real.as_ref().map(|r| r.state_file.clone()),
        ),
    })
}

fn fail_on_problems(r: &Report) -> anyhow::Result<()> {
    let n = r.problems().count();
    if n > 0 {
        return Err(errors::check(format!("{n} problem(s) reported")));
    }
    Ok(())
}

fn print_report(ctx: &Ctx, t: &IntegrationTarget, r: &Report) {
    let v = json!({
        "target": {
            "script_commands": t.script_commands(),
            "codesys_roaming": t.codesys.roaming,
            "state_file": t.state_file,
        },
        "report": r,
        "changes": r.changes(),
        "problems": r.problems().count(),
    });
    ctx.out.emit(&v, || {
        let mut s = String::new();
        for line in r.to_string().lines() {
            let colored = if line.contains("PROBLEM") {
                style::err(line)
            } else if line.trim_start().starts_with("skipped") {
                style::warn(line)
            } else {
                line.to_string()
            };
            s.push_str(&colored);
            s.push('\n');
        }
        if r.items_with(Action::Skip).next().is_some() {
            s.push_str(&style::dim(
                "  (skipped items are explained in their message)\n",
            ));
        }
        s
    });
}

fn list(ctx: &Ctx, roots: Vec<PathBuf>) -> anyhow::Result<()> {
    let roots = if roots.is_empty() {
        default_program_files_roots()
    } else {
        roots
    };
    let installs = discover_installations(&roots);
    let running = running_codesys();
    let v = json!({
        "roots": roots,
        "installations": installs,
        "running": running,
        "min_supported": "3.5.22.30",
    });
    ctx.out.emit(&v, || {
        if installs.is_empty() {
            return format!(
                "no CODESYS installation found under {}\n",
                roots
                    .iter()
                    .map(|r| r.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let rows: Vec<Vec<String>> = installs
            .iter()
            .map(|i| {
                vec![
                    i.version
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "?".into()),
                    if i.supported { "yes" } else { "no" }.into(),
                    i.profiles.join("; "),
                    i.script_engine_versions.join(", "),
                    i.install_dir.display().to_string(),
                ]
            })
            .collect();
        let mut s = table(
            &["version", "supported", "profiles", "ScriptEngine", "folder"],
            &rows,
        );
        s.push_str(&format!(
            "running CODESYS processes: {}\n",
            if running.is_empty() {
                "none".to_string()
            } else {
                running
                    .iter()
                    .map(|r| r.pid.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ));
        s
    });
    Ok(())
}
