//! Visualization styles (`styledef.xml`).
//!
//! Installed styles live in
//! `%ProgramData%\CODESYS\Visualization Styles\<Company>\<Style>\<Version>\styledef.xml`.
//! A style names its base style (`baseStyle="FlatCommon, 4.10.0.0 (CODESYS)"`)
//! and only lists what it changes; resolving walks the chain and lets the
//! derived style win. Partial styles (`partialOnly="true"`) only serve as
//! bases.
//!
//! Elements reference style entries by *canonical name*
//! (`NamedStyleColor.CanonicalName`, `NamedStyleFont.CanonicalName`, image
//! names such as `Element-Switch-PowerSwitch-Green`).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use visusys_archive::xml::XmlDocument;
use visusys_archive::{Element, Node};

use crate::SchemaError;
use crate::repository::Version;

/// Identity of a style: `Name, Version (Company)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StyleRef {
    /// Style name (`Flat style`).
    pub name: String,
    /// Version text (`4.10.0.0`).
    pub version: String,
    /// Company (`CODESYS`).
    pub company: String,
}

impl StyleRef {
    /// Creates a reference.
    pub fn new(name: &str, version: &str, company: &str) -> Self {
        StyleRef {
            name: name.into(),
            version: version.into(),
            company: company.into(),
        }
    }

    /// Parses `Name, Version (Company)` (the form used by `baseStyle` and the
    /// visualization manager's `VisuStyle` setting).
    pub fn parse(s: &str) -> Option<StyleRef> {
        let s = s.trim();
        let open = s.rfind('(')?;
        let company = s[open + 1..].strip_suffix(')')?.trim();
        let head = s[..open].trim();
        let comma = head.rfind(',')?;
        Some(StyleRef::new(
            head[..comma].trim(),
            head[comma + 1..].trim(),
            company,
        ))
    }

    fn matches(&self, other: &StyleRef) -> bool {
        self.name.eq_ignore_ascii_case(&other.name)
            && self.company.eq_ignore_ascii_case(&other.company)
            && Version::parse(&self.version) == Version::parse(&other.version)
    }
}

impl fmt::Display for StyleRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {} ({})", self.name, self.version, self.company)
    }
}

/// `System.Drawing.FontStyle` flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FontStyleFlags(pub u32);

impl FontStyleFlags {
    /// Bold.
    pub const BOLD: u32 = 1;
    /// Italic.
    pub const ITALIC: u32 = 2;
    /// Underline.
    pub const UNDERLINE: u32 = 4;
    /// Strikeout.
    pub const STRIKEOUT: u32 = 8;

    /// Parses `Bold`, `Bold, Italic`, `Regular` or a number.
    pub fn parse(s: &str) -> FontStyleFlags {
        if let Ok(n) = s.trim().parse() {
            return FontStyleFlags(n);
        }
        let mut v = 0;
        for p in s
            .split([',', '|', ' '])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            v |= match p.to_ascii_lowercase().as_str() {
                "bold" => Self::BOLD,
                "italic" => Self::ITALIC,
                "underline" => Self::UNDERLINE,
                "strikeout" => Self::STRIKEOUT,
                _ => 0,
            };
        }
        FontStyleFlags(v)
    }

    /// Bold flag.
    pub fn bold(self) -> bool {
        self.0 & Self::BOLD != 0
    }
    /// Italic flag.
    pub fn italic(self) -> bool {
        self.0 & Self::ITALIC != 0
    }
    /// Underline flag.
    pub fn underline(self) -> bool {
        self.0 & Self::UNDERLINE != 0
    }
    /// Strikeout flag.
    pub fn strikeout(self) -> bool {
        self.0 & Self::STRIKEOUT != 0
    }
}

/// A named style font.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleFont {
    /// Font family (`Segoe UI`).
    pub family: String,
    /// Size in points.
    pub size: f32,
    /// Style flags.
    pub style: FontStyleFlags,
}

/// An additional style value (`<Value name type>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleValue {
    /// Declared type (`string`, `dint`, `udint`).
    pub ty: String,
    /// Raw text.
    pub value: String,
}

/// One `styledef.xml`, unresolved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleDef {
    /// Identity.
    pub id: StyleRef,
    /// Base style.
    pub base: Option<StyleRef>,
    /// Only usable as a base.
    pub partial: bool,
    /// File.
    pub path: PathBuf,
    /// Colors (ARGB).
    pub colors: BTreeMap<String, u32>,
    /// Fonts.
    pub fonts: BTreeMap<String, StyleFont>,
    /// Images (file names relative to the style directory).
    pub images: BTreeMap<String, String>,
    /// Additional values.
    pub values: BTreeMap<String, StyleValue>,
    /// Display strings: language → identifier → text.
    pub strings: BTreeMap<String, BTreeMap<String, String>>,
}

/// Parses `0xAARRGGBB` (6-digit hex gets opaque alpha) or a decimal number.
pub fn parse_color(s: &str) -> Option<u32> {
    let t = s.trim();
    if let Some(h) = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .or_else(|| t.strip_prefix("16#"))
    {
        let v = u32::from_str_radix(h, 16).ok()?;
        return Some(if h.len() <= 6 { v | 0xFF00_0000 } else { v });
    }
    t.parse::<i64>().ok().map(|v| v as u32)
}

fn child_text(e: &Element, tag: &str) -> Option<String> {
    e.child(tag).map(|c| c.text.trim().to_string())
}

fn decode_text_file(bytes: &[u8]) -> Vec<u8> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units).into_bytes()
    } else {
        bytes.to_vec()
    }
}

impl StyleDef {
    /// Reads a `styledef.xml` (or `*.visustyle.xml`) file.
    pub fn load(path: &Path) -> Result<StyleDef, SchemaError> {
        let bytes = std::fs::read(path).map_err(|e| SchemaError::io(path, e))?;
        let mut def = Self::parse(&decode_text_file(&bytes)).map_err(|e| match e {
            SchemaError::Xml { source, .. } => SchemaError::Xml {
                path: path.to_path_buf(),
                source,
            },
            other => other,
        })?;
        def.path = path.to_path_buf();
        Ok(def)
    }

    /// Parses style XML.
    pub fn parse(bytes: &[u8]) -> Result<StyleDef, SchemaError> {
        let doc = XmlDocument::parse(bytes).map_err(|source| SchemaError::Xml {
            path: PathBuf::new(),
            source,
        })?;
        let Node::Element(root) = &doc.root else {
            return Err(SchemaError::Missing("<VisualizationStyle> root".into()));
        };
        let general = root.child("General");
        let info = general.and_then(|g| g.child("StyleInfo"));
        let id = StyleRef::new(
            &info.and_then(|i| child_text(i, "Name")).unwrap_or_default(),
            &info
                .and_then(|i| child_text(i, "Version"))
                .unwrap_or_default(),
            &info
                .and_then(|i| child_text(i, "Company"))
                .unwrap_or_default(),
        );
        let mut def = StyleDef {
            id,
            base: general
                .and_then(|g| g.attr("baseStyle"))
                .and_then(StyleRef::parse),
            partial: general
                .and_then(|g| g.attr("partialOnly"))
                .is_some_and(|v| v.eq_ignore_ascii_case("true")),
            path: PathBuf::new(),
            colors: BTreeMap::new(),
            fonts: BTreeMap::new(),
            images: BTreeMap::new(),
            values: BTreeMap::new(),
            strings: BTreeMap::new(),
        };
        if let Some(strings) = general.and_then(|g| g.child("Strings")) {
            for lang in strings.child_elements().filter(|e| e.tag == "Language") {
                let l = def
                    .strings
                    .entry(lang.attr("lang").unwrap_or("").to_string())
                    .or_default();
                for s in lang.child_elements() {
                    if let Some(id) = s.attr("identifier") {
                        l.insert(id.to_string(), s.text.clone());
                    }
                }
            }
        }
        let Some(sd) = root.child("StyleDefinition") else {
            return Ok(def);
        };
        for f in sd
            .child("Fonts")
            .into_iter()
            .flat_map(Element::child_elements)
        {
            if let Some(name) = f.attr("name") {
                def.fonts.insert(
                    name.to_string(),
                    StyleFont {
                        family: child_text(f, "FontName").unwrap_or_default(),
                        size: child_text(f, "FontSize")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0.0),
                        style: child_text(f, "FontStyle")
                            .map(|s| FontStyleFlags::parse(&s))
                            .unwrap_or_default(),
                    },
                );
            }
        }
        for c in sd
            .child("Colors")
            .into_iter()
            .flat_map(Element::child_elements)
        {
            if let (Some(name), Some(v)) = (c.attr("name"), parse_color(&c.text)) {
                def.colors.insert(name.to_string(), v);
            }
        }
        for i in sd
            .child("Images")
            .into_iter()
            .flat_map(Element::child_elements)
        {
            if let Some(name) = i.attr("name") {
                def.images
                    .insert(name.to_string(), i.text.trim().to_string());
            }
        }
        for v in sd
            .child("AdditionalStyles")
            .into_iter()
            .flat_map(Element::child_elements)
        {
            if let Some(name) = v.attr("name") {
                def.values.insert(
                    name.to_string(),
                    StyleValue {
                        ty: v.attr("type").unwrap_or("").to_string(),
                        value: v.text.clone(),
                    },
                );
            }
        }
        Ok(def)
    }
}

/// A style with its base chain merged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStyle {
    /// The style.
    pub id: StyleRef,
    /// The chain, the style itself first.
    pub chain: Vec<StyleRef>,
    /// Bases named in the chain that are not installed.
    pub missing: Vec<StyleRef>,
    /// Colors (ARGB).
    pub colors: BTreeMap<String, u32>,
    /// Fonts.
    pub fonts: BTreeMap<String, StyleFont>,
    /// Images.
    pub images: BTreeMap<String, String>,
    /// Additional values.
    pub values: BTreeMap<String, StyleValue>,
    /// Display strings: language → identifier → text.
    pub strings: BTreeMap<String, BTreeMap<String, String>>,
}

fn get_ci<'a, T>(m: &'a BTreeMap<String, T>, name: &str) -> Option<&'a T> {
    m.get(name).or_else(|| {
        m.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    })
}

impl ResolvedStyle {
    /// Color by canonical name (exact, then case-insensitive), ARGB.
    pub fn color(&self, name: &str) -> Option<u32> {
        get_ci(&self.colors, name).copied()
    }
    /// Font by canonical name.
    pub fn font(&self, name: &str) -> Option<&StyleFont> {
        get_ci(&self.fonts, name)
    }
    /// Image file by name.
    pub fn image(&self, name: &str) -> Option<&str> {
        get_ci(&self.images, name).map(String::as_str)
    }
    /// Additional value by name.
    pub fn value(&self, name: &str) -> Option<&StyleValue> {
        get_ci(&self.values, name)
    }
    /// Display name of an entry in `lang` (falls back to `en`).
    pub fn display_name(&self, name: &str, lang: &str) -> Option<&str> {
        self.strings
            .get(lang)
            .and_then(|m| m.get(name))
            .or_else(|| self.strings.get("en").and_then(|m| m.get(name)))
            .map(String::as_str)
    }
}

/// All style definitions found below a root directory.
#[derive(Clone, Debug, Default)]
pub struct StyleCatalog {
    defs: Vec<StyleDef>,
}

/// The default style root: `%ProgramData%\CODESYS\Visualization Styles`.
pub fn default_styles_root() -> Option<PathBuf> {
    let pd = std::env::var_os("ProgramData")?;
    Some(Path::new(&pd).join("CODESYS").join("Visualization Styles"))
}

impl StyleCatalog {
    /// Scans `root` recursively for `styledef.xml` and `*.visustyle.xml`.
    /// Files that fail to parse are skipped and returned as errors.
    pub fn discover(root: &Path) -> Result<(StyleCatalog, Vec<SchemaError>), SchemaError> {
        if !root.is_dir() {
            return Err(SchemaError::Missing(format!(
                "style directory {}",
                root.display()
            )));
        }
        let mut files = Vec::new();
        walk(root, &mut files);
        files.sort();
        let mut cat = StyleCatalog::default();
        let mut errors = Vec::new();
        for f in files {
            match StyleDef::load(&f) {
                Ok(d) => cat.defs.push(d),
                Err(e) => errors.push(e),
            }
        }
        Ok((cat, errors))
    }

    /// Scans the default root.
    pub fn installed() -> Result<StyleCatalog, SchemaError> {
        let root = default_styles_root()
            .ok_or_else(|| SchemaError::Missing("%ProgramData% is not set".into()))?;
        Ok(Self::discover(&root)?.0)
    }

    /// Adds a definition (e.g. a project-specific style file).
    pub fn add(&mut self, def: StyleDef) {
        self.defs.push(def);
    }

    /// All definitions, including partial ones.
    pub fn definitions(&self) -> &[StyleDef] {
        &self.defs
    }

    /// Selectable (non-partial) styles, sorted by name and version.
    pub fn list(&self) -> Vec<&StyleRef> {
        let mut v: Vec<&StyleRef> = self
            .defs
            .iter()
            .filter(|d| !d.partial)
            .map(|d| &d.id)
            .collect();
        v.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then(Version::parse(&a.version).cmp(&Version::parse(&b.version)))
        });
        v
    }

    /// Definition by reference.
    pub fn get(&self, r: &StyleRef) -> Option<&StyleDef> {
        self.defs.iter().find(|d| d.id.matches(r))
    }

    /// Newest definition with this name (case-insensitive).
    pub fn find(&self, name: &str) -> Option<&StyleDef> {
        self.defs
            .iter()
            .filter(|d| d.id.name.eq_ignore_ascii_case(name))
            .max_by_key(|d| Version::parse(&d.id.version))
    }

    /// Resolves the base chain of `r`.
    pub fn resolve(&self, r: &StyleRef) -> Result<ResolvedStyle, SchemaError> {
        let first = self
            .get(r)
            .ok_or_else(|| SchemaError::Missing(format!("style {r}")))?;
        let mut chain = vec![first];
        let mut missing = Vec::new();
        let mut cur = first;
        while let Some(b) = &cur.base {
            if chain.len() > 32 || chain.iter().any(|d| d.id.matches(b)) {
                break;
            }
            match self.get(b) {
                Some(d) => {
                    chain.push(d);
                    cur = d;
                }
                None => {
                    missing.push(b.clone());
                    break;
                }
            }
        }
        let mut res = ResolvedStyle {
            id: first.id.clone(),
            chain: chain.iter().map(|d| d.id.clone()).collect(),
            missing,
            colors: BTreeMap::new(),
            fonts: BTreeMap::new(),
            images: BTreeMap::new(),
            values: BTreeMap::new(),
            strings: BTreeMap::new(),
        };
        for d in chain.iter().rev() {
            res.colors
                .extend(d.colors.iter().map(|(k, v)| (k.clone(), *v)));
            res.fonts
                .extend(d.fonts.iter().map(|(k, v)| (k.clone(), v.clone())));
            res.images
                .extend(d.images.iter().map(|(k, v)| (k.clone(), v.clone())));
            res.values
                .extend(d.values.iter().map(|(k, v)| (k.clone(), v.clone())));
            for (lang, m) in &d.strings {
                res.strings
                    .entry(lang.clone())
                    .or_default()
                    .extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
        }
        Ok(res)
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
            let l = n.to_ascii_lowercase();
            if l == "styledef.xml" || l.ends_with(".visustyle.xml") {
                out.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_colors_fonts() {
        let r = StyleRef::parse("FlatCommon, 4.10.0.0 (CODESYS)").unwrap();
        assert_eq!(r, StyleRef::new("FlatCommon", "4.10.0.0", "CODESYS"));
        assert_eq!(r.to_string(), "FlatCommon, 4.10.0.0 (CODESYS)");
        assert_eq!(
            StyleRef::parse("Basic style, 3.5.16.0 (3S-Smart Software Solutions GmbH)")
                .unwrap()
                .company,
            "3S-Smart Software Solutions GmbH"
        );
        assert_eq!(parse_color("0xFF3080C0"), Some(0xFF3080C0));
        assert_eq!(parse_color("0x3080C0"), Some(0xFF3080C0));
        assert_eq!(parse_color("-16777216"), Some(0xFF000000));
        assert!(FontStyleFlags::parse("Bold, Italic").italic());
        assert!(FontStyleFlags::parse("1").bold());
    }

    #[test]
    fn parse_and_resolve() {
        let base = br#"<?xml version="1.0" encoding="utf-8"?>
<VisualizationStyle>
  <General partialOnly="true">
    <StyleInfo><Name>B</Name><Company>C</Company><Version>1.0.0.0</Version></StyleInfo>
  </General>
  <StyleDefinition>
    <Fonts><Font name="Font-Standard"><FontName>Arial</FontName><FontSize>10</FontSize></Font></Fonts>
    <Colors><!-- c --><Color name="A">0xFF000001</Color><Color name="B">0xFF000002</Color></Colors>
  </StyleDefinition>
</VisualizationStyle>"#;
        let derived = br#"<VisualizationStyle>
  <General baseStyle="B, 1.0.0.0 (C)">
    <Strings><Language lang="de"><String identifier="A">Farbe A</String></Language></Strings>
    <StyleInfo><Name>D</Name><Company>C</Company><Version>1.0.0.0</Version></StyleInfo>
  </General>
  <StyleDefinition><Colors><Color name="B">0xFF0000FF</Color></Colors></StyleDefinition>
</VisualizationStyle>"#;
        let mut cat = StyleCatalog::default();
        cat.add(StyleDef::parse(base).unwrap());
        cat.add(StyleDef::parse(derived).unwrap());
        assert_eq!(cat.list().len(), 1);
        let r = cat.resolve(&StyleRef::new("D", "1.0.0.0", "C")).unwrap();
        assert_eq!(r.chain.len(), 2);
        assert_eq!(r.color("A"), Some(0xFF000001));
        assert_eq!(r.color("b"), Some(0xFF0000FF));
        assert_eq!(r.font("Font-Standard").unwrap().family, "Arial");
        assert_eq!(r.display_name("A", "de"), Some("Farbe A"));
    }
}
