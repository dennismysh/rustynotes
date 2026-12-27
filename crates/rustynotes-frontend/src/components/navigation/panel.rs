//! Hiding and showing the panel beside the note, which holds the sidebar or
//! the Miller columns. The breadcrumb has no panel.

use gloo_storage::{LocalStorage, Storage};
use leptos::prelude::*;
use rustynotes_common::NavMode;
use wasm_bindgen::JsCast;
use web_sys::{FocusOptions, HtmlElement};

use crate::components::icon::{Icon, IconName};
use crate::state::{use_app_state, AppState};

const STORAGE_KEY: &str = "sidebar-hidden";

/// Whether the panel was hidden when the app was last used. This is kept out of
/// the config because the settings window saves its own copy of that.
pub fn was_hidden() -> bool {
    LocalStorage::get(STORAGE_KEY).unwrap_or(false)
}

pub fn set_hidden(state: &AppState, hidden: bool) {
    if state.sidebar_hidden.get_untracked() == hidden {
        return;
    }
    if hidden {
        // A filter that can't be seen must not stay on.
        state.show_search.set(false);
        focus_note_if_in_panel();
    }
    state.sidebar_hidden.set(hidden);
    if let Err(e) = LocalStorage::set(STORAGE_KEY, hidden) {
        web_sys::console::error_1(&format!("remember sidebar: {e}").into());
    }
}

/// Whether there is a panel to hide or show right now.
fn has_panel(state: &AppState) -> bool {
    state.current_folder.with(Option::is_some) && state.nav_mode.get() != NavMode::Breadcrumb
}

pub fn toggle(state: &AppState) {
    if untrack(|| has_panel(state)) {
        set_hidden(state, !state.sidebar_hidden.get_untracked());
    }
}

/// Don't leave the keyboard in a panel that is going away.
fn focus_note_if_in_panel() {
    let document = document();
    let in_panel = document
        .active_element()
        .is_some_and(|el| el.closest(".sidebar").ok().flatten().is_some());
    if !in_panel {
        return;
    }
    let note = document
        .query_selector(".content-area textarea, .content-area [contenteditable=true]")
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<HtmlElement>().ok());
    if let Some(note) = note {
        let options = FocusOptions::new();
        options.set_prevent_scroll(true);
        let _ = note.focus_with_options(&options);
    }
}

/// The toolbar button for the panel. `shortcut` is how to write its keys.
#[component]
pub fn PanelToggle(shortcut: &'static str) -> impl IntoView {
    let state = use_app_state();
    let label = move || if state.sidebar_hidden.get() { "Show sidebar" } else { "Hide sidebar" };
    view! {
        <Show when=move || has_panel(&state)>
            <button
                class="toolbar-icon-btn"
                on:click=move |_| toggle(&state)
                title=move || format!("{} ({shortcut})", label())
                aria-label=label
            >
                <Icon name=IconName::PanelLeft />
            </button>
        </Show>
    }
}
