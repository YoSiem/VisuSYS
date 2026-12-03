//! Human / JSON output. Human text goes through `anstream`, which strips the
//! colours when stdout is not a terminal (or `--color never` / `NO_COLOR`).
//! JSON output never contains colours.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::cli::ColorMode;

/// Applies `--color`.
pub fn init_color(mode: ColorMode) {
    let choice = match mode {
        ColorMode::Auto => anstream::ColorChoice::Auto,
        ColorMode::Always => anstream::ColorChoice::Always,
        ColorMode::Never => anstream::ColorChoice::Never,
    };
    choice.write_global();
}

static JSON_EMITTED: AtomicBool = AtomicBool::new(false);

/// `true` once a JSON result document was printed (an error after it is
/// then reported on stderr only, so stdout stays one JSON document).
pub fn json_emitted() -> bool {
    JSON_EMITTED.load(Ordering::Relaxed)
}

/// Output settings of one run.
#[derive(Debug, Clone, Copy)]
pub struct Out {
    pub json: bool,
    pub quiet: bool,
}

impl Out {
    /// A note on stderr (suppressed by `-q`).
    pub fn note(&self, s: impl AsRef<str>) {
        if !self.quiet {
            anstream::eprintln!("{}", s.as_ref());
        }
    }

    /// A warning on stderr (also shown with `-q`).
    pub fn warn(&self, s: impl AsRef<str>) {
        anstream::eprintln!("{} {}", style::warn("warning:"), s.as_ref());
    }

    /// Pretty JSON on stdout.
    pub fn json(&self, v: &Value) {
        JSON_EMITTED.store(true, Ordering::Relaxed);
        let mut o = anstream::stdout().lock();
        let _ = writeln!(
            o,
            "{}",
            serde_json::to_string_pretty(v).unwrap_or_else(|_| "null".into())
        );
    }

    /// One compact JSON line on stdout, flushed (streaming commands).
    pub fn json_line(&self, v: &Value) {
        JSON_EMITTED.store(true, Ordering::Relaxed);
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    }

    /// A human line on stdout, flushed (streaming commands).
    pub fn stream_text(&self, s: impl AsRef<str>) {
        let mut o = anstream::stdout().lock();
        let _ = writeln!(o, "{}", s.as_ref());
        let _ = o.flush();
    }

    /// JSON in JSON mode, else the human text built by `human`.
    pub fn emit(&self, v: &Value, human: impl FnOnce() -> String) {
        if self.json {
            self.json(v);
        } else {
            let s = human();
            let mut o = anstream::stdout().lock();
            let _ = write!(o, "{s}");
            if !s.ends_with('\n') {
                let _ = writeln!(o);
            }
        }
    }
}

/// ANSI styling helpers (stripped by anstream when colours are off).
pub mod style {
    use anstyle::{AnsiColor, Style};

    fn paint(st: Style, s: &str) -> String {
        format!("{}{s}{}", st.render(), st.render_reset())
    }

    pub fn ok(s: &str) -> String {
        paint(
            Style::new().fg_color(Some(AnsiColor::Green.into())).bold(),
            s,
        )
    }
    pub fn err(s: &str) -> String {
        paint(Style::new().fg_color(Some(AnsiColor::Red.into())).bold(), s)
    }
    pub fn warn(s: &str) -> String {
        paint(
            Style::new().fg_color(Some(AnsiColor::Yellow.into())).bold(),
            s,
        )
    }
    pub fn dim(s: &str) -> String {
        paint(Style::new().dimmed(), s)
    }
    pub fn bold(s: &str) -> String {
        paint(Style::new().bold(), s)
    }
    pub fn accent(s: &str) -> String {
        paint(Style::new().fg_color(Some(AnsiColor::Cyan.into())), s)
    }
}

/// A plain text table with aligned columns (no colours inside cells).
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let n = headers.len();
    let mut w: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, c) in r.iter().enumerate().take(n) {
            w[i] = w[i].max(c.chars().count());
        }
    }
    let mut s = String::new();
    let line = |cells: Vec<String>, s: &mut String| {
        let mut l = String::new();
        for (i, c) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                l.push_str(c);
            } else {
                l.push_str(c);
                l.push_str(&" ".repeat(w[i] - c.chars().count() + 2));
            }
        }
        s.push_str(l.trim_end());
        s.push('\n');
    };
    line(headers.iter().map(|h| h.to_string()).collect(), &mut s);
    line(w.iter().map(|&x| "-".repeat(x)).collect(), &mut s);
    for r in rows {
        line(r.clone(), &mut s);
    }
    s
}
