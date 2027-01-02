use tauri::{
    menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder, HELP_SUBMENU_ID},
    AppHandle, Emitter, EventTarget, Manager, Runtime, WebviewWindow,
};

use rustynotes_common::folders;
use rustynotes_rich::options;

use crate::commands::config::ConfigState;
use crate::commands::window_mgmt::push_recent;

/// The ids of the Format menu start with this, before the name.
const FORMAT: &str = "format.";

/// Build the full application menu from the current config state.
pub fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    let config_state = app.state::<ConfigState>();
    let config = config_state.config.lock().unwrap();
    let recent_files = config.recent_files.clone();
    let recent_folders = config.recent_folders.clone();
    drop(config);

    // ── App menu (macOS only — shows as the application name) ─────────────
    let app_menu = SubmenuBuilder::new(app, "RustyNotes")
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        // Not the predefined Quit item: that one terminates the process
        // without giving windows a chance to save.
        .item(
            &MenuItemBuilder::with_id("app.quit", "Quit RustyNotes")
                .accelerator("CmdOrCtrl+Q")
                .build(app)?,
        )
        .build()?;

    // ── Open Recent submenu ───────────────────────────────────────────────
    let mut recent_builder = SubmenuBuilder::new(app, "Open Recent");

    if recent_files.is_empty() && recent_folders.is_empty() {
        // Show a single disabled placeholder so the submenu isn't empty
        recent_builder = recent_builder.item(
            &MenuItemBuilder::with_id("recent.empty", "No Recent Items")
                .enabled(false)
                .build(app)?,
        );
    } else {
        if !recent_files.is_empty() {
            recent_builder = recent_builder.item(
                &MenuItemBuilder::with_id("recent.header.files", "Recent Files")
                    .enabled(false)
                    .build(app)?,
            );
            for (i, path) in recent_files.iter().take(10).enumerate() {
                let label = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                let id = format!("recent.file:{i}");
                recent_builder = recent_builder.item(
                    &MenuItemBuilder::with_id(id, label)
                        .build(app)?,
                );
            }
        }

        if !recent_files.is_empty() && !recent_folders.is_empty() {
            recent_builder = recent_builder.separator();
        }

        if !recent_folders.is_empty() {
            recent_builder = recent_builder.item(
                &MenuItemBuilder::with_id("recent.header.folders", "Recent Folders")
                    .enabled(false)
                    .build(app)?,
            );
            for (i, folder) in recent_folders.iter().take(10).enumerate() {
                let label = std::path::Path::new(folder)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| folder.clone());
                let id = format!("recent.folder:{i}");
                recent_builder = recent_builder.item(
                    &MenuItemBuilder::with_id(id, label)
                        .build(app)?,
                );
            }
        }

        recent_builder = recent_builder
            .separator()
            .item(
                &MenuItemBuilder::with_id("recent.clear", "Clear Recent")
                    .build(app)?,
            );
    }

    let open_recent = recent_builder.build()?;

    // ── File menu ─────────────────────────────────────────────────────────
    let file_menu = SubmenuBuilder::new(app, "File")
        .item(
            &MenuItemBuilder::with_id("file.new", "New File")
                .accelerator("CmdOrCtrl+N")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("file.new-tab", "New Tab")
                .accelerator("CmdOrCtrl+T")
                .build(app)?,
        )
        // Without their keys, which the page handles.
        .item(&MenuItemBuilder::with_id("file.daily", "Today's Note").build(app)?)
        .item(&MenuItemBuilder::with_id("file.template", "New from Template…").build(app)?)
        .item(
            &MenuItemBuilder::with_id("file.open-file", "Open File…")
                .accelerator("CmdOrCtrl+O")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("file.open-folder", "Open Folder…")
                .accelerator("CmdOrCtrl+Shift+O")
                .build(app)?,
        )
        .item(&MenuItemBuilder::with_id("file.add-folder", "Add Folder…").build(app)?)
        .item(&MenuItemBuilder::with_id("file.new-workspace", "New Workspace…").build(app)?)
        .separator()
        // Without its keys, which work in every app.
        .item(&MenuItemBuilder::with_id("file.capture", "Quick Capture").build(app)?)
        .separator()
        .item(&open_recent)
        .separator()
        .item(
            &MenuItemBuilder::with_id("file.save", "Save")
                .accelerator("CmdOrCtrl+S")
                .build(app)?,
        )
        // Without its keys, which the page handles.
        .item(&MenuItemBuilder::with_id("file.history", "Version History").build(app)?)
        .separator()
        .item(
            &MenuItemBuilder::with_id("file.export-word", "Export Word…")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("file.export", "Export HTML…")
                .build(app)?,
        )
        .separator()
        .item(
            &MenuItemBuilder::with_id("file.print", "Print…")
                .accelerator("CmdOrCtrl+P")
                .build(app)?,
        )
        .build()?;

    // ── Edit menu ─────────────────────────────────────────────────────────
    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(
            &MenuItemBuilder::with_id("edit.copy-markdown", "Copy as Markdown")
                .accelerator("CmdOrCtrl+Shift+C")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("edit.copy-linked", "Copy with Linked Notes")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("edit.copy-context", "Copy AI Context")
                .accelerator("CmdOrCtrl+Alt+Shift+C")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("edit.copy-formatted", "Copy Formatted")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("edit.copy-path", "Copy File Path")
                .build(app)?,
        )
        .build()?;

    // ── Format menu ───────────────────────────────────────────────────────
    // Without the keys, which the page handles.
    let mut format_menu = SubmenuBuilder::new(app, "Format");
    for group in options::GROUPS {
        let item = |choice: &options::Choice| MenuItemBuilder::with_id(format!("{FORMAT}{}", choice.name), choice.name).build(app);
        if ["Alerts", "Insert", "Block", options::TABLE_GROUP].contains(&group.title) {
            let mut submenu = SubmenuBuilder::new(app, group.title);
            for choice in group.choices {
                submenu = submenu.item(&item(choice)?);
            }
            format_menu = format_menu.item(&submenu.build()?);
        } else {
            for choice in group.choices {
                format_menu = format_menu.item(&item(choice)?);
            }
            format_menu = format_menu.separator();
        }
    }
    let format_menu = format_menu.build()?;

    // ── Window menu ───────────────────────────────────────────────────────
    let window_menu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .fullscreen()
        .separator()
        // Without its keys, which the page handles.
        .item(&MenuItemBuilder::with_id("window.focus", "Focus Mode").build(app)?)
        .item(&MenuItemBuilder::with_id("window.context", "AI Context").build(app)?)
        .item(&MenuItemBuilder::with_id("window.tasks", "Tasks").build(app)?)
        .item(&MenuItemBuilder::with_id("window.due", "Tasks Due Today").build(app)?)
        .item(&MenuItemBuilder::with_id("window.inbox", "Inbox").build(app)?)
        .separator()
        .item(
            &MenuItemBuilder::with_id("window.close-tab", "Close Tab")
                .accelerator("CmdOrCtrl+W")
                .build(app)?,
        )
        .item(
            &MenuItemBuilder::with_id("window.close", "Close Window")
                .accelerator("CmdOrCtrl+Shift+W")
                .build(app)?,
        )
        .build()?;

    // ── Help menu ─────────────────────────────────────────────────────────
    // macOS adds its menu search to the submenu with this ID.
    let help_menu = SubmenuBuilder::with_id(app, HELP_SUBMENU_ID, "Help")
        .item(
            &MenuItemBuilder::with_id("help.shortcuts", "Keyboard Shortcuts")
                .accelerator("CmdOrCtrl+Alt+/")
                .build(app)?,
        )
        .build()?;

    // ── Assemble top-level menu ───────────────────────────────────────────
    MenuBuilder::new(app)
        .item(&app_menu)
        .item(&file_menu)
        .item(&edit_menu)
        .item(&format_menu)
        .item(&window_menu)
        .item(&help_menu)
        .build()
}

fn focused_window(app: &AppHandle) -> Option<(String, WebviewWindow)> {
    app.webview_windows().into_iter().find(|(_, window)| window.is_focused().unwrap_or(false))
}

/// Send a document command to the focused window only. Broadcasting it would
/// save, clear or export the document in every open window.
fn emit_to_focused(app: &AppHandle, event: &str) {
    if let Some((label, _)) = focused_window(app) {
        let _ = app.emit_to(EventTarget::webview_window(label), event, ());
    }
}

/// Do what a menu item does, for the list of commands in the page. The page
/// does the rest of them itself.
#[tauri::command]
pub fn press_menu_item(app: AppHandle, window: WebviewWindow, id: &str) -> Result<(), String> {
    match id {
        // The system does these two when they are picked in the menu.
        "window.minimize" => window.minimize().map_err(|e| e.to_string()),
        "window.full-screen" => {
            let is_full = window.is_fullscreen().map_err(|e| e.to_string())?;
            window.set_fullscreen(!is_full).map_err(|e| e.to_string())
        }
        "window.close" => window.close().map_err(|e| e.to_string()),
        "file.capture" | "file.open-file" | "app.quit" => {
            handle_menu_event(&app, id);
            Ok(())
        }
        _ => Err(format!("No menu item {id}")),
    }
}

/// Dispatch a menu event by its string ID.
pub fn handle_menu_event(app: &AppHandle, id: &str) {
    if let Some(rest) = id.strip_prefix("recent.file:") {
        if let Ok(idx) = rest.parse::<usize>() {
            let config_state = app.state::<ConfigState>();
            let path = config_state
                .config
                .lock()
                .unwrap()
                .recent_files
                .get(idx)
                .cloned();
            if let Some(path) = path {
                let fw = app.state::<crate::commands::window_mgmt::FileWindows>();
                let cs = app.state::<ConfigState>();
                let _ = crate::commands::window_mgmt::open_file_in_new_window_inner(
                    app, path, &fw, &cs,
                );
            }
        }
        return;
    }

    if let Some(name) = id.strip_prefix(FORMAT) {
        if let Some((label, _)) = focused_window(app) {
            let _ = app.emit_to(EventTarget::webview_window(label), "menu:format", name);
        }
        return;
    }

    if let Some(rest) = id.strip_prefix("recent.folder:") {
        if let Ok(idx) = rest.parse::<usize>() {
            let config_state = app.state::<ConfigState>();
            let folder = config_state
                .config
                .lock()
                .unwrap()
                .recent_folders
                .get(idx)
                .cloned();
            if let Some(folder) = folder {
                if !crate::has_windows(app) {
                    let config_state = app.state::<ConfigState>();
                    {
                        let mut config = config_state.config.lock().unwrap();
                        config.folders = folders::open(&config.open_folders(), &folder);
                        push_recent(&mut config.recent_folders, folder, 10);
                    }
                    crate::show_main_if_none(app);
                    return;
                }
                let _ = app.emit(
                    "open-folder-with-file",
                    serde_json::json!({ "folder": folder, "file": "" }),
                );
            }
        }
        return;
    }

    // The app may still be there for quick capture only.
    if matches!(id, "file.new" | "file.new-tab" | "file.daily" | "file.template" | "file.open-folder" | "file.add-folder" | "file.new-workspace") && !crate::has_windows(app) {
        crate::show_main_if_none(app);
        return;
    }

    match id {
        "file.capture" => crate::capture::show(app),
        "file.new" => {
            emit_to_focused(app, "menu:new-file");
        }
        "file.daily" => {
            emit_to_focused(app, "menu:daily");
        }
        "file.template" => {
            emit_to_focused(app, "menu:template");
        }
        "file.open-file" => {
            let _ = crate::commands::window_mgmt::open_file_dialog(app.clone());
        }
        "file.open-folder" => {
            let _ = app.emit("menu:open-folder", ());
        }
        "file.add-folder" => {
            let _ = app.emit("menu:add-folder", ());
        }
        "file.new-workspace" => {
            let _ = app.emit("menu:new-workspace", ());
        }
        "file.new-tab" => {
            emit_to_focused(app, "menu:new-tab");
        }
        "window.close-tab" | "window.close" => {
            if crate::capture::is_focused(app) {
                crate::capture::dismiss(app);
                return;
            }
            let Some((label, window)) = focused_window(app) else { return };
            // The other windows have no tabs.
            if id == "window.close-tab" && label == "main" {
                emit_to_focused(app, "menu:close-tab");
            } else {
                let _ = window.close();
            }
        }
        "window.focus" => {
            emit_to_focused(app, "menu:focus-mode");
        }
        "window.context" => {
            emit_to_focused(app, "menu:context");
        }
        "window.tasks" => {
            emit_to_focused(app, "menu:tasks");
        }
        "window.due" => {
            emit_to_focused(app, "menu:due");
        }
        "window.inbox" => {
            emit_to_focused(app, "menu:inbox");
        }
        "file.save" => {
            emit_to_focused(app, "menu:save");
        }
        "file.history" => {
            emit_to_focused(app, "menu:history");
        }
        "file.export-word" => {
            emit_to_focused(app, "menu:export-word");
        }
        "file.export" => {
            emit_to_focused(app, "menu:export");
        }
        "file.print" => {
            emit_to_focused(app, "menu:print");
        }
        "edit.copy-markdown" => {
            emit_to_focused(app, "menu:copy-markdown");
        }
        "edit.copy-linked" => {
            emit_to_focused(app, "menu:copy-linked");
        }
        "edit.copy-context" => {
            emit_to_focused(app, "menu:copy-context");
        }
        "edit.copy-formatted" => {
            emit_to_focused(app, "menu:copy-formatted");
        }
        "edit.copy-path" => {
            emit_to_focused(app, "menu:copy-path");
        }
        "help.shortcuts" => {
            let _ = crate::commands::config::open_shortcuts(app.clone());
        }
        "app.quit" => {
            use crate::commands::unsaved::{blocks_exit, Exit};
            if !blocks_exit(app, Exit::Quit) {
                app.exit(0);
            }
        }
        "recent.clear" => {
            let config_state = app.state::<ConfigState>();
            {
                let mut config = config_state.config.lock().unwrap();
                config.recent_files.clear();
                config.recent_folders.clear();
                let _ = crate::config::save_config(&config);
                let _ = app.emit("config-changed", config.clone());
            }
            crate::remembered::forget();
            // Rebuild menu so Open Recent becomes empty
            if let Ok(new_menu) = build_menu(app) {
                let _ = app.set_menu(new_menu);
            }
        }
        _ => {}
    }
}
