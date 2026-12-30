//! Quick capture: a shortcut that works in every app opens a small window, and
//! what is typed there goes at the end of a note (see `capture_note.rs`).
//!
//! The window is made ahead of time, and only hidden after that, so it opens at
//! once and keeps what wasn't saved. Making it brings the app to the front on a
//! Mac, so that is done while the app is there already. On a Mac the page is shown
//! in a panel instead (see `capture_panel.rs`), and the app keeps running
//! without windows so that the shortcut goes on working.
//!
//! What is selected in the app in front comes along (see `selection.rs`), and
//! so does what that app hands over through the Services menu.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Duration;

use rustynotes_common::clip::{Clip, Grabbed};
use rustynotes_common::{Access, AppConfig};
use tauri::{AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::commands::config::ConfigState;
use crate::{capture_files, capture_note, config, images};

pub const LABEL: &str = capture_note::CAPTURE_WINDOW;
pub const WIDTH: f64 = 560.0;
pub const HEIGHT: f64 = 250.0;

#[derive(Default)]
pub struct Capture {
    /// Why the shortcut doesn't work, if it doesn't.
    problem: Mutex<Option<String>>,
    page: Mutex<Page>,
    /// What to show with the window, once it is there.
    grabbed: Mutex<Option<Grabbed>>,
    /// Reading what is selected.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    is_grabbing: AtomicBool,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Loading,
    /// To be shown once it has loaded.
    Wanted,
    Ready,
}

/// How long after the app came to the front to make the window, so that a
/// start isn't slower for it.
const AHEAD: Duration = Duration::from_secs(1);

fn config(app: &AppHandle) -> AppConfig {
    app.state::<ConfigState>().config.lock().unwrap().clone()
}

// ---- The shortcut ----

/// Call once, when the app starts.
pub fn start(app: &AppHandle) {
    let problem = register(app, &config(app).capture_shortcut).err();
    if let Some(problem) = &problem {
        eprintln!("quick capture: {problem}");
    }
    *app.state::<Capture>().problem.lock().unwrap() = problem;
}

/// Have this shortcut open the window, and no other one.
fn register(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| e.to_string())?;
    if shortcut.is_empty() {
        return Ok(());
    }
    let keys: Shortcut = shortcut.parse().map_err(|_| "This key can't be used".to_string())?;
    let pressed = |app: &AppHandle, _: &Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent| {
        if event.state == ShortcutState::Pressed {
            toggle(app);
        }
    };
    shortcuts.on_shortcut(keys, pressed).map_err(|e| {
        eprintln!("quick capture: {e}");
        "Another app uses this shortcut".to_string()
    })
}

/// Use another shortcut from now on, or none if it is blank. If that doesn't
/// work, the old one stays.
#[tauri::command]
pub fn set_capture_shortcut(app: AppHandle, shortcut: String) -> Result<(), String> {
    let mut config = config(&app);
    if let Err(e) = register(&app, &shortcut) {
        let _ = register(&app, &config.capture_shortcut);
        return Err(e);
    }
    *app.state::<Capture>().problem.lock().unwrap() = None;
    config.capture_shortcut = shortcut;
    config::save_config(&config)?;
    *app.state::<ConfigState>().config.lock().unwrap() = config.clone();
    let _ = app.emit("config-changed", config);
    Ok(())
}

/// Whether the app stays when its last window is closed. Mac apps can, as
/// their icon in the Dock brings them back.
pub fn keeps_running(app: &AppHandle) -> bool {
    cfg!(target_os = "macos") && !config(app).capture_shortcut.is_empty()
}

/// The hidden window doesn't keep the app running on its own.
pub fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let app = window.app_handle();
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } if window.label() == LABEL => {
            api.prevent_close();
            dismiss(app);
        }
        tauri::WindowEvent::Focused(true) if window.label() != LABEL && app.get_webview_window(LABEL).is_none() => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(AHEAD);
                let _ = app.clone().run_on_main_thread(move || create_ahead(&app));
            });
        }
        tauri::WindowEvent::Destroyed => {
            let others = app.webview_windows();
            let is_last = others.keys().all(|label| label == LABEL || label == window.label());
            if is_last && others.contains_key(LABEL) && !keeps_running(app) {
                app.exit(0);
            }
        }
        _ => {}
    }
}

// ---- The window ----

fn toggle(app: &AppHandle) {
    if is_focused(app) {
        dismiss(app);
    } else {
        grab_and_show(app);
    }
}

/// Open the window with what is selected in the app in front. That has to be
/// read before, as the window takes the keyboard.
#[cfg(target_os = "macos")]
fn grab_and_show(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    let is_grabbing = &app.state::<Capture>().is_grabbing;
    if !config(app).capture_selection || !crate::selection::is_allowed() {
        return show(app);
    }
    if is_grabbing.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let grabbed = crate::selection::grab(&app);
        app.state::<Capture>().is_grabbing.store(false, Ordering::Release);
        let _ = app.clone().run_on_main_thread(move || show_with(&app, grabbed));
    });
}

#[cfg(not(target_os = "macos"))]
fn grab_and_show(app: &AppHandle) {
    show(app);
}

/// Call on the main thread.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn show_with(app: &AppHandle, new: Grabbed) {
    {
        let capture = app.state::<Capture>();
        let mut grabbed = capture.grabbed.lock().unwrap();
        let grabbed = grabbed.get_or_insert_default();
        grabbed.clips.extend(new.clips);
        grabbed.page = new.page;
    }
    show(app);
}

/// Call on the main thread, as for the ones below.
pub fn show(app: &AppHandle) {
    let window = app.get_webview_window(LABEL).or_else(|| create(app));
    let Some(window) = window else { return };
    {
        let capture = app.state::<Capture>();
        let mut page = capture.page.lock().unwrap();
        if *page != Page::Ready {
            *page = Page::Wanted;
            return;
        }
    }
    #[cfg(target_os = "macos")]
    crate::capture_panel::show(&window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window.show();
        let _ = window.set_focus();
    }
    let grabbed = app.state::<Capture>().grabbed.lock().unwrap().take().unwrap_or_default();
    let _ = window.emit_to(EventTarget::webview_window(LABEL), "capture-shown", grabbed);
}

fn create_ahead(app: &AppHandle) {
    let windows = app.webview_windows();
    let is_in_front = windows.values().any(|window| window.is_focused().unwrap_or(false));
    if is_in_front && !windows.contains_key(LABEL) && !config(app).capture_shortcut.is_empty() {
        create(app);
    }
}

/// The app has just started without windows of its own. This way the window
/// isn't in the way when it is first needed.
pub fn create_in_background(app: &AppHandle) {
    create(app);
    #[cfg(target_os = "macos")]
    crate::capture_panel::give_way();
}

fn create(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(drafts) = capture_files::drafts() {
        // The page shows the pictures in there.
        let _ = app.asset_protocol_scope().allow_directory(drafts, false);
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("/capture".into()))
        .title("Quick Capture")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .center()
        .visible(false)
        .focused(false)
        .build();
    let window = window.inspect_err(|e| eprintln!("quick capture: {e}")).ok()?;
    crate::attach_drop_handler(&window);
    Some(window)
}

/// Files were dropped on the window.
pub fn dropped(app: &AppHandle, paths: &[PathBuf]) {
    let clips = paths.iter().filter_map(|path| picture_clip(path)).map(|clip| Clip { added: true, ..clip });
    let grabbed = Grabbed { clips: clips.collect(), page: None };
    let _ = app.emit_to(EventTarget::webview_window(LABEL), "capture-added", grabbed);
}

/// The picture in the file at `path`, if it is one.
pub fn picture_clip(path: &Path) -> Option<Clip> {
    if !images::is_image(path) {
        return None;
    }
    let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let bytes = fs::read(path).ok()?;
    let picture = capture_files::draft(&part(path.file_stem()), &part(path.extension()).to_lowercase(), &bytes);
    Some(Clip { picture: Some(picture.inspect_err(|e| eprintln!("quick capture: {e}")).ok()?), ..Default::default() })
}

/// The person closed the window without its page knowing.
pub fn dismiss(app: &AppHandle) {
    hide(app);
    let _ = app.emit_to(EventTarget::webview_window(LABEL), "capture-dismissed", ());
}

/// The app that was in front gets the keyboard back.
pub fn hide(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::capture_panel::hide();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

pub fn is_focused(app: &AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::capture_panel::is_focused()
    }
    #[cfg(not(target_os = "macos"))]
    app.get_webview_window(LABEL).is_some_and(|window| window.is_focused().unwrap_or(false))
}

/// `pictures` are the ones that the page still has from last time.
#[tauri::command]
pub fn capture_ready(app: AppHandle, mut pictures: Vec<String>) {
    if let Some(grabbed) = &*app.state::<Capture>().grabbed.lock().unwrap() {
        pictures.extend(grabbed.clips.iter().filter_map(|clip| Some(clip.picture.as_ref()?.path.clone())));
    }
    capture_files::keep_only(&pictures);
    let page = std::mem::replace(&mut *app.state::<Capture>().page.lock().unwrap(), Page::Ready);
    if page == Page::Wanted {
        show(&app);
    }
}

#[tauri::command]
pub fn hide_capture(app: AppHandle) {
    hide(&app);
}

/// Whether the window starts with what is selected.
pub fn selection(app: &AppHandle) -> Access {
    #[cfg(target_os = "macos")]
    return match (config(app).capture_selection, crate::selection::is_allowed()) {
        (false, _) => Access::Off,
        (true, false) => Access::Blocked,
        (true, true) => Access::On,
    };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Access::Unavailable
    }
}

/// Have macOS ask to let the app read what is selected.
#[tauri::command]
pub fn allow_selection() {
    #[cfg(target_os = "macos")]
    crate::selection::ask();
}

/// Why the shortcut doesn't work, if it doesn't.
pub fn problem(app: &AppHandle) -> Option<String> {
    app.state::<Capture>().problem.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_read_as_the_settings_write_it() {
        for keys in [rustynotes_common::default_capture_shortcut().as_str(), "Alt+Space", "Ctrl+Shift+F5"] {
            assert!(keys.parse::<Shortcut>().is_ok(), "{keys}");
        }
    }
}
