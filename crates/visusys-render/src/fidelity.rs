//! Rendering fidelity tiers per element type.
//!
//! The GUI badges elements whose drawing is not faithful to the CODESYS
//! editor. The tiers are documented with their evidence in
//! `docs/rendering.md`.

/// How faithfully an element type is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fidelity {
    /// Matches the CODESYS editor within anti-aliasing noise (calibrated
    /// against screenshots).
    Exact,
    /// Recognisable, drawn from the active style's colours, fonts and images
    /// where available, but details differ.
    Approximate,
    /// A schematic box with a glyph and the type name.
    Placeholder,
}

const EXACT: &[&str] = &[
    "VisuFbElemSimple",
    "VisuFbElemLine",
    "VisuFbElemPolygon",
    "VisuFbElemPie",
    "VisuFbLabel",
    "VisuFbElemTextfield",
    "VisuFbElemButton",
    "VisuFbGroupBox",
    "VisuFbFrame",
    "VisuFbElemImage",
    "VisuFbGroup",
];

const APPROXIMATE: &[&str] = &[
    "VisuFbCheckbox",
    "VisuFbRadioButton",
    "VisuFbComboBoxInteger",
    "VisuFbComboBoxArray",
    "VisuFbElemSpinControl",
    "VisuFbElemSlider",
    "VisuFbElemScrollbar",
    "VisuFbProgressBar",
    "VisuFbTabControl",
    "VisuFbElemTable",
    "VisuFbElemLamp",
    "VisuFbElemDipSwitch",
    "VisuFbElemPowerSwitch",
    "VisuFbElemPushSwitch",
    "VisuFbElemPushSwitchLed",
    "VisuFbElemRockerSwitch",
    "VisuFbElemRotarySwitch",
    "VisuFbElemInvisibleInput",
    "VisuFbElemBarDisplay",
    "VisuFbElemBarDisplayImage",
    "VisuFbElemMeter",
    "VisuFbElemMeter90",
    "VisuFbElemMeter180",
    "VisuFbElemMeter360",
    "VisuFbElemPotentiometer",
    "VisuFbElemPotentiometer360",
    "VisuFbImageSwitcher",
];

/// The fidelity tier of an element type (case-insensitive; unknown types
/// are placeholders).
pub fn fidelity(type_name: &str) -> Fidelity {
    let eq = |s: &&str| s.eq_ignore_ascii_case(type_name);
    if EXACT.iter().any(eq) {
        Fidelity::Exact
    } else if APPROXIMATE.iter().any(eq) {
        Fidelity::Approximate
    } else {
        Fidelity::Placeholder
    }
}

/// All element types with an explicit tier (for documentation and tests).
pub fn known_types() -> impl Iterator<Item = (&'static str, Fidelity)> {
    EXACT
        .iter()
        .map(|t| (*t, Fidelity::Exact))
        .chain(APPROXIMATE.iter().map(|t| (*t, Fidelity::Approximate)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers() {
        assert_eq!(fidelity("VisuFbElemSimple"), Fidelity::Exact);
        assert_eq!(fidelity("VISUFBELEMSIMPLE"), Fidelity::Exact);
        assert_eq!(fidelity("VisuFbElemLamp"), Fidelity::Approximate);
        assert_eq!(fidelity("VisuFbElemTrend"), Fidelity::Placeholder);
        assert_eq!(fidelity("Whatever"), Fidelity::Placeholder);
    }
}
