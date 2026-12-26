//! The frame around our windows.
//!
//! macOS draws the rounded corners, shadow, outline and close/minimize/zoom
//! buttons. The page fills the whole window, title bar included, so our own
//! bar shows behind those buttons and leaves room for them (see
//! `styles/base.css`).

use tauri::{Manager, WebviewWindow, WebviewWindowBuilder, Wry};

/// Heights in `styles/`, for centring the window buttons in our own bars.
pub const TOOLBAR_HEIGHT: f64 = 42.0;
pub const SLIM_BAR_HEIGHT: f64 = 36.0;

/// Creates the window with the page running under the title bar, and the window
/// buttons centred in a bar of the given height at the top of the page.
pub fn build<M: Manager<Wry>>(
    builder: WebviewWindowBuilder<'_, Wry, M>,
    bar_height: f64,
) -> tauri::Result<WebviewWindow> {
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(
            16.0,
            button_offset(bar_height, system_title_bar_height()),
        ));
    #[cfg(not(target_os = "macos"))]
    let _ = bar_height;

    let window = builder.build()?;
    #[cfg(target_os = "macos")]
    without_full_screen(&window)?;
    Ok(window)
}

/// Makes the green button zoom the window instead of taking it full screen.
///
/// On macOS 26 our windows often stop halfway into full screen and stay there,
/// with or without the settings above. Seen with tauri 2.10 and tao 0.34.
#[cfg(target_os = "macos")]
fn without_full_screen(window: &WebviewWindow) -> tauri::Result<()> {
    use objc2::{msg_send, runtime::AnyObject};

    // NSWindowCollectionBehavior
    const FULL_SCREEN_PRIMARY: usize = 1 << 7;
    const FULL_SCREEN_NONE: usize = 1 << 9;

    let window = window.clone();
    window.clone().run_on_main_thread(move || {
        let Ok(ns_window) = window.ns_window() else { return };
        let ns_window = ns_window.cast::<AnyObject>();
        // SAFETY: on the main thread, with the live NSWindow that `window`
        // keeps, reading and writing its NSUInteger `collectionBehavior`.
        unsafe {
            let behavior: usize = msg_send![ns_window, collectionBehavior];
            let behavior = behavior & !FULL_SCREEN_PRIMARY | FULL_SCREEN_NONE;
            let _: () = msg_send![ns_window, setCollectionBehavior: behavior];
        }
    })
}

/// The `y` that puts the middle of the window buttons in the middle of our bar.
///
/// `y` is not simply a distance from the top: the buttons keep the place they
/// have in the system's own title bar, whose height depends on the macOS
/// version. Measured with a `y` of 19, their middle was at 21 on macOS 15 (a
/// 28px title bar) and at 17 on macOS 26 (32px).
#[cfg(any(target_os = "macos", test))]
fn button_offset(bar_height: f64, title_bar_height: f64) -> f64 {
    bar_height / 2.0 + title_bar_height - 30.0
}

#[cfg(target_os = "macos")]
fn system_title_bar_height() -> f64 {
    use objc2::{class, msg_send};
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    const TITLED: usize = 1; // NSWindowStyleMaskTitled
    let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 400.0));
    // SAFETY: a class method that only computes a size, called with the
    // argument types it declares.
    let frame: NSRect = unsafe {
        msg_send![class!(NSWindow), frameRectForContentRect: content, styleMask: TITLED]
    };
    frame.size.height - content.size.height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_centred_on_each_macos() {
        // macOS 15 draws them 2px below `y`, macOS 26 2px above it.
        assert_eq!(button_offset(TOOLBAR_HEIGHT, 28.0) + 2.0, 21.0);
        assert_eq!(button_offset(TOOLBAR_HEIGHT, 32.0) - 2.0, 21.0);
        assert_eq!(button_offset(SLIM_BAR_HEIGHT, 28.0) + 2.0, 18.0);
        assert_eq!(button_offset(SLIM_BAR_HEIGHT, 32.0) - 2.0, 18.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_title_bar_has_a_plausible_height() {
        let height = system_title_bar_height();
        assert!((20.0..=60.0).contains(&height), "{height}");
    }
}
