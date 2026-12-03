//! Value helpers for the property grid: arithmetic in number fields, value
//! formatting, colour conversion, the expression-editor hook.

use visusys_model::{ColorValue, FontValue, PropValue};

/// Evaluates `+ - * / ( )` over numbers (`120+16`, `(10+5)*2`).
pub fn eval(s: &str) -> Option<f64> {
    let toks: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    let mut p = Parser { t: &toks, i: 0 };
    let v = p.expr()?;
    (p.i == toks.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    t: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c) = self.peek() {
            match c {
                '+' => {
                    self.i += 1;
                    v += self.term()?;
                }
                '-' => {
                    self.i += 1;
                    v -= self.term()?;
                }
                _ => break,
            }
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.factor()?;
        while let Some(c) = self.peek() {
            match c {
                '*' => {
                    self.i += 1;
                    v *= self.factor()?;
                }
                '/' => {
                    self.i += 1;
                    let d = self.factor()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                _ => break,
            }
        }
        Some(v)
    }
    fn factor(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.factor()?)
            }
            '+' => {
                self.i += 1;
                self.factor()
            }
            '(' => {
                self.i += 1;
                let v = self.expr()?;
                if self.peek()? != ')' {
                    return None;
                }
                self.i += 1;
                Some(v)
            }
            _ => {
                let start = self.i;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',')
                {
                    self.i += 1;
                }
                let s: String = self.t[start..self.i]
                    .iter()
                    .map(|c| if *c == ',' { '.' } else { *c })
                    .collect();
                s.parse().ok()
            }
        }
    }
}

/// How a typed number applies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumberInput {
    /// Set to this value.
    Absolute(f64),
    /// Add to each element's current value (`+10`, `+-5`).
    Relative(f64),
}

/// Parses a number field: a leading `+` means "relative to the current
/// value" (applied per element, also on mixed values); anything else is an
/// absolute arithmetic expression (`120+16`, `-20`).
pub fn parse_number(s: &str) -> Option<NumberInput> {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix('+') {
        return eval(rest).map(NumberInput::Relative);
    }
    eval(t).map(NumberInput::Absolute)
}

/// `#RRGGBB` (opaque) or `#AARRGGBB`.
pub fn argb_hex(v: u32) -> String {
    if v >> 24 == 0xFF {
        format!("#{:06X}", v & 0x00FF_FFFF)
    } else {
        format!("#{v:08X}")
    }
}

/// Parses `#RGB`, `#RRGGBB`, `#AARRGGBB` (with or without `#`, `16#` too).
pub fn parse_hex(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches("16#").trim_start_matches('#');
    let t = t.replace('_', "");
    match t.len() {
        3 => {
            let v = u32::from_str_radix(&t, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some(0xFF00_0000 | (r * 17) << 16 | (g * 17) << 8 | (b * 17))
        }
        6 => u32::from_str_radix(&t, 16).ok().map(|v| 0xFF00_0000 | v),
        8 => u32::from_str_radix(&t, 16).ok(),
        _ => None,
    }
}

/// egui colour of an ARGB value.
pub fn color32(v: u32) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied((v >> 16) as u8, (v >> 8) as u8, v as u8, (v >> 24) as u8)
}

/// ARGB of an egui colour.
pub fn argb_of(c: egui::Color32) -> u32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    u32::from(a) << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Short text of a font value: `Arial, 12 px, B I`.
pub fn font_text(f: &FontValue) -> String {
    if let Some(s) = &f.style_name {
        return s.clone();
    }
    let mut flags = String::new();
    for (on, c) in [
        (f.bold(), " B"),
        (f.italic(), " I"),
        (f.underline(), " U"),
        (f.strikeout(), " S"),
    ] {
        if on {
            flags.push_str(c);
        }
    }
    format!("{}, {} px{}", f.family, f.size, flags)
}

/// Display text of a value (read-only fallback and tooltips).
pub fn value_text(v: &PropValue) -> String {
    match v {
        PropValue::Unset => String::new(),
        PropValue::Int { value, .. } => value.to_string(),
        PropValue::Float(f) => format!("{f}"),
        PropValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        PropValue::Text(s) | PropValue::Expression(s) | PropValue::Enum(s) => s.clone(),
        PropValue::Color(c) => match c {
            ColorValue::Named { name, .. } => name.clone(),
            other => argb_hex(other.argb()),
        },
        PropValue::Font(f) => font_text(f),
        PropValue::Gradient(g) => {
            let k = match g.kind {
                1 => "Radial",
                2 => "Axial",
                _ => "Linear",
            };
            format!("{k}, {}°", g.angle)
        }
        PropValue::Points(p) => format!("{} points", p.len()),
        PropValue::Raw(_) => "(stored value)".into(),
    }
}

/// A 13 px check box painted into `r` (list rows).
pub fn paint_check(p: &egui::Painter, pal: &crate::theme::Pal, r: egui::Rect, on: bool) {
    let b = egui::Rect::from_center_size(r.center(), egui::vec2(13.0, 13.0));
    p.rect(
        b,
        egui::CornerRadius::same(2),
        pal.raised,
        egui::Stroke::new(1.0, pal.border_strong),
        egui::StrokeKind::Inside,
    );
    if on {
        crate::icons::paint(p, visusys_assets::Icon::Check, b.center(), 10.0, pal.accent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        assert_eq!(eval("120+16"), Some(136.0));
        assert_eq!(eval("(10+5)*2"), Some(30.0));
        assert_eq!(eval("-20"), Some(-20.0));
        assert_eq!(eval("1/0"), None);
        assert_eq!(eval("abc"), None);
        assert_eq!(parse_number("+10"), Some(NumberInput::Relative(10.0)));
        assert_eq!(parse_number("+-5"), Some(NumberInput::Relative(-5.0)));
        assert_eq!(parse_number("30*2"), Some(NumberInput::Absolute(60.0)));
    }

    #[test]
    fn hex_colours() {
        assert_eq!(parse_hex("#1E3A5F"), Some(0xFF1E_3A5F));
        assert_eq!(parse_hex("80FF0000"), Some(0x80FF_0000));
        assert_eq!(parse_hex("#fff"), Some(0xFFFF_FFFF));
        assert_eq!(argb_hex(0xFF1E_3A5F), "#1E3A5F");
        assert_eq!(argb_hex(0x80FF_0000), "#80FF0000");
    }
}
