//! The tabs above the note. They show once there are two.

use leptos::prelude::*;
use web_sys::MouseEvent;

use super::icon::{Icon, IconName};
use super::navigation::without_ending;
use crate::state::{use_app_state, AppState, PendingAction};
use crate::tabs::Tabs;
use crate::{save, tauri_ipc};

#[component]
pub fn TabBar() -> impl IntoView {
    let state = use_app_state();
    let tabs = state.tabs;
    let rows = Memo::new(move |_| {
        tabs.with(|tabs| {
            let names = tabs.names();
            let row = |(tab, name): (&crate::tabs::Tab, String)| (tab.id, name, tab.path.clone(), tab.draft.is_some());
            tabs.list.iter().zip(names).map(row).collect::<Vec<_>>()
        })
    });
    let current = Memo::new(move |_| tabs.with(Tabs::current));
    let keys = if tauri_ipc::is_mac() { ["\u{2318}W", "\u{2318}T"] } else { ["Ctrl+W", "Ctrl+T"] };

    // Keep the current one in view.
    let bar = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        (current.track(), rows.track());
        crate::components::navigation::file_list::request_animation_frame(move || {
            let tab = bar.try_get_untracked().flatten().and_then(|bar| bar.query_selector(".tab.current").ok()?);
            if let Some(tab) = tab {
                tab.scroll_into_view_with_bool(false);
            }
        });
    });

    let tab = move |(id, name, path, draft): (u32, String, Option<String>, bool)| {
        // The inbox is in place of the note.
        let is_current = move || current.get() == id && !state.inbox.is_open.get();
        let is_dirty = move || draft || (is_current() && state.is_dirty.get());
        let close = move |event: MouseEvent| {
            event.prevent_default();
            save::close_tab(&state, id);
        };
        view! {
            <div
                class="tab"
                class:current=is_current
                class:dirty=is_dirty
                // The middle button.
                on:auxclick=move |event| if event.button() == 1 { close(event) }
            >
                <button
                    class="tab-name"
                    role="tab"
                    aria-selected=move || is_current().to_string()
                    title=path.unwrap_or_else(|| name.clone())
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| save::show_tab(&state, id)
                >
                    {without_ending(&name).to_owned()}
                </button>
                <button
                    class="tab-close"
                    title=format!("Close tab ({})", keys[0])
                    aria-label=move || format!("Close {name}{}", if is_dirty() { ", not saved" } else { "" })
                    on:mousedown=|event| event.prevent_default()
                    on:click=close
                >
                    <Icon name=IconName::Close />
                </button>
            </div>
        }
    };

    view! {
        <Show when=move || rows.with(|rows| rows.len() > 1)>
            <div class="tab-bar">
                <div class="tabs" role="tablist" aria-label="Open notes" node_ref=bar>
                    <For each=move || rows.get() key=Clone::clone children=tab />
                </div>
                <button
                    class="tab-new"
                    title=format!("New tab ({})", keys[1])
                    aria-label="New tab"
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| save::new_tab(&state)
                >
                    <Icon name=IconName::Plus />
                </button>
            </div>
        </Show>
    }
}

/// The menu items for tabs, which only the folder window has.
pub fn init_menu() {
    let state = use_app_state();
    tauri_ipc::listen_window_event("menu:new-tab", move || save::new_tab(&state));
    tauri_ipc::listen_window_event("menu:close-tab", move || close_current(&state));
}

/// Close the tab on screen, or the window with the last one.
pub fn close_current(state: &AppState) {
    let id = state.tabs.with_untracked(Tabs::current);
    if state.tabs.with_untracked(|tabs| tabs.list.len() > 1) {
        save::close_tab(state, id);
    } else {
        save::guard(state, PendingAction::CloseWindow);
    }
}
