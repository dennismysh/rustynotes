use rustynotes_common::{AppConfig, ThemeData, ThemeOverrides};
use wasm_bindgen::JsCast;

const LIGHT_THEME_JSON: &str = include_str!("../../../styles/themes/default-light.json");
const DARK_THEME_JSON: &str = include_str!("../../../styles/themes/default-dark.json");

/// Parse a theme JSON string into a `ThemeData`.
pub fn load_theme(json: &str) -> ThemeData {
    serde_json::from_str(json).expect("theme JSON must be valid")
}

/// Detect the system color-scheme preference via `matchMedia`.
pub fn get_system_theme() -> &'static str {
    let window = web_sys::window().expect("no global `window`");
    match window.match_media("(prefers-color-scheme: dark)") {
        Ok(Some(mql)) if mql.matches() => "dark",
        _ => "light",
    }
}

/// Resolve a theme name (including `"auto"`) to a concrete `ThemeData`.
pub fn resolve_theme(active: &str) -> ThemeData {
    let key = if active == "auto" {
        get_system_theme()
    } else {
        active
    };

    match key {
        "dark" => load_theme(DARK_THEME_JSON),
        _ => load_theme(LIGHT_THEME_JSON),
    }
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

/// Relative luminance (WCAG) of a `#rrggbb` colour.
fn luminance(hex: &str) -> Option<f64> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6 && d.is_ascii())?;
    let channel = |i: usize| {
        let value = f64::from(u8::from_str_radix(&digits[i..i + 2], 16).ok()?) / 255.0;
        Some(if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) })
    };
    Some(0.2126 * channel(0)? + 0.7152 * channel(2)? + 0.0722 * channel(4)?)
}

/// Dark or white text, whichever contrasts more with `background`.
fn text_on(background: &str) -> Option<&'static str> {
    const DARK: &str = "#1e1e2e";
    let bg = luminance(background)?;
    let on_white = 1.05 / (bg + 0.05);
    let on_dark = (bg + 0.05) / (luminance(DARK)? + 0.05);
    Some(if on_dark > on_white { DARK } else { "#ffffff" })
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

/// Apply everything in the config that affects appearance.
pub fn apply_config(config: &AppConfig) {
    apply_theme(&resolve_theme(&config.theme.active), Some(&config.theme.overrides));

    let window = web_sys::window().expect("no global `window`");
    let document = window.document().expect("no document");
    let root = document.document_element().expect("no document element");
    let style = root.unchecked_ref::<web_sys::HtmlElement>().style();
    let _ = style.set_property("--font-editor", &editor_font_family(&config.editor_font));
    if !config.theme.overrides.typography.contains_key("line-height") {
        let _ = style.set_property("--line-height", &config.line_height.to_string());
    }

    // CodeMirror caches line positions and measures again on resize.
    if let Ok(event) = web_sys::Event::new("resize") {
        let _ = window.dispatch_event(&event);
    }
}

/// Apply a resolved theme (and optional overrides) to the document root as
/// CSS custom properties. This mirrors the behaviour of `applyTheme` in
/// `src/lib/theme.ts`.
pub fn apply_theme(theme: &ThemeData, overrides: Option<&ThemeOverrides>) {
    let window = web_sys::window().expect("no global `window`");
    let document = window.document().expect("no document");
    let root = document.document_element().expect("no document element");
    let root: &web_sys::HtmlElement = root.unchecked_ref();
    let style = root.style();

    // --- base colors ---
    for (key, value) in &theme.colors {
        let _ = style.set_property(&format!("--{key}"), value);
    }

    // --- base typography (with key mapping) ---
    for (key, value) in &theme.typography {
        let prop = typography_css_prop(key);
        let _ = style.set_property(&prop, value);
    }

    // --- base spacing ---
    for (key, value) in &theme.spacing {
        let _ = style.set_property(&format!("--{key}"), value);
    }

    // --- overrides ---
    if let Some(ov) = overrides {
        for (k, v) in &ov.colors {
            let _ = style.set_property(&format!("--{k}"), v);
        }
        // Keep text on a custom accent readable.
        if !ov.colors.contains_key("accent-fg") {
            if let Some(fg) = ov.colors.get("accent").and_then(|accent| text_on(accent)) {
                let _ = style.set_property("--accent-fg", fg);
            }
        }
        for (k, v) in &ov.typography {
            let prop = typography_css_prop(k);
            let _ = style.set_property(&prop, v);
        }
        for (k, v) in &ov.spacing {
            let _ = style.set_property(&format!("--{k}"), v);
        }
    }

    // --- native controls and scrollbars ---
    let is_dark = overrides
        .and_then(|ov| ov.colors.get("bg-primary"))
        .or_else(|| theme.colors.get("bg-primary"))
        .and_then(|bg| luminance(bg))
        .is_some_and(|l| l < 0.18);
    let _ = style.set_property("color-scheme", if is_dark { "dark" } else { "light" });

    // --- sync meta theme-color ---
    let bg_secondary = overrides
        .and_then(|ov| ov.colors.get("bg-secondary"))
        .or_else(|| theme.colors.get("bg-secondary"));
    if let Some(color) = bg_secondary {
        if let Ok(Some(meta)) = document.query_selector(r#"meta[name="theme-color"]"#) {
            let _ = meta.set_attribute("content", color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{editor_font_family, text_on};

    #[test]
    fn text_on_accent_contrasts() {
        assert_eq!(text_on("#f9e2af"), Some("#1e1e2e"));
        assert_eq!(text_on("#B0502A"), Some("#ffffff"));
        assert_eq!(text_on("tomato"), None);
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
