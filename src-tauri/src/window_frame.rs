//! The frame around our windows.
//!
//! macOS draws the rounded corners, shadow, outline and close/minimize/zoom
//! buttons. The page fills the whole window, title bar included, so our own
//! bar shows behind those buttons and leaves room for them (see
//! `styles/base.css`). The main window sets the same in `tauri.conf.json`.

use tauri::{Manager, WebviewWindowBuilder};

/// Lets the page run under the title bar, with the window buttons centred in a
/// bar like the 36px one that the file and settings windows have.
pub fn under_title_bar<'a, M: Manager<tauri::Wry>>(
    builder: WebviewWindowBuilder<'a, tauri::Wry, M>,
) -> WebviewWindowBuilder<'a, tauri::Wry, M> {
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 16.0));
    builder
}
