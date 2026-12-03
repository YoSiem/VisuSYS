//! `info`

use serde_json::{Value, json};
use visusys_platform::codesys::{default_program_files_roots, discover_installations};
use visusys_platform::paths::VisusysDirs;

use crate::ctx::{Ctx, source_name};
use crate::output::style;

pub fn gui_exe_next_to_cli() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("visusys.exe")))
}

pub fn run(ctx: &Ctx) -> anyhow::Result<()> {
    let schema = ctx.schema()?;
    let installs = discover_installations(&default_program_files_roots());
    let running = visusys_platform::codesys::running_codesys();
    let styles: Vec<String> = match &schema.styles {
        Some(cat) => cat.list().iter().map(|r| r.to_string()).collect(),
        None => schema
            .builtin_styles
            .iter()
            .map(|s| s.id.to_string())
            .collect(),
    };
    let dirs = VisusysDirs::from_env().ok();
    let dir_json = |p: std::path::PathBuf| json!({ "path": p, "exists": p.exists() });
    let gui = gui_exe_next_to_cli();
    #[cfg(windows)]
    let pipe = visusys_platform::ipc::default_pipe_name().ok();
    #[cfg(not(windows))]
    let pipe: Option<String> = None;
    let repo = &schema.repository;
    let v = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "build": {
            "target": env!("VISUSYS_BUILD_TARGET"),
            "profile": env!("VISUSYS_BUILD_PROFILE"),
            "features": features(),
        },
        "exe": std::env::current_exe().ok(),
        "gui_exe": gui.as_ref().map(|p| json!({ "path": p, "exists": p.is_file() })),
        "codesys": {
            "installations": installs.iter().map(|i| json!({
                "version": i.version.map(|v| v.to_string()),
                "install_dir": i.install_dir,
                "exe": i.exe,
                "exe_exists": i.exe_exists,
                "supported": i.supported,
                "profiles": i.profiles,
                "script_engine_versions": i.script_engine_versions,
            })).collect::<Vec<_>>(),
            "running": running.iter().map(|r| json!({ "pid": r.pid, "exe": r.exe })).collect::<Vec<_>>(),
            "min_supported": "3.5.22.30",
        },
        "schema": {
            "source": source_name(&schema.source),
            "profile": repo.profile.name,
            "profile_version": repo.profile.version.as_ref().map(|v| v.to_string()),
            "profile_path": repo.profile.path,
            "element_types": repo.elements().len(),
            "styles_source": if schema.styles.is_some() { "installed" } else { "builtin" },
            "styles": styles,
        },
        "templates": visusys_model::TemplateStore::builtin().entries().len(),
        "data_dirs": dirs.as_ref().map(|d| json!({
            "root": dir_json(d.root().to_path_buf()),
            "exports": dir_json(d.exports()),
            "outbox": dir_json(d.outbox()),
            "logs": dir_json(d.logs()),
            "integration_state": dir_json(d.integration_state()),
        })),
        "ipc_pipe": pipe,
    });
    ctx.out.emit(&v, || human(&v));
    Ok(())
}

fn features() -> Vec<&'static str> {
    let mut f = Vec::new();
    if cfg!(feature = "render") {
        f.push("render");
    }
    f
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

fn human(v: &Value) -> String {
    let mut o = String::new();
    o.push_str(&format!(
        "{} {}  ({} {}, features: {})\n",
        style::bold("visusys-cli"),
        s(&v["version"]),
        s(&v["build"]["target"]),
        s(&v["build"]["profile"]),
        v["build"]["features"]
            .as_array()
            .map(|a| a.iter().map(s).collect::<Vec<_>>().join(", "))
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| "none".into())
    ));
    if let Some(g) = v["gui_exe"].as_object() {
        o.push_str(&format!(
            "GUI exe      {} {}\n",
            s(&g["path"]),
            if g["exists"] == true {
                style::ok("(found)")
            } else {
                style::warn("(not found)")
            }
        ));
    }
    o.push_str(&format!("\n{}\n", style::bold("CODESYS installations")));
    let inst = v["codesys"]["installations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if inst.is_empty() {
        o.push_str("  none found\n");
    }
    for i in inst {
        o.push_str(&format!(
            "  {:<12} {}  {}\n",
            s(&i["version"]),
            if i["supported"] == true {
                style::ok("supported")
            } else {
                style::warn("not supported")
            },
            s(&i["install_dir"])
        ));
    }
    let running = v["codesys"]["running"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    o.push_str(&format!(
        "  running: {}\n",
        if running.is_empty() {
            "no".to_string()
        } else {
            running
                .iter()
                .map(|r| format!("pid {}", s(&r["pid"])))
                .collect::<Vec<_>>()
                .join(", ")
        }
    ));
    let sc = &v["schema"];
    o.push_str(&format!("\n{}\n", style::bold("Schema")));
    o.push_str(&format!(
        "  source       {} ({}, {} element types)\n",
        s(&sc["source"]),
        s(&sc["profile"]),
        s(&sc["element_types"])
    ));
    o.push_str(&format!("  profile path {}\n", s(&sc["profile_path"])));
    o.push_str(&format!("  styles ({})\n", s(&sc["styles_source"])));
    for st in sc["styles"].as_array().cloned().unwrap_or_default() {
        o.push_str(&format!("    {}\n", s(&st)));
    }
    o.push_str(&format!("  templates    {}\n", s(&v["templates"])));
    o.push_str(&format!("\n{}\n", style::bold("VisuSYS data folders")));
    if let Some(d) = v["data_dirs"].as_object() {
        for k in ["root", "exports", "outbox", "logs", "integration_state"] {
            o.push_str(&format!(
                "  {:<18} {}{}\n",
                k,
                s(&d[k]["path"]),
                if d[k]["exists"] == true {
                    String::new()
                } else {
                    style::dim(" (missing)")
                }
            ));
        }
    }
    o.push_str(&format!("  ipc pipe           {}\n", s(&v["ipc_pipe"])));
    o
}
