//! UI icons (generated enum) and toolbox element icons.

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

/// Origin of an icon's artwork (for attribution and the contact sheets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconSource {
    /// Drawn for VisuSYS (`assets/icons/ui/<name>.svg`, MIT).
    VisuSys,
    /// Taken from the `lucide-static-svg` crate (Lucide, ISC); payload = Lucide name.
    Lucide(&'static str),
}

impl Icon {
    /// Looks an icon up by its kebab-case [`name`](Icon::name).
    pub fn from_name(name: &str) -> Option<Icon> {
        Icon::ALL.iter().copied().find(|i| i.name() == name)
    }
}

/// SVG document of a UI icon (24 x 24 viewBox, strokes/fills in `currentColor`).
pub const fn icon_svg(icon: Icon) -> &'static str {
    icon.svg()
}

/// A toolbox element icon and the CODESYS element it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementIcon {
    /// File stem in `assets/icons/elements/`.
    pub file: &'static str,
    /// CODESYS element function-block type (`VisualElementTypeName`), empty for fallbacks.
    pub type_name: &'static str,
    /// Sub type (`VISU_ST_*`, `VISU_PT_*`) or frame reference; empty = any.
    pub variant: &'static str,
    /// English toolbox label.
    pub label: &'static str,
    /// Toolbox category.
    pub category: &'static str,
    /// SVG document (24 x 24 viewBox, `currentColor`, may use `fill-opacity` as a second tone).
    pub svg: &'static str,
}

impl ElementIcon {
    /// `true` for the generic `unknown` / `html5` fallback icons.
    pub fn is_fallback(&self) -> bool {
        self.type_name.is_empty()
    }
}

/// All element icons in toolbox order (including the `html5` and `unknown` fallbacks).
pub fn element_icons() -> &'static [ElementIcon] {
    ELEMENTS
}

/// `(type_name, icon file, label)` of catalogue types that reuse another element's icon
/// (the hidden "free configurable" variants).
pub fn element_type_aliases() -> &'static [(&'static str, &'static str, &'static str)] {
    ALIASES
}

fn by_file(file: &str) -> &'static ElementIcon {
    ELEMENTS
        .iter()
        .find(|e| e.file == file)
        .unwrap_or_else(|| ELEMENTS.last().expect("element table is never empty"))
}

/// Resolves the icon for a CODESYS element type and optional variant.
///
/// Resolution order: exact `type_name` + `variant` (the variant may be the CODESYS
/// sub type such as `VISU_PT_POLYLINE`, the frame reference such as
/// `VisuElem3DPath.ControlPanel`, or the file suffix such as `polyline`; compared
/// case-insensitively) -> the type's default entry -> catalogue aliases -> `html5`
/// for HTML5 controls (`<Name>_<Library>` type names) -> `unknown`.
pub fn element_icon(type_name: &str, variant: Option<&str>) -> &'static ElementIcon {
    let candidates = || {
        ELEMENTS
            .iter()
            .filter(move |e| !e.type_name.is_empty() && e.type_name == type_name)
    };
    if let Some(v) = variant.filter(|v| !v.is_empty()) {
        let hit = candidates().find(|e| {
            e.variant.eq_ignore_ascii_case(v)
                || e.file
                    .rsplit_once('-')
                    .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(v))
        });
        if let Some(e) = hit {
            return e;
        }
    }
    if let Some(e) = candidates()
        .find(|e| e.variant.is_empty())
        .or_else(|| candidates().next())
    {
        return e;
    }
    if let Some((_, file, _)) = ALIASES.iter().find(|(t, _, _)| *t == type_name) {
        return by_file(file);
    }
    if is_html5_type_name(type_name) {
        return by_file("html5");
    }
    by_file("unknown")
}

/// SVG of [`element_icon`]; never fails (falls back to the `unknown` icon).
pub fn element_icon_svg(type_name: &str, variant: Option<&str>) -> &'static str {
    element_icon(type_name, variant).svg
}

/// CODESYS HTML5 elements are registered as `<ElementName>_<LibraryName>`, while the
/// built-in elements are `VisuFb*` function blocks.
fn is_html5_type_name(type_name: &str) -> bool {
    !type_name.starts_with("VisuFb")
        && type_name
            .split_once('_')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
}
