//! File save logic — perform_save, keyboard shortcuts, auto-save timer,
//! focus-loss handler, and the guard that protects unsaved edits.

use leptos::prelude::*;
use rustynotes_common::{EditorMode, NavMode, OpenedNote, SaveMode, WriteOutcome};
use wasm_bindgen::prelude::*;
use web_sys::KeyboardEvent;

use crate::components::navigation::panel;
use crate::components::{find_bar, focus, note_panel};
use crate::{context_tray, daily, folders, history, inbox, phone, review, tasks, workspaces};
use crate::state::{AppState, PendingAction, Place, SaveStatus};
use crate::export::{count, notice};
use crate::tabs::{folder_name, Draft, Tab, Tabs};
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
    save_as(state, false).await
}

/// Save the note after going back to an earlier copy, which its history says.
pub async fn save_restored(state: &AppState) -> bool {
    save_as(state, true).await
}

async fn save_as(state: &AppState, restored: bool) -> bool {
    // One save at a time: an overlapping one would compare against outdated
    // `disk_content` and report a false conflict.
    while state.save_in_flight.get_untracked() {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    state.save_in_flight.set(true);
    let saved = write_document(state, restored).await;
    state.save_in_flight.set(false);
    saved
}

async fn write_document(state: &AppState, restored: bool) -> bool {
    let original_path = state.active_file_path.get_untracked();
    let tab = state.tabs.with_untracked(Tabs::current);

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

    let before = review::before_with(state, &path, &content);
    state.save_status.set(SaveStatus::Saving);

    let result = tauri_ipc::write_file(&path, &content, expected.as_deref(), before.as_deref(), restored).await;

    // Another document replaced this one meanwhile, so its state is not ours to
    // touch. Its edits were settled by `guard`, or are kept in their tab.
    if state.tabs.with_untracked(Tabs::current) != tab || state.active_file_path.get_untracked() != original_path {
        if let Ok(WriteOutcome::Saved) = result {
            review::edited(state, &path, &content);
            state.tabs.update(|tabs| tabs.saved(tab, path, &content));
        }
        return !state.is_dirty.get_untracked();
    }

    match result {
        Ok(WriteOutcome::Saved) => {
            if original_path.is_none() {
                set_path(state, Some(path));
            }
            if let Some(path) = state.active_file_path.get_untracked() {
                review::edited(state, &path, &content);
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
            // While they are being reviewed there is nothing to ask.
            state.show_conflict_prompt.set(!review::is_open(state));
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

/// Run `f`, which changes notes on disk, while nothing else is saved.
pub async fn alone<T>(state: &AppState, f: impl std::future::Future<Output = T>) -> T {
    while state.save_in_flight.get_untracked() {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    state.save_in_flight.set(true);
    let result = f.await;
    state.save_in_flight.set(false);
    result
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
        load_file(state, path, Load::Here { discard: true });
    }
}

/// Whether auto-save may write right now. It never opens dialogs, and it
/// waits while the user is deciding what to do with their edits.
pub fn can_auto_save(state: &AppState) -> bool {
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

    let state_history = *state;
    tauri_ipc::listen_window_event("menu:history", move || history::toggle(&state_history));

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
        let dirty = state.is_dirty.get() || state.tabs.with(|tabs| tabs.with_draft().is_some()) || state.workspaces.with_draft().is_some();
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
    tauri_ipc::listen_note_saved(move |path, content| review::saved_in_other_window(&state, &path, content));

    // Only the open folders are watched, and a file can be from anywhere.
    let look = Closure::<dyn Fn()>::new(move || {
        if let Some(path) = state.active_file_path.get_untracked() {
            reload_if_changed(&state, &[path]);
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.add_event_listener_with_callback("focus", look.as_ref().unchecked_ref());
    }
    look.forget();
}

/// The DOM id of the search box in the list of a phone, or in the breadcrumb menu.
pub const FILTER_INPUT_ID: &str = "file-filter";

/// Search the notes: over the window, or on a phone in the list.
pub fn open_search(state: &AppState) {
    if !untrack(|| state.has_folder()) {
        return;
    }
    state.show_search.set(true);
    if phone::is_phone() {
        focus_filter_input();
    }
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
        if ke.ctrl_key() && ke.code() == "Tab" {
            ke.prevent_default();
            step_tab(&state, !ke.shift_key());
            return;
        }
        if ke.ctrl_key() && ke.meta_key() && !ke.shift_key() && !ke.alt_key() {
            let place = ke.code().strip_prefix("Digit").and_then(|digit| digit.parse::<usize>().ok()?.checked_sub(1));
            if let Some(place) = place {
                ke.prevent_default();
                workspaces::switch_to_place(&state, place);
                return;
            }
        }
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
        if ke.shift_key() && !ke.alt_key() && ke.code() == "KeyH" {
            ke.prevent_default();
            history::toggle(&state);
            return;
        }
        if ke.shift_key() && !ke.alt_key() && ke.code() == "KeyD" {
            ke.prevent_default();
            daily::open(&state);
            return;
        }
        if ke.shift_key() && !ke.alt_key() && ke.code() == "KeyN" {
            ke.prevent_default();
            daily::pick_template(&state);
            return;
        }
        if ke.shift_key() && ke.alt_key() && ke.code() == "KeyT" {
            ke.prevent_default();
            tasks::toggle_due(&state);
            return;
        }
        if ke.shift_key() && !ke.alt_key() && matches!(ke.code().as_str(), "BracketLeft" | "BracketRight") {
            ke.prevent_default();
            step_tab(&state, ke.code() == "BracketRight");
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

        if ke.alt_key() && ke.code() == "KeyA" {
            ke.prevent_default();
            context_tray::toggle(&state);
            return;
        }

        if ke.alt_key() && ke.code() == "KeyT" {
            ke.prevent_default();
            tasks::toggle(&state);
            return;
        }

        if ke.alt_key() && ke.code() == "KeyI" {
            ke.prevent_default();
            inbox::toggle(&state);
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
            "k" => {
                ke.prevent_default();
                open_search(&state);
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
    // A stack keeps its notes.
    if action == PendingAction::NewFile && state.tabs.with_untracked(|tabs| tabs.current_stack().is_some()) {
        add_tab(state, false);
        return;
    }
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

    if saves_itself(state) {
        let state = *state;
        leptos::task::spawn_local(async move {
            save_then_run(&state, action).await;
        });
    } else {
        state.pending_action.set(Some(action));
    }
}

/// Whether the open note is one that is saved without asking.
pub fn saves_itself(state: &AppState) -> bool {
    let auto_save = state.app_config.get_untracked().is_some_and(|c| c.save_mode != SaveMode::Manual);
    auto_save && state.active_file_path.get_untracked().is_some() && !state.disk_conflict.get_untracked()
}

/// Open the note that `place` is in, if it isn't open, and scroll to the place.
pub fn open_at(state: &AppState, place: Place) {
    guard_file_switch(state, place.path.clone());
    state.place.set(Some(place));
}

/// `guard` for opening another file. One that has a tab is shown there, and a
/// click with Cmd opens a new tab. Nothing happens if it is already open.
pub fn guard_file_switch(state: &AppState, path: String) {
    open_file(state, path, asks_for_new_tab());
}

pub fn open_in_new_tab(state: &AppState, path: String) {
    open_file(state, path, true);
}

fn open_file(state: &AppState, path: String, new_tab: bool) {
    phone::show_note(state);
    state.place.set(None);
    state.ready_to_type.set(None);
    inbox::close(state);
    if state.active_file_path.with_untracked(|p| p.as_ref() == Some(&path)) {
        state.opening_file.set(None);
        return;
    }
    if let Some(id) = state.tabs.with_untracked(|tabs| tabs.with_path(&path)) {
        show_tab(state, id);
    } else if state.tabs.with_untracked(|tabs| tabs.current_stack().is_some())
        || new_tab && state.active_file_path.with_untracked(Option::is_some)
    {
        // What is in a stack stays there.
        leave_then(state, move |state| load_file(state, path, Load::NewTab));
    } else {
        guard(state, PendingAction::OpenFile(path));
    }
}

/// Whether what is being handled now is a click, or the Return key, with Cmd.
pub fn asks_for_new_tab() -> bool {
    let event = web_sys::window().map(|window| window.event());
    let Some(event) = event.filter(|event| !event.is_undefined()) else { return false };
    let mac = tauri_ipc::is_mac();
    if let Some(click) = event.dyn_ref::<web_sys::MouseEvent>() {
        return if mac { click.meta_key() } else { click.ctrl_key() };
    }
    event
        .dyn_ref::<KeyboardEvent>()
        .is_some_and(|key| key.key() == "Enter" && if mac { key.meta_key() } else { key.ctrl_key() })
}

// ---- Tabs ----

/// How many notes a folder can have to open all of them. More are of no use in
/// a bar.
const MOST_IN_STACK: usize = 100;

/// Run `then`, which leaves the current tab. A note that saves itself is saved
/// first. Edits that are still not on disk stay in their tab, so there is
/// nothing to ask.
fn leave_then(state: &AppState, then: impl FnOnce(&AppState) + 'static) {
    if !state.is_dirty.get_untracked() || !saves_itself(state) {
        return then(state);
    }
    let state = *state;
    leptos::task::spawn_local(async move {
        perform_save(&state).await;
        if !state.show_conflict_prompt.get_untracked() {
            then(&state);
        }
    });
}

/// Wait for a save that is going on, and save a note that saves itself. Says
/// whether the note can be left now.
pub async fn settle(state: &AppState) -> bool {
    if state.is_dirty.get_untracked() && saves_itself(state) {
        perform_save(state).await;
    }
    while state.save_in_flight.get_untracked() {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    !state.show_conflict_prompt.get_untracked()
}

/// Show the current tab of tabs that were just put in `state`. `note` is what
/// it has if it has no unsaved edits.
pub fn show_current(state: &AppState, note: Option<(String, OpenedNote)>) {
    let current = state.tabs.with_untracked(Tabs::current);
    let path = state.tabs.with_untracked(|tabs| tabs.get(current)?.path.clone());
    // Takes the edits.
    let draft = state.tabs.try_update(|tabs| tabs.go(current)).flatten();
    match (draft, note) {
        (Some(draft), _) => show_draft(state, path, draft),
        (None, Some((path, OpenedNote { content, before }))) => show_document(state, path, content, before),
        (None, None) => show_empty(state),
    }
    scroll_back(state);
}

/// What can be scrolled, one for each half of Split.
const SCROLLERS: [&str; 3] = [".rn-scroller", ".wysiwyg-editor", ".preview-container"];

/// Part of the note area.
fn in_note_area(selector: &str) -> Option<web_sys::Element> {
    let area = web_sys::window()?.document()?.query_selector(".content-area").ok()??;
    area.query_selector(selector).ok()?
}

/// Keep the open note's unsaved edits, and how far down it was, in its tab.
pub fn put_away(state: &AppState) {
    let draft = state.is_dirty.get_untracked().then(|| Draft {
        content: state.active_file_content.get_untracked(),
        disk_content: state.disk_content.get_untracked(),
        disk_conflict: state.disk_conflict.get_untracked(),
    });
    let tops = SCROLLERS.into_iter().filter_map(|name| Some((name, in_note_area(name)?.scroll_top())));
    let scrolled = (state.editor_mode.get_untracked(), tops.collect());
    state.tabs.update(|tabs| tabs.put_away(draft, Some(scrolled)));
}

/// Scroll to where the current tab was when it was left.
fn scroll_back(state: &AppState) {
    let state = *state;
    let id = state.tabs.with_untracked(Tabs::current);
    let scrolled = state.tabs.with_untracked(|tabs| tabs.get(id)?.scrolled.clone());
    let Some((mode, tops)) = scrolled.filter(|(mode, _)| *mode == state.editor_mode.get_untracked()) else { return };
    leptos::task::spawn_local(async move {
        // Preview gets its text later, and what Rich draws has its height later.
        for _ in 0..20 {
            gloo_timers::future::TimeoutFuture::new(16).await;
            let moved_on = state.tabs.with_untracked(Tabs::current) != id
                || state.editor_mode.get_untracked() != mode
                || state.place.with_untracked(Option::is_some);
            if moved_on {
                return;
            }
            let mut there = true;
            for (name, top) in &tops {
                let Some(scroller) = in_note_area(name) else { continue };
                if scroller.scroll_height() - scroller.client_height() < *top {
                    there = false;
                } else {
                    scroller.set_scroll_top(*top);
                }
            }
            if there {
                return;
            }
        }
    });
}

/// Show an open tab.
pub fn show_tab(state: &AppState, id: u32) {
    inbox::close(state);
    if state.tabs.with_untracked(Tabs::current) != id {
        leave_then(state, move |state| go_to_tab(state, id, false));
    }
}

pub fn step_tab(state: &AppState, forward: bool) {
    let id = state.tabs.with_untracked(|tabs| tabs.step(forward));
    state.place.set(None);
    show_tab(state, id);
}

/// Open an empty tab.
pub fn new_tab(state: &AppState) {
    add_tab(state, true);
}

fn add_tab(state: &AppState, start_page: bool) {
    leave_then(state, move |state| {
        put_away(state);
        state.tabs.update(Tabs::add);
        show_empty(state);
        state.start_page.set(start_page);
        // Ready for typing, once the start page is gone.
        request_animation_frame(focus_editor);
    });
}

/// Open all the notes in a folder, and in the folders in it, as a stack.
pub fn open_folder(state: &AppState, folder: String) {
    let notes = untrack(|| state.notes_in(&folder));
    let name = folder_name(&folder);
    if notes.is_empty() || notes.len() > MOST_IN_STACK {
        let (text, detail) = if notes.is_empty() {
            (format!("There are no notes in {name}"), String::new())
        } else {
            (format!("{} are too many", count(notes.len(), "note")), format!("A stack holds up to {MOST_IN_STACK}"))
        };
        state.notice.set(Some(notice(&text, &detail)));
        return;
    }
    if let [note] = &notes[..] {
        open_in_new_tab(state, note.clone());
        return;
    }
    inbox::close(state);
    state.place.set(None);
    state.ready_to_type.set(None);
    leave_then(state, move |state| {
        state.tabs.update(|tabs| tabs.stack_folder(&folder, &notes));
        // The note that is open stays, if it is one of them.
        let is_open = state.active_file_path.with_untracked(|open| open.as_ref().is_some_and(|open| notes.contains(open)));
        let first = state.tabs.with_untracked(|tabs| tabs.with_path(&notes[0]));
        if let Some(first) = first.filter(|_| !is_open) {
            go_to_tab(state, first, false);
        }
    });
}

/// Give the keyboard to the editor, if there is one.
pub fn focus_editor() {
    let editor = in_note_area(".rich-text, .rn-input").and_then(|editor| editor.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(editor) = editor {
        let _ = editor.focus();
    }
}

/// Close a tab, after asking about unsaved edits.
pub fn close_tab(state: &AppState, id: u32) {
    close_tabs(state, vec![id]);
}

/// Close tabs, asking about the unsaved edits in each.
pub fn close_tabs(state: &AppState, ids: Vec<u32>) {
    let ids = state.tabs.try_update(|tabs| tabs.remove_settled(ids)).unwrap_or_default();
    let current = state.tabs.with_untracked(Tabs::current);
    if ids.contains(&current) {
        guard(state, PendingAction::CloseTabs(ids));
    } else if let Some(first) = ids.first().copied() {
        // Show what the question is about.
        leave_then(state, move |state| {
            go_to_tab(state, first, false);
            guard(state, PendingAction::CloseTabs(ids));
        });
    }
}

/// Go to another tab, and with `close`, close the current one. Its edits are
/// then dropped.
fn go_to_tab(state: &AppState, id: u32, close: bool) {
    let tab = state.tabs.with_untracked(|tabs| tabs.get(id).cloned());
    match tab {
        Some(Tab { draft: Some(draft), path, .. }) => {
            state.opening_file.set(None);
            switch_tab(state, id, close);
            show_draft(state, path, draft);
            scroll_back(state);
        }
        Some(Tab { path: Some(path), .. }) => load_file(state, path, Load::Tab { id, close }),
        _ => {}
    }
}

/// The part of `go_to_tab` that is about the tabs, not the note.
fn switch_tab(state: &AppState, id: u32, close: bool) {
    if !close {
        put_away(state);
    }
    state.tabs.update(|tabs| {
        let left = tabs.current();
        tabs.go(id);
        if close {
            tabs.remove(left);
        }
    });
}

fn show_draft(state: &AppState, path: Option<String>, draft: Draft) {
    review::leave(state);
    show(state, path.clone(), draft.disk_content, draft.content);
    state.disk_conflict.set(draft.disk_conflict);
    state.is_dirty.set(true);
    if let Some(path) = path {
        reload_if_changed(state, &[path]);
    }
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
            load_file(state, path, Load::Here { discard });
        }
        PendingAction::NewFile => {
            show_empty(state);
            state.start_page.set(false);
            // Once the start page is gone.
            request_animation_frame(focus_editor);
        }
        PendingAction::CloseTabs(mut ids) => {
            let current = state.tabs.with_untracked(Tabs::current);
            // Another tab may have been picked while this one was being saved.
            if !ids.contains(&current) {
                return;
            }
            ids.retain(|id| *id != current);
            if let Some(next) = ids.first().copied() {
                // It has edits, so it shows at once.
                go_to_tab(state, next, true);
                guard(state, PendingAction::CloseTabs(ids));
                return;
            }
            match state.tabs.with_untracked(Tabs::neighbour) {
                Some(next) => go_to_tab(state, next, true),
                None => show_empty(state),
            }
        }
        PendingAction::CloseWindow => {
            // Ask about the other tabs too, one by one.
            if let Some(next) = state.tabs.with_untracked(Tabs::with_draft) {
                go_to_tab(state, next, state.is_dirty.get_untracked());
                guard(state, action);
                return;
            }
            // And about the ones in other workspaces.
            if let Some(other) = state.workspaces.with_draft() {
                // Those of this note were given up.
                state.is_dirty.set(false);
                let state = *state;
                leptos::task::spawn_local(async move {
                    if workspaces::go(&state, other).await {
                        guard(&state, action);
                    } else {
                        cancel_exit();
                    }
                });
                return;
            }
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
pub fn show_document(state: &AppState, path: String, content: String, before: Option<String>) {
    review::leave(state);
    review::read(state, &path, &content, before);
    show(state, Some(path), Some(content.clone()), content);
}

fn show_empty(state: &AppState) {
    review::leave(state);
    inbox::close(state);
    state.opening_file.set(None);
    show(state, None, None, String::new());
    state.start_page.set(true);
    state.rendered_html.set(String::new());
}

fn show(state: &AppState, path: Option<String>, disk_content: Option<String>, content: String) {
    set_path(state, path);
    state.disk_content.set(disk_content);
    state.disk_conflict.set(false);
    state.active_file_content.set(content);
    state.is_dirty.set(false);
    state.save_status.set(SaveStatus::Idle);
}

fn set_path(state: &AppState, path: Option<String>) {
    if state.active_file_path.with_untracked(|open| *open != path) {
        history::close(state);
    }
    state.tabs.update(|tabs| tabs.set_path(path.clone()));
    state.active_file_path.set(path);
}

/// Where a file that is being read will go.
#[derive(Clone, Copy)]
enum Load {
    /// In the current tab. `discard` drops unsaved edits; otherwise, edits
    /// typed while the file was being read bring up the save prompt.
    Here { discard: bool },
    NewTab,
    /// In its own tab. With `close`, the current one closes.
    Tab { id: u32, close: bool },
}

/// Load a file by path into the editor state. The current document stays in
/// place until the new one has been read, so a failed read changes nothing.
///
/// If another file is picked meanwhile, that one wins.
fn load_file(state: &AppState, path: String, to: Load) {
    let state = *state;
    state.opening_file.set(Some(path.clone()));
    leptos::task::spawn_local(async move {
        let result = tauri_ipc::open_note(&path).await;
        if state.opening_file.with_untracked(|p| p.as_ref() != Some(&path)) {
            return;
        }
        match result {
            Ok(_) if matches!(to, Load::Here { discard: false }) && state.is_dirty.get_untracked() => {
                state.pending_action.set(Some(PendingAction::OpenFile(path)));
            }
            Ok(OpenedNote { content, before }) => {
                match to {
                    Load::Here { .. } => {}
                    Load::NewTab => {
                        put_away(&state);
                        state.tabs.update(Tabs::add);
                    }
                    Load::Tab { id, close } => switch_tab(&state, id, close),
                }
                let typing = state.ready_to_type.get_untracked().filter(|(note, _)| *note == path);
                show_document(&state, path, content, before);
                // Reset scroll position to top for the new file
                if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                    for selector in [".content-area", ".editor-container", ".preview-container"] {
                        if let Some(el) = doc.query_selector(selector).ok().flatten() {
                            el.set_scroll_top(0);
                        }
                    }
                }
                if let Load::Tab { .. } = to {
                    scroll_back(&state);
                }
                if let Some((_, at_end)) = typing {
                    state.ready_to_type.set(None);
                    // Once the editor has it.
                    request_animation_frame(move || match state.editor.get_value() {
                        Some(editor) if at_end => (editor.write_at_end)(),
                        _ => focus_editor(),
                    });
                }
            }
            // The file has gone, so go on to the next tab.
            Err(_) if matches!(to, Load::Tab { close: true, .. }) => {
                let Load::Tab { id, .. } = to else { return };
                state.opening_file.set(None);
                state.tabs.update(|tabs| tabs.remove(id));
                let current = state.tabs.with_untracked(Tabs::current);
                run_action(&state, PendingAction::CloseTabs(vec![current]));
                return;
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
/// the note stays as it is, and `ReviewBar` offers to go through the changes.
pub fn reload_if_changed(state: &AppState, paths: &[String]) {
    let Some(path) = state.active_file_path.get_untracked() else {
        return;
    };
    if !paths.contains(&path) {
        return;
    }
    let state = *state;
    leptos::task::spawn_local(async move {
        let is_open = || state.active_file_path.with_untracked(|open| open.as_ref() == Some(&path));
        let content = loop {
            while state.save_in_flight.get_untracked() {
                gloo_timers::future::TimeoutFuture::new(20).await;
            }
            let disk = state.disk_content.get_untracked();
            // A failed read means the file was deleted or moved; keep the text.
            let Ok(content) = tauri_ipc::read_file(&path).await else { return };
            if !is_open() {
                return;
            }
            // Otherwise this could be from before our own save.
            if !state.save_in_flight.get_untracked() && state.disk_content.with_untracked(|now| *now == disk) {
                break content;
            }
        };
        if state.disk_content.with_untracked(|disk| disk.as_ref() == Some(&content)) {
            // The other program may have taken its change back.
            state.disk_conflict.set(false);
            review::close_if_held(&state);
        } else if !state.is_dirty.get_untracked() {
            let reviewing = review::is_open(&state);
            // It is known already, so what is up for review is too.
            show_document(&state, path, content, None);
            if reviewing {
                review::open(&state);
            }
        } else if state.active_file_content.with_untracked(|note| *note == content) {
            state.disk_content.set(Some(content));
            state.disk_conflict.set(false);
            state.is_dirty.set(false);
            review::close_if_held(&state);
        } else {
            state.disk_conflict.set(true);
            review::refresh(&state, &content);
        }
    });
}

/// Show the last folders and note as they were when the app was last used.
/// `folders::start` then brings both up to date.
pub fn show_remembered(state: &AppState, start: StartInfo) {
    let open = start.config.open_folders();
    let mut lists = start.lists;
    lists.retain(|list| open.iter().any(|folder| folder.path == list.folder));
    if start.note.is_some() || !lists.is_empty() {
        folders::show_remembered(state, open, lists);
    }
    if let Some(note) = start.note {
        state.tabs.set(Tabs::remembered(note.tabs, note.stacks, &note.path));
        show_document(state, note.path, note.content, note.before);
    }
}

/// Remember which notes are open, for the next start.
pub fn init_remember_note(state: &AppState) {
    let state = *state;
    let open = Memo::new(move |_| {
        let tabs = state.tabs.with(|tabs| (tabs.paths(), tabs.saved_stacks()));
        (state.workspaces.current(), state.active_file_path.get(), tabs)
    });
    // The workspace and its last note.
    Effect::new(move |last: Option<(u32, Option<String>)>| {
        let (workspace, path, (tabs, stacks)) = open.get();
        // Before the first note opens, the last one may still be wanted.
        let is_start = last.is_none();
        // With no note open, the last one is, but not the tabs that were closed.
        let note = path.or(last.filter(|last| last.0 == workspace).and_then(|last| last.1));
        if note.is_some() || !is_start {
            let note = note.clone().unwrap_or_default();
            leptos::task::spawn_local(async move {
                if let Err(e) = tauri_ipc::remember_note(&note, &tabs, &stacks).await {
                    web_sys::console::error_1(&e.into());
                }
            });
        }
        (workspace, note)
    });
}
