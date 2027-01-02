use leptos::prelude::*;
use rustynotes_common::FileNode;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent, MouseEvent};

use super::file_list::{move_cursor, move_to_note, pick_at, row_at, row_id, FileList};
use super::filter::empty_message;
use super::found::{command_rows, follow_search, open_row, text_search, MatchSteps};
use super::places::PlaceButtons;
use super::tree::{contents, flat_rows, path_steps, search, without_ending, Query, Row};
use crate::components::icon::{Icon, IconName};
use crate::save::{self, FILTER_INPUT_ID};
use crate::state::{use_app_state, Matches};

/// In place of a folder, when several are open: the list of them.
const ALL: &str = "";

/// The open menu: the folder it lists, or `ALL`, and how far from the left it is.
#[derive(Clone, PartialEq)]
struct Menu {
    folder: String,
    left: i32,
}

fn last_part(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// The path to the open note. Each folder in it opens a menu of what it holds,
/// and the note a menu of what is next to it.
/// The menu reads the tree in memory, never the disk.
#[component]
pub fn Breadcrumb() -> impl IntoView {
    let state = use_app_state();
    // What the menu can't go up from.
    let top = Memo::new(move |_| {
        if state.has_several_folders() { Some(ALL.to_owned()) } else { state.folder_paths().pop() }
    });

    let menu: RwSignal<Option<Menu>> = RwSignal::new(None);
    let query = RwSignal::new(String::new());
    let cursor: RwSignal<Option<String>> = RwSignal::new(None);
    // Where the keyboard was before the menu opened, usually the editor.
    let focused_before: StoredValue<Option<HtmlElement>, LocalStorage> = StoredValue::new_local(None);

    let searched = Signal::derive(move || match menu.with(|m| m.as_ref().map(|m| m.folder.clone())) {
        Some(folder) if folder == ALL => state.shown_folders(),
        folder => folder.into_iter().collect(),
    });
    let in_notes = text_search(&state, query.into(), searched);
    let searching = Signal::derive(move || {
        menu.with(Option::is_some) && query.with(|q| !q.trim().is_empty())
    });
    let commands = command_rows(&state, query.into());
    let rows = Memo::new(move |_| {
        let Some(Menu { folder, .. }) = menu.get() else { return Vec::new() };
        let query = query.with(|q| Query::new(q));
        let is_root = top.with(|top| top.as_ref() == Some(&folder));
        state.file_tree.with(|tree| {
            let entries = if is_root { tree } else { contents(tree, &folder) };
            if query.is_empty() {
                flat_rows(entries)
            } else {
                let mut rows = search(entries, &query);
                commands.with(|commands| rows.extend_from_slice(commands));
                in_notes.rows.with(|found| rows.extend_from_slice(found));
                rows
            }
        })
    });
    follow_search(&state, rows, cursor, searching);

    let first_row = move || rows.with_untracked(|r| r.first().map(|r| r.path.clone()));

    // List `folder` in the menu, with the cursor on `select`, or on the first
    // row when that isn't there.
    let show_folder = move |folder: String, left: i32, select: Option<String>| {
        if menu.with_untracked(Option::is_none) {
            let focused = document()
                .active_element()
                .and_then(|el| el.dyn_into::<HtmlElement>().ok());
            focused_before.set_value(focused);
        }
        query.set(String::new());
        menu.set(Some(Menu { folder, left }));
        let select = select.filter(|p| rows.with_untracked(|r| r.iter().any(|r| r.path == *p)));
        cursor.set(select.or_else(first_row));
        save::focus_filter_input();
    };
    let close = move || {
        if menu.with_untracked(Option::is_none) {
            return;
        }
        menu.set(None);
        state.matches.set(Matches::default());
        if let Some(element) = focused_before.try_update_value(Option::take).flatten() {
            let _ = element.focus();
        }
    };

    // The menu of a row can open a note too.
    Effect::new(move |_| {
        state.active_file_path.track();
        menu.set(None);
    });

    // The search box opens over the menu.
    Effect::new(move |_| {
        if state.show_search.get() {
            menu.set(None);
        }
    });

    let go_up = move || {
        let Some(Menu { folder, left }) = menu.get_untracked() else { return };
        if top.with_untracked(|top| top.as_ref() == Some(&folder)) {
            return;
        }
        let parent = if untrack(|| state.is_open_folder(&folder)) { Some(ALL) } else { folder.rsplit_once('/').map(|(parent, _)| parent) };
        if let Some(parent) = parent {
            show_folder(parent.to_string(), left, Some(folder.clone()));
        }
    };
    let activate = move |row: Row| {
        if row.is_dir && save::asks_for_new_tab() {
            close();
            save::open_folder(&state, row.path);
        } else if row.is_dir {
            let left = menu.with_untracked(|m| m.as_ref().map_or(0, |m| m.left));
            show_folder(row.path, left, None);
        } else {
            // With the menu closed, Cmd+G still goes through them.
            let matches = state.matches.get_untracked();
            close();
            state.matches.set(matches);
            open_row(&state, row);
        }
    };

    let on_key = move |ev: KeyboardEvent| {
        // With Cmd, Return opens a new tab.
        if ev.is_composing() || (ev.meta_key() || ev.ctrl_key()) && ev.key() != "Enter" {
            return;
        }
        if ev.alt_key() {
            if let key @ ("ArrowDown" | "ArrowUp") = ev.key().as_str() {
                rows.with_untracked(|rows| move_to_note(rows, cursor, key == "ArrowDown"));
                ev.prevent_default();
            } else if ev.key() == "Enter" {
                rows.with_untracked(|rows| pick_at(&state, rows, cursor));
                ev.prevent_default();
            }
            return;
        }
        let row = rows.with_untracked(|rows| row_at(rows, cursor));
        let browsing = query.with_untracked(String::is_empty);
        match ev.key().as_str() {
            "Escape" | "Tab" => close(),
            key @ ("ArrowDown" | "ArrowUp") => {
                rows.with_untracked(|rows| move_cursor(rows, cursor, key, false));
            }
            "Enter" => {
                if let Some(row) = row {
                    activate(row);
                }
            }
            "ArrowRight" if browsing => {
                if let Some(row) = row.filter(|row| row.is_dir) {
                    activate(row);
                }
            }
            "ArrowLeft" | "Backspace" if browsing => go_up(),
            _ => return,
        }
        ev.prevent_default();
    };

    // Open the menu for a step, or close it when it is already open there.
    let toggle = move |ev: MouseEvent, folder: String, select: Option<String>| {
        let left = event_target::<HtmlElement>(&ev).offset_left();
        let clicked = Menu { folder, left };
        if menu.with_untracked(|m| m.as_ref() == Some(&clicked)) {
            close();
        } else {
            show_folder(clicked.folder, left, select);
        }
    };
    // Clicking here leaves the keyboard where it is.
    let keep_focus = |ev: MouseEvent| ev.prevent_default();

    let name_of = move |folder: &str| match folder {
        ALL => "All folders".to_string(),
        folder if state.is_open_folder(folder) => {
            let entry = |tree: &Vec<FileNode>| tree.iter().find(|entry| entry.path == folder).map(|entry| entry.name.clone());
            state.file_tree.with(entry).unwrap_or_else(|| last_part(folder))
        }
        folder => last_part(folder),
    };
    // The folder that the path starts from: the one that the note is in, unless
    // that is hidden or somewhere else.
    let root = Memo::new(move |_| {
        let top = top.get()?;
        let own = state.current_note().and_then(|note| state.folder_of(&note));
        Some(own.filter(|own| top == ALL && state.shown_folders().contains(own)).unwrap_or(top))
    });
    let root_name = move || root.get().map(|root| name_of(&root)).unwrap_or_default();
    // The name of each step, the folder its menu lists, the row that is on the
    // way to the note there, and whether the step is the last.
    let steps = move || {
        let (Some(root), Some(note)) = (root.get(), state.current_note()) else {
            return Vec::new();
        };
        let steps = path_steps(&root, &note);
        let step = |(i, (name, folder)): (usize, &(String, String))| {
            let next = steps.get(i + 1);
            let on_the_way = next.map_or(name, |(next, _)| next);
            (name.clone(), folder.clone(), format!("{folder}/{on_the_way}"), next.is_none())
        };
        steps.iter().enumerate().map(step).collect()
    };
    let menu_folder = move || menu.with(|m| m.as_ref().map(|m| m.folder.clone()).unwrap_or_default());
    let at_top = move || top.with(|top| top.as_ref() == Some(&menu_folder()));
    let find_in = move || {
        let folder = menu_folder();
        if folder == ALL { "Find in all folders".to_owned() } else { format!("Find in {}", name_of(&folder)) }
    };
    let empty_message = move || query.with(|query| empty_message(&state, query, in_notes.busy.get()));

    view! {
        <nav class="breadcrumb-bar" aria-label="File path">
            <button
                class="breadcrumb-root"
                aria-label=move || format!("Root folder: {}", root_name())
                on:mousedown=keep_focus
                on:click=move |ev| {
                    if let Some(root) = root.get_untracked() {
                        let next = untrack(steps).into_iter().next();
                        let on_the_way = next.filter(|_| root != ALL).map(|(name, ..)| format!("{root}/{name}"));
                        toggle(ev, root, on_the_way);
                    }
                }
            >
                {root_name}
            </button>
            <For
                each=steps
                key=|step| step.clone()
                children=move |(name, folder, on_the_way, is_last)| {
                    view! {
                        <span class="breadcrumb-separator" aria-hidden="true">"/"</span>
                        <button
                            class="breadcrumb-segment"
                            class:active=is_last
                            aria-current=is_last.then_some("page")
                            on:mousedown=keep_focus
                            on:click=move |ev| {
                                toggle(ev, folder.clone(), Some(on_the_way.clone()));
                            }
                        >
                            {if is_last { without_ending(&name).to_owned() } else { name }}
                        </button>
                    }
                }
            />

            <Show when=move || menu.with(Option::is_some)>
                <div class="breadcrumb-dropdown-overlay" on:mousedown=keep_focus on:click=move |_| close() />
                <div
                    class="breadcrumb-dropdown"
                    style:left=move || {
                        let left = menu.with(|m| m.as_ref().map_or(0, |m| m.left));
                        format!("clamp(16px, {left}px, calc(100% - 336px))")
                    }
                >
                    <div class="breadcrumb-search">
                        <Show when=move || !at_top()>
                            <button
                                class="breadcrumb-up"
                                title="Up one folder"
                                aria-label="Up one folder"
                                on:mousedown=keep_focus
                                on:click=move |_| go_up()
                            >
                                <Icon name=IconName::ChevronLeft />
                            </button>
                        </Show>
                        <input
                            id=FILTER_INPUT_ID
                            type="text"
                            placeholder=move || find_in()
                            aria-label=move || find_in()
                            aria-activedescendant=move || cursor.with(|c| c.as_deref().map(row_id))
                            autocomplete="off"
                            spellcheck="false"
                            prop:value=move || query.get()
                            on:input=move |ev| {
                                query.set(event_target_value(&ev));
                                cursor.set(None);
                                rows.with_untracked(|rows| move_cursor(rows, cursor, "Home", false));
                            }
                            on:keydown=on_key
                        />
                    </div>
                    <Show when=move || searching.get()>
                        <MatchSteps />
                    </Show>
                    <Show
                        when=move || rows.with(|r| !r.is_empty())
                        fallback=move || view! { <div class="file-list-empty">{empty_message}</div> }
                    >
                        <div role="listbox" aria-label="Files" on:mousedown=keep_focus>
                            <FileList rows cursor item_role="option" activate=Callback::new(activate) />
                        </div>
                    </Show>
                </div>
            </Show>
            <PlaceButtons />
        </nav>
    }
}
