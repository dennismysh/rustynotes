//! Tracks which windows hold unsaved edits, so that closing a window,
//! quitting, or relaunching never silently discards them.
//!
//! The frontend reports changes through `set_window_dirty`. When something
//! would close a dirty window, the backend refuses and sends that window
//! `CLOSE_BLOCKED_EVENT`; the frontend then shows its save prompt and, once
//! the user decides, clears the flag and closes the window normally.

use std::collections::HashSet;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, EventTarget, Manager};

const CLOSE_BLOCKED_EVENT: &str = "close-blocked";

#[derive(Default)]
pub struct DirtyWindows {
    labels: Mutex<HashSet<String>>,
}

impl DirtyWindows {
    pub fn set(&self, label: &str, dirty: bool) {
        let mut labels = self.labels.lock().unwrap();
        if dirty {
            labels.insert(label.to_string());
        } else {
            labels.remove(label);
        }
    }

    pub fn contains(&self, label: &str) -> bool {
        self.labels.lock().unwrap().contains(label)
    }

    pub fn is_empty(&self) -> bool {
        self.labels.lock().unwrap().is_empty()
    }

    fn labels(&self) -> Vec<String> {
        self.labels.lock().unwrap().iter().cloned().collect()
    }
}

#[tauri::command]
pub fn set_window_dirty(
    window: tauri::WebviewWindow,
    dirty: bool,
    state: tauri::State<DirtyWindows>,
) {
    state.set(window.label(), dirty);
}

/// Ask one window to show its save prompt.
fn prompt_window(app: &AppHandle, label: &str) {
    let _ = app.emit_to(
        EventTarget::webview_window(label),
        CLOSE_BLOCKED_EVENT,
        (),
    );
}

/// Window-event hook, registered for every window.
pub fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let dirty = window.state::<DirtyWindows>();
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            if dirty.contains(window.label()) {
                api.prevent_close();
                prompt_window(window.app_handle(), window.label());
            }
        }
        tauri::WindowEvent::Destroyed => dirty.set(window.label(), false),
        _ => {}
    }
}

/// Call before exiting the process. If any window has unsaved edits, brings
/// each one forward with its save prompt and returns true: do not exit.
pub fn blocks_exit(app: &AppHandle) -> bool {
    let dirty = app.state::<DirtyWindows>();
    for label in dirty.labels() {
        match app.get_webview_window(&label) {
            Some(window) => {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
                prompt_window(app, &label);
            }
            // The window is gone, so there is nothing left to save.
            None => dirty.set(&label, false),
        }
    }
    !dirty.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_each_window_separately() {
        let dirty = DirtyWindows::default();
        assert!(dirty.is_empty());

        dirty.set("main", true);
        dirty.set("file-1", true);
        dirty.set("main", false);

        assert!(!dirty.contains("main"));
        assert!(dirty.contains("file-1"));
        assert!(!dirty.is_empty());
    }

    #[test]
    fn clearing_an_unknown_window_is_harmless() {
        let dirty = DirtyWindows::default();
        dirty.set("never-seen", false);
        assert!(dirty.is_empty());
    }
}
