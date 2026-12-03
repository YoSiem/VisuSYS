//! Discovery of installed CODESYS IDEs and of per-profile toolbar files.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Plug-in GUID of the CODESYS ScriptEngine.
pub const SCRIPT_ENGINE_PLUGIN: &str = "dc937c18-e9f0-434d-85b7-1b8f499e378a";

/// A four-part CODESYS version (`3.5.22.30` = V3.5 SP22 Patch 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct IdeVersion(pub [u32; 4]);

impl IdeVersion {
    /// Oldest version VisuSYS supports.
    pub const MIN_SUPPORTED: IdeVersion = IdeVersion([3, 5, 22, 30]);

    /// Parses `a.b.c.d` (missing trailing parts are 0).
    pub fn parse(s: &str) -> Option<Self> {
        let mut v = [0u32; 4];
        let mut n = 0;
        for (i, part) in s.trim().split('.').enumerate() {
            if i >= 4 {
                return None;
            }
            v[i] = part.parse().ok()?;
            n += 1;
        }
        (n >= 2).then_some(Self(v))
    }

    pub fn is_supported(&self) -> bool {
        *self >= Self::MIN_SUPPORTED
    }

    /// Version of a standard CODESYS profile name, the inverse of
    /// [`profile_style`](Self::profile_style): `CODESYS V3.5 SP22 Patch 3` →
    /// `3.5.22.30`, `CODESYS V3.5 SP23` → `3.5.23.0`. Anything else (vendor
    /// forks, extra words) is `None`: the profile cannot be attributed.
    pub fn from_profile_name(name: &str) -> Option<Self> {
        let rest = name.strip_prefix("CODESYS V")?;
        let (ab, rest) = rest.split_once(" SP")?;
        let (a, b) = ab.split_once('.')?;
        let (sp, patch) = match rest.split_once(" Patch ") {
            Some((sp, p)) => (sp, Some(p)),
            None => (rest, None),
        };
        let num = |s: &str| -> Option<u32> {
            if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            s.parse().ok()
        };
        let patch = match patch {
            Some(p) => num(p)?.checked_mul(10)?,
            None => 0,
        };
        Some(Self([num(a)?, num(b)?, num(sp)?, patch]))
    }

    /// Profile-style name, e.g. `CODESYS V3.5 SP22 Patch 3`.
    pub fn profile_style(&self) -> String {
        let [a, b, sp, p] = self.0;
        let patch = p / 10;
        if patch == 0 {
            format!("CODESYS V{a}.{b} SP{sp}")
        } else {
            format!("CODESYS V{a}.{b} SP{sp} Patch {patch}")
        }
    }
}

impl fmt::Display for IdeVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

/// One installed CODESYS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IdeInstallation {
    /// e.g. `C:\Program Files\CODESYS 3.5.22.30`
    pub install_dir: PathBuf,
    /// `…\CODESYS\Common\CODESYS.exe`
    pub exe: PathBuf,
    pub exe_exists: bool,
    /// From the folder name `CODESYS <version>`.
    pub version: Option<IdeVersion>,
    /// Profile names (`…\CODESYS\Profiles\<name>.profile.xml`).
    pub profiles: Vec<String>,
    /// ScriptEngine plug-in versions (`…\PlugIns\dc937c18-…\<ver>`).
    pub script_engine_versions: Vec<String>,
    /// `version >= 3.5.22.30` and the executable exists.
    pub supported: bool,
}

/// `%ProgramW6432%`, `%ProgramFiles%`, `%ProgramFiles(x86)%` (deduplicated).
pub fn default_program_files_roots() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(v) = std::env::var_os(var) {
            let p = PathBuf::from(v);
            if !out.iter().any(|o| eq_path(o, &p)) {
                out.push(p);
            }
        }
    }
    out
}

fn eq_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn sorted_dir(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Every `<root>\CODESYS <version>` with a `CODESYS\Common` folder, sorted by
/// version.
pub fn discover_installations(roots: &[PathBuf]) -> Vec<IdeInstallation> {
    let mut out = Vec::new();
    for root in roots {
        for dir in sorted_dir(root) {
            let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(rest) = name.strip_prefix("CODESYS ") else {
                continue;
            };
            let codesys = dir.join("CODESYS");
            if !codesys.join("Common").is_dir() {
                continue;
            }
            let exe = codesys.join("Common").join("CODESYS.exe");
            let exe_exists = exe.is_file();
            let version = IdeVersion::parse(rest);
            let profiles = sorted_dir(&codesys.join("Profiles"))
                .into_iter()
                .filter_map(|p| {
                    p.file_name()?
                        .to_str()?
                        .strip_suffix(".profile.xml")
                        .map(str::to_string)
                })
                .collect();
            let script_engine_versions =
                sorted_dir(&codesys.join("PlugIns").join(SCRIPT_ENGINE_PLUGIN))
                    .into_iter()
                    .filter(|p| p.is_dir())
                    .filter_map(|p| p.file_name()?.to_str().map(str::to_string))
                    .collect();
            out.push(IdeInstallation {
                supported: exe_exists && version.is_some_and(|v| v.is_supported()),
                install_dir: dir,
                exe,
                exe_exists,
                version,
                profiles,
                script_engine_versions,
            });
        }
    }
    out.sort_by_key(|a| a.version);
    out
}

/// A profile's toolbar file.
///
/// Mapping rule: a `UserOptions-<hash>` folder holds the option files of a
/// CODESYS *profile*. The hash cannot be derived, but every file in the
/// folder is named `CODESYS (<profile name>).opt.*`, and the profile name is
/// the stem of `<install>\CODESYS\Profiles\<profile name>.profile.xml` of one
/// installation. Standard profile names encode the version
/// ([`IdeVersion::from_profile_name`]), so each toolbar file is attributed to
/// a version by its own file name. Files that cannot be attributed are never
/// modified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileToolbar {
    pub file: PathBuf,
    /// Profile name from `CODESYS (<profile>).opt.tbar`, when it matches.
    pub profile: Option<String>,
    /// Version the profile belongs to, when the name can be attributed.
    pub version: Option<IdeVersion>,
}

impl ProfileToolbar {
    /// Attributed to a supported version (>= 3.5.22.30).
    pub fn supported(&self) -> bool {
        self.version.is_some_and(|v| v.is_supported())
    }

    /// Why VisuSYS must not modify this file, or `None` when it may.
    pub fn unsupported_reason(&self) -> Option<String> {
        match (&self.profile, self.version) {
            (_, Some(v)) if v.is_supported() => None,
            (Some(p), Some(v)) => Some(format!(
                "unsupported version: profile \"{p}\" is CODESYS {v}; VisuSYS needs {} or newer",
                IdeVersion::MIN_SUPPORTED
            )),
            (Some(p), None) => Some(format!(
                "cannot attribute profile \"{p}\" to a CODESYS version"
            )),
            (None, _) => Some("cannot attribute this file to a CODESYS profile".into()),
        }
    }
}

/// The toolbar file `path`, attributed by its file name.
pub fn profile_toolbar(path: &Path) -> ProfileToolbar {
    let profile = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".opt.tbar"))
        .and_then(|s| s.strip_prefix("CODESYS ("))
        .and_then(|s| s.strip_suffix(')'))
        .map(str::to_string);
    let version = profile.as_deref().and_then(IdeVersion::from_profile_name);
    ProfileToolbar {
        file: path.to_path_buf(),
        profile,
        version,
    }
}

/// Every `<codesys_roaming>\UserOptions-*\*.opt.tbar`, sorted, of every
/// version (filter with [`ProfileToolbar::supported`]).
pub fn toolbar_files(codesys_roaming: &Path) -> Vec<ProfileToolbar> {
    let mut out = Vec::new();
    for dir in sorted_dir(codesys_roaming) {
        let is_opts = dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("UserOptions-"));
        if !is_opts || !dir.is_dir() {
            continue;
        }
        for f in sorted_dir(&dir) {
            let Some(name) = f.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".opt.tbar") else {
                continue;
            };
            if stem.is_empty() || !f.is_file() {
                continue;
            }
            out.push(profile_toolbar(&f));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let v = IdeVersion::parse("3.5.22.30").unwrap();
        assert!(v.is_supported());
        assert_eq!(v.profile_style(), "CODESYS V3.5 SP22 Patch 3");
        assert!(!IdeVersion::parse("3.5.22.10").unwrap().is_supported());
        assert!(IdeVersion::parse("3.5.23.0").unwrap().is_supported());
        assert_eq!(
            IdeVersion::parse("3.5.19.0").unwrap().profile_style(),
            "CODESYS V3.5 SP19"
        );
        assert!(IdeVersion::parse("x").is_none());
        assert!(IdeVersion::parse("1.2.3.4.5").is_none());
    }

    #[test]
    fn fake_install_tree() {
        let t = tempfile::tempdir().unwrap();
        let mk = |v: &str, exe: bool| {
            let c = t.path().join(format!("CODESYS {v}")).join("CODESYS");
            std::fs::create_dir_all(c.join("Common")).unwrap();
            std::fs::create_dir_all(c.join("Profiles")).unwrap();
            std::fs::create_dir_all(c.join("PlugIns").join(SCRIPT_ENGINE_PLUGIN).join("4.2.0.0"))
                .unwrap();
            std::fs::write(
                c.join("Profiles").join(format!(
                    "{}.profile.xml",
                    IdeVersion::parse(v).unwrap().profile_style()
                )),
                "",
            )
            .unwrap();
            if exe {
                std::fs::write(c.join("Common").join("CODESYS.exe"), "").unwrap();
            }
        };
        mk("3.5.22.30", true);
        mk("3.5.19.70", true);
        mk("3.5.23.10", false);
        std::fs::create_dir_all(t.path().join("Unrelated")).unwrap();
        let found = discover_installations(&[t.path().to_path_buf()]);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].version, IdeVersion::parse("3.5.19.70"));
        assert!(!found[0].supported);
        assert!(found[1].supported);
        assert_eq!(found[1].profiles, vec!["CODESYS V3.5 SP22 Patch 3"]);
        assert_eq!(found[1].script_engine_versions, vec!["4.2.0.0"]);
        assert!(!found[2].supported, "no exe");
    }

    #[test]
    fn toolbar_enumeration() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("UserOptions-ABC");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("CODESYS (CODESYS V3.5 SP22 Patch 3).opt.tbar"), "").unwrap();
        std::fs::write(
            d.join("CODESYS (CODESYS V3.5 SP22 Patch 3).opt.tbar.cts-backup"),
            "",
        )
        .unwrap();
        std::fs::write(d.join("CODESYS (CODESYS V3.5 SP22 Patch 3).opt.menu"), "").unwrap();
        std::fs::create_dir_all(t.path().join("Simulation")).unwrap();
        let f = toolbar_files(t.path());
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].profile.as_deref(), Some("CODESYS V3.5 SP22 Patch 3"));
        assert_eq!(f[0].version, IdeVersion::parse("3.5.22.30"));
        assert!(f[0].supported());
    }

    #[test]
    fn profile_names() {
        let p = IdeVersion::from_profile_name;
        assert_eq!(
            p("CODESYS V3.5 SP22 Patch 3"),
            IdeVersion::parse("3.5.22.30")
        );
        assert_eq!(
            p("CODESYS V3.5 SP19 Patch 7"),
            IdeVersion::parse("3.5.19.70")
        );
        assert_eq!(p("CODESYS V3.5 SP23"), IdeVersion::parse("3.5.23.0"));
        for bad in [
            "Vendor IDE 1.0",
            "CODESYS V3.5 SP22 Patch 3 Hotfix",
            "CODESYS V3.5 SPx",
            "",
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
        for v in ["3.5.22.30", "3.5.19.70", "3.5.23.0"] {
            let v = IdeVersion::parse(v).unwrap();
            assert_eq!(p(&v.profile_style()), Some(v));
        }
        let t = profile_toolbar(Path::new("X/CODESYS (CODESYS V3.5 SP22 Patch 1).opt.tbar"));
        assert!(!t.supported());
        assert!(t.unsupported_reason().unwrap().contains("3.5.22.10"));
        let t = profile_toolbar(Path::new("X/CODESYS (Vendor IDE).opt.tbar"));
        assert!(t.unsupported_reason().unwrap().contains("cannot attribute"));
    }
}
