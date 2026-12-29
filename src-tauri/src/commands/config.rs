use crate::config::{self, AppConfig};
use rustynotes_common::{EditorMode, NavMode};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, EventTarget, Manager};

pub struct ConfigState {
    pub config: Mutex<AppConfig>,
}

#[tauri::command]
pub fn get_config(state: tauri::State<ConfigState>) -> AppConfig {
    let mut config = state.config.lock().unwrap();
    let changed = crate::commands::window_mgmt::prune_missing(&mut config.recent_files)
        | crate::commands::window_mgmt::prune_missing(&mut config.recent_folders);
    if changed {
        let _ = crate::config::save_config(&config);
    }
    config.clone()
}

#[tauri::command]
pub fn save_config_cmd(
    app: AppHandle,
    config_data: AppConfig,
    state: tauri::State<ConfigState>,
) -> Result<(), String> {
    config::save_config(&config_data)?;
    *state.config.lock().unwrap() = config_data.clone();
    let _ = app.emit("config-changed", config_data);
    if let Ok(new_menu) = crate::menu::build_menu(&app) {
        let _ = app.set_menu(new_menu);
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

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_at(&app, "/settings")
}

/// Open the settings window at the list of keyboard shortcuts.
#[tauri::command]
pub fn open_shortcuts(app: AppHandle) -> Result<(), String> {
    open_category(&app, "shortcuts")
}

#[tauri::command]
pub fn open_capture_settings(app: AppHandle) -> Result<(), String> {
    crate::capture::hide(&app);
    open_category(&app, "capture")
}

fn open_category(app: &AppHandle, category: &str) -> Result<(), String> {
    if app.get_webview_window("settings").is_some() {
        let _ = app.emit_to(EventTarget::webview_window("settings"), &format!("settings:{category}"), ());
    }
    open_settings_at(app, &format!("/settings?page={category}"))
}

/// Focus the settings window, or create it at `url`.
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
