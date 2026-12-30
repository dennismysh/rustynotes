use crate::commands::window_mgmt::{push_recent, RECENT_CAP};
use crate::config::{self, AppConfig};
use rustynotes_common::{EditorMode, NavMode, OpenFolder};
use std::path::Path;
use std::sync::Mutex;
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, Emitter, EventTarget};

pub struct ConfigState {
    pub config: Mutex<AppConfig>,
}

#[tauri::command]
pub fn get_config(state: tauri::State<ConfigState>) -> AppConfig {
    let mut config = state.config.lock().unwrap();
    let changed = crate::commands::window_mgmt::prune_missing(&mut config.recent_files)
        | crate::commands::window_mgmt::prune_missing(&mut config.recent_folders);
    // Several stay, as one can be on a disk that isn't connected. A single one
    // makes way for the folder before it.
    let is_gone = matches!(&config.folders[..], [only] if !Path::new(&only.path).is_dir());
    if is_gone {
        config.folders.clear();
    }
    if changed || is_gone {
        let _ = crate::config::save_config(&config);
    }
    config.clone()
}

#[tauri::command]
pub fn save_config_cmd(
    app: AppHandle,
    mut config_data: AppConfig,
    state: tauri::State<ConfigState>,
) -> Result<(), String> {
    {
        let mut config = state.config.lock().unwrap();
        // The window that saves this may have read them a while ago.
        config_data.folders = config.folders.clone();
        config_data.claude_folders = config.claude_folders.clone();
        config::save_config(&config_data)?;
        *config = config_data.clone();
    }
    let _ = app.emit("config-changed", config_data);
    update_menu(&app);
    Ok(())
}

/// Keep which folders are open. `opened` is the one that was opened just now.
#[tauri::command]
pub fn set_folders(
    app: AppHandle,
    folders: Vec<OpenFolder>,
    opened: Option<String>,
    state: tauri::State<ConfigState>,
) -> Result<(), String> {
    let is_recent_new;
    let config = {
        let mut config = state.config.lock().unwrap();
        config.folders = folders;
        is_recent_new = opened.is_some_and(|opened| push_recent(&mut config.recent_folders, opened, RECENT_CAP));
        config::save_config(&config)?;
        config.clone()
    };
    let _ = app.emit("config-changed", config);
    // As in `save_view`.
    let _ = app.emit_to(EventTarget::webview_window("settings"), "view-changed", ());
    if is_recent_new {
        update_menu(&app);
    }
    Ok(())
}

/// Keep how the main window shows notes and files, for the next start.
#[tauri::command]
pub fn save_view(
    app: AppHandle,
    editor_mode: EditorMode,
    nav_mode: NavMode,
    state: tauri::State<ConfigState>,
) -> Result<(), String> {
    {
        let mut config = state.config.lock().unwrap();
        config.editor_mode = editor_mode.to_string();
        config.nav_mode = nav_mode.to_string();
        config::save_config(&config)?;
    }
    // The settings window has its own copy of the config, and saves all of it.
    let _ = app.emit_to(EventTarget::webview_window("settings"), "view-changed", ());
    Ok(())
}

/// The menu lists the recent folders and files. Phones have none.
fn update_menu(app: &AppHandle) {
    #[cfg(desktop)]
    if let Ok(new_menu) = crate::menu::build_menu(app) {
        let _ = app.set_menu(new_menu);
    }
    #[cfg(mobile)]
    let _ = app;
}

/// Switch to another theme from the main window.
#[tauri::command]
pub fn set_theme(app: AppHandle, active: String, state: tauri::State<ConfigState>) -> Result<(), String> {
    let config = {
        let mut config = state.config.lock().unwrap();
        config.theme.active = active;
        config::save_config(&config)?;
        config.clone()
    };
    let _ = app.emit("config-changed", config);
    // As in `save_view`.
    let _ = app.emit_to(EventTarget::webview_window("settings"), "view-changed", ());
    Ok(())
}

#[cfg(desktop)]
#[tauri::command]
pub fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_at(&app, "/settings")
}

/// Open the settings window at the list of keyboard shortcuts.
#[cfg(desktop)]
#[tauri::command]
pub fn open_shortcuts(app: AppHandle) -> Result<(), String> {
    open_category(&app, "shortcuts")
}

#[cfg(desktop)]
#[tauri::command]
pub fn open_capture_settings(app: AppHandle) -> Result<(), String> {
    crate::capture::hide(&app);
    open_category(&app, "capture")
}

/// Open the settings window at what Claude may read.
#[cfg(desktop)]
#[tauri::command]
pub fn open_claude_settings(app: AppHandle) -> Result<(), String> {
    open_category(&app, "claude")
}

#[cfg(desktop)]
fn open_category(app: &AppHandle, category: &str) -> Result<(), String> {
    if app.get_webview_window("settings").is_some() {
        let _ = app.emit_to(EventTarget::webview_window("settings"), &format!("settings:{category}"), ());
    }
    open_settings_at(app, &format!("/settings?page={category}"))
}

/// Focus the settings window, or create it at `url`.
#[cfg(desktop)]
fn open_settings_at(app: &AppHandle, url: &str) -> Result<(), String> {
    use tauri::WebviewWindowBuilder;

    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.set_focus();
        return Ok(());
    }

    // Create new settings window
    let builder = WebviewWindowBuilder::new(app, "settings", tauri::WebviewUrl::App(url.into()))
        .title("Settings")
        .inner_size(700.0, 500.0)
        .min_inner_size(500.0, 350.0);
    let builder = crate::full_screen::place(app, "settings", builder);
    crate::window_frame::build(builder, crate::window_frame::SLIM_BAR_HEIGHT)
        .map_err(|e| e.to_string())?;

    Ok(())
}
