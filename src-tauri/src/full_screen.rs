//! Full screen across restarts, for the window-state plugin.
//!
//! On its own the plugin saves the size of the whole screen over the size the
//! window had before, so we correct its file on exit. And it moves a window
//! into place after creating it, but around full screen macOS puts windows
//! back where they were created, other windows of the app included. So we
//! create a window where it was, and take it full screen once it has appeared.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, WebviewWindowBuilder, Window, WindowEvent, Wry};
use tauri_plugin_window_state::AppHandleExt;

/// Size and position in physical pixels, as the plugin saves them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    width: u32,
    height: u32,
    x: i32,
    y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    /// The last one outside full screen.
    frame: Frame,
    fullscreen: bool,
}

/// What we know of each window, by label.
#[derive(Default)]
pub struct Windows {
    seen: Mutex<HashMap<String, Seen>>,
    /// Windows to take full screen when they next appear.
    returning: Mutex<HashSet<String>>,
}

/// Reads what was saved last time. Call this before creating windows.
pub fn load(app: &AppHandle) {
    if let Some(saved) = read(app) {
        let seen = seen_in(&saved);
        let windows = app.state::<Windows>();
        *windows.returning.lock().unwrap() =
            seen.iter().filter(|(_, seen)| seen.fullscreen).map(|(label, _)| label.clone()).collect();
        *windows.seen.lock().unwrap() = seen;
    }
}

/// Has a window created where it was last time.
pub fn place<'a, M: Manager<Wry>>(
    app: &AppHandle,
    label: &str,
    builder: WebviewWindowBuilder<'a, Wry, M>,
) -> WebviewWindowBuilder<'a, Wry, M> {
    let seen = app.state::<Windows>().seen.lock().unwrap().get(label).copied();
    let Some(Seen { frame, .. }) = seen else { return builder };
    // Leave the place to macOS if that display is gone.
    let monitors = app.available_monitors().unwrap_or_default();
    let Some(monitor) = monitors.iter().find(|monitor| {
        let (start, size) = (monitor.position(), monitor.size());
        (start.x..start.x + size.width as i32).contains(&frame.x)
            && (start.y..start.y + size.height as i32).contains(&frame.y)
    }) else {
        return builder;
    };
    let logical = |pixels: f64| pixels / monitor.scale_factor();
    builder
        .inner_size(logical(frame.width.into()), logical(frame.height.into()))
        .position(logical(frame.x.into()), logical(frame.y.into()))
}

pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    let windows = window.state::<Windows>();
    let label = window.label();
    match event {
        // Focus counts too, because a window may never be moved or resized.
        WindowEvent::Focused(_) | WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            // Already true while macOS animates the window into full screen.
            let Ok(fullscreen) = window.is_fullscreen() else { return };
            if fullscreen {
                if let Some(seen) = windows.seen.lock().unwrap().get_mut(label) {
                    seen.fullscreen = true;
                }
                return;
            }
            // Until it is back in full screen, keep what we know of it.
            if windows.returning.lock().unwrap().contains(label) {
                if matches!(event, WindowEvent::Focused(true)) {
                    windows.returning.lock().unwrap().remove(label);
                    let _ = window.set_fullscreen(true);
                }
                return;
            }
            if let (Ok(false), Ok(size), Ok(position)) =
                (window.is_minimized(), window.inner_size(), window.outer_position())
            {
                let frame = Frame { width: size.width, height: size.height, x: position.x, y: position.y };
                windows.seen.lock().unwrap().insert(label.to_string(), Seen { frame, fullscreen });
            }
        }
        // It may be opened again before the app quits.
        WindowEvent::Destroyed => {
            let seen = windows.seen.lock().unwrap().get(label).copied();
            if seen.is_some_and(|seen| seen.fullscreen) {
                windows.returning.lock().unwrap().insert(label.to_string());
            }
        }
        _ => {}
    }
}

/// Call this on exit, after the plugin has saved.
pub fn save(app: &AppHandle) {
    let Some(mut saved) = read(app) else { return };
    correct(&mut saved, &app.state::<Windows>().seen.lock().unwrap());
    let written = path(app)
        .ok_or_else(|| "no config folder".to_string())
        .and_then(|path| std::fs::write(path, format!("{saved:#}")).map_err(|e| e.to_string()));
    if let Err(e) = written {
        eprintln!("could not save the window size: {e}");
    }
}

fn path(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join(app.filename()))
}

fn read(app: &AppHandle) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path(app)?).ok()?).ok()
}

fn seen_in(saved: &Value) -> HashMap<String, Seen> {
    let seen = |window: &Value| {
        let frame = Frame {
            width: window["width"].as_u64()?.try_into().ok()?,
            height: window["height"].as_u64()?.try_into().ok()?,
            x: window["x"].as_i64()?.try_into().ok()?,
            y: window["y"].as_i64()?.try_into().ok()?,
        };
        Some(Seen { frame, fullscreen: window["fullscreen"].as_bool()? })
    };
    let windows = saved.as_object().into_iter().flatten();
    windows.filter_map(|(label, window)| Some((label.clone(), seen(window)?))).collect()
}

/// Records which windows are full screen, and the frames those had before.
fn correct(saved: &mut Value, seen: &HashMap<String, Seen>) {
    for (label, window) in saved.as_object_mut().into_iter().flatten() {
        let Some(Seen { frame, fullscreen }) = seen.get(label) else { continue };
        window["fullscreen"] = json!(fullscreen);
        if *fullscreen {
            window["width"] = json!(frame.width);
            window["height"] = json!(frame.height);
            window["x"] = json!(frame.x);
            window["y"] = json!(frame.y);
            // A full screen window can count as maximized, and restoring that
            // would enlarge it again.
            window["maximized"] = json!(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(width: u32, x: i32, maximized: bool, fullscreen: bool) -> Value {
        json!({
            "width": width, "height": 500, "x": x, "y": 60, "prev_x": 0, "prev_y": 0,
            "maximized": maximized, "visible": true, "decorated": true, "fullscreen": fullscreen,
        })
    }

    #[test]
    fn full_screen_windows_are_saved_with_their_earlier_frame() {
        let mut seen = seen_in(&json!({ "main": window(800, 60, false, false) }));
        seen.get_mut("main").unwrap().fullscreen = true;
        // The plugin doesn't record full screen.
        let mut saved = json!({ "main": window(1920, 0, true, false) });
        correct(&mut saved, &seen);
        assert_eq!(saved, json!({ "main": window(800, 60, false, true) }));
        assert_eq!(seen_in(&saved), seen);
    }

    #[test]
    fn other_windows_keep_what_the_plugin_saved() {
        // It left full screen, which the plugin still has from last time.
        let seen = seen_in(&json!({ "main": window(700, 10, false, false) }));
        let mut saved = json!({ "main": window(720, 20, true, true), "new": window(500, 5, false, false) });
        correct(&mut saved, &seen);
        assert_eq!(saved, json!({ "main": window(720, 20, true, false), "new": window(500, 5, false, false) }));
        assert!(seen_in(&json!(["not a window state"])).is_empty());
    }
}
