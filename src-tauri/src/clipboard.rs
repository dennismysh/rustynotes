//! Copying text. The web view only lets a page do that right after a click or
//! a key, and the menu bar is neither.

use tauri::AppHandle;

#[cfg(desktop)]
pub fn set_text(_: &AppHandle, text: &str) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)).map_err(|e| e.to_string())
}

/// `text` is for apps that take no formatting.
#[cfg(desktop)]
pub fn set_formatted(_: &AppHandle, html: String, text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_html(html, Some(text))).map_err(|e| e.to_string())
}

#[cfg(mobile)]
pub fn set_text(app: &AppHandle, text: &str) -> Result<(), String> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

/// The plugin has no formatted text on phones.
#[cfg(mobile)]
pub fn set_formatted(app: &AppHandle, _: String, text: String) -> Result<(), String> {
    set_text(app, &text)
}
