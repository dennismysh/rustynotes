#[cfg(desktop)]
mod capture;
mod capture_files;
mod capture_note;
mod clipboard;
#[cfg(target_os = "macos")]
mod capture_panel;
#[cfg(desktop)]
mod claude;
#[cfg(desktop)]
mod claude_setup;
mod commands;
mod config;
mod daily;
mod diagrams;
mod export;
mod fs_ops;
mod history;
#[cfg(desktop)]
mod full_screen;
mod images;
mod inbox;
#[cfg(desktop)]
mod login;
mod markdown_parser;
mod math;
#[cfg(desktop)]
mod menu;
mod note_files;
mod note_links;
mod paths;
#[cfg(any(mobile, test))]
mod phone;
#[cfg(desktop)]
mod print;
mod remembered;
mod sanitize;
mod search;
#[cfg(any(mobile, test))]
mod shared;
#[cfg(target_os = "macos")]
mod selection;
#[cfg(target_os = "macos")]
mod services;
mod tasks;
mod watcher;
mod workspaces;
#[cfg(desktop)]
mod window_frame;
#[cfg(desktop)]
mod updater;
#[cfg(desktop)]
mod binary_watcher;
#[cfg(target_os = "macos")]
mod macos_quit;

#[cfg(desktop)]
pub use claude::{serve as serve_claude, ARGUMENT as FOR_CLAUDE};

use std::sync::Mutex;
#[cfg(desktop)]
use tauri::{Emitter, Manager};

#[cfg(desktop)]
pub fn attach_drop_handler(window: &tauri::WebviewWindow) {
    let target = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) = event {
            dropped(&target, paths, *position);
        }
    });
}

#[cfg(desktop)]
#[derive(Clone, serde::Serialize)]
struct DroppedImages {
    paths: Vec<String>,
    /// Where on the page.
    x: f64,
    y: f64,
}

/// Files were dropped on `window`: pictures go in its note, and notes open.
#[cfg(desktop)]
pub fn dropped(window: &tauri::WebviewWindow, paths: &[std::path::PathBuf], at: tauri::PhysicalPosition<f64>) {
    if window.label() == capture::LABEL {
        return capture::dropped(window.app_handle(), paths);
    }
    let files = paths.iter().filter(|path| !path.is_dir()).take(10);
    let (pictures, others): (Vec<_>, Vec<_>) = files.partition(|path| images::is_image(path));
    if !pictures.is_empty() {
        let at = at.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
        let paths = pictures.iter().map(|path| path.to_string_lossy().into_owned()).collect();
        let _ = window.emit_to(window.label(), "images-dropped", DroppedImages { paths, x: at.x, y: at.y });
    }
    let app = window.app_handle();
    for path in others {
        let file_windows = app.state::<commands::window_mgmt::FileWindows>();
        let config_state = app.state::<commands::config::ConfigState>();
        let path = path.to_string_lossy().into_owned();
        let _ = commands::window_mgmt::open_file_in_new_window_inner(app, path, &file_windows, &config_state);
    }
}

struct WatcherState {
    _watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

#[tauri::command]
fn watch_folders(
    paths: Vec<String>,
    app_handle: tauri::AppHandle,
    state: tauri::State<WatcherState>,
) -> Result<(), String> {
    let watcher = watcher::start_watcher(app_handle, &paths)
        .map_err(|e| e.to_string())?;
    *state._watcher.lock().unwrap() = Some(watcher);
    history::folders_opened(&paths);
    Ok(())
}

/// Whether there is any window but that of quick capture, hidden or not.
#[cfg(desktop)]
fn has_windows(app: &tauri::AppHandle) -> bool {
    app.webview_windows().keys().any(|label| label != capture::LABEL)
}

#[cfg(desktop)]
fn show_main_if_none(app: &tauri::AppHandle) {
    if has_windows(app) {
        return;
    }
    match commands::window_mgmt::create_main_window(app) {
        Ok(main) => attach_drop_handler(&main),
        Err(e) => eprintln!("main window: {e}"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(WatcherState {
            _watcher: Mutex::new(None),
        })
        .manage(commands::unsaved::DirtyWindows::default())
        .invoke_handler(tauri::generate_handler![
            commands::fs::read_file,
            commands::fs::open_note,
            commands::fs::write_file,
            commands::fs::new_note,
            note_files::rename_note,
            note_files::new_folder,
            note_files::delete_folder,
            note_files::delete_note,
            note_files::deleted_notes,
            note_files::put_back_note,
            #[cfg(mobile)]
            shared::take_shared,
            #[cfg(target_os = "android")]
            shared::leave_app,
            commands::fs::set_unreviewed,
            commands::fs::note_versions,
            commands::fs::read_version,
            commands::fs::list_folders,
            commands::fs::remember_note,
            workspaces::save_workspaces,
            workspaces::notes_there,
            commands::fs::find_linked_note,
            commands::fs::notes_linking_to,
            commands::fs::search_notes,
            commands::fs::list_tasks,
            commands::fs::change_task,
            commands::fs::save_image,
            commands::fs::add_image,
            commands::config::get_config,
            commands::config::save_config_cmd,
            commands::config::save_view,
            commands::config::set_theme,
            commands::config::set_folders,
            #[cfg(desktop)]
            menu::press_menu_item,
            #[cfg(desktop)]
            commands::config::open_settings,
            #[cfg(desktop)]
            commands::config::open_shortcuts,
            #[cfg(desktop)]
            commands::config::open_capture_settings,
            #[cfg(desktop)]
            commands::config::open_claude_settings,
            #[cfg(desktop)]
            claude_setup::claude_info,
            #[cfg(desktop)]
            claude_setup::allow_claude,
            #[cfg(desktop)]
            claude_setup::connect_claude,
            #[cfg(desktop)]
            capture::capture_ready,
            capture_note::capture_info,
            capture_note::save_capture,
            #[cfg(desktop)]
            capture::hide_capture,
            capture_note::add_capture_picture,
            capture_note::forget_capture_picture,
            #[cfg(desktop)]
            capture::allow_selection,
            #[cfg(desktop)]
            capture::set_capture_shortcut,
            #[cfg(desktop)]
            login::open_at_login,
            #[cfg(desktop)]
            login::set_open_at_login,
            #[cfg(desktop)]
            login::show_login_items,
            daily::open_daily_note,
            daily::daily_info,
            daily::list_templates,
            daily::make_template,
            daily::fill_template,
            daily::new_from_template,
            inbox::read_inbox,
            inbox::file_capture,
            inbox::unfile_capture,
            commands::export::export_file,
            commands::export::pictures_to_draw,
            commands::export::export_word,
            commands::export::copy_markdown,
            commands::export::copy_with_linked_notes,
            commands::export::context_sizes,
            commands::export::copy_context,
            commands::export::context_links,
            commands::export::copy_formatted,
            commands::export::copy_text,
            #[cfg(desktop)]
            commands::export::print_window,
            commands::markdown::parse_markdown,
            commands::markdown::highlight_code,
            commands::markdown::draw_pieces,
            watch_folders,
            commands::unsaved::set_window_dirty,
            commands::unsaved::cancel_exit,
            #[cfg(desktop)]
            commands::update::check_for_update,
            #[cfg(desktop)]
            commands::update::apply_update,
            #[cfg(desktop)]
            commands::update::restart_after_update,
            #[cfg(desktop)]
            commands::update::get_update_status,
            #[cfg(desktop)]
            commands::update::get_current_version,
            #[cfg(desktop)]
            commands::update::dismiss_update,
            #[cfg(desktop)]
            commands::window_mgmt::open_file_in_new_window,
            #[cfg(desktop)]
            commands::window_mgmt::open_file_dialog,
            #[cfg(desktop)]
            commands::window_mgmt::open_folder_in_window,
        ]);
    #[cfg(desktop)]
    let builder = on_desktop(builder);
    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| phone::setup(app.handle()));
    builder
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            #[cfg(desktop)]
            on_event(app, &event);
            #[cfg(mobile)]
            let _ = (app, event);
        });
}

/// What only the app on a computer has: several windows, a menu, quick capture
/// from any app, and updates of its own.
#[cfg(desktop)]
fn on_desktop(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            for arg in argv.iter().skip(1) {
                if arg.starts_with('-') {
                    continue;
                }
                let path = arg.clone();
                let file_windows = app.state::<commands::window_mgmt::FileWindows>();
                let config_state = app.state::<commands::config::ConfigState>();
                let _ = commands::window_mgmt::open_file_in_new_window_inner(
                    app, path, &file_windows, &config_state,
                );
            }
            show_main_if_none(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(
            // Full screen is left to `full_screen.rs`.
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED
                        | tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .with_denylist(&[capture::LABEL])
                .build(),
        )
        .manage(capture::Capture::default())
        .manage(commands::config::ConfigState {
            config: Mutex::new(config::load_config()),
        })
        .manage(commands::update::UpdateState::new())
        .manage(commands::window_mgmt::FileWindows::new())
        .manage(full_screen::Windows::default())
        .on_window_event(commands::unsaved::handle_window_event)
        .on_window_event(full_screen::handle_window_event)
        .on_window_event(capture::handle_window_event)
        .setup(|app| {
            full_screen::load(app.handle());

            // Cold-launch CLI argument handling
            let startup_paths: Vec<String> = std::env::args()
                .skip(1)
                .filter(|a| !a.starts_with('-'))
                .collect();

            for path in startup_paths {
                let file_windows = app.state::<commands::window_mgmt::FileWindows>();
                let config_state = app.state::<commands::config::ConfigState>();
                let _ = commands::window_mgmt::open_file_in_new_window_inner(
                    app.handle(), path, &file_windows, &config_state,
                );
            }

            // No file to show, or none that could be opened
            let in_background = login::is_background_start() && capture::keeps_running(app.handle());
            if app.webview_windows().is_empty() && !in_background {
                let main = commands::window_mgmt::create_main_window(app.handle())?;
                attach_drop_handler(&main);
            }

            capture::start(app.handle());
            if app.webview_windows().is_empty() {
                capture::create_in_background(app.handle());
            }
            #[cfg(target_os = "macos")]
            services::install(app.handle());

            let app_handle = app.handle().clone();

            // Background update check on startup + periodic (every 6 hours)
            std::thread::spawn(move || {
                loop {
                    let update_state = app_handle.state::<commands::update::UpdateState>();
                    let config_state = app_handle.state::<commands::config::ConfigState>();

                    if let Ok(Some(info)) = commands::update::perform_check(&app_handle, &update_state) {
                        let dismissed = config_state
                            .config
                            .lock()
                            .unwrap()
                            .dismissed_version
                            .clone();

                        // Skip if user dismissed this version
                        let is_dismissed = dismissed.as_deref() == Some(info.version.as_str());

                        // Clear stale dismissed_version if a newer version appeared
                        if !is_dismissed && dismissed.is_some() {
                            let mut config = config_state.config.lock().unwrap();
                            config.dismissed_version = None;
                            let _ = crate::config::save_config(&config);
                        }

                        let auto_update = config_state.config.lock().unwrap().auto_update;

                        if auto_update && !is_dismissed {
                            commands::update::perform_install(&app_handle, &update_state, &info);
                        }
                    }

                    std::thread::sleep(std::time::Duration::from_secs(6 * 60 * 60));
                }
            });

            // Binary self-watch
            if let Some(mut watcher) = binary_watcher::BinaryWatcher::start() {
                let app_handle2 = app.handle().clone();
                std::thread::spawn(move || {
                    let mut relaunch_pending = false;
                    loop {
                        if watcher.poll() {
                            let update_state = app_handle2.state::<commands::update::UpdateState>();
                            let in_progress = *update_state.update_in_progress.lock().unwrap();
                            if !in_progress {
                                relaunch_pending = true;
                            }
                        }
                        // Exiting discards unsaved edits, so wait for a clean moment.
                        if relaunch_pending
                            && app_handle2.state::<commands::unsaved::DirtyWindows>().is_empty()
                        {
                            let _ = updater::relaunch(!has_windows(&app_handle2));
                            std::process::exit(0);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                });
            }

            #[cfg(target_os = "macos")]
            macos_quit::install(app.handle());

            // Native menu
            let app_menu = menu::build_menu(app.handle())?;
            app.set_menu(app_menu)?;

            let app_handle_menu = app.handle().clone();
            app.on_menu_event(move |_app, event| {
                menu::handle_menu_event(&app_handle_menu, event.id().0.as_str());
            });

            Ok(())
        })
}

#[cfg(desktop)]
fn on_event(app: &tauri::AppHandle, event: &tauri::RunEvent) {
    if let tauri::RunEvent::Exit = event {
        full_screen::save(app);
    }
    if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
        if capture::keeps_running(app) {
            api.prevent_exit();
        }
    }
    // A click on the Dock icon.
    #[cfg(target_os = "macos")]
    if let tauri::RunEvent::Reopen { .. } = event {
        show_main_if_none(app);
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if let tauri::RunEvent::Opened { urls } = event {
        for url in urls {
            if url.scheme() == "file" {
                if let Ok(path_buf) = url.to_file_path() {
                    let path = path_buf.to_string_lossy().into_owned();
                    let file_windows = app.state::<commands::window_mgmt::FileWindows>();
                    let config_state = app.state::<commands::config::ConfigState>();
                    let _ = commands::window_mgmt::open_file_in_new_window_inner(
                        app, path, &file_windows, &config_state,
                    );
                }
            }
        }
    }
}
