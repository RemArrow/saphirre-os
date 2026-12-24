use serde::Deserialize;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color(pub [u8; 3]);

pub const BLACK: Color = Color([0, 0, 0]);
pub const WHITE: Color = Color([255, 255, 255]);

impl TryFrom<String> for Color {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let wrong = || format!("{s:?} is not a colour like #2061e8");
        let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(wrong)?;
        let n = u32::from_str_radix(hex, 16).map_err(|_| wrong())?;
        Ok(Color([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
    }
}

/// #rrggbb
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

impl Color {
    /// "r,g,b", the way KDE's configuration files write colours.
    pub fn kde(self) -> String {
        let [r, g, b] = self.0;
        format!("{r},{g},{b}")
    }

    pub fn mix(self, other: Color, amount: f64) -> Color {
        let mut out = [0; 3];
        for (o, (a, b)) in out.iter_mut().zip(self.0.into_iter().zip(other.0)) {
            *o = (f64::from(a) + (f64::from(b) - f64::from(a)) * amount).round() as u8;
        }
        Color(out)
    }

    fn luminance(self) -> f64 {
        let part = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        let [r, g, b] = self.0;
        0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
    }

    /// WCAG contrast, 1 to 21.
    pub fn contrast(self, other: Color) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// This colour, or as far towards `to` as it takes to be read on `on`.
    pub fn readable(self, on: Color, to: Color) -> Color {
        (0..=20).map(|i| self.mix(to, f64::from(i) / 20.0)).find(|c| c.contrast(on) >= 4.5).unwrap_or(to)
    }
}
