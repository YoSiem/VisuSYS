//! Member ids read by the scene builder (CRC-32 of the member path; the
//! unit test recomputes every id from its path).

/// Declares `pub const NAME: u32 = id; // path` and a table for the test.
macro_rules! ids {
    ($($name:ident = $id:literal, $path:literal;)*) => {
        $(
            #[doc = concat!("`", $path, "`")]
            pub const $name: u32 = $id;
        )*
        #[cfg(test)]
        pub(crate) const ALL: &[(u32, &str)] = &[$(($id, $path)),*];
    };
}

ids! {
    X = 1649127785, "m_StaticPosition.iX";
    Y = 357335551, "m_StaticPosition.iY";
    W = 2422045748, "m_StaticPosition.iWidth";
    H = 2134141914, "m_StaticPosition.iHeight";
    ANGLE = 3719097617, "m_StaticPosition.m_iAngle";
    ANGLE_POLY = 3553112287, "m_iAngle";
    CENTER_X = 550940142, "m_StaticCenter.iX";
    CENTER_Y = 1473355128, "m_StaticCenter.iY";
    SHAPE_TYPE = 564465120, "m_StaticType";
    RADIUS_KIND = 1225741287, "m_Radius.m_RadiusSelectedValue";
    RADIUS = 1869484343, "m_Radius.m_iRadius";
    FRAME_COLOR = 494569607, "m_StaticColors.NormalColors.dwFrameColor";
    FILL_COLOR = 2812299069, "m_StaticColors.NormalColors.dwFillColor";
    NORMAL_COLOR = 2341735680, "m_StaticColors.dwNormalColor";
    USE_GRADIENT = 1375557818, "m_bUseGradient";
    GRADIENT = 494542316, "m_GradientData";
    LINE_WIDTH = 2678395525, "m_StaticElementLook.iLineWidth";
    FILL_FLAGS = 1782330054, "m_StaticElementLook.dwFillFlags";
    FRAME_FLAGS = 2827249010, "m_StaticElementLook.dwFrameFlags";
    LINE_ELEM_WIDTH = 3107618019, "m_StaticElementLook._StaticLineWidth";
    LINE_ELEM_STYLE = 2648674388, "m_StaticElementLook._StaticPenStyle";
    TEXT = 390574330, "m_StaticTexts.pstText";
    H_ALIGN = 2340015797, "m_pStaticTextProperties..HorizontalAlignment";
    V_ALIGN = 2565699834, "m_pStaticTextProperties..VerticalAlignment";
    TEXT_FLAG = 4134387352, "m_pStaticTextProperties..TextFlag";
    FONT = 3729828405, "m_pStaticTextProperties..Font";
    FONT_NAME = 1603690730, "m_pStaticTextProperties..Font.Name";
    FONT_HEIGHT = 4253639993, "m_pStaticTextProperties..Font.Height";
    FONT_FLAGS = 2729990903, "m_pStaticTextProperties..Font.Flags";
    FONT_COLOR = 3488306084, "m_pStaticTextProperties..Font.Color";
    TP_FONT = 2703123772, "m_TextProperties.pStaticTextProperties..Font";
    TP_H_ALIGN = 2028009121, "m_TextProperties.pStaticTextProperties..HorizontalAlignment";
    TP_V_ALIGN = 3191134607, "m_TextProperties.pStaticTextProperties..VerticalAlignment";
    TP_TEXT_FLAG = 3218484809, "m_TextProperties.pStaticTextProperties..TextFlag";
    TP_SOURCE = 686910351, "m_TextProperties.TextPropSource";
    PIE_BEGIN = 1892739093, "m_AngleBegin";
    PIE_END = 3606942214, "m_AngleEnd";
    PIE_ONLY_LINE = 555222051, "m_ShowOnlyLine";
    IMAGE_ID = 3332245745, "m_stStaticID";
    SHOW_FRAME = 1651471674, "m_bShowFrame";
    CLIP_FRAME = 875576371, "m_bClipFrame";
    TRANSPARENT = 3848356177, "m_bTransparent";
    TRANSPARENT_COLOR = 2338788730, "m_dwTransparentColor";
    ISOTROPIC = 3549563837, "m_nIsotropicType";
    IMAGE_H_ALIGN = 2499261498, "m_eHorizontalAlignment";
    IMAGE_V_ALIGN = 3210445324, "m_eVerticalAlignment";
    BUTTON_IMAGE_ID = 2478807622, "m_BitmapInfo.m_stStaticID";
    BUTTON_IMAGE_SCALING = 977183128, "m_BitmapInfo.m_nIsotropicType";
    BUTTON_IMAGE_H_ALIGN = 1485826586, "m_BitmapInfo.m_eHorizontalAlignment";
    BUTTON_IMAGE_V_ALIGN = 658287759, "m_BitmapInfo.m_eVerticalAlignment";
    GROUPBOX_DRAW_FRAME = 394923068, "m_bDrawFrame";
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_crc_of_paths() {
        for &(id, path) in super::ALL {
            assert_eq!(visusys_schema::property_id(path), id, "{path}");
        }
    }
}
