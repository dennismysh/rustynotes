//! File save logic — perform_save, keyboard shortcuts, auto-save timer,
//! focus-loss handler, and the guard that protects unsaved edits.

use leptos::prelude::*;
use rustynotes_common::{EditorMode, NavMode, SaveMode, WriteOutcome};
use wasm_bindgen::prelude::*;
use web_sys::KeyboardEvent;

use crate::components::navigation::panel;
use crate::components::{find_bar, focus, note_panel};
use crate::state::{AppState, PendingAction, Place, SaveStatus};
use crate::tauri_ipc::{self, StartInfo};

// ---------------------------------------------------------------------------
// Core save function
// ---------------------------------------------------------------------------

/// Save the current editor content to disk. If no file path is set (new file),
/// opens a save dialog first.
///
/// Returns true only if everything in the editor is now on disk. Callers must
/// not replace or close the document when this returns false.
pub async fn perform_save(state: &AppState) -> bool {
    // One save at a time: an overlapping one would compare against outdated
    // `disk_content` and report a false conflict.
    while state.save_in_flight.get_untracked() {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    state.save_in_flight.set(true);
    let saved = write_document(state).await;
    state.save_in_flight.set(false);
    saved
}

async fn write_document(state: &AppState) -> bool {
    let original_path = state.active_file_path.get_untracked();

    let path = match original_path.clone() {
        Some(p) => p,
        None => {
            // New file — open save dialog
            match tauri_ipc::save_file_dialog("Untitled.md").await {
                Ok(Some(p)) => p,
                Ok(None) => return false, // user cancelled
                Err(e) => {
                    state.save_status.set(SaveStatus::Error(e));
                    return false;
                }
            }
        }
    };
    // For a new file the save dialog has already confirmed any overwrite.
    let expected = if original_path.is_some() {
        state.disk_content.get_untracked()
    } else {
        None
    };
    let content = state.active_file_content.get_untracked();

    state.save_status.set(SaveStatus::Saving);

    let result = tauri_ipc::write_file(&path, &content, expected.as_deref()).await;

    // Another document replaced this one meanwhile, so its state is not ours to
    // touch. Every switch goes through `guard`, which settled the old edits.
    if state.active_file_path.get_untracked() != original_path {
        return !state.is_dirty.get_untracked();
    }

    match result {
        Ok(WriteOutcome::Saved) => {
            if original_path.is_none() {
                state.active_file_path.set(Some(path));
            }
            // Edits typed while the write was running are not on disk yet.
            let up_to_date = state.active_file_content.with_untracked(|c| *c == content);
            state.disk_content.set(Some(content));
            state.disk_conflict.set(false);
            state.is_dirty.set(!up_to_date);
            state.save_status.set(SaveStatus::Saved);
            up_to_date
        }
        Ok(WriteOutcome::Conflict) => {
            state.disk_conflict.set(true);
            state.show_conflict_prompt.set(true);
            state.save_status.set(SaveStatus::Error(
                "This file was changed by another program".into(),
            ));
            false
        }
        Err(e) => {
            state
                .save_status
                .set(SaveStatus::Error(format!("Could not save: {e}")));
            false
        }
    }
}

/// Resolve a conflict by keeping the editor's version.
pub async fn overwrite_disk_version(state: &AppState) {
    state.show_conflict_prompt.set(false);
    state.disk_content.set(None);
    perform_save(state).await;
}

/// Resolve a conflict by dropping the editor's version.
pub fn reload_disk_version(state: &AppState) {
    state.show_conflict_prompt.set(false);
    if let Some(path) = state.active_file_path.get_untracked() {
        load_file(state, path, true);
    }
}

/// Whether auto-save may write right now. It never opens dialogs, and it
/// waits while the user is deciding what to do with their edits.
fn can_auto_save(state: &AppState) -> bool {
    state.is_dirty.get_untracked()
        && state.active_file_path.get_untracked().is_some()
        && !state.save_in_flight.get_untracked()
        && !state.disk_conflict.get_untracked()
        && state.pending_action.get_untracked().is_none()
}

// ---------------------------------------------------------------------------
// Save handlers (keyboard, auto-save, focus loss)
// ---------------------------------------------------------------------------

/// Initialize all save-related event handlers. Call once at app mount.
pub fn init_save_handlers(state: &AppState) {
    init_keyboard_shortcuts(state);
    crate::components::navigation::init_match_keys(state);
    crate::components::editor::pictures::init_drop(state);
    init_menu_listeners(state);
    init_dirty_reporting(state);
    init_external_change_reload(state);
    init_auto_save(state);
    init_focus_loss_save(state);
}

fn init_menu_listeners(state: &AppState) {
    // menu:save → perform_save
    let state_save = state.clone();
    tauri_ipc::listen_window_event("menu:save", move || {
        let state = state_save.clone();
        leptos::task::spawn_local(async move {
            perform_save(&state).await;
        });
    });

    let state_focus = *state;
    tauri_ipc::listen_window_event("menu:focus-mode", move || focus::toggle(&state_focus));

    let state_new = *state;
    tauri_ipc::listen_window_event("menu:new-file", move || {
        guard(&state_new, PendingAction::NewFile);
    });
}

/// Keep the backend informed about unsaved edits, and react when it refuses
/// to close this window because of them.
fn init_dirty_reporting(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_window_event("close-blocked", move || {
        guard(&state, PendingAction::CloseWindow);
    });

    Effect::new(move |previous: Option<bool>| {
        let dirty = state.is_dirty.get();
        if previous != Some(dirty) {
            leptos::task::spawn_local(async move {
                if let Err(e) = tauri_ipc::set_window_dirty(dirty).await {
                    web_sys::console::error_1(&format!("set_window_dirty: {e}").into());
                }
            });
        }
        dirty
    });
}

fn init_external_change_reload(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_file_changed(move |paths| reload_if_changed(&state, &paths));
}

/// The DOM id of the search box, in the sidebar or breadcrumb menu.
pub const FILTER_INPUT_ID: &str = "file-filter";

/// Show the search box of the current navigation style.
pub fn open_file_filter(state: &AppState) {
    if state.nav_mode.get_untracked() != NavMode::Breadcrumb {
        panel::set_hidden(state, false);
    }
    state.show_search.set(true);
    focus_filter_input();
}

/// Focus the search box once it has rendered.
pub fn focus_filter_input() {
    gloo_timers::callback::Timeout::new(0, || {
        let input = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(FILTER_INPUT_ID))
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok());
        if let Some(input) = input {
            let _ = input.focus();
        }
    })
    .forget();
}

fn init_keyboard_shortcuts(state: &AppState) {
    let state = state.clone();
    let mac = tauri_ipc::is_mac();

    let handler = Closure::<dyn Fn(web_sys::Event)>::new(move |ev: web_sys::Event| {
        let Ok(ke) = ev.dyn_into::<KeyboardEvent>() else { return };
        let modifier = if mac { ke.meta_key() } else { ke.ctrl_key() };
        if !modifier {
            return;
        }

        // Shift+digit: navigation style. Match on the physical key, since
        // Shift changes `key()` ("!" instead of "1").
        if ke.shift_key() && !ke.alt_key() && ke.code() == "KeyF" {
            ke.prevent_default();
            focus::toggle(&state);
            return;
        }
        if ke.shift_key() {
            let nav = match ke.code().as_str() {
                "Digit1" => Some(NavMode::Sidebar),
                "Digit2" => Some(NavMode::Miller),
                "Digit3" => Some(NavMode::Breadcrumb),
                _ => None,
            };
            if let Some(nav) = nav {
                ke.prevent_default();
                state.nav_mode.set(nav);
                panel::set_hidden(&state, false);
            }
            return;
        }

        // Alt changes what the key types.
        if ke.alt_key() && ke.code() == "KeyO" {
            ke.prevent_default();
            note_panel::toggle(&state);
            return;
        }

        // Alt is part of typing a backslash on some keyboards, so not with Alt.
        if !ke.alt_key() && (ke.key() == "\\" || ke.code() == "Backslash") {
            ke.prevent_default();
            panel::toggle(&state);
            return;
        }

        match ke.key().to_lowercase().as_str() {
            "1" => {
                ke.prevent_default();
                state.editor_mode.set(EditorMode::Source);
            }
            "2" => {
                ke.prevent_default();
                state.editor_mode.set(EditorMode::Wysiwyg);
            }
            "3" => {
                ke.prevent_default();
                state.editor_mode.set(EditorMode::Split);
            }
            "4" => {
                ke.prevent_default();
                state.editor_mode.set(EditorMode::Preview);
            }
            "f" if !ke.alt_key() && find_bar::open(&state) => ke.prevent_default(),
            // Search: only meaningful with a folder open.
            "k" if state.current_folder.get_untracked().is_some() => {
                ke.prevent_default();
                open_file_filter(&state);
            }
            _ => {}
        }
    });

    if let Some(window) = web_sys::window() {
        let _ = window.add_event_listener_with_callback(
            "keydown",
            handler.as_ref().unchecked_ref(),
        );
    }
    handler.forget();
}

fn init_auto_save(state: &AppState) {
    let state = state.clone();

    // Reactive effect: when config changes, (re)start or stop the auto-save timer.
    Effect::new(move |prev_handle: Option<Option<gloo_timers::callback::Interval>>| {
        // Drop previous interval if any
        drop(prev_handle.flatten());

        let config = state.app_config.get();
        let Some(config) = config else {
            return None;
        };

        if config.save_mode != SaveMode::AfterDelay {
            return None;
        }

        let delay = config.auto_save_delay_ms.max(200); // floor at 200ms
        let state = state.clone();

        let interval = gloo_timers::callback::Interval::new(delay as u32, move || {
            if can_auto_save(&state) {
                let state = state.clone();
                leptos::task::spawn_local(async move {
                    perform_save(&state).await;
                });
            }
        });

        Some(interval)
    });
}

fn init_focus_loss_save(state: &AppState) {
    let state = state.clone();

    let handler = Closure::<dyn Fn()>::new(move || {
        let config = state.app_config.get_untracked();
        let is_focus_mode = config
            .as_ref()
            .map(|c| c.save_mode == SaveMode::OnFocusLoss)
            .unwrap_or(false);

        if !is_focus_mode || !can_auto_save(&state) {
            return;
        }

        let state = state.clone();
        leptos::task::spawn_local(async move {
            perform_save(&state).await;
        });
    });

    // `visibilitychange` is not enough: it only fires once the window is fully
    // hidden, so switching to a smaller window would not save.
    if let Some(window) = web_sys::window() {
        let _ = window.add_event_listener_with_callback("blur", handler.as_ref().unchecked_ref());
    }
    handler.forget();
}

// ---------------------------------------------------------------------------
// Unsaved-edit guard and file loading
// ---------------------------------------------------------------------------

/// Run `action`, which replaces or closes the current document, without
/// losing unsaved edits.
///
/// - Not dirty: runs immediately.
/// - Auto-save modes: saves silently, then runs; prompts if the save fails.
/// - Manual mode, or a new file with no path yet: prompts.
pub fn guard(state: &AppState, action: PendingAction) {
    if !state.is_dirty.get_untracked() {
        run_action(state, action);
        return;
    }

    // An error from some earlier action would be misleading in this prompt.
    if !state.disk_conflict.get_untracked()
        && matches!(state.save_status.get_untracked(), SaveStatus::Error(_))
    {
        state.save_status.set(SaveStatus::Idle);
    }

    let auto_save = state
        .app_config
        .get_untracked()
        .is_some_and(|c| c.save_mode != SaveMode::Manual);

    if auto_save
        && state.active_file_path.get_untracked().is_some()
        && !state.disk_conflict.get_untracked()
    {
        let state = *state;
        leptos::task::spawn_local(async move {
            save_then_run(&state, action).await;
        });
    } else {
        state.pending_action.set(Some(action));
    }
}

/// Open the note that `place` is in, if it isn't open, and scroll to the place.
pub fn open_at(state: &AppState, place: Place) {
    guard_file_switch(state, place.path.clone());
    state.place.set(Some(place));
}

/// `guard` for opening another file. Nothing happens if it is already open.
pub fn guard_file_switch(state: &AppState, path: String) {
    state.place.set(None);
    if state.active_file_path.with_untracked(|p| p.as_ref() == Some(&path)) {
        state.opening_file.set(None);
        return;
    }
    guard(state, PendingAction::OpenFile(path));
}

/// Save, then run `action`. If the save does not complete, the document stays
/// open and the user is asked again (or shown the conflict prompt).
pub async fn save_then_run(state: &AppState, action: PendingAction) {
    if perform_save(state).await {
        run_action(state, action);
    } else if !state.show_conflict_prompt.get_untracked() {
        state.pending_action.set(Some(action));
    } else {
        // The conflict prompt takes over, and `action` is dropped.
        cancel_exit();
    }
}

/// Stop a quit or restart that was waiting for this window to close.
pub fn cancel_exit() {
    leptos::task::spawn_local(async {
        if let Err(e) = tauri_ipc::cancel_exit().await {
            web_sys::console::error_1(&format!("cancel_exit: {e}").into());
        }
    });
}

/// Run `action` now. Unsaved edits are discarded: call only when the document
/// is clean or the user chose to discard.
pub fn run_action(state: &AppState, action: PendingAction) {
    match action {
        PendingAction::OpenFile(path) => {
            // Edits present now were given up; ones typed later were not.
            let discard = state.is_dirty.get_untracked();
            load_file(state, path, discard);
        }
        PendingAction::NewFile => {
            state.opening_file.set(None);
            state.active_file_path.set(None);
            state.disk_content.set(None);
            state.disk_conflict.set(false);
            state.active_file_content.set(String::new());
            state.is_dirty.set(false);
            state.save_status.set(SaveStatus::Idle);
            state.rendered_html.set(String::new());
        }
        PendingAction::CloseWindow => {
            leptos::task::spawn_local(async move {
                // The backend refuses to close a window it believes is dirty.
                if let Err(e) = tauri_ipc::set_window_dirty(false).await {
                    web_sys::console::error_1(&format!("set_window_dirty: {e}").into());
                }
                tauri_ipc::close_current_window();
            });
        }
    }
}

/// Put freshly read file content into the editor as a clean document.
pub fn show_document(state: &AppState, path: String, content: String) {
    state.active_file_path.set(Some(path));
    state.disk_content.set(Some(content.clone()));
    state.disk_conflict.set(false);
    state.active_file_content.set(content);
    state.is_dirty.set(false);
    state.save_status.set(SaveStatus::Idle);
}

/// Load a file by path into the editor state. The current document stays in
/// place until the new one has been read, so a failed read changes nothing.
///
/// `discard` drops unsaved edits; otherwise, edits typed while the file was
/// being read bring up the save prompt. If another file is picked meanwhile,
/// that one wins.
fn load_file(state: &AppState, path: String, discard: bool) {
    let state = *state;
    state.opening_file.set(Some(path.clone()));
    leptos::task::spawn_local(async move {
        let result = tauri_ipc::read_file(&path).await;
        if state.opening_file.with_untracked(|p| p.as_ref() != Some(&path)) {
            return;
        }
        match result {
            Ok(_) if !discard && state.is_dirty.get_untracked() => {
                state.pending_action.set(Some(PendingAction::OpenFile(path)));
            }
            Ok(content) => {
                show_document(&state, path, content);
                // Reset scroll position to top for the new file
                if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                    for selector in [".content-area", ".editor-container", ".preview-container"] {
                        if let Some(el) = doc.query_selector(selector).ok().flatten() {
                            el.set_scroll_top(0);
                        }
                    }
                }
            }
            Err(e) => {
                web_sys::console::error_1(&format!("Failed to read file: {e}").into());
                state
                    .save_status
                    .set(SaveStatus::Error(format!("Could not open {path}")));
            }
        }
        // Last, so that the mark in the file list goes straight to the new file.
        state.opening_file.set(None);
    });
}

/// Pick up a change another program made to the open file. With unsaved edits
/// this does nothing: the next save detects the conflict and asks.
fn reload_if_changed(state: &AppState, paths: &[String]) {
    let Some(path) = state.active_file_path.get_untracked() else {
        return;
    };
    if !paths.contains(&path) || state.is_dirty.get_untracked() {
        return;
    }
    let state = *state;
    leptos::task::spawn_local(async move {
        // A failed read means the file was deleted or moved; keep the text.
        let Ok(content) = tauri_ipc::read_file(&path).await else {
            return;
        };
        let unchanged = state
            .disk_content
            .with_untracked(|disk| disk.as_ref() == Some(&content));
        let still_open = state.active_file_path.get_untracked().as_ref() == Some(&path);
        if !unchanged
            && still_open
            && !state.is_dirty.get_untracked()
            && !state.save_in_flight.get_untracked()
        {
            show_document(&state, path, content);
        }
    });
}

/// Read the list of notes in the current folder.
async fn load_tree(state: &AppState) {
    let Some(folder) = state.current_folder.get_untracked() else { return };
    let read = state.tree_reads.get_untracked() + 1;
    state.tree_reads.set(read);
    let result = tauri_ipc::list_directory(&folder).await;
    if state.tree_reads.get_untracked() != read {
        return;
    }
    match result {
        // Most changes on disk leave the list as it is: don't redraw for those.
        Ok(tree) if state.file_tree.with_untracked(|old| *old == tree) => {}
        Ok(tree) => state.file_tree.set(tree),
        Err(e) => {
            web_sys::console::error_1(&format!("list_directory failed: {e}").into());
        }
    }
    state.tree_loaded.set(true);
}

/// Keep the list of notes up to date with the disk.
pub fn init_tree_refresh(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_window_event("tree-changed", move || {
        leptos::task::spawn_local(async move { load_tree(&state).await });
    });
}

/// Show the last folder and note as they were when the app was last used.
/// `open_folder` then brings both up to date.
pub fn show_remembered(state: &AppState, start: StartInfo) {
    let folder = start.config.recent_folders.first().cloned();
    if let Some(list) = start.list.filter(|list| folder.as_ref() == Some(&list.folder)) {
        state.current_folder.set(folder.clone());
        state.file_tree.set(list.notes);
        state.tree_loaded.set(true);
    }
    if let Some(note) = start.note {
        state.current_folder.set(folder);
        show_document(state, note.path, note.content);
    }
}

/// Remember which note is open, for the next start.
pub fn init_remember_note(state: &AppState) {
    let state = *state;
    Effect::new(move |previous: Option<Option<String>>| {
        let note = state.active_file_path.get();
        if let Some(path) = note.clone().filter(|_| previous.flatten() != note) {
            leptos::task::spawn_local(async move {
                if let Err(e) = tauri_ipc::remember_note(&path).await {
                    web_sys::console::error_1(&e.into());
                }
            });
        }
        note
    });
}

/// Open a folder: set it as current, load file tree, watch for changes,
/// and persist it to recent_folders in the config.
pub async fn open_folder(state: &AppState, folder: String) {
    if state.current_folder.with_untracked(|f| f.as_ref() != Some(&folder)) {
        state.tree_loaded.set(false);
        state.file_tree.set(Vec::new());
        state.expanded_folders.set(Default::default());
        state.current_folder.set(Some(folder.clone()));
    }
    // Watch first, so that no change can slip in between.
    if let Err(e) = tauri_ipc::watch_folder(&folder).await {
        web_sys::console::error_1(&format!("watch_folder failed: {e}").into());
    }
    // The open note may have changed before that, on a start.
    if let Some(note) = state.active_file_path.get_untracked() {
        reload_if_changed(state, &[note]);
    }
    load_tree(state).await;
    // Persist to recent_folders
    if let Some(mut config) = state.app_config.get_untracked() {
        // Nothing to save when it was the last one already, as on every start.
        if config.recent_folders.first() == Some(&folder) {
            return;
        }
        config.recent_folders.retain(|f| f != &folder);
        config.recent_folders.insert(0, folder);
        config.recent_folders.truncate(10);
        let _ = tauri_ipc::save_config_cmd(config).await;
    }
}
