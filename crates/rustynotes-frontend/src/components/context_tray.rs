//! The AI context tray, in place of the outline, and the buttons in the file
//! list that put notes in it.

use std::collections::HashMap;

use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::MouseEvent;

use super::icon::{Icon, IconName};
use super::resizer::{Pane, Resizer};
use crate::context_tray as tray;
use crate::export::{count, short_size, size};
use crate::state::use_app_state;
use crate::tauri_ipc::{self, ContextSizes};
use crate::save;

/// How long to wait for more typing or picking before reading the notes.
const PAUSE_MS: u32 = 150;

#[component]
pub fn ContextToggle() -> impl IntoView {
    let state = use_app_state();
    let shown = move || tray::is_shown(&state);
    let label = move || if shown() { "Hide AI Context" } else { "Show AI Context" };
    view! {
        <button
            class="toolbar-icon-btn"
            class:active=shown
            prop:disabled=move || state.current_folder.with(Option::is_none)
            on:click=move |_| tray::toggle(&state)
            title=move || format!("{} ({})", label(), tray::shortcut())
            aria-label=label
            aria-expanded=move || shown().to_string()
        >
            <Icon name=IconName::Layers />
        </button>
    }
}

/// The button in a row of a file list. Only there while the tray is.
#[component]
pub fn PickButton(path: String, is_dir: bool) -> impl IntoView {
    let state = use_app_state();
    let shown = Memo::new(move |_| tray::is_shown(&state));
    let path = StoredValue::new(path);
    let on = Memo::new(move |_| shown.get() && path.with_value(|path| tray::has(&state, path)));
    let label = move || match (on.get(), is_dir) {
        (true, false) => "Take out of the AI context",
        (false, false) => "Add to the AI context",
        (true, true) => "Take the notes in this folder out of the AI context",
        (false, true) => "Add the notes in this folder to the AI context",
    };
    view! {
        <Show when=move || shown.get()>
            <button
                class="pick"
                class:on=on
                tabindex="-1"
                title=label
                aria-label=label
                aria-pressed=move || on.get().to_string()
                // The keyboard stays where it is.
                on:mousedown=|event| event.prevent_default()
                on:click=move |event: MouseEvent| {
                    event.stop_propagation();
                    path.with_value(|path| tray::toggle_notes(&state, path));
                }
            >
                {move || view! { <Icon name=if on.get() { IconName::Check } else { IconName::Plus } /> }}
            </button>
        </Show>
    }
}

#[component]
pub fn ContextTray() -> impl IntoView {
    let state = use_app_state();
    let notes = state.context_tray;
    let sizes: RwSignal<Option<ContextSizes>> = RwSignal::new(None);
    // By path, so that a size stays with its note when others come and go.
    let by_note: RwSignal<HashMap<String, Option<usize>>> = RwSignal::new(HashMap::new());

    // Only the latest reading is used.
    let latest = StoredValue::new(0u32);
    let timer: StoredValue<Option<Timeout>, LocalStorage> = StoredValue::new_local(None);
    Effect::new(move |before: Option<()>| {
        (state.context_changes.track(), state.file_tree.track(), state.disk_content.track());
        let picked = tray::picked(&state);
        let folder = state.current_folder.get();
        latest.update_value(|latest| *latest += 1);
        let own = latest.get_value();
        let read = move || {
            spawn_local(async move {
                let read = tauri_ipc::context_sizes(&picked, folder.as_deref()).await;
                // The tray can be gone by now.
                if latest.try_get_value() != Some(own) {
                    return;
                }
                match read {
                    Ok(read) => {
                        by_note.set(picked.into_iter().map(|note| note.path).zip(read.notes.iter().copied()).collect());
                        sizes.set(Some(read));
                    }
                    Err(e) => web_sys::console::error_1(&e.into()),
                }
            });
        };
        if before.is_none() {
            read();
        } else {
            timer.set_value(Some(Timeout::new(PAUSE_MS, read)));
        }
    });

    let rows = Memo::new(move |_| notes.with(|notes| notes.iter().cloned().zip(tray::names(notes)).collect::<Vec<_>>()));
    let row = move |(path, name): (String, String)| {
        let path = StoredValue::new(path);
        // Not known yet, not found, or how big.
        let found = Memo::new(move |_| path.with_value(|path| by_note.with(|sizes| sizes.get(path).copied())));
        let is_open = move || state.active_file_path.with(|open| path.with_value(|path| open.as_ref() == Some(path)));
        let remove = move |_| {
            let left = notes.with_untracked(|notes| notes.iter().filter(|note| path.with_value(|path| *note != path)).cloned().collect());
            tray::set(&state, left);
        };
        view! {
            <li class="context-note" class:gone=move || found.get() == Some(None)>
                <button
                    class="context-name"
                    title=path.get_value()
                    aria-current=move || is_open().then_some("page")
                    on:click=move |_| save::guard_file_switch(&state, path.get_value())
                >
                    {name.clone()}
                </button>
                <span class="context-size">
                    {move || found.get().map(|size| size.map_or_else(|| "Not found".to_owned(), short_size))}
                </span>
                <button
                    class="context-remove"
                    title="Take out"
                    aria-label=format!("Take out {name}")
                    on:mousedown=|event| event.prevent_default()
                    on:click=remove
                >
                    <Icon name=IconName::Close />
                </button>
            </li>
        }
    };

    let is_empty = Memo::new(move |_| notes.with(Vec::is_empty));
    // The open note, if it isn't here yet.
    let can_add = Memo::new(move |_| {
        state.active_file_path.with(|open| open.as_ref().is_some_and(|open| notes.with(|notes| !notes.contains(open))))
    });
    let add_open = move |_| {
        if let Some(open) = state.active_file_path.get_untracked() {
            tray::toggle_notes(&state, &open);
        }
    };
    let total = move || {
        sizes.with(|sizes| match sizes {
            // The ones that are copied.
            Some(sizes) => format!("{}, {}", count(sizes.notes.iter().flatten().count(), "note"), size(sizes.tokens)),
            None => count(notes.with(Vec::len), "note"),
        })
    };
    let images = move || sizes.with(|sizes| sizes.as_ref().map_or(0, |sizes| sizes.images));

    view! {
        <Resizer pane=Pane::NotePanel />
        <aside class="note-panel context-tray" aria-label="AI context">
            <div class="context-heading">
                <h2 class="note-panel-heading">"AI context"</h2>
                <Show when=move || !is_empty.get()>
                    <button class="context-clear" on:click=move |_| tray::set(&state, Vec::new())>"Clear"</button>
                </Show>
            </div>
            <Show when=move || is_empty.get()>
                <p class="note-panel-empty">
                    "Pick notes to copy together for an AI chat. Use the plus beside a note or folder in the file list."
                </p>
            </Show>
            <ul class="context-notes">
                <For each=move || rows.get() key=Clone::clone children=row />
            </ul>
            <div class="context-actions">
                <Show when=move || can_add.get()>
                    <button class="context-add" on:click=add_open>
                        <Icon name=IconName::Plus />"Add the open note"
                    </button>
                </Show>
                <Show when=move || !is_empty.get()>
                    <button class="context-add" title="Add the notes that these link to" on:click=move |_| tray::add_linked(&state)>
                        <Icon name=IconName::Plus />"Add linked notes"
                    </button>
                </Show>
            </div>
            <Show when=move || !is_empty.get()>
                <div class="context-total">
                    <div role="status">{total}</div>
                    <Show when=move || { images() > 0 }>
                        <div class="note-length-more">{move || format!("{} left out", count(images(), "image"))}</div>
                    </Show>
                    <button
                        class="review-button primary"
                        title=format!("Copy ({})", tray::copy_shortcut())
                        on:mousedown=|event| event.prevent_default()
                        on:click=move |_| tray::copy(&state)
                    >
                        <Icon name=IconName::Copy />"Copy for AI"
                    </button>
                </div>
            </Show>
        </aside>
    }
}
