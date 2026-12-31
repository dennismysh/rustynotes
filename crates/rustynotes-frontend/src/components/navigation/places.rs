//! What stays in reach whichever folder is open: search, today's note and the
//! inbox above the file list, and the folders and settings below it.

use leptos::prelude::*;

use crate::components::folder_menu::FolderButton;
use crate::components::icon::{Icon, IconName};
use crate::components::inbox_view::InboxCount;
use crate::state::{use_app_state, AppState};
use crate::{daily, inbox, save, tauri_ipc};

fn search_keys() -> &'static str {
    if tauri_ipc::is_mac() { "\u{2318}K" } else { "Ctrl+K" }
}

fn inbox_label(state: &AppState) -> String {
    match state.inbox.count() {
        0 => "Inbox".to_owned(),
        count => format!("Inbox, {count} to file"),
    }
}

/// The rows above the file list.
#[component]
pub fn Places() -> impl IntoView {
    let state = use_app_state();
    let count = Memo::new(move |_| state.inbox.count());
    view! {
        <div class="places">
            <button class="place" title="Search notes and commands" on:click=move |_| save::open_search(&state)>
                <Icon name=IconName::Search />
                "Search"
                <span class="place-more" aria-hidden="true">{search_keys()}</span>
            </button>
            <button class="place" title=format!("Today's note ({})", daily::shortcut()) on:click=move |_| daily::open(&state)>
                <Icon name=IconName::Calendar />
                "Today"
            </button>
            <button
                class="place"
                class:active=state.inbox.is_open
                title=format!("Inbox ({})", inbox::shortcut())
                aria-label=move || inbox_label(&state)
                aria-expanded=move || state.inbox.is_open.get().to_string()
                on:click=move |_| inbox::toggle(&state)
            >
                <Icon name=IconName::Inbox />
                "Inbox"
                <Show when=move || { count.get() > 0 }>
                    <span class="place-more">{count}</span>
                </Show>
            </button>
        </div>
    }
}

/// The line below the file list.
#[component]
pub fn PanelFoot() -> impl IntoView {
    view! {
        <div class="panel-foot">
            <FolderButton />
            <SettingsButton />
        </div>
    }
}

/// All of it as icons, for the breadcrumb, which has no list to put it beside.
#[component]
pub fn PlaceButtons() -> impl IntoView {
    let state = use_app_state();
    let count = Memo::new(move |_| state.inbox.count());
    view! {
        <div class="place-buttons">
            <button
                class="toolbar-icon-btn"
                title=format!("Search notes and commands ({})", search_keys())
                aria-label="Search notes and commands"
                on:click=move |_| save::open_search(&state)
            >
                <Icon name=IconName::Search />
            </button>
            <button
                class="toolbar-icon-btn"
                title=format!("Today's note ({})", daily::shortcut())
                aria-label="Today's note"
                on:click=move |_| daily::open(&state)
            >
                <Icon name=IconName::Calendar />
            </button>
            <button
                class="toolbar-icon-btn inbox-toggle"
                class:active=state.inbox.is_open
                title=move || format!("{} ({})", inbox_label(&state), inbox::shortcut())
                aria-label=move || inbox_label(&state)
                aria-expanded=move || state.inbox.is_open.get().to_string()
                on:click=move |_| inbox::toggle(&state)
            >
                <Icon name=IconName::Inbox />
                <Show when=move || { count.get() > 0 }>
                    <InboxCount />
                </Show>
            </button>
            <FolderButton small=true />
            <SettingsButton />
        </div>
    }
}

#[component]
pub fn SettingsButton() -> impl IntoView {
    let open = move |_| {
        leptos::task::spawn_local(async move {
            if let Err(e) = tauri_ipc::open_settings().await {
                web_sys::console::error_1(&format!("open_settings failed: {e}").into());
            }
        });
    };
    let keys = if tauri_ipc::is_mac() { "\u{2318}," } else { "Ctrl+," };
    view! {
        <button class="toolbar-icon-btn" title=format!("Settings ({keys})") aria-label="Settings" on:click=open>
            <Icon name=IconName::Settings />
        </button>
    }
}
