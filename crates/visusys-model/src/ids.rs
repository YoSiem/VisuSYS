//! Well-known property ids (CRC-32 of the member path, see
//! [`visusys_schema::property_id`]) and class ids used by the model.
//!
//! Every constant with a known path is checked against its CRC in the unit
//! tests of this module.

/// `m_StaticPosition.iX` — left.
pub const X: u32 = 1649127785;
/// `m_StaticPosition.iY` — top.
pub const Y: u32 = 357335551;
/// `m_StaticPosition.iWidth`.
pub const WIDTH: u32 = 2422045748;
/// `m_StaticPosition.iHeight`.
pub const HEIGHT: u32 = 2134141914;
/// `m_StaticPosition.m_iAngle` — static rotation in degrees, clockwise.
pub const ANGLE: u32 = 3719097617;
/// `m_StaticCenter.iX` — rotation centre (pivot) X.
pub const CENTER_X: u32 = 550940142;
/// `m_StaticCenter.iY` — rotation centre (pivot) Y.
pub const CENTER_Y: u32 = 1473355128;
/// `m_StaticTexts.pstText` — static text / format string.
pub const TEXT: u32 = 390574330;
/// `m_StaticTexts.pstToolTip`.
pub const TOOLTIP: u32 = 571893170;
/// `_pstTextId` — GlobalTextList id of the static text.
pub const TEXT_ID: u32 = 823443203;
/// `_pstTooltipId` — GlobalTextList id of the static tooltip.
pub const TOOLTIP_ID: u32 = 3438453433;
/// `m_pTextChanges..pVarText` — text variable.
pub const TEXT_VARIABLE: u32 = 2477733581;
/// `m_pTextChanges..pVarTooltip` — tooltip variable.
pub const TOOLTIP_VARIABLE: u32 = 4168582468;
/// `m_StaticColors.NormalColors.dwFillColor`.
pub const FILL_COLOR: u32 = 2812299069;
/// `m_StaticColors.NormalColors.dwFrameColor`.
pub const FRAME_COLOR: u32 = 494569607;
/// `m_StaticColors.AlarmColors.dwFillColor`.
pub const ALARM_FILL_COLOR: u32 = 493260384;
/// `m_StaticColors.AlarmColors.dwFrameColor`.
pub const ALARM_FRAME_COLOR: u32 = 135947015;
/// `m_StaticColors.dwNormalColor` — colour of line-like elements and groups.
pub const COLOR: u32 = 2341735680;
/// `m_StaticColors.dwAlarmColor`.
pub const ALARM_COLOR: u32 = 438423234;
/// `m_StaticElementLook.iLineWidth`.
pub const LINE_WIDTH: u32 = 2678395525;
/// `m_StaticElementLook.dwFrameFlags` — pen style (`PS_SOLID` …).
pub const LINE_STYLE: u32 = 2827249010;
/// `m_StaticElementLook.dwFillFlags` — brush style (`BS_SOLID` …).
pub const FILL_FLAGS: u32 = 1782330054;
/// `m_StaticElementLook._StaticLineWidth` — line width of `VisuFbElemLine`.
pub const LINE_ELEMENT_WIDTH: u32 = 3107618019;
/// `m_StaticElementLook._StaticPenStyle` — pen style of `VisuFbElemLine`.
pub const LINE_ELEMENT_STYLE: u32 = 2648674388;
/// `m_StaticType` — shape variant (`VISU_ST_RECTANGLE`, `VISU_PT_POLYGON` …).
pub const SHAPE: u32 = 564465120;
/// `m_Radius.m_RadiusSelectedValue`.
pub const RADIUS_MODE: u32 = 1225741287;
/// `m_Radius.m_iRadius`.
pub const RADIUS: u32 = 1869484343;
/// `m_pStaticTextProperties..HorizontalAlignment`.
pub const H_ALIGN: u32 = 2340015797;
/// `m_pStaticTextProperties..VerticalAlignment`.
pub const V_ALIGN: u32 = 2565699834;
/// `m_pStaticTextProperties..TextFlag`.
pub const TEXT_FORMAT: u32 = 4134387352;
/// `m_pStaticTextProperties..Font` — font structure (FontDescription /
/// NamedStyleFont list, legacy list).
pub const FONT: u32 = 3729828405;
/// `m_pStaticTextProperties..Font.Name` (flat leaf).
pub const FONT_NAME: u32 = 1603690730;
/// `m_pStaticTextProperties..Font.Height` (flat leaf, pixels).
pub const FONT_HEIGHT: u32 = 4253639993;
/// `m_pStaticTextProperties..Font.Flags` (flat leaf, style bits).
pub const FONT_FLAGS: u32 = 2729990903;
/// `m_pStaticTextProperties..Font.CharSet` (flat leaf).
pub const FONT_CHARSET: u32 = 1213979116;
/// `m_pStaticTextProperties..Font.Color` (flat leaf).
pub const FONT_COLOR: u32 = 3488306084;
/// `m_pStaticTextProperties..AlarmColor`.
pub const FONT_ALARM_COLOR: u32 = 663104332;
/// `m_bUseGradient`.
pub const USE_GRADIENT: u32 = 1375557818;
/// `m_GradientData` — positional gradient list.
pub const GRADIENT: u32 = 494542316;
/// `m_pColorVariables..ToggleColor`.
pub const TOGGLE_COLOR: u32 = 1999528970;
/// `m_pStateVariables..State.bInvisible` — visibility expression.
pub const INVISIBLE: u32 = 2880254039;
/// `m_pStateVariables..State.bInputDeactivated`.
pub const INPUT_DEACTIVATED: u32 = 2496894244;
/// `m_pVariable..pVariable` (switches, lamps).
pub const VARIABLE: u32 = 743958181;
/// Static image id (`Pool.Id`) — path differs per element type.
pub const IMAGE_ID: u32 = 3332245745;
/// `m_References` — frame references.
pub const REFERENCES: u32 = 363316305;
/// `m_References.pReferences.[0]` — first referenced visualization node.
pub const REFERENCE_0: u32 = 2473092364;
/// `m_StaticPosition` — the point-array structure of `VisuFbElemPolygon`.
pub const POLYGON_POSITION: u32 = 1223594359;
/// `m_StaticPositionPolygon` — the point-array structure of `VisuFbElemLine`.
pub const LINE_POSITION: u32 = 1051212449;
/// `m_AngleStart` — pie start angle.
pub const PIE_ANGLE_START: u32 = 2502699151;
/// `m_AngleEnd` — pie end angle.
pub const PIE_ANGLE_END: u32 = 3606942214;
/// `__StaticElementMember` — synthetic "element is purely static" flag.
pub const STATIC_ELEMENT: u32 = 2597686782;

/// Complex-input member `pVariable` (Tap/Toggle variable).
pub const CI_VARIABLE: u32 = 1186196937;
/// Complex-input member `bTapFalse`.
pub const CI_TAP_FALSE: u32 = 1329445385;
/// Complex-input member `bTapOnEnterIfCaptured`.
pub const CI_TAP_ON_ENTER_IF_CAPTURED: u32 = 3779583253;
/// Complex-input member `bToggleOnCapturedUp`.
pub const CI_TOGGLE_ON_CAPTURED_UP: u32 = 2164770859;
/// Complex-input member `diBitOffset`.
pub const CI_BIT_OFFSET: u32 = 1861972352;

/// Class ids.
pub mod class {
    /// A visual element.
    pub const ELEMENT: &str = "{f86c2928-8614-4cca-824b-e819ac4d58c4}";
    /// The member-list wrapper object.
    pub const MEMBER_LIST_WRAPPER: &str = "{17e26cd1-bb9b-47fe-a3d5-18fcd63b9c96}";
    /// The member list.
    pub const MEMBER_LIST: &str = "{a4b83bea-3742-489c-9fe8-d96d68dba7ab}";
    /// One `(Id, Value)` member.
    pub const MEMBER: &str = "{c694e3a2-5c0b-4177-ab35-cb06bd5a6a02}";
    /// NamedStyleColor `{Color, CanonicalName}`.
    pub const NAMED_COLOR: &str = "{fa491db2-51ff-4bc1-9cd0-ce8c94ff6216}";
    /// NamedStyleFont.
    pub const NAMED_FONT: &str = "{9e842eb2-1463-4af2-b605-4fbb17044f94}";
    /// FontDescription (explicit font).
    pub const FONT_DESCRIPTION: &str = "{896a5e54-96c3-433b-96d2-4f1442fef591}";
    /// Configured complex input (Tap/Toggle).
    pub const COMPLEX_INPUT: &str = "{1de566f6-72a7-494c-9353-9a418172c96e}";
    /// Array type of input actions.
    pub const ACTION_ARRAY: &str = "{69265815-ba9d-4bec-bfcb-427fb9172844}";
    /// Project-object entry (`MetaObject` + `Object`).
    pub const OBJECT_ENTRY: &str = "{6198ad31-4b98-445c-927f-3258a0e82fe3}";
    /// Visualization object (`TypeGuid`, also the `Object` class).
    pub const VISUALIZATION: &str = "{f18bec89-9fef-401d-9953-2f11739a6808}";
    /// Visualization object type GUID without braces.
    pub const VISUALIZATION_GUID: &str = "f18bec89-9fef-401d-9953-2f11739a6808";
    /// Visu page properties entry (`VisuUsageType`, `SizeX`, `SizeY` …).
    pub const VISU_PROPERTIES: &str = "{477d844b-9b2a-407e-90a4-d36fd6dde2fc}";
    /// Visu page properties key GUID without braces.
    pub const VISU_PROPERTIES_GUID: &str = "477d844b-9b2a-407e-90a4-d36fd6dde2fc";
    /// `ParentObjects` property key GUID (stripped for import as new object).
    pub const PARENT_OBJECTS_GUID: &str = "829a18f2";
    /// Structured type node.
    pub const STRUCTURED_TYPE_NODE: &str = "{503c5b2e-e80e-4ee7-ae00-c5b93a62b1aa}";
    /// Dynamic array type node.
    pub const DYNAMIC_ARRAY_NODE: &str = "{6c16f79c-dd98-4c29-b3ba-7042e3055542}";
    /// Basic type node.
    pub const BASIC_TYPE_NODE: &str = "{f7e1e748-ea0f-4fcb-b563-94837ee17e8d}";
}

/// Placeholder an unused toggle/tap colour variable holds.
pub const TOGGLE_PLACEHOLDER: &str = "<toggle/tap variable>";
/// Negated placeholder.
pub const TOGGLE_PLACEHOLDER_NOT: &str = "<NOT toggle/tap variable>";

#[cfg(test)]
mod tests {
    use super::*;
    use visusys_schema::property_id;

    #[test]
    fn ids_are_crc_of_paths() {
        for (path, id) in [
            ("m_StaticPosition.iX", X),
            ("m_StaticPosition.iY", Y),
            ("m_StaticPosition.iWidth", WIDTH),
            ("m_StaticPosition.iHeight", HEIGHT),
            ("m_StaticPosition.m_iAngle", ANGLE),
            ("m_StaticCenter.iX", CENTER_X),
            ("m_StaticCenter.iY", CENTER_Y),
            ("m_StaticTexts.pstText", TEXT),
            ("m_StaticTexts.pstToolTip", TOOLTIP),
            ("_pstTextId", TEXT_ID),
            ("_pstTooltipId", TOOLTIP_ID),
            ("m_pTextChanges..pVarText", TEXT_VARIABLE),
            ("m_pTextChanges..pVarTooltip", TOOLTIP_VARIABLE),
            ("m_StaticColors.NormalColors.dwFillColor", FILL_COLOR),
            ("m_StaticColors.NormalColors.dwFrameColor", FRAME_COLOR),
            ("m_StaticColors.AlarmColors.dwFillColor", ALARM_FILL_COLOR),
            ("m_StaticColors.AlarmColors.dwFrameColor", ALARM_FRAME_COLOR),
            ("m_StaticColors.dwNormalColor", COLOR),
            ("m_StaticColors.dwAlarmColor", ALARM_COLOR),
            ("m_StaticElementLook.iLineWidth", LINE_WIDTH),
            ("m_StaticElementLook.dwFrameFlags", LINE_STYLE),
            ("m_StaticElementLook.dwFillFlags", FILL_FLAGS),
            ("m_StaticElementLook._StaticLineWidth", LINE_ELEMENT_WIDTH),
            ("m_StaticElementLook._StaticPenStyle", LINE_ELEMENT_STYLE),
            ("m_StaticType", SHAPE),
            ("m_Radius.m_RadiusSelectedValue", RADIUS_MODE),
            ("m_Radius.m_iRadius", RADIUS),
            ("m_pStaticTextProperties..HorizontalAlignment", H_ALIGN),
            ("m_pStaticTextProperties..VerticalAlignment", V_ALIGN),
            ("m_pStaticTextProperties..TextFlag", TEXT_FORMAT),
            ("m_pStaticTextProperties..Font", FONT),
            ("m_pStaticTextProperties..Font.Name", FONT_NAME),
            ("m_pStaticTextProperties..Font.Height", FONT_HEIGHT),
            ("m_pStaticTextProperties..Font.Flags", FONT_FLAGS),
            ("m_pStaticTextProperties..Font.CharSet", FONT_CHARSET),
            ("m_pStaticTextProperties..Font.Color", FONT_COLOR),
            ("m_pStaticTextProperties..AlarmColor", FONT_ALARM_COLOR),
            ("m_bUseGradient", USE_GRADIENT),
            ("m_GradientData", GRADIENT),
            ("m_pColorVariables..ToggleColor", TOGGLE_COLOR),
            ("m_pStateVariables..State.bInvisible", INVISIBLE),
            (
                "m_pStateVariables..State.bInputDeactivated",
                INPUT_DEACTIVATED,
            ),
            ("m_pVariable..pVariable", VARIABLE),
            ("m_References", REFERENCES),
            ("m_References.pReferences.[0]", REFERENCE_0),
            ("m_StaticPosition", POLYGON_POSITION),
            ("m_StaticPositionPolygon", LINE_POSITION),
            ("m_AngleStart", PIE_ANGLE_START),
            ("m_AngleEnd", PIE_ANGLE_END),
            ("__StaticElementMember", STATIC_ELEMENT),
            ("pVariable", CI_VARIABLE),
            ("bTapFalse", CI_TAP_FALSE),
            ("bTapOnEnterIfCaptured", CI_TAP_ON_ENTER_IF_CAPTURED),
            ("bToggleOnCapturedUp", CI_TOGGLE_ON_CAPTURED_UP),
            ("diBitOffset", CI_BIT_OFFSET),
        ] {
            assert_eq!(property_id(path), id, "{path}");
        }
    }
}
