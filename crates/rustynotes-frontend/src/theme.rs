use std::cell::RefCell;
use std::collections::HashMap;

use leptos::prelude::*;
use rustynotes_common::{AppConfig, ThemeConfig, ThemeData};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::accent;
use crate::color::Rgb;
use crate::state::AppState;

const LIGHT_THEME_JSON: &str = include_str!("../../../styles/themes/default-light.json");
const DARK_THEME_JSON: &str = include_str!("../../../styles/themes/default-dark.json");

thread_local! {
    /// What `apply_config` applied last, to apply again when the system changes.
    static APPLIED: RefCell<Option<AppConfig>> = const { RefCell::new(None) };
}

/// Whether the system is in dark mode, kept up to date.
#[derive(Clone, Copy)]
pub struct SystemDark(ReadSignal<bool>);

impl SystemDark {
    /// Whether a theme setting (`light`, `dark` or `auto`) means dark right now.
    pub fn is_dark(self, active: &str) -> bool {
        is_dark(active, self.0.get())
    }
}

fn is_dark(active: &str, system_dark: bool) -> bool {
    match active {
        "auto" => system_dark,
        other => other == "dark",
    }
}

fn system_query() -> Option<web_sys::MediaQueryList> {
    let window = web_sys::window().expect("no global `window`");
    window.match_media("(prefers-color-scheme: dark)").ok().flatten()
}

fn system_is_dark() -> bool {
    system_query().is_some_and(|query| query.matches())
}

/// Provide `SystemDark`, and have the Auto theme follow the system from now on.
pub fn provide_system_theme() {
    let (dark, set_dark) = signal(system_is_dark());
    provide_context(SystemDark(dark));

    let Some(query) = system_query() else { return };
    let on_change = Closure::<dyn FnMut()>::new(move || {
        set_dark.set(system_is_dark());
        if let Some(config) = APPLIED.with_borrow(Clone::clone) {
            apply_config(&config);
        }
    });
    let _ = query.add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref());
    // Both last as long as the window.
    on_change.forget();
    std::mem::forget(query);
}

fn load_theme(dark: bool) -> ThemeData {
    let json = if dark { DARK_THEME_JSON } else { LIGHT_THEME_JSON };
    serde_json::from_str(json).expect("theme JSON must be valid")
}

/// Every colour token of the light or dark theme, with the user's accent and
/// overrides in place.
pub fn colors(config: &ThemeConfig, dark: bool) -> HashMap<String, String> {
    let mut colors = load_theme(dark).colors;
    colors.extend(config.overrides.colors.clone());

    let grounds: Vec<Rgb> = ["bg-primary", "bg-secondary"]
        .iter()
        .filter_map(|key| Rgb::parse(colors.get(*key)?))
        .collect();
    let accent = accent::shade(config, dark, &grounds);
    if !config.overrides.colors.contains_key("accent-fg") {
        if let Some(fg) = Rgb::parse(&accent).map(text_on) {
            colors.insert("accent-fg".into(), fg.into());
        }
    }
    colors.insert("accent".into(), accent);
    colors
}

/// The colours in use, for what can't see the page's own.
pub fn current_colors(state: &AppState) -> Memo<HashMap<String, String>> {
    let (state, system) = (*state, expect_context::<SystemDark>());
    Memo::new(move |_| {
        let config = state.app_config.with(|config| config.as_ref().map(|config| config.theme.clone())).unwrap_or_default();
        colors(&config, system.is_dark(&config.active))
    })
}

/// Map theme typography keys to CSS custom property names.
/// Matches the mapping in the existing TypeScript `theme.ts`.
fn typography_css_prop(key: &str) -> String {
    match key {
        "body-font" => "--font-body".to_string(),
        "body-size" => "--font-size".to_string(),
        "mono-font" => "--font-mono".to_string(),
        "line-height" => "--line-height".to_string(),
        other => format!("--{other}"),
    }
}

/// Dark or white text, whichever contrasts more with `background`.
fn text_on(background: Rgb) -> &'static str {
    const DARK: &str = "#161413";
    let dark = Rgb::parse(DARK).expect("a hex colour");
    if background.contrast(dark) > background.contrast(Rgb([255; 3])) { DARK } else { "#ffffff" }
}

/// Turn the Editor Font setting into a `font-family` value. A bare family name
/// is quoted; a list or an already quoted name is used as typed.
fn editor_font_family(setting: &str) -> String {
    let font = setting.trim();
    if font.is_empty() {
        "var(--font-mono)".to_string()
    } else if font.contains([',', '"', '\'']) {
        format!("{font}, var(--font-mono)")
    } else {
        format!("\"{font}\", var(--font-mono)")
    }
}

/// Apply everything in the config that affects appearance, as CSS custom
/// properties on the document root.
pub fn apply_config(config: &AppConfig) {
    APPLIED.set(Some(config.clone()));

    let window = web_sys::window().expect("no global `window`");
    let document = window.document().expect("no document");
    let root = document.document_element().expect("no document element");
    let style = root.unchecked_ref::<web_sys::HtmlElement>().style();

    let dark = is_dark(&config.theme.active, system_is_dark());
    let theme = load_theme(dark);
    let overrides = &config.theme.overrides;
    let colors = colors(&config.theme, dark);

    for (key, value) in &colors {
        let _ = style.set_property(&format!("--{key}"), value);
    }
    for (key, value) in theme.typography.iter().chain(&overrides.typography) {
        let _ = style.set_property(&typography_css_prop(key), value);
    }
    for (key, value) in theme.spacing.iter().chain(&overrides.spacing) {
        let _ = style.set_property(&format!("--{key}"), value);
    }

    let _ = style.set_property("--font-editor", &editor_font_family(&config.editor_font));
    if !overrides.typography.contains_key("line-height") {
        let _ = style.set_property("--line-height", &config.line_height.to_string());
    }

    // The widths are in base.css.
    let _ = root.set_attribute("data-text-width", &config.text_width);

    // --- native controls and scrollbars ---
    let is_dark = colors
        .get("bg-primary")
        .and_then(|bg| Rgb::parse(bg))
        .is_some_and(|bg| bg.luminance() < 0.18);
    let _ = style.set_property("color-scheme", if is_dark { "dark" } else { "light" });

    // --- sync meta theme-color ---
    if let Some(color) = colors.get("bg-secondary") {
        if let Ok(Some(meta)) = document.query_selector(r#"meta[name="theme-color"]"#) {
            let _ = meta.set_attribute("content", color);
        }
    }

    // The Source editor places its cursors again on resize.
    if let Ok(event) = web_sys::Event::new("resize") {
        let _ = window.dispatch_event(&event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accent::PRESETS;
    use crate::color::READABLE;

    fn contrast(colors: &HashMap<String, String>, a: &str, b: &str) -> f64 {
        let color = |key: &str| Rgb::parse(&colors[key]).unwrap();
        color(a).contrast(color(b))
    }

    #[test]
    fn auto_follows_the_system() {
        assert!(is_dark("auto", true) && !is_dark("auto", false));
        assert!(is_dark("dark", false) && !is_dark("light", true));
    }

    #[test]
    fn text_is_readable_on_every_ground() {
        for dark in [false, true] {
            let colors = colors(&ThemeConfig::default(), dark);
            for ground in ["bg-primary", "bg-secondary", "bg-tertiary", "surface", "surface-hover"] {
                for text in ["text-primary", "text-secondary"] {
                    assert!(contrast(&colors, text, ground) >= READABLE, "{text} on {ground}, dark {dark}");
                }
            }
            for ground in ["bg-primary", "bg-secondary", "surface"] {
                for text in ["text-muted", "error", "alert-tip", "alert-important", "alert-warning", "alert-caution"] {
                    assert!(contrast(&colors, text, ground) >= READABLE, "{text} on {ground}, dark {dark}");
                }
            }
        }
    }

    #[test]
    fn every_preset_is_readable_as_it_is() {
        for preset in &PRESETS {
            for (dark, shade) in [(false, preset.light), (true, preset.dark)] {
                let config = ThemeConfig { accent: preset.id.into(), ..Default::default() };
                let colors = colors(&config, dark);
                assert_eq!(colors["accent"], shade);
                for ground in ["bg-primary", "bg-secondary", "surface", "accent-fg"] {
                    assert!(contrast(&colors, "accent", ground) >= READABLE, "{} on {ground}", preset.id);
                }
            }
        }
    }

    #[test]
    fn an_overridden_background_moves_the_accent() {
        let mut config = ThemeConfig::default();
        config.overrides.colors.insert("bg-primary".into(), "#505050".into());
        assert!(contrast(&colors(&config, true), "accent", "bg-primary") >= READABLE);
    }

    /// `base.css` repeats the themes for the moment before the config is read.
    #[test]
    fn the_fallbacks_in_css_match_the_themes() {
        let css = include_str!("../../../styles/base.css");
        let (light, dark) = css.split_once("@media (prefers-color-scheme: dark)").unwrap();
        for (is_dark, block) in [(false, light), (true, dark)] {
            for (key, value) in load_theme(is_dark).colors {
                assert!(block.contains(&format!("--{key}: {value};")), "--{key}, dark {is_dark}");
            }
        }
    }

    #[test]
    fn blank_editor_font_uses_the_theme_monospace() {
        assert_eq!(editor_font_family("  "), "var(--font-mono)");
    }

    #[test]
    fn bare_editor_font_is_quoted() {
        assert_eq!(editor_font_family("0xProto"), "\"0xProto\", var(--font-mono)");
    }

    #[test]
    fn editor_font_list_is_kept() {
        assert_eq!(editor_font_family("Menlo, Monaco"), "Menlo, Monaco, var(--font-mono)");
    }
}
