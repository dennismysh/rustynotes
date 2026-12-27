//! Accent colours. Each one has a shade for light and a shade for dark, and a
//! colour of the user's own is turned into such a pair. No DOM.

use rustynotes_common::ThemeConfig;

use crate::color::{Oklch, Rgb, READABLE};

pub struct Preset {
    /// What the config file holds.
    pub id: &'static str,
    pub name: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
}

/// The first one is the default. Apart from Rust, whose shades come from the app
/// icon, all light shades have OKLCH lightness 0.515 and all dark ones 0.755, so
/// that none is louder than the others.
pub const PRESETS: [Preset; 8] = [
    Preset { id: "rust", name: "Rust", light: "#b0502a", dark: "#e8875b" },
    Preset { id: "ochre", name: "Ochre", light: "#895e01", dark: "#dba549" },
    Preset { id: "moss", name: "Moss", light: "#477629", dark: "#8ec172" },
    Preset { id: "teal", name: "Teal", light: "#027774", dark: "#56c4c0" },
    Preset { id: "blue", name: "Blue", light: "#0065c6", dark: "#7ab2fa" },
    Preset { id: "violet", name: "Violet", light: "#7346c6", dark: "#b69ef9" },
    Preset { id: "rose", name: "Rose", light: "#b12867", dark: "#f587af" },
    Preset { id: "slate", name: "Slate", light: "#546a81", dark: "#9bb2cc" },
];

/// What the user chose, as a preset or as a colour of their own.
pub enum Choice<'a> {
    Preset(&'static Preset),
    Custom(&'a str),
}

pub fn choice(theme: &ThemeConfig) -> Choice<'_> {
    let chosen = theme.accent.trim();
    if let Some(preset) = PRESETS.iter().find(|p| p.id == chosen) {
        Choice::Preset(preset)
    } else if Rgb::parse(chosen).is_some() {
        Choice::Custom(chosen)
    } else if let Some(old) = theme.overrides.colors.get("accent") {
        // Where older versions kept it.
        Choice::Custom(old)
    } else {
        Choice::Preset(&PRESETS[0])
    }
}

/// The accent to show on `grounds`, all of them dark or all light. A CSS colour
/// that isn't hex, from a config edited by hand, is used as it is.
pub fn shade(theme: &ThemeConfig, dark: bool, grounds: &[Rgb]) -> String {
    let wanted = match choice(theme) {
        Choice::Preset(preset) => if dark { preset.dark } else { preset.light },
        Choice::Custom(custom) => custom,
    };
    match Rgb::parse(wanted) {
        Some(color) => readable_on(color, dark, grounds).hex(),
        None => wanted.to_string(),
    }
}

/// `color`, made lighter in dark mode or darker in light mode only as far as it
/// takes to read it as text on all of `grounds`.
fn readable_on(color: Rgb, dark: bool, grounds: &[Rgb]) -> Rgb {
    let readable = |c: Rgb| grounds.iter().all(|g| c.contrast(*g) >= READABLE);
    let start = color.to_oklch();
    let step = if dark { 0.005 } else { -0.005 };
    let mut shown = color;
    let mut l = start.l;
    while !readable(shown) && (0.0..=1.0).contains(&l) {
        l += step;
        shown = Oklch { l, ..start }.to_rgb();
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb([255; 3]);
    const DARK: Rgb = Rgb([0x1d, 0x1b, 0x1a]);

    fn theme(accent: &str, old: Option<&str>) -> ThemeConfig {
        let mut theme = ThemeConfig { accent: accent.into(), ..Default::default() };
        if let Some(old) = old {
            theme.overrides.colors.insert("accent".into(), old.into());
        }
        theme
    }

    fn pair(theme: &ThemeConfig) -> (String, String) {
        (shade(theme, false, &[WHITE]), shade(theme, true, &[DARK]))
    }

    #[test]
    fn rust_is_the_default() {
        for unset in ["", "a-preset-from-the-future"] {
            assert_eq!(pair(&theme(unset, None)), ("#b0502a".into(), "#e8875b".into()));
        }
    }

    #[test]
    fn an_accent_from_an_older_version_is_kept() {
        assert!(matches!(choice(&theme("", Some("#3366cc"))), Choice::Custom("#3366cc")));
        assert!(matches!(choice(&theme("moss", Some("#3366cc"))), Choice::Preset(p) if p.id == "moss"));
        assert_eq!(shade(&theme("", Some("tomato")), false, &[WHITE]), "tomato");
    }

    #[test]
    fn a_colour_that_is_readable_already_is_not_changed() {
        assert_eq!(shade(&theme("#0055aa", None), false, &[WHITE]), "#0055aa");
        assert_eq!(shade(&theme("#ffee00", None), true, &[DARK]), "#ffee00");
    }

    #[test]
    fn any_colour_is_readable_in_both_modes() {
        for hex in ["#000000", "#ffffff", "#808080", "#ffee00", "#0000ff", "#00ff00", "#ff0000"] {
            let (light, dark) = pair(&theme(hex, None));
            assert!(Rgb::parse(&light).unwrap().contrast(WHITE) >= READABLE, "{hex} {light}");
            assert!(Rgb::parse(&dark).unwrap().contrast(DARK) >= READABLE, "{hex} {dark}");
        }
    }

    #[test]
    fn a_changed_colour_keeps_its_hue() {
        let shown = Rgb::parse(&shade(&theme("#7ab2fa", None), false, &[WHITE])).unwrap().to_oklch();
        let picked = Rgb::parse("#7ab2fa").unwrap().to_oklch();
        assert!((shown.h - picked.h).abs() < 2.0, "{shown:?} {picked:?}");
    }
}
