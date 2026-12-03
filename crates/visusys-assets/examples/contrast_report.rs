//! Prints the token contrast contract as a Markdown table (pasted into
//! `docs/design/design-system.md`).
//!
//! ```text
//! cargo run -p visusys-assets --example contrast_report
//! ```

use visusys_assets::theme::{ThemeKind, Tokens};

fn main() {
    let dark = Tokens::contrast_report(ThemeKind::Dark);
    let light = Tokens::contrast_report(ThemeKind::Light);
    println!("| Foreground | Background | Min | Dark | Light |");
    println!("|---|---|---:|---:|---:|");
    for (d, l) in dark.iter().zip(&light) {
        let mark = |ok: bool| if ok { "" } else { " FAIL" };
        println!(
            "| `{}` | `{}` | {:.1} | {:.2}{} | {:.2}{} |",
            d.rule.fg,
            d.rule.bg,
            d.rule.kind.min_ratio(),
            d.ratio,
            mark(d.passes()),
            l.ratio,
            mark(l.passes())
        );
    }
}
