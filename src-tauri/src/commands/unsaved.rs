//! Tracks which windows hold unsaved edits, so that closing a window,
//! quitting, or relaunching never silently discards them.
//!
//! The frontend reports changes through `set_window_dirty`. When something
//! would close a dirty window, the backend refuses and sends that window
//! `CLOSE_BLOCKED_EVENT`; the frontend then shows its save prompt and, once
//! the user decides, clears the flag and closes the window normally.
//!
//! A quit or restart held up this way is remembered and carried out once the
//! last window with unsaved edits has closed, unless the user cancels it.
//!
//! Phones end apps without asking, so there the page saves by itself.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use std::collections::HashSet;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, EventTarget, Manager};

const CLOSE_BLOCKED_EVENT: &str = "close-blocked";

/// A way of ending the process.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exit {
    Quit,
    Restart,
}

#[derive(Default)]
pub struct DirtyWindows {
    labels: Mutex<HashSet<String>>,
    /// The exit to carry out once no window has unsaved edits.
    held_exit: Mutex<Option<Exit>>,
}

impl DirtyWindows {
    pub fn set(&self, label: &str, dirty: bool) {
        let mut labels = self.labels.lock().unwrap();
        if dirty {
            // Someone who starts editing again no longer wants to quit.
            if labels.insert(label.to_string()) {
                self.cancel_exit();
            }
        } else {
            labels.remove(label);
        }
    }

    fn hold_exit(&self, exit: Exit) {
        *self.held_exit.lock().unwrap() = Some(exit);
    }

    pub fn cancel_exit(&self) {
        *self.held_exit.lock().unwrap() = None;
    }

    /// The held exit, if nothing stands in its way any more.
    fn take_ready_exit(&self) -> Option<Exit> {
        if self.is_empty() {
            self.held_exit.lock().unwrap().take()
        } else {
            None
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

/// The user backed out of a save prompt, so do not quit or restart.
#[tauri::command]
pub fn cancel_exit(state: tauri::State<DirtyWindows>) {
    state.cancel_exit();
}

/// Ask one window to show its save prompt.
#[cfg(desktop)]
fn prompt_window(app: &AppHandle, label: &str) {
    let _ = app.emit_to(
        EventTarget::webview_window(label),
        CLOSE_BLOCKED_EVENT,
        (),
    );
}

/// Window-event hook, registered for every window.
#[cfg(desktop)]
pub fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let dirty = window.state::<DirtyWindows>();
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            if dirty.contains(window.label()) {
                api.prevent_close();
                prompt_window(window.app_handle(), window.label());
            }
        }
        tauri::WindowEvent::Destroyed => {
            dirty.set(window.label(), false);
            match dirty.take_ready_exit() {
                Some(Exit::Quit) => window.app_handle().exit(0),
                Some(Exit::Restart) => {
                    if let Err(e) = super::update::restart() {
                        eprintln!("restart failed: {e}");
                    }
                }
                None => {}
            }
        }
        _ => {}
    }
}

/// Call before exiting the process. If any window has unsaved edits, brings
/// each one forward with its save prompt and returns true: do not exit. `exit`
/// then happens by itself once those windows have closed.
#[cfg(desktop)]
pub fn blocks_exit(app: &AppHandle, exit: Exit) -> bool {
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
    let blocked = !dirty.is_empty();
    if blocked {
        dirty.hold_exit(exit);
    }
    blocked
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
    fn held_exit_waits_for_every_dirty_window() {
        let dirty = DirtyWindows::default();
        dirty.set("main", true);
        dirty.set("file-1", true);
        dirty.hold_exit(Exit::Restart);

        dirty.set("main", false);
        assert_eq!(dirty.take_ready_exit(), None);

        dirty.set("file-1", false);
        assert_eq!(dirty.take_ready_exit(), Some(Exit::Restart));
        assert_eq!(dirty.take_ready_exit(), None);
    }

    #[test]
    fn closing_windows_does_not_exit_without_a_request() {
        let dirty = DirtyWindows::default();
        dirty.set("main", true);
        dirty.set("main", false);
        assert_eq!(dirty.take_ready_exit(), None);
    }

    #[test]
    fn cancelling_drops_the_held_exit() {
        let dirty = DirtyWindows::default();
        dirty.set("main", true);
        dirty.hold_exit(Exit::Quit);
        dirty.cancel_exit();
        dirty.set("main", false);
        assert_eq!(dirty.take_ready_exit(), None);
    }

    #[test]
    fn new_edits_drop_the_held_exit() {
        let dirty = DirtyWindows::default();
        dirty.set("main", true);
        dirty.hold_exit(Exit::Quit);

        // Reporting the same edits again changes nothing.
        dirty.set("main", true);
        assert_eq!(*dirty.held_exit.lock().unwrap(), Some(Exit::Quit));

        dirty.set("file-1", true);
        dirty.set("main", false);
        dirty.set("file-1", false);
        assert_eq!(dirty.take_ready_exit(), None);
    }

    #[test]
    fn clearing_an_unknown_window_is_harmless() {
        let dirty = DirtyWindows::default();
        dirty.set("never-seen", false);
        assert!(dirty.is_empty());
    }
}
