//! Integrity tests for the VisuSYS identity package.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use visusys_assets::app_icon::{self, LOGO_SVGS};
use visusys_assets::theme::{Theme, ThemeKind, Tokens};
use visusys_assets::{
    Icon, IconCache, IconSource, Rgba8, contrast_ratio, element_icon, element_icon_svg,
    element_icons, element_type_aliases, icon_svg, rasterize, rasterize_to,
};

const SIZES: [u32; 4] = [16, 20, 24, 32];

fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
}

fn svg_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let p = entry.expect("entry").path();
        if p.is_dir() {
            svg_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "svg") {
            out.push(p);
        }
    }
}

fn assert_renders(name: &str, svg: &str) {
    for size in SIZES {
        let img =
            rasterize(svg, size, Rgba8::WHITE).unwrap_or_else(|e| panic!("{name} @ {size}px: {e}"));
        assert_eq!((img.width, img.height), (size, size));
        let cov = img.coverage();
        assert!(cov > 0, "{name} renders empty at {size}px");
        assert!(
            cov < (size * size) as usize || name.contains("mark"),
            "{name} fills every pixel at {size}px"
        );
    }
}

/// No scripts, no external references, no embedded bitmaps, no event handlers.
fn assert_safe(name: &str, svg: &str) {
    let lower = svg.to_ascii_lowercase();
    for banned in [
        "<script",
        "<image",
        "<foreignobject",
        "<iframe",
        "<use",
        "@import",
        "data:",
        "javascript:",
        "<!entity",
        "<!doctype",
    ] {
        assert!(!lower.contains(banned), "{name} contains {banned:?}");
    }
    // `url(...)` only to local fragments.
    for (i, _) in lower.match_indices("url(") {
        assert!(
            lower[i + 4..].trim_start().starts_with('#'),
            "{name}: non-local url()"
        );
    }
    // `href` only to local fragments.
    for (i, _) in lower.match_indices("href=") {
        let rest = lower[i + 5..].trim_start_matches(['"', '\'']);
        assert!(rest.starts_with('#'), "{name}: external href");
    }
    // No on* event-handler attributes.
    for token in lower.split(|c: char| c.is_whitespace() || c == '<') {
        if let Some((attr, _)) = token.split_once('=') {
            assert!(
                !(attr.starts_with("on") && attr.len() > 2),
                "{name}: event handler attribute {attr}"
            );
        }
    }
}

#[test]
fn every_ui_icon_parses_and_rasterises() {
    assert!(Icon::ALL.len() >= 110, "only {} UI icons", Icon::ALL.len());
    for icon in Icon::ALL {
        assert_renders(icon.name(), icon_svg(*icon));
        assert_safe(icon.name(), icon_svg(*icon));
        assert!(
            icon_svg(*icon).contains("viewBox=\"0 0 24 24\""),
            "{} is not on the 24 px grid",
            icon.name()
        );
    }
}

#[test]
fn every_element_icon_parses_and_rasterises() {
    for e in element_icons() {
        assert_renders(e.file, e.svg);
        assert_safe(e.file, e.svg);
        assert!(
            e.svg.contains("viewBox=\"0 0 24 24\""),
            "{} is not on the 24 px grid",
            e.file
        );
    }
}

#[test]
fn every_logo_and_asset_svg_is_safe_and_renders() {
    for (name, svg) in LOGO_SVGS {
        assert_renders(name, svg);
        assert_safe(name, svg);
    }
    let mut files = Vec::new();
    svg_files(&assets_dir(), &mut files);
    assert!(files.len() > 100);
    for f in files {
        let svg = std::fs::read_to_string(&f).expect("read svg");
        let name = f.display().to_string();
        assert_safe(&name, &svg);
        let img =
            rasterize_to(&svg, 64, 64, Rgba8::WHITE).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(img.coverage() > 0, "{name} renders empty");
    }
}

/// VisuSYS-drawn icons follow the grid rules: 24 px viewBox, 2 px base stroke,
/// round caps/joins, detail strokes of 1.5 px only.
#[test]
fn custom_icons_follow_the_stroke_rules() {
    let customs = Icon::ALL
        .iter()
        .filter(|i| i.source() == IconSource::VisuSys)
        .map(|i| (i.name(), i.svg()))
        .chain(element_icons().iter().map(|e| (e.file, e.svg)));
    for (name, svg) in customs {
        assert!(svg.starts_with("<svg"), "{name}");
        assert!(
            svg.contains(r#"stroke-width="2" stroke-linecap="round" stroke-linejoin="round""#),
            "{name}: root style"
        );
        for (i, _) in svg.match_indices("stroke-width=\"") {
            let v: f32 = svg[i + 14..]
                .split('"')
                .next()
                .and_then(|s| s.parse().ok())
                .expect("number");
            assert!(
                v == 2.0 || v == 1.5,
                "{name}: stroke-width {v} not in {{1.5, 2}}"
            );
        }
        assert!(
            !svg.contains("#") || !svg.contains("fill=\"#"),
            "{name}: hard-coded colour"
        );
    }
}

#[test]
fn ui_manifest_and_files_agree() {
    let dir = assets_dir().join("icons").join("ui");
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .expect("ui dir")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .map(|p| p.file_stem().expect("stem").to_string_lossy().into_owned())
        .collect();
    let in_manifest: BTreeSet<String> = Icon::ALL
        .iter()
        .filter(|i| i.source() == IconSource::VisuSys)
        .map(|i| i.name().to_owned())
        .collect();
    assert_eq!(
        on_disk, in_manifest,
        "assets/icons/ui/*.svg and ui.toml disagree"
    );

    let names: BTreeSet<&str> = Icon::ALL.iter().map(|i| i.name()).collect();
    assert_eq!(names.len(), Icon::ALL.len(), "duplicate icon names");
    for icon in Icon::ALL {
        assert_eq!(Icon::from_name(icon.name()), Some(*icon));
        assert!(!icon.label().is_empty());
    }
    // The brief's must-haves.
    for must in [
        "file-new",
        "file-open",
        "save",
        "save-as",
        "import",
        "export",
        "undo",
        "redo",
        "cut",
        "copy",
        "paste",
        "duplicate",
        "delete",
        "codesys-copy",
        "codesys-paste",
        "tool-select",
        "tool-pan",
        "tool-zoom",
        "zoom-in",
        "zoom-out",
        "zoom-fit",
        "zoom-100",
        "grid",
        "snap",
        "rulers",
        "guides",
        "align-left",
        "align-center-h",
        "align-right",
        "align-top",
        "align-middle-v",
        "align-bottom",
        "distribute-h",
        "distribute-v",
        "space-h",
        "space-v",
        "same-width",
        "same-height",
        "same-size",
        "bring-to-front",
        "bring-forward",
        "send-backward",
        "send-to-back",
        "group",
        "ungroup",
        "lock",
        "unlock",
        "show",
        "hide",
        "rotate-cw",
        "flip-h",
        "flip-v",
        "layers",
        "properties",
        "toolbox",
        "variables",
        "pages",
        "search",
        "replace",
        "filter",
        "lint",
        "warning",
        "error",
        "info",
        "success",
        "settings",
        "theme",
        "link",
        "unlink",
        "refresh",
        "import-variables",
        "codesys-connected",
        "codesys-disconnected",
        "command-palette",
        "chevron-down",
        "expand",
        "collapse",
        "plus",
        "minus",
        "close",
        "pin",
        "more",
        "drag-handle",
        "eyedropper",
        "bold",
        "italic",
        "underline",
        "strikethrough",
        "text-align-left",
        "text-align-center",
        "text-align-right",
        "text-valign-top",
        "text-valign-middle",
        "text-valign-bottom",
        "help",
        "about",
        "external-link",
        "folder",
        "history",
    ] {
        assert!(Icon::from_name(must).is_some(), "missing UI icon {must}");
    }
}

#[test]
fn element_manifest_and_files_agree() {
    let dir = assets_dir().join("icons").join("elements");
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .expect("elements dir")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .map(|p| p.file_stem().expect("stem").to_string_lossy().into_owned())
        .collect();
    let in_manifest: BTreeSet<String> = element_icons().iter().map(|e| e.file.to_owned()).collect();
    assert_eq!(on_disk, in_manifest);
}

/// Every built-in (`VisuFb*`) key of `research/04-visu-format/element-catalog.json`
/// (`element_types`, CODESYS Visualization 4.10) - copied here so the test is
/// hermetic. HTML5 controls from third-party libraries are covered generically
/// by `html5_controls_use_the_generic_icon`.
const CATALOGUE_TYPES: &[&str] = &[
    "VisuFb3DPathViewElement",
    "VisuFbAnalogClockElement",
    "VisuFbCalendarElement",
    "VisuFbCamDisplayer",
    "VisuFbCheckbox",
    "VisuFbComboBoxArray",
    "VisuFbComboBoxInteger",
    "VisuFbDateTimePicker",
    "VisuFbDonutChart",
    "VisuFbElemAlarmBanner",
    "VisuFbElemAlarmTable",
    "VisuFbElemBarDisplay",
    "VisuFbElemBarDisplayImage",
    "VisuFbElemButton",
    "VisuFbElemDateRangeSelector",
    "VisuFbElemDipSwitch",
    "VisuFbElemImage",
    "VisuFbElemInvisibleInput",
    "VisuFbElemLamp",
    "VisuFbElemLegendDisplayer",
    "VisuFbElemLine",
    "VisuFbElemMeter",
    "VisuFbElemMeter180",
    "VisuFbElemMeter360",
    "VisuFbElemMeter90",
    "VisuFbElemPie",
    "VisuFbElemPolygon",
    "VisuFbElemPotentiometer",
    "VisuFbElemPotentiometer360",
    "VisuFbElemPowerSwitch",
    "VisuFbElemPushSwitch",
    "VisuFbElemPushSwitchLed",
    "VisuFbElemRockerSwitch",
    "VisuFbElemRotarySwitch",
    "VisuFbElemRuntimeTrace",
    "VisuFbElemScrollbar",
    "VisuFbElemSimple",
    "VisuFbElemSlider",
    "VisuFbElemSpinControl",
    "VisuFbElemTable",
    "VisuFbElemTextEditor",
    "VisuFbElemTextfield",
    "VisuFbElemTimeSelector",
    "VisuFbElemTrend",
    "VisuFbElemXYChart",
    "VisuFbFrame",
    "VisuFbGroup",
    "VisuFbGroupBox",
    "VisuFbHistogram",
    "VisuFbImageSwitcher",
    "VisuFbLabel",
    "VisuFbNativeElement",
    "VisuFbProgressBar",
    "VisuFbRadioButton",
    "VisuFbRoundSlider",
    "VisuFbTabControl",
    "VisuFbWaitingCube",
    "VisuFbWaitingFlower",
    "VisuFbWebBrowser",
];

/// The 60 toolbox entries of `research/05-docs-catalog/catalog-notes.md` section 1
/// (+ Group), as `(label, type_name, variant)`.
const TOOLBOX: &[(&str, &str, &str)] = &[
    ("Rectangle", "VisuFbElemSimple", "VISU_ST_RECTANGLE"),
    ("Rounded rectangle", "VisuFbElemSimple", "VISU_ST_ROUNDRECT"),
    ("Ellipse", "VisuFbElemSimple", "VISU_ST_CIRCLE"),
    ("Line", "VisuFbElemLine", ""),
    ("Polygon", "VisuFbElemPolygon", "VISU_PT_POLYGON"),
    ("Polyline", "VisuFbElemPolygon", "VISU_PT_POLYLINE"),
    ("Bezier", "VisuFbElemPolygon", "VISU_PT_POLYBEZIERS"),
    ("Pie", "VisuFbElemPie", ""),
    ("Image", "VisuFbElemImage", ""),
    ("Frame", "VisuFbFrame", ""),
    ("Label", "VisuFbLabel", ""),
    ("Combo box integer", "VisuFbComboBoxInteger", ""),
    ("Combo box array", "VisuFbComboBoxArray", ""),
    ("Tabs", "VisuFbTabControl", ""),
    ("Button", "VisuFbElemButton", ""),
    ("Group box", "VisuFbGroupBox", ""),
    ("Table", "VisuFbElemTable", ""),
    ("Text field", "VisuFbElemTextfield", ""),
    ("Scroll bar", "VisuFbElemScrollbar", ""),
    ("Slider", "VisuFbElemSlider", ""),
    ("Spin box", "VisuFbElemSpinControl", ""),
    ("Invisible input", "VisuFbElemInvisibleInput", ""),
    ("Check box", "VisuFbCheckbox", ""),
    ("Progress bar", "VisuFbProgressBar", ""),
    ("Radio buttons", "VisuFbRadioButton", ""),
    ("Alarm table", "VisuFbElemAlarmTable", ""),
    ("Alarm banner", "VisuFbElemAlarmBanner", ""),
    ("Bar display", "VisuFbElemBarDisplayImage", ""),
    ("Meter 90", "VisuFbElemMeter90", ""),
    ("Meter 180", "VisuFbElemMeter180", ""),
    ("Meter", "VisuFbElemMeter360", ""),
    ("Potentiometer", "VisuFbElemPotentiometer360", ""),
    ("Donut chart", "VisuFbDonutChart", ""),
    ("Round slider", "VisuFbRoundSlider", ""),
    ("Histogram", "VisuFbHistogram", ""),
    ("Image switcher", "VisuFbImageSwitcher", ""),
    ("Lamp", "VisuFbElemLamp", ""),
    ("Dip switch", "VisuFbElemDipSwitch", ""),
    ("Power switch", "VisuFbElemPowerSwitch", ""),
    ("Push switch", "VisuFbElemPushSwitch", ""),
    ("Push switch LED", "VisuFbElemPushSwitchLed", ""),
    ("Rocker switch", "VisuFbElemRockerSwitch", ""),
    ("Rotary switch", "VisuFbElemRotarySwitch", ""),
    ("Trace", "VisuFbElemRuntimeTrace", ""),
    ("Trend", "VisuFbElemTrend", ""),
    ("Legend", "VisuFbElemLegendDisplayer", ""),
    ("ActiveX", "VisuFbNativeElement", ""),
    ("Web browser", "VisuFbWebBrowser", ""),
    ("Busy cube", "VisuFbWaitingCube", ""),
    ("Busy flower", "VisuFbWaitingFlower", ""),
    ("Text editor", "VisuFbElemTextEditor", ""),
    ("Path3D", "VisuFb3DPathViewElement", ""),
    (
        "Control panel",
        "VisuFbFrame",
        "VisuElem3DPath.ControlPanel",
    ),
    ("Cartesian XY chart", "VisuFbElemXYChart", ""),
    ("Date range picker", "VisuFbElemDateRangeSelector", ""),
    ("Time range picker", "VisuFbElemTimeSelector", ""),
    ("Date picker", "VisuFbCalendarElement", ""),
    ("Analog clock", "VisuFbAnalogClockElement", ""),
    ("Date/time picker", "VisuFbDateTimePicker", ""),
    ("Group", "VisuFbGroup", ""),
];

#[test]
fn every_catalogue_element_has_an_icon() {
    let unknown = element_icon("NoSuchElement", None);
    assert_eq!(unknown.file, "unknown");
    for t in CATALOGUE_TYPES {
        let icon = element_icon(t, None);
        assert_ne!(icon.file, "unknown", "{t} falls back to the unknown icon");
        assert!(!icon.is_fallback(), "{t} uses a fallback icon");
    }
    for (alias, file, _) in element_type_aliases() {
        assert_eq!(element_icon(alias, None).file, *file);
    }
}

/// HTML5 controls are registered as `<ElementName>_<LibraryName>`; whatever the
/// library, they get the generic "HTML5 control" icon.
#[test]
fn html5_controls_use_the_generic_icon() {
    for t in [
        "Gauge_ExampleLib",
        "PumpSymbol_AnyVendorLibrary",
        "Widget_Lib",
    ] {
        assert_eq!(element_icon(t, None).file, "html5", "{t}");
    }
    for t in ["VisuFbNotYetKnown", "Plain", "_Lib", "Name_"] {
        assert_eq!(element_icon(t, None).file, "unknown", "{t}");
    }
}

#[test]
fn every_toolbox_entry_has_a_distinct_icon() {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (label, type_name, variant) in TOOLBOX {
        let v = (!variant.is_empty()).then_some(*variant);
        let icon = element_icon(type_name, v);
        assert!(!icon.is_fallback(), "{label} has no icon");
        if let Some(prev) = seen.insert(icon.file, label) {
            panic!("{label} and {prev} share the icon {}", icon.file);
        }
        assert_eq!(element_icon_svg(type_name, v), icon.svg);
    }
    assert_eq!(seen.len(), TOOLBOX.len());
    // Variants also resolve by file suffix and case-insensitively.
    assert_eq!(
        element_icon("VisuFbElemPolygon", Some("polyline")).file,
        "VisuFbElemPolygon-polyline"
    );
    assert_eq!(
        element_icon("VisuFbElemSimple", Some("visu_st_circle")).file,
        "VisuFbElemSimple-ellipse"
    );
    // Unknown variant -> the type's default.
    assert_eq!(
        element_icon("VisuFbFrame", Some("MyVisu")).file,
        "VisuFbFrame"
    );
    assert_eq!(
        element_icon("VisuFbElemSimple", None).file,
        "VisuFbElemSimple-rectangle"
    );
}

#[test]
fn themes_load_and_meet_the_contrast_contract() {
    let dark = Theme::dark();
    let light = Theme::light();
    assert_eq!(dark.kind, ThemeKind::Dark);
    assert_eq!(light.kind, ThemeKind::Light);
    assert_eq!(Tokens::embedded().meta.default_theme, "light");
    assert_eq!(Theme::default(), light);
    let mut failures = Vec::new();
    for kind in [ThemeKind::Dark, ThemeKind::Light] {
        let report = Tokens::contrast_report(kind);
        assert!(report.len() >= 40);
        for r in report.iter().filter(|r| !r.passes()) {
            failures.push(format!(
                "{:?}: {} on {} = {:.2} < {}",
                kind,
                r.rule.fg,
                r.rule.bg,
                r.ratio,
                r.rule.kind.min_ratio()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "contrast failures:\n{}",
        failures.join("\n")
    );
}

/// The canvas overlay (selection, guides, smart guides, marquee) must stay visible
/// on any page colour: at least one of core / light halo / dark halo reaches 3:1.
#[test]
fn canvas_overlay_is_visible_on_every_test_page() {
    let pages = &Tokens::embedded().canvas_check.pages;
    assert!(pages.len() >= 12);
    for theme in [Theme::dark(), Theme::light()] {
        let cv = theme.color.canvas;
        for page in pages {
            let best = |core: Rgba8| {
                [core, cv.halo_light, cv.halo_dark]
                    .iter()
                    .map(|c| contrast_ratio(c.over(*page), *page))
                    .fold(0.0, f64::max)
            };
            for (role, core) in [
                ("selection", cv.selection),
                ("snap", cv.snap),
                ("guide", cv.guide),
            ] {
                assert!(best(core) >= 3.0, "{role} invisible on page {page}");
            }
            let ants = contrast_ratio(cv.marquee_dash_a.over(*page), *page)
                .max(contrast_ratio(cv.marquee_dash_b.over(*page), *page));
            assert!(ants >= 3.0, "marquee invisible on page {page}");
            // Handles: white fill + selection-coloured 1 px border + dark halo.
            let handle = contrast_ratio(cv.handle_fill, *page).max(best(cv.selection));
            assert!(handle >= 3.0, "handles invisible on page {page}");
        }
    }
}

#[test]
fn token_scales_are_on_grid() {
    let t = Theme::dark();
    for v in [
        t.space.x1,
        t.space.x2,
        t.space.x3,
        t.space.x4,
        t.space.x5,
        t.space.x6,
        t.space.x8,
        t.space.x10,
    ] {
        assert_eq!(v % 4.0, 0.0, "spacing {v} is off the 4 px grid");
    }
    for v in [
        t.size.control_compact,
        t.size.control,
        t.size.control_large,
        t.size.property_row,
        t.size.tree_row,
    ] {
        assert_eq!(v % 2.0, 0.0, "size {v} is odd");
    }
    // 150 property rows fit in 3600 px; editors fit inside a row.
    assert!(t.size.control_compact < t.size.property_row);
    assert!(t.size.property_row * 150.0 <= 3600.0);
    assert_eq!(
        t.size.handle % 2.0,
        1.0,
        "handles must be odd-sized to centre on a pixel"
    );
}

#[test]
fn app_icons_contain_the_required_frames() {
    fn frames(ico: &[u8]) -> Vec<u32> {
        assert_eq!(&ico[0..4], &[0, 0, 1, 0], "ICO header");
        let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        (0..n)
            .map(|i| u32::from(ico[6 + i * 16]).max(1))
            .map(|s| if s == 1 { 256 } else { s })
            .collect()
    }
    assert_eq!(
        frames(app_icon::APP_ICO),
        vec![16, 20, 24, 32, 40, 48, 64, 256]
    );
    assert_eq!(frames(app_icon::COMMAND_ICO), vec![16, 32]);
    let png = app_icon::APP_PNG_256;
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(
        u32::from_be_bytes([png[16], png[17], png[18], png[19]]),
        256
    );
    assert_eq!(app_icon::mark_svg_for(16), app_icon::MARK_16_SVG);
    assert_eq!(icon_svg(Icon::About), app_icon::MARK_MONO_SVG);
}

#[test]
fn tint_and_cache_behave() {
    let red = Rgba8::rgb(255, 0, 0);
    let img = rasterize(icon_svg(Icon::Close), 24, red).expect("render");
    for px in img.pixels.chunks_exact(4).filter(|p| p[3] > 32) {
        assert!(
            px[0] > 240 && px[1] < 16 && px[2] < 16,
            "tint not applied: {px:?}"
        );
    }
    let half = rasterize(icon_svg(Icon::Close), 24, red.with_alpha(128)).expect("render");
    let max_a = half.pixels.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0);
    assert!(
        (120..=136).contains(&max_a),
        "tint alpha not applied: {max_a}"
    );

    let mut cache = IconCache::new();
    let a = cache.icon(Icon::Save, 16, Rgba8::WHITE);
    let b = cache.icon(Icon::Save, 16, Rgba8::WHITE);
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    let _ = cache.element("VisuFbElemLamp", None, 24, Rgba8::WHITE);
    assert_eq!(cache.len(), 2);
    cache.clear();
    assert!(cache.is_empty());
    assert!(rasterize("<svg", 16, Rgba8::WHITE).is_err());
    assert!(rasterize(icon_svg(Icon::Save), 0, Rgba8::WHITE).is_err());
}
