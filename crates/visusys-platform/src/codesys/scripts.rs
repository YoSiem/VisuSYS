//! The IronPython scripts and the icon that get installed into
//! `Script Commands\VisuSYS\`, embedded at compile time from
//! `integration/codesys/` and `assets/`.

use std::path::Path;

/// "Open in VisuSYS" as shipped (exe path not yet baked in).
pub const OPEN_SCRIPT_TEMPLATE: &str =
    include_str!("../../../../integration/codesys/visusys_open.py");
/// "Import page from VisuSYS".
pub const IMPORT_SCRIPT: &str = include_str!("../../../../integration/codesys/visusys_import.py");
/// The script a placeholder entry runs after uninstall.
pub const REMOVED_SCRIPT: &str = include_str!("../../../../integration/codesys/visusys_removed.py");
/// 16/24/32/48 px icon for the Script Command and the toolbar button.
pub const COMMAND_ICON: &[u8] = include_bytes!("../../../../assets/visusys-command.ico");

/// The one line of the template the installer replaces.
pub const EXE_MARKER_LINE: &str = "VISUSYS_EXE = None  # baked in by the VisuSYS installer";

/// `s` as an ASCII-only Python 2/3 unicode literal (`u"…"`, non-ASCII as
/// `\uXXXX`, so IronPython reads it independent of the file encoding).
pub fn python_unicode_literal(s: &str) -> String {
    let mut out = String::from("u\"");
    for unit in s.encode_utf16() {
        match unit {
            0x5C => out.push_str("\\\\"),
            0x22 => out.push_str("\\\""),
            0x20..=0x7E => out.push(unit as u8 as char),
            _ => out.push_str(&format!("\\u{unit:04x}")),
        }
    }
    out.push('"');
    out
}

/// The open script with the absolute `exe` path baked in.
pub fn bake_open_script(exe: &Path) -> Result<String, String> {
    let template = OPEN_SCRIPT_TEMPLATE;
    let count = template.lines().filter(|l| *l == EXE_MARKER_LINE).count();
    if count != 1 {
        return Err(format!(
            "visusys_open.py must contain the line {EXE_MARKER_LINE:?} exactly once (found {count})"
        ));
    }
    let baked = format!(
        "VISUSYS_EXE = {}  # baked in by the VisuSYS installer",
        python_unicode_literal(&exe.to_string_lossy())
    );
    Ok(template.replacen(EXE_MARKER_LINE, &baked, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal() {
        assert_eq!(
            python_unicode_literal(r#"C:\a "b"\ü"#),
            r#"u"C:\\a \"b\"\\\u00fc""#
        );
    }

    #[test]
    fn bake() {
        let s = bake_open_script(Path::new(r"C:\Program Files\VisuSYS\visusys.exe")).unwrap();
        assert!(s.contains(r#"VISUSYS_EXE = u"C:\\Program Files\\VisuSYS\\visusys.exe""#));
        assert!(!s.contains(EXE_MARKER_LINE));
        assert_eq!(s.lines().count(), OPEN_SCRIPT_TEMPLATE.lines().count());
    }

    #[test]
    fn icon_is_an_ico() {
        assert_eq!(&COMMAND_ICON[..4], &[0, 0, 1, 0]);
    }
}
