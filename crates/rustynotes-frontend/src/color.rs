//! Colour arithmetic for themes: hex, OKLCH and WCAG contrast. No DOM.

/// The contrast WCAG AA asks of body text.
pub const READABLE: f64 = 4.5;

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

/// A colour as the eye sorts it: lightness 0 to 1, chroma from 0 (grey), hue in
/// degrees. Equal steps in lightness look equal whatever the hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn to_linear(value: f64) -> f64 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(value: f64) -> f64 {
    if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

impl Rgb {
    /// Reads `#rrggbb` or `#rgb`. The `#` may be left out.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let long: String = match digits.len() {
            3 => digits.chars().flat_map(|c| [c, c]).collect(),
            6 => digits.to_string(),
            _ => return None,
        };
        let value = u32::from_str_radix(&long, 16).ok()?;
        Some(Self([(value >> 16) as u8, (value >> 8) as u8, value as u8]))
    }

    pub fn hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    fn linear(self) -> [f64; 3] {
        self.0.map(|channel| to_linear(f64::from(channel) / 255.0))
    }

    /// Relative luminance (WCAG).
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// Contrast ratio (WCAG), 1 to 21.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    // The matrices are from https://bottosson.github.io/posts/oklab/
    pub fn to_oklch(self) -> Oklch {
        let [r, g, b] = self.linear();
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        Oklch {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            c: a.hypot(bb),
            h: bb.atan2(a).to_degrees().rem_euclid(360.0),
        }
    }
}

impl Oklch {
    /// The nearest colour a screen can show, keeping lightness and hue.
    pub fn to_rgb(self) -> Rgb {
        let fits = |c: f64| self.linear_with(c).iter().all(|v| (-0.0005..=1.0005).contains(v));
        let mut chroma = self.c;
        if !fits(chroma) {
            let mut low = 0.0;
            for _ in 0..16 {
                let middle = (low + chroma) / 2.0;
                if fits(middle) { low = middle } else { chroma = middle }
            }
            chroma = low;
        }
        Rgb(self.linear_with(chroma).map(|v| (from_linear(v.clamp(0.0, 1.0)) * 255.0).round() as u8))
    }

    fn linear_with(self, chroma: f64) -> [f64; 3] {
        let (sin, cos) = self.h.to_radians().sin_cos();
        let (a, b) = (chroma * cos, chroma * sin);
        let l = (self.l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (self.l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (self.l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_read_in_every_common_form() {
        let rust = Some(Rgb([0xb0, 0x50, 0x2a]));
        assert_eq!(Rgb::parse("#b0502a"), rust);
        assert_eq!(Rgb::parse(" B0502A "), rust);
        assert_eq!(Rgb::parse("#fa0"), Some(Rgb([255, 170, 0])));
        for bad in ["", "#", "#12", "#12345", "tomato", "#ééé", "+12345"] {
            assert_eq!(Rgb::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn oklch_there_and_back_is_the_same_colour() {
        for hex in ["#000000", "#ffffff", "#808080", "#b0502a", "#ffee00", "#0000ff", "#12fe9a"] {
            assert_eq!(Rgb::parse(hex).unwrap().to_oklch().to_rgb().hex(), hex);
        }
    }

    #[test]
    fn a_colour_no_screen_can_show_keeps_its_lightness() {
        let shown = Oklch { l: 0.5, c: 0.4, h: 140.0 }.to_rgb().to_oklch();
        assert!((shown.l - 0.5).abs() < 0.01 && shown.c < 0.4);
    }

    #[test]
    fn black_on_white_is_the_most_contrast() {
        assert!((Rgb([0; 3]).contrast(Rgb([255; 3])) - 21.0).abs() < 1e-9);
    }
}
