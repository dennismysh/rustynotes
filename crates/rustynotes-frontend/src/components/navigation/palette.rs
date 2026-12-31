//! The box over the window that finds notes, lines in them and commands. A
//! phone has its own in the file list, in `filter.rs`.

use leptos::html;
use leptos::prelude::*;
use rustynotes_common::folders::place;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent, MouseEvent};

use super::file_list::{move_cursor, move_to_note, pick_at, row_at, row_id, FileList};
use super::filter::empty_message;
use super::found::{command_rows, follow_search, line_key, open_row, row, text_search, Found, MatchSteps};
use super::tree::{search, Query, Row};
use crate::commands;
use crate::components::icon::{Icon, IconName};
use crate::recent;
use crate::state::{use_app_state, AppState, Matches};

/// How many notes are listed before anything is typed.
const RECENT: usize = 8;

fn recent_rows(state: &AppState) -> Vec<Row> {
    let folders = state.folder_paths();
    let to_row = |path: String| {
        let inside = place(&folders, &path).unwrap_or_else(|| path.clone());
        let (location, name) = inside.rsplit_once('/').unwrap_or(("", &inside));
        Row { name: name.into(), location: location.into(), path, is_dir: false, open: false, depth: 0, found: None }
    };
    let mut rows: Vec<Row> = recent::list(state, RECENT).into_iter().map(to_row).collect();
    if !rows.is_empty() {
        rows.insert(0, row("Recent".into(), "#recent".into(), 0, String::new(), Found::Label));
    }
    rows
}

#[component]
pub fn SearchPalette() -> impl IntoView {
    let state = use_app_state();
    // After opening a line that was found, the same search is there again, to
    // go on with or to type over.
    let last = state.matches.with_untracked(|matches| matches.at.filter(|_| matches.opened).map(|at| matches.places[at].clone()));
    let query = RwSignal::new(last.as_ref().map(|place| place.query.clone()).unwrap_or_default());
    let back_to = StoredValue::new(last.as_ref().map(line_key));
    let cursor: RwSignal<Option<String>> = RwSignal::new(None);
    let input = NodeRef::<html::Input>::new();
    // Where the keyboard was, usually in the editor.
    let focused_before: StoredValue<Option<HtmlElement>, LocalStorage> =
        StoredValue::new_local(document().active_element().and_then(|el| el.dyn_into().ok()));

    let searching = Signal::derive(move || query.with(|query| !query.trim().is_empty()));
    let in_notes = text_search(&state, query.into(), Signal::derive(move || state.shown_folders()));
    let commands = command_rows(&state, query.into());
    let rows = Memo::new(move |_| {
        if !searching.get() {
            return recent_rows(&state);
        }
        let mut rows = if query.with(|query| commands::only(query).is_some()) {
            Vec::new()
        } else {
            let query = query.with(|query| Query::new(query));
            state.file_tree.with(|tree| search(tree, &query))
        };
        commands.with(|commands| rows.extend_from_slice(commands));
        in_notes.rows.with(|found| rows.extend_from_slice(found));
        rows
    });
    follow_search(&state, rows, cursor, searching);
    Effect::new(move |_| {
        if !searching.get() {
            state.matches.set(Matches::default());
            rows.with(|rows| move_cursor(rows, cursor, "Home", true));
        }
    });
    // The lines come a little after the names.
    Effect::new(move |_| {
        let is_there = back_to.with_value(|key| rows.with(|rows| key.is_some() && rows.iter().any(|row| Some(&row.path) == key.as_ref())));
        if is_there {
            cursor.set(back_to.try_update_value(Option::take).flatten());
        }
    });
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
                input.select();
            });
        }
    });

    let leave = move || {
        state.show_search.set(false);
        if let Some(element) = focused_before.try_update_value(Option::take).flatten() {
            let _ = element.focus();
        }
    };
    let cancel = move || {
        state.matches.set(Matches::default());
        leave();
    };
    let activate = move |row: Row| {
        // With the box gone, Cmd+G still goes through the lines.
        let matches = state.matches.get_untracked();
        let is_line = matches!(row.found, Some(Found::Note(_) | Found::Line(_)));
        leave();
        state.matches.set(if is_line { matches } else { Matches::default() });
        open_row(&state, row);
    };

    let on_key = move |event: KeyboardEvent| {
        if event.is_composing() {
            return;
        }
        match event.key().as_str() {
            "Escape" => cancel(),
            // There is nothing else to go to.
            "Tab" => {}
            "Enter" if event.alt_key() => rows.with_untracked(|rows| pick_at(&state, rows, cursor)),
            "Enter" => {
                if let Some(row) = rows.with_untracked(|rows| row_at(rows, cursor)) {
                    activate(row);
                }
            }
            key @ ("ArrowDown" | "ArrowUp") if event.alt_key() => {
                rows.with_untracked(|rows| move_to_note(rows, cursor, key == "ArrowDown"));
            }
            key @ ("ArrowDown" | "ArrowUp") => {
                rows.with_untracked(|rows| move_cursor(rows, cursor, key, true));
            }
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };
    // The keyboard stays in the box.
    let keep_focus = |event: MouseEvent| event.prevent_default();
    let empty = move || match searching.get() {
        true => query.with(|query| empty_message(&state, query, in_notes.busy.get())),
        false => "Type to find a note, a line in one, or a command",
    };

    view! {
        <div class="palette-veil" on:mousedown=move |event| { event.prevent_default(); cancel(); }>
            <div
                class="palette"
                role="dialog"
                aria-modal="true"
                aria-label="Search notes and commands"
                on:mousedown=|event| event.stop_propagation()
                on:keydown=on_key
            >
                <label class="palette-input">
                    <Icon name=IconName::Search />
                    <input
                        node_ref=input
                        type="text"
                        placeholder="Search notes and commands"
                        aria-label="Search notes and commands"
                        aria-activedescendant=move || cursor.with(|c| c.as_deref().map(row_id))
                        autocomplete="off"
                        spellcheck="false"
                        prop:value=move || query.get()
                        on:input=move |event| {
                            back_to.set_value(None);
                            query.set(event_target_value(&event));
                            cursor.set(None);
                            rows.with_untracked(|rows| move_cursor(rows, cursor, "Home", true));
                        }
                    />
                </label>
                <Show
                    when=move || rows.with(|rows| !rows.is_empty())
                    fallback=move || view! { <div class="file-list-empty" on:mousedown=keep_focus>{empty}</div> }
                >
                    <div role="listbox" aria-label="Found" on:mousedown=keep_focus>
                        <FileList rows cursor item_role="option" activate=Callback::new(activate) />
                    </div>
                </Show>
                <div class="palette-foot" aria-hidden="true" on:mousedown=keep_focus>
                    <span><kbd>"\u{21a9}"</kbd>" Open"</span>
                    <span><kbd>"\u{2191}\u{2193}"</kbd>" Move"</span>
                    <span><kbd>{commands::ONLY.to_string()}</kbd>" Only commands"</span>
                </div>
            </div>
        </div>
    }
}

/// Over the foot of the note after opening a line that was found: which one it
/// is, and buttons for the others. It goes once the note is edited.
#[component]
pub fn MatchBar() -> impl IntoView {
    let state = use_app_state();
    let shown = Memo::new(move |_| {
        let is_open = state.matches.with(|matches| matches.opened && matches.places.len() > 1);
        is_open && !state.show_search.get() && state.place.with(|place| place.as_ref().is_some_and(|place| !place.query.is_empty()))
    });
    view! {
        <Show when=move || shown.get()>
            <div class="match-bar" role="group" aria-label="Lines that were found">
                <MatchSteps />
                <button
                    title="Done"
                    aria-label="Done"
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| state.matches.set(Matches::default())
                >
                    <Icon name=IconName::Close />
                </button>
            </div>
        </Show>
    }
}
