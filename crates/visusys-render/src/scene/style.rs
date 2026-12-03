//! The active visualization style as seen by the scene builder.

use std::path::{Path, PathBuf};

use visusys_schema::styles::{StyleCatalog, StyleRef};
use visusys_schema::{ResolvedStyle, Schema};

use crate::geom::Argb;

/// Colours, fonts, values and image files of the active style.
#[derive(Clone, Debug, Default)]
pub struct StyleContext {
    /// The resolved style (`None` = no style: literal values only).
    pub style: Option<ResolvedStyle>,
    /// Directories of the style chain (the style itself first), used to
    /// resolve image file names.
    pub dirs: Vec<PathBuf>,
}

impl StyleContext {
    /// No style at all (cached colours stored in the elements are used).
    pub fn none() -> Self {
        StyleContext::default()
    }

    /// Wraps a resolved style without image directories.
    pub fn from_resolved(style: ResolvedStyle) -> Self {
        StyleContext {
            style: Some(style),
            dirs: Vec::new(),
        }
    }

    /// Resolves `r` from a catalog, with image directories.
    pub fn from_catalog(cat: &StyleCatalog, r: &StyleRef) -> Option<Self> {
        let style = cat.resolve(r).ok()?;
        let dirs = style
            .chain
            .iter()
            .filter_map(|id| cat.get(id))
            .filter_map(|d| d.path.parent().map(Path::to_path_buf))
            .collect();
        Some(StyleContext {
            style: Some(style),
            dirs,
        })
    }

    /// The installed style named `name_or_ref` (`Flat style` or
    /// `Flat style, 4.10.0.0 (CODESYS)`), else the builtin table of the
    /// schema, else none.
    pub fn named(schema: &Schema, name_or_ref: &str) -> Self {
        Self::lookup(schema.styles.as_ref(), &schema.builtin_styles, name_or_ref)
    }

    fn lookup(cat: Option<&StyleCatalog>, builtin: &[ResolvedStyle], name_or_ref: &str) -> Self {
        let r = StyleRef::parse(name_or_ref);
        if let Some(cat) = cat {
            let def = match &r {
                Some(r) => cat.get(r),
                None => cat.find(name_or_ref),
            };
            if let Some(d) = def
                && let Some(ctx) = Self::from_catalog(cat, &d.id.clone())
            {
                return ctx;
            }
        }
        builtin
            .iter()
            .find(|s| match &r {
                Some(r) => s.id.name.eq_ignore_ascii_case(&r.name) && s.id.version == r.version,
                None => s.id.name.eq_ignore_ascii_case(name_or_ref),
            })
            .cloned()
            .map(Self::from_resolved)
            .unwrap_or_default()
    }

    /// The CODESYS default project style, *Flat style 4.10.0.0*, from the
    /// installed styles if present, else from the builtin table.
    pub fn flat_default() -> Self {
        let cat = StyleCatalog::installed().ok();
        let builtin = visusys_schema::snapshot::builtin_styles()
            .map(|s| s.styles)
            .unwrap_or_default();
        Self::lookup(cat.as_ref(), &builtin, "Flat style, 4.10.0.0 (CODESYS)")
    }

    /// Colour by canonical name.
    pub fn color(&self, name: &str) -> Option<Argb> {
        self.style.as_ref()?.color(name).map(Argb)
    }

    /// Font by canonical name: `(family, size, style bits)`.
    pub fn font(&self, name: &str) -> Option<(String, f64, u32)> {
        let f = self.style.as_ref()?.font(name)?;
        Some((f.family.clone(), f64::from(f.size), f.style.0))
    }

    /// Additional style value (`STYLE9_FLAT`, …).
    pub fn value(&self, name: &str) -> Option<&str> {
        self.style.as_ref()?.value(name).map(|v| v.value.trim())
    }

    /// File of a style image, if the style declares it and the file exists.
    pub fn image_path(&self, name: &str) -> Option<PathBuf> {
        let file = self.style.as_ref()?.image(name)?;
        self.dirs.iter().map(|d| d.join(file)).find(|p| p.is_file())
    }

    /// `true` if the style declares an image of this name.
    pub fn has_image(&self, name: &str) -> bool {
        self.style.as_ref().is_some_and(|s| s.image(name).is_some())
    }
}
