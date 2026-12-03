//! `help-markdown`: the command reference of `docs/cli.md`, generated from
//! the clap definitions.

use clap::CommandFactory;

use crate::cli::Cli;

fn walk(cmd: &mut clap::Command, path: &str, out: &mut String) {
    let name = if path.is_empty() {
        cmd.get_name().to_string()
    } else {
        format!("{path} {}", cmd.get_name())
    };
    if cmd.is_hide_set() {
        return;
    }
    out.push_str(&format!("### `{name}`\n\n```text\n"));
    let help = cmd.render_long_help().to_string();
    for line in help.lines() {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out.push_str("```\n\n");
    let mut subs: Vec<clap::Command> = cmd.get_subcommands().cloned().collect();
    for s in &mut subs {
        if s.get_name() == "help" {
            continue;
        }
        walk(s, &name, out);
    }
}

/// The generated reference (Markdown).
pub fn reference() -> String {
    let mut cmd = Cli::command();
    cmd.build();
    let mut out = String::new();
    walk(&mut cmd, "", &mut out);
    out.trim_end().to_string() + "\n"
}

pub fn run() -> anyhow::Result<()> {
    print!("{}", reference());
    Ok(())
}
