//! `%LOCALAPPDATA%\CODESYS\Script Commands\config.json`.
//!
//! A JSON array of `{Desc, Icon, Name, Path}` objects; entry *n* becomes the
//! IDE command `ExecuteScript1n` with the fixed GUID
//! [`super::COMMAND_GUIDS`]`[n]`, which toolbar items reference. Hence:
//! never reorder, never remove a non-last entry (that would re-target other
//! tools' buttons), at most 16 entries.
//!
//! Entries of other tools are kept **byte-for-byte** (they are carried as raw
//! JSON text); only our own entries are (re)serialised, in the 4-space,
//! alphabetical-key style the existing files on disk use.

use serde_json::Value;
use serde_json::value::RawValue;

use super::MAX_SCRIPT_COMMANDS;

/// One Script Command entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCommandEntry {
    pub name: String,
    pub desc: String,
    /// Relative to the `Script Commands` folder, backslash-separated.
    pub icon: String,
    /// Relative to the `Script Commands` folder, backslash-separated.
    pub path: String,
}

impl ScriptCommandEntry {
    /// The entry as pretty JSON indented for position inside the array.
    fn to_raw(&self) -> String {
        let s = |v: &str| Value::from(v).to_string();
        format!(
            "{{\n        \"Desc\": {},\n        \"Icon\": {},\n        \"Name\": {},\n        \"Path\": {}\n    }}",
            s(&self.desc),
            s(&self.icon),
            s(&self.name),
            s(&self.path)
        )
    }
}

#[derive(Debug, Clone)]
struct RawEntry {
    raw: String,
    path: Option<String>,
}

impl RawEntry {
    fn from_raw(raw: String) -> Self {
        let path = serde_json::from_str::<Value>(&raw)
            .ok()
            .and_then(|v| v.get("Path").and_then(Value::as_str).map(str::to_string));
        Self { raw, path }
    }
}

/// Why a `config.json` cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("config.json is not readable JSON ({0}); left as it is")]
    NotJson(String),
    #[error("config.json is not a JSON array; left as it is")]
    NotArray,
    #[error(
        "config.json already has {MAX_SCRIPT_COMMANDS} entries (the CODESYS maximum); no free slot"
    )]
    Full,
}

/// How [`CommandsConfig::upsert`] placed an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Unchanged,
    Updated,
    ReusedPlaceholder,
    Appended,
}

/// Parsed `config.json` that preserves foreign entries verbatim.
#[derive(Debug, Clone)]
pub struct CommandsConfig {
    entries: Vec<RawEntry>,
    bom: bool,
}

/// Case-insensitive, separator-insensitive path comparison.
pub fn same_rel_path(a: &str, b: &str) -> bool {
    let n = |s: &str| s.replace('/', "\\").to_lowercase();
    n(a) == n(b)
}

impl CommandsConfig {
    pub fn empty() -> Self {
        Self {
            entries: Vec::new(),
            bom: false,
        }
    }

    /// Parses file bytes; an empty / whitespace-only file is an empty array.
    pub fn parse(bytes: &[u8]) -> Result<Self, ConfigError> {
        let (bom, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let text = std::str::from_utf8(body).map_err(|e| ConfigError::NotJson(e.to_string()))?;
        if text.trim().is_empty() {
            return Ok(Self {
                entries: Vec::new(),
                bom,
            });
        }
        let value: Value =
            serde_json::from_str(text).map_err(|e| ConfigError::NotJson(e.to_string()))?;
        if !value.is_array() {
            return Err(ConfigError::NotArray);
        }
        let raws: Vec<Box<RawValue>> =
            serde_json::from_str(text).map_err(|e| ConfigError::NotJson(e.to_string()))?;
        Ok(Self {
            entries: raws
                .into_iter()
                .map(|r| RawEntry::from_raw(r.get().to_string()))
                .collect(),
            bom,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `Path` of entry `i`, when it has one.
    pub fn path_at(&self, i: usize) -> Option<&str> {
        self.entries.get(i).and_then(|e| e.path.as_deref())
    }

    /// Index of the first entry whose `Path` equals `path`.
    pub fn find_by_path(&self, path: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.path.as_deref().is_some_and(|p| same_rel_path(p, path)))
    }

    /// Indices of all entries whose `Path` equals `path`.
    pub fn find_all_by_path(&self, path: &str) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&i| self.path_at(i).is_some_and(|p| same_rel_path(p, path)))
            .collect()
    }

    /// Puts `entry` into the file: in place when an entry with its `Path`
    /// exists, else into the first entry whose path is `placeholder_path`,
    /// else appended (refused at 16 entries).
    pub fn upsert(
        &mut self,
        entry: &ScriptCommandEntry,
        placeholder_path: &str,
    ) -> Result<(usize, Placement), ConfigError> {
        let raw = entry.to_raw();
        if let Some(i) = self.find_by_path(&entry.path) {
            if self.entries[i].raw == raw {
                return Ok((i, Placement::Unchanged));
            }
            self.entries[i] = RawEntry::from_raw(raw);
            return Ok((i, Placement::Updated));
        }
        if let Some(i) = self.find_by_path(placeholder_path) {
            self.entries[i] = RawEntry::from_raw(raw);
            return Ok((i, Placement::ReusedPlaceholder));
        }
        if self.entries.len() >= MAX_SCRIPT_COMMANDS {
            return Err(ConfigError::Full);
        }
        self.entries.push(RawEntry::from_raw(raw));
        Ok((self.entries.len() - 1, Placement::Appended))
    }

    /// Overwrites entry `i` with `entry` (used to leave a placeholder).
    pub fn replace(&mut self, i: usize, entry: &ScriptCommandEntry) {
        if let Some(slot) = self.entries.get_mut(i) {
            *slot = RawEntry::from_raw(entry.to_raw());
        }
    }

    /// Removes entries at the end of the array whose `Path` is
    /// `placeholder_path`; returns how many were removed.
    pub fn trim_trailing(&mut self, placeholder_path: &str) -> usize {
        let mut n = 0;
        while self
            .entries
            .last()
            .and_then(|e| e.path.as_deref())
            .is_some_and(|p| same_rel_path(p, placeholder_path))
        {
            self.entries.pop();
            n += 1;
        }
        n
    }

    /// File bytes: `[`, entries (4-space indent, `,` separated), `]`, `\n`.
    /// A UTF-8 BOM present on input is kept.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::new();
        if self.entries.is_empty() {
            s.push_str("[]\n");
        } else {
            s.push_str("[\n");
            for (i, e) in self.entries.iter().enumerate() {
                s.push_str("    ");
                s.push_str(&e.raw);
                s.push_str(if i + 1 < self.entries.len() {
                    ",\n"
                } else {
                    "\n"
                });
            }
            s.push_str("]\n");
        }
        let mut out = Vec::with_capacity(s.len() + 3);
        if self.bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(s.as_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ours() -> ScriptCommandEntry {
        ScriptCommandEntry {
            name: "VisuSYS".into(),
            desc: "Open".into(),
            icon: "VisuSYS\\visusys.ico".into(),
            path: "VisuSYS\\visusys_open.py".into(),
        }
    }

    #[test]
    fn roundtrip_pretty_is_identity() {
        let text = "[\n    {\n        \"Desc\": \"Other tool\",\n        \"Icon\": \"other\\\\o.ico\",\n        \"Name\": \"other\",\n        \"Path\": \"other\\\\o.py\"\n    }\n]\n";
        let c = CommandsConfig::parse(text.as_bytes()).unwrap();
        assert_eq!(c.to_bytes(), text.as_bytes());
    }

    #[test]
    fn upsert_and_placeholder() {
        let mut c = CommandsConfig::parse(b"[{\"Path\":\"a.py\"}]").unwrap();
        assert_eq!(
            c.upsert(&ours(), "P\\p.py").unwrap(),
            (1, Placement::Appended)
        );
        assert_eq!(
            c.upsert(&ours(), "P\\p.py").unwrap(),
            (1, Placement::Unchanged)
        );
        let mut changed = ours();
        changed.desc = "new".into();
        assert_eq!(
            c.upsert(&changed, "P\\p.py").unwrap(),
            (1, Placement::Updated)
        );
        // foreign entry untouched (minified as it was)
        assert!(
            String::from_utf8(c.to_bytes())
                .unwrap()
                .contains("{\"Path\":\"a.py\"}")
        );
    }

    #[test]
    fn errors() {
        assert_eq!(
            CommandsConfig::parse(b"{}").unwrap_err(),
            ConfigError::NotArray
        );
        assert!(matches!(
            CommandsConfig::parse(b"[").unwrap_err(),
            ConfigError::NotJson(_)
        ));
        assert!(CommandsConfig::parse(b"  ").unwrap().is_empty());
        let full = format!(
            "[{}]",
            (0..16)
                .map(|i| format!("{{\"Path\":\"t{i}.py\"}}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut c = CommandsConfig::parse(full.as_bytes()).unwrap();
        assert_eq!(c.upsert(&ours(), "P\\p.py").unwrap_err(), ConfigError::Full);
    }

    #[test]
    fn bom_is_kept() {
        let c = CommandsConfig::parse(b"\xEF\xBB\xBF[]").unwrap();
        assert!(c.to_bytes().starts_with(&[0xEF, 0xBB, 0xBF]));
    }
}
