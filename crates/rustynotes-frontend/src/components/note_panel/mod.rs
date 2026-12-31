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
use crate::phone::is_phone;
use crate::{context_tray, history, inbox, tasks, tauri_ipc};

const STORAGE_KEY: &str = "note-panel";
const SIDE_KEY: &str = "side-panel";
/// What was in place of the outline when the panel was hidden.
const LAST_SIDE_KEY: &str = "last-side-panel";

/// How long to wait for more typing before looking at the note again.
const PAUSE_MS: u32 = 150;

/// Whether the panel was open when the app was last used. Like the sidebar's,
/// this is not in the config.
pub fn was_open() -> bool {
    gloo_storage::LocalStorage::get(STORAGE_KEY).unwrap_or(false)
}

pub fn toggle(state: &AppState) {
    let open = untrack(|| shown_tab(state)) != Some(Tab::Outline);
    history::close(state);
    inbox::close(state);
    set_side(state, None);
    set_outline(state, open);
}

fn set_outline(state: &AppState, open: bool) {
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
    if untrack(|| state.has_folder()) {
        let is_shown = untrack(|| is_shown(state, side));
        set_side(state, (!is_shown).then_some(side));
    }
}

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if tauri_ipc::is_mac() { "\u{2325}\u{2318}O" } else { "Ctrl+Alt+O" }
}

/// What the panel shows.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Outline,
    History,
    Side(Side),
}

fn shown_tab(state: &AppState) -> Option<Tab> {
    if state.history.with(Option::is_some) {
        return Some(Tab::History);
    }
    match state.side.get() {
        Some(side) => Some(Tab::Side(side)),
        // It is about the note, which the inbox is in place of.
        None => (state.note_panel.get() && !state.inbox.is_open.get()).then_some(Tab::Outline),
    }
}

/// Hide the panel, or bring back what it had.
fn toggle_panel(state: &AppState) {
    match untrack(|| shown_tab(state)) {
        Some(_) => {
            let side = state.side.get_untracked();
            history::close(state);
            set_side(state, None);
            set_outline(state, false);
            if let Err(e) = gloo_storage::LocalStorage::set(LAST_SIDE_KEY, side) {
                web_sys::console::error_1(&format!("remember last panel: {e}").into());
            }
        }
        None => {
            let last: Option<Side> = gloo_storage::LocalStorage::get(LAST_SIDE_KEY).unwrap_or(None);
            // The inbox has no outline, and makes tasks.
            match last.or(state.inbox.is_open.get_untracked().then_some(Side::Tasks)) {
                Some(side) => set_side(state, Some(side)),
                None => toggle(state),
            }
        }
    }
}

/// The toolbar button for the panel.
#[component]
pub fn SidePanelToggle() -> impl IntoView {
    let state = use_app_state();
    let open = Memo::new(move |_| shown_tab(&state).is_some());
    let label = move || if open.get() { "Hide side panel" } else { "Show side panel" };
    view! {
        <button
            class="toolbar-icon-btn"
            on:click=move |_| toggle_panel(&state)
            title=move || format!("{}: outline, tasks, AI context and history", label())
            aria-label=label
            aria-expanded=move || open.get().to_string()
        >
            <Icon name=IconName::PanelRight />
        </button>
    }
}

/// The buttons that pick what the panel shows.
#[component]
fn Tabs() -> impl IntoView {
    let state = use_app_state();
    let current = Memo::new(move |_| shown_tab(&state));
    let tab = move |tab: Tab, icon: IconName, label: &'static str, keys: &'static str, show: fn(&AppState)| {
        let is_current = move || current.get() == Some(tab);
        view! {
            <button
                role="tab"
                class:active=is_current
                aria-selected=move || is_current().to_string()
                title=format!("{label} ({keys})")
                aria-label=label
                prop:disabled=move || tab == Tab::History && state.active_file_path.with(Option::is_none)
                on:click=move |_| if !untrack(is_current) { show(&state) }
            >
                <Icon name=icon />
            </button>
        }
    };
    view! {
        <div class="panel-tabs" role="tablist" aria-label="Side panel">
            {tab(Tab::Outline, IconName::Outline, "Outline", shortcut(), |state| {
                history::close(state);
                inbox::close(state);
                set_side(state, None);
                set_outline(state, true);
            })}
            {tab(Tab::Side(Side::Tasks), IconName::ListTodo, "Tasks", tasks::shortcut(), |state| toggle_side(state, Side::Tasks))}
            {tab(Tab::Side(Side::Context), IconName::Layers, "AI context", context_tray::shortcut(), |state| toggle_side(state, Side::Context))}
            {tab(Tab::History, IconName::History, "Version history", history::shortcut(), history::toggle)}
        </div>
    }
}

/// `tabs` puts buttons above it that pick what it shows.
#[component]
pub fn NotePanel(#[prop(optional)] tabs: bool) -> impl IntoView {
    let state = use_app_state();
    let shown = Memo::new(move |_| shown_tab(&state));
    let content = move || match shown.get() {
        Some(Tab::Outline) => view! { <Contents /> }.into_any(),
        Some(Tab::History) => view! { <VersionList /> }.into_any(),
        Some(Tab::Side(Side::Tasks)) => view! { <TaskList /> }.into_any(),
        Some(Tab::Side(Side::Context)) => view! { <ContextTray /> }.into_any(),
        None => ().into_any(),
    };
    // A phone has room for nothing beside it.
    if is_phone() {
        return content.into_any();
    }
    let is_open = Memo::new(move |_| shown.with(Option::is_some));
    view! {
        <Show when=move || is_open.get()>
            <Resizer pane=Pane::NotePanel />
            <div class="side-panel">
                {tabs.then(|| view! { <Tabs /> })}
                {content}
            </div>
        </Show>
    }
    .into_any()
}

#[component]
fn Contents() -> impl IntoView {
    let state = use_app_state();
    let note = settled_note(&state);
    view! {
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
