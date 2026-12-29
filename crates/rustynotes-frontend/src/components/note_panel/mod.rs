//! The panel to the right of the note, with what there is to know about it:
//! its headings, the notes that link to it and how long it is.

mod backlinks;
mod length;
mod outline;

use gloo_storage::Storage;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::components::context_tray::ContextTray;
use crate::components::history_view::VersionList;
use crate::components::icon::{Icon, IconName};
use crate::components::resizer::{Pane, Resizer};
use crate::components::task_list::TaskList;
use crate::state::{use_app_state, AppState};
use crate::{history, tauri_ipc};

const STORAGE_KEY: &str = "note-panel";
const SIDE_KEY: &str = "side-panel";

/// How long to wait for more typing before looking at the note again.
const PAUSE_MS: u32 = 150;

/// Whether the panel was open when the app was last used. Like the sidebar's,
/// this is not in the config.
pub fn was_open() -> bool {
    gloo_storage::LocalStorage::get(STORAGE_KEY).unwrap_or(false)
}

pub fn toggle(state: &AppState) {
    let open = state.side.with_untracked(Option::is_some) || !state.note_panel.get_untracked();
    set_side(state, None);
    state.note_panel.set(open);
    if let Err(e) = gloo_storage::LocalStorage::set(STORAGE_KEY, open) {
        web_sys::console::error_1(&format!("remember note panel: {e}").into());
    }
}

/// What can be in place of the outline. It is about the whole folder.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Side {
    /// The AI context tray.
    Context,
    Tasks,
}

/// Bring back what was in place of the outline when the app was last used.
pub fn restore_side(state: &AppState) {
    state.side.set(gloo_storage::LocalStorage::get(SIDE_KEY).unwrap_or(None));
}

/// Whether `side` is on screen. The version history takes its place.
pub fn is_shown(state: &AppState, side: Side) -> bool {
    state.side.get() == Some(side) && state.history.with(Option::is_none)
}

pub fn set_side(state: &AppState, side: Option<Side>) {
    if side.is_some() {
        history::close(state);
        state.focus_mode.set(false);
    }
    if state.side.get_untracked() != side {
        state.side.set(side);
        if let Err(e) = gloo_storage::LocalStorage::set(SIDE_KEY, side) {
            web_sys::console::error_1(&format!("remember side panel: {e}").into());
        }
    }
}

pub fn toggle_side(state: &AppState, side: Side) {
    if state.current_folder.with_untracked(Option::is_some) {
        let is_shown = untrack(|| is_shown(state, side));
        set_side(state, (!is_shown).then_some(side));
    }
}

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if tauri_ipc::is_mac() { "\u{2325}\u{2318}O" } else { "Ctrl+Alt+O" }
}

#[component]
pub fn NotePanelToggle() -> impl IntoView {
    let state = use_app_state();
    let open = move || state.note_panel.get() && state.side.with(Option::is_none);
    let label = move || if open() { "Hide Outline" } else { "Show Outline" };
    view! {
        <button
            class="toolbar-icon-btn"
            class:active=open
            on:click=move |_| toggle(&state)
            title=move || format!("{} ({})", label(), shortcut())
            aria-label=label
            aria-expanded=move || open().to_string()
        >
            <Icon name=IconName::Outline />
        </button>
    }
}

#[component]
pub fn NotePanel() -> impl IntoView {
    let state = use_app_state();
    let history = Memo::new(move |_| state.history.with(Option::is_some));
    view! {
        <Show when=move || history.get()>
            <VersionList />
        </Show>
        <Show when=move || is_shown(&state, Side::Context)>
            <ContextTray />
        </Show>
        <Show when=move || is_shown(&state, Side::Tasks)>
            <TaskList />
        </Show>
        <Show when=move || state.note_panel.get() && state.side.with(Option::is_none) && !history.get()>
            <Contents />
        </Show>
    }
}

#[component]
fn Contents() -> impl IntoView {
    let state = use_app_state();
    let note = settled_note(&state);
    view! {
        <Resizer pane=Pane::NotePanel />
        <aside class="note-panel" aria-label="About this note">
            <outline::Outline note=note />
            <backlinks::Backlinks />
            <length::NoteLength note=note />
        </aside>
    }
}

/// The text of the open note, once typing pauses. Another note is there at
/// once.
fn settled_note(state: &AppState) -> RwSignal<String> {
    let state = *state;
    let note = RwSignal::new(state.active_file_content.get_untracked());
    let timer: StoredValue<Option<Timeout>, LocalStorage> = StoredValue::new_local(None);
    Effect::new(move |before: Option<Option<String>>| {
        let path = state.active_file_path.get();
        state.active_file_content.track();
        let update = move || {
            let new = state.active_file_content.get_untracked();
            if note.try_with_untracked(|old| *old != new).unwrap_or(false) {
                note.set(new);
            }
        };
        let is_other = before.is_some_and(|before| before != path);
        if is_other {
            timer.set_value(None);
            update();
        } else {
            timer.set_value(Some(Timeout::new(PAUSE_MS, update)));
        }
        path
    });
    note
}
