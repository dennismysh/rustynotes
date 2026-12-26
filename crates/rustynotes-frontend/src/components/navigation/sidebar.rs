use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::file_list::{move_cursor, on_note_opened, row_at, row_id, FileList};
use super::tree::{matching_rows, tree_rows, Query, Row};
use crate::save::{self, FILTER_INPUT_ID};
use crate::state::use_app_state;

#[component]
pub fn Sidebar() -> impl IntoView {
    let state = use_app_state();
    let expanded = state.expanded_folders;
    let search_query = state.search_query;
    let show_search = state.show_search;
    let cursor: RwSignal<Option<String>> = RwSignal::new(None);

    let filtering = Memo::new(move |_| search_query.with(|q| !q.trim().is_empty()));
    let rows = Memo::new(move |_| {
        let query = search_query.with(|q| Query::new(q));
        state.file_tree.with(|tree| {
            if query.is_empty() {
                expanded.with(|expanded| tree_rows(tree, expanded))
            } else {
                matching_rows(tree, &query)
            }
        })
    });

    // A closed filter box must not leave files hidden.
    Effect::new(move || {
        if !show_search.get() {
            search_query.set(String::new());
        }
    });

    on_note_opened(&state, move |folders, note| {
        if !folders.is_empty() {
            expanded.update(|e| e.extend(folders));
        }
        cursor.set(Some(note));
    });

    let set_open = move |folder: &str, open: bool| {
        expanded.update(|e| {
            if open {
                e.insert(folder.to_string());
            } else {
                e.remove(folder);
            }
        });
    };
    let activate = move |row: Row| {
        if !row.is_dir {
            save::guard_file_switch(&state, row.path.clone());
        } else if !filtering.get_untracked() {
            // While a filter is active, folders stay open so that matches are visible.
            set_open(&row.path, !row.open);
        }
        cursor.set(Some(row.path));
    };

    let on_tree_key = move |ev: KeyboardEvent| {
        if ev.meta_key() || ev.ctrl_key() || ev.alt_key() {
            return;
        }
        let key = ev.key();
        let handled = rows.with_untracked(|rows| {
            if move_cursor(rows, cursor, &key, false) {
                return true;
            }
            let Some(row) = row_at(rows, cursor) else { return false };
            match key.as_str() {
                "Enter" | " " => activate(row),
                "ArrowRight" if row.is_dir && !row.open => set_open(&row.path, true),
                "ArrowRight" if row.is_dir => {
                    move_cursor(rows, cursor, "ArrowDown", false);
                }
                "ArrowLeft" if row.open && !filtering.get_untracked() => set_open(&row.path, false),
                "ArrowLeft" => {
                    let above = rows.iter().take_while(|r| r.path != row.path);
                    if let Some(parent) = above.filter(|r| r.depth < row.depth).last() {
                        cursor.set(Some(parent.path.clone()));
                    }
                }
                _ => return false,
            }
            true
        });
        if handled {
            ev.prevent_default();
        }
    };

    let on_filter_key = move |ev: KeyboardEvent| {
        if ev.is_composing() {
            return;
        }
        match ev.key().as_str() {
            "Escape" => show_search.set(false),
            "Enter" => {
                if let Some(row) = rows.with_untracked(|rows| row_at(rows, cursor)) {
                    activate(row);
                }
            }
            key @ ("ArrowDown" | "ArrowUp") => {
                rows.with_untracked(|rows| move_cursor(rows, cursor, key, filtering.get_untracked()));
            }
            _ => return,
        }
        ev.prevent_default();
    };

    let empty_message = move || {
        if !state.tree_loaded.get() {
            "Reading folder\u{2026}"
        } else if filtering.get() {
            "No files match your search"
        } else {
            "No .md files in this folder"
        }
    };
    let cursor_id = move || cursor.with(|c| c.as_deref().map(row_id));

    view! {
        <div class="sidebar">
            <Show when=move || show_search.get()>
                <div class="sidebar-search">
                    <input
                        id=FILTER_INPUT_ID
                        type="text"
                        placeholder="Filter files"
                        aria-label="Filter files"
                        aria-activedescendant=cursor_id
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
                        on:keydown=on_filter_key
                        autofocus=true
                    />
                </div>
            </Show>
            <Show
                when=move || rows.with(|r| !r.is_empty())
                fallback=move || view! { <div class="file-list-empty">{empty_message}</div> }
            >
                <div
                    class="file-tree"
                    role="tree"
                    aria-label="File tree"
                    aria-activedescendant=cursor_id
                    tabindex=0
                    on:keydown=on_tree_key
                >
                    <FileList rows cursor item_role="treeitem" activate=Callback::new(activate) />
                </div>
            </Show>
        </div>
    }
}
