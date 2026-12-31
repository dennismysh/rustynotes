//! The menu for copying, exporting and printing the note.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::components::icon::{Icon, IconName};
use crate::components::focus;
use crate::export::{self, Action};
use crate::state::use_app_state;
use crate::tauri_ipc;

const ITEMS: [&[(Action, &str, &str)]; 2] = [
    &[
        (Action::CopyMarkdown, "Copy as Markdown", "\u{21e7}\u{2318}C"),
        (Action::CopyLinked, "Copy with Linked Notes", ""),
        (Action::CopyFormatted, "Copy Formatted", ""),
        (Action::CopyPath, "Copy File Path", ""),
    ],
    &[
        (Action::ExportWord, "Export Word\u{2026}", ""),
        (Action::ExportHtml, "Export HTML\u{2026}", ""),
        (Action::Print, "Print or Save as PDF\u{2026}", "\u{2318}P"),
    ],
];

/// The items, for a menu that is shown while `open`.
#[component]
pub fn ExportItems(open: RwSignal<bool>) -> impl IntoView {
    let state = use_app_state();
    let item = move |&(action, label, keys): &(Action, &'static str, &'static str)| {
        view! {
            <button
                class="overflow-item"
                role="menuitem"
                // Keep the selection, which is what gets copied.
                on:mousedown=|ev| ev.prevent_default()
                on:click=move |_| {
                    open.set(false);
                    export::run(&state, action);
                }
            >
                {label}
                <span class="overflow-keys" aria-hidden="true">{keys}</span>
            </button>
        }
    };
    let [copy, rest] = ITEMS.map(|items| items.iter().map(item).collect_view());
    view! {
        {copy}
        <div class="overflow-sep" />
        {rest}
    }
}

/// Close a menu on a click anywhere but in `wrapper`.
pub fn close_on_click_outside(open: RwSignal<bool>, wrapper: NodeRef<leptos::html::Div>) {
    let listener = window_event_listener_untyped("mousedown", move |event| {
        let target = event.target().and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        if open.get_untracked() && !wrapper.get_untracked().is_some_and(|w| w.contains(target.as_ref())) {
            open.set(false);
        }
    });
    on_cleanup(move || listener.remove());
}

/// The toolbar button with what can be done with the note.
#[component]
pub fn NoteMenu() -> impl IntoView {
    let state = use_app_state();
    let open = RwSignal::new(false);
    let wrapper = NodeRef::<leptos::html::Div>::new();

    close_on_click_outside(open, wrapper);

    let nothing = move || {
        state.inbox.is_open.get() || (state.active_file_path.get().is_none() && state.active_file_content.with(String::is_empty))
    };
    let focus_keys = if tauri_ipc::is_mac() { "\u{21e7}\u{2318}F" } else { "Ctrl+Shift+F" };

    view! {
        <div
            class="overflow-menu-wrapper"
            node_ref=wrapper
            on:keydown=move |ev| {
                if ev.key() == "Escape" && open.get_untracked() {
                    ev.stop_propagation();
                    open.set(false);
                }
            }
        >
            <button
                class="toolbar-icon-btn"
                class:active=move || open.get()
                prop:disabled=nothing
                on:mousedown=|ev| ev.prevent_default()
                on:click=move |_| open.update(|open| *open = !*open)
                title="Copy, export, print and focus"
                aria-label="More about this note"
                aria-haspopup="menu"
                aria-expanded=move || open.get().to_string()
            >
                <Icon name=IconName::Ellipsis />
            </button>
            <Show when=move || open.get()>
                <div class="overflow-menu" role="menu">
                    <button
                        class="overflow-item"
                        role="menuitem"
                        on:mousedown=|ev| ev.prevent_default()
                        on:click=move |_| {
                            open.set(false);
                            focus::toggle(&state);
                        }
                    >
                        "Focus Mode"
                        <span class="overflow-keys" aria-hidden="true">{focus_keys}</span>
                    </button>
                    <div class="overflow-sep" />
                    <ExportItems open=open />
                </div>
            </Show>
        </div>
    }
}
