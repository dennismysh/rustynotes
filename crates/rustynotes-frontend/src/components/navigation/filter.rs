//! The box that searches the notes, at the top of the sidebar or the Miller columns.

use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::file_list::{move_cursor, move_to_note, pick_at, row_at, row_id};
use super::found::MatchSteps;
use super::tree::Row;
use crate::commands;
use crate::save::FILTER_INPUT_ID;
use crate::state::{use_app_state, AppState, Matches};

/// Whether something is typed in the filter.
pub fn is_filtering(state: &AppState) -> Memo<bool> {
    let search_query = state.search_query;
    Memo::new(move |_| search_query.with(|q| !q.trim().is_empty()))
}

/// What to say in place of an empty list of files.
pub fn empty_message(state: &AppState, query: &str, searching: bool) -> &'static str {
    let filtering = !query.trim().is_empty();
    if commands::only(query).is_some() {
        "No commands match"
    } else if !state.tree_loaded.get() {
        "Reading folder\u{2026}"
    } else if state.shown_folders().is_empty() {
        "All folders are hidden"
    } else if filtering && searching {
        "Searching\u{2026}"
    } else if filtering {
        "No notes or commands match"
    } else {
        "No .md files in this folder"
    }
}

/// Shown while the filter is on. The arrow keys move `cursor` through `rows`,
/// and Enter activates the row it is on.
#[component]
pub fn FilterBox(
    rows: Memo<Vec<Row>>,
    cursor: RwSignal<Option<String>>,
    activate: Callback<Row>,
) -> impl IntoView {
    let state = use_app_state();
    let search_query = state.search_query;
    let show_search = state.show_search;
    let filtering = is_filtering(&state);

    // A closed filter box must not leave files hidden.
    Effect::new(move || {
        if !show_search.get() {
            search_query.set(String::new());
        }
    });

    // Nor may its matches stay without anything to show them.
    Effect::new(move || {
        if !filtering.get() {
            state.matches.set(Matches::default());
        }
    });

    let on_key = move |ev: KeyboardEvent| {
        if ev.is_composing() {
            return;
        }
        match ev.key().as_str() {
            "Escape" => show_search.set(false),
            "Enter" if ev.alt_key() => rows.with_untracked(|rows| pick_at(&state, rows, cursor)),
            "Enter" => {
                if let Some(row) = rows.with_untracked(|rows| row_at(rows, cursor)) {
                    activate.run(row);
                }
            }
            key @ ("ArrowDown" | "ArrowUp") if ev.alt_key() => {
                rows.with_untracked(|rows| move_to_note(rows, cursor, key == "ArrowDown"));
            }
            key @ ("ArrowDown" | "ArrowUp") => {
                rows.with_untracked(|rows| move_cursor(rows, cursor, key, filtering.get_untracked()));
            }
            _ => return,
        }
        ev.prevent_default();
    };

    view! {
        <Show when=move || show_search.get()>
            <div class="sidebar-search">
                <input
                    id=FILTER_INPUT_ID
                    type="text"
                    placeholder=if crate::phone::is_phone() { "Search notes" } else { "Search notes and commands" }
                    aria-label="Search notes and commands"
                    aria-activedescendant=move || cursor.with(|c| c.as_deref().map(row_id))
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=move || search_query.get()
                    on:input=move |ev| {
                        search_query.set(event_target_value(&ev));
                        if filtering.get_untracked() {
                            cursor.set(None);
                            rows.with_untracked(|rows| move_cursor(rows, cursor, "Home", true));
                        }
                    }
                    on:keydown=on_key
                    autofocus=true
                />
                <Show when=move || filtering.get()>
                    <MatchSteps />
                </Show>
            </div>
        </Show>
    }
}
