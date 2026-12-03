//! sRGB8 colour with straight alpha and WCAG helpers.

use std::fmt;

/// An sRGB colour, 8 bit per channel, straight (non-premultiplied) alpha.
///
/// Deserialises from `"#RRGGBB"` or `"#RRGGBBAA"`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct Rgba8 {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha (255 = opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Opaque white.
    pub const WHITE: Rgba8 = Rgba8::rgb(255, 255, 255);
    /// Opaque black.
    pub const BLACK: Rgba8 = Rgba8::rgb(0, 0, 0);
    /// Fully transparent.
    pub const TRANSPARENT: Rgba8 = Rgba8::rgba(0, 0, 0, 0);

    /// Opaque colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Colour with straight alpha.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parses `#RGB`, `#RRGGBB` or `#RRGGBBAA` (leading `#` optional).
    pub fn from_hex(s: &str) -> Option<Self> {
        let h = s.strip_prefix('#').unwrap_or(s);
        if !h.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        match h.len() {
            3 => {
                let n = |i: usize| {
                    u8::from_str_radix(h.get(i..i + 1)?, 16)
                        .ok()
                        .map(|v| v * 17)
                };
                Some(Self::rgb(n(0)?, n(1)?, n(2)?))
            }
            6 => Some(Self::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Self::rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    /// `#RRGGBB` (opaque) or `#RRGGBBAA`.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// `[r, g, b, a]`, e.g. for `egui::Color32::from_rgba_unmultiplied`.
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// The same colour with a different alpha.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Source-over composite of `self` onto an opaque-assumed `bg` (result is opaque
    /// when `bg` is opaque).
    pub fn over(self, bg: Rgba8) -> Rgba8 {
        let a = f32::from(self.a) / 255.0;
        let ba = f32::from(bg.a) / 255.0;
        let out_a = a + ba * (1.0 - a);
        if out_a <= 0.0 {
            return Rgba8::TRANSPARENT;
        }
        let ch = |f: u8, b: u8| -> u8 {
            let v = (f32::from(f) * a + f32::from(b) * ba * (1.0 - a)) / out_a;
            v.round().clamp(0.0, 255.0) as u8
        };
        Rgba8::rgba(
            ch(self.r, bg.r),
            ch(self.g, bg.g),
            ch(self.b, bg.b),
            (out_a * 255.0).round() as u8,
        )
    }
}

impl TryFrom<String> for Rgba8 {
    type Error = String;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Rgba8::from_hex(&s)
            .ok_or_else(|| format!("invalid colour {s:?}, expected #RRGGBB or #RRGGBBAA"))
    }
}

impl fmt::Debug for Rgba8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Display for Rgba8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// WCAG 2.x relative luminance of the colour's RGB (alpha ignored).
pub fn relative_luminance(c: Rgba8) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG 2.x contrast ratio (1.0 ..= 21.0) of two opaque colours.
pub fn contrast_ratio(a: Rgba8, b: Rgba8) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        assert_eq!(Rgba8::from_hex("#2766E8").unwrap().to_hex(), "#2766E8");
        assert_eq!(
            Rgba8::from_hex("3D7BFF29").unwrap(),
            Rgba8::rgba(0x3D, 0x7B, 0xFF, 0x29)
        );
        assert_eq!(Rgba8::from_hex("#fff").unwrap(), Rgba8::WHITE);
        assert!(Rgba8::from_hex("#12345").is_none());
        assert!(Rgba8::from_hex("#GG0000").is_none());
    }

    #[test]
    fn wcag_reference_values() {
        assert!((contrast_ratio(Rgba8::WHITE, Rgba8::BLACK) - 21.0).abs() < 1e-9);
        // #767676 on white is the classic 4.54:1 reference.
        let c = contrast_ratio(Rgba8::from_hex("#767676").unwrap(), Rgba8::WHITE);
        assert!((c - 4.54).abs() < 0.01, "{c}");
    }

    #[test]
    fn compositing() {
        let half_black = Rgba8::rgba(0, 0, 0, 128);
        let c = half_black.over(Rgba8::WHITE);
        assert_eq!(c.a, 255);
        assert!((126..=128).contains(&c.r));
    }
}
