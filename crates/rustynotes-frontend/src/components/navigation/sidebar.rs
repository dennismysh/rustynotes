use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::file_list::{move_cursor, on_note_opened, pick_at, row_at, row_id, FileList};
use super::filter::{empty_message, is_filtering, FilterBox};
use super::found::{command_rows, follow_search, open_row, text_search, Found};
use super::places::{PanelFoot, Places};
use super::tree::{matching_rows, tree_rows, Query, Row};
use crate::components::folder_menu::HiddenFolders;
use crate::phone::is_phone;
use crate::save;
use crate::state::use_app_state;

#[component]
pub fn Sidebar() -> impl IntoView {
    let state = use_app_state();
    let expanded = state.expanded_folders;
    let search_query = state.search_query;
    let cursor: RwSignal<Option<String>> = RwSignal::new(None);

    let filtering = is_filtering(&state);
    let in_notes = text_search(&state, search_query.into(), Signal::derive(move || state.shown_folders()));
    let by_name = Memo::new(move |_| {
        let query = search_query.with(|q| Query::new(q));
        state.file_tree.with(|tree| {
            if query.is_empty() {
                expanded.with(|expanded| tree_rows(tree, expanded))
            } else {
                matching_rows(tree, &query)
            }
        })
    });

    let commands = command_rows(&state, search_query.into());
    let rows = Memo::new(move |_| {
        let mut rows = by_name.get();
        commands.with(|commands| rows.extend_from_slice(commands));
        in_notes.rows.with(|found| rows.extend_from_slice(found));
        rows
    });
    follow_search(&state, rows, cursor, filtering.into());

    on_note_opened(&state, move |folders, note| {
        if !folders.is_empty() {
            expanded.update(|e| e.extend(folders));
        }
        if !filtering.get_untracked() {
            cursor.set(Some(note));
        }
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
        if let Some(Found::Command(_)) = row.found {
            open_row(&state, row);
            cursor.set(state.active_file_path.get_untracked());
            return;
        }
        if row.is_dir && save::asks_for_new_tab() {
            save::open_folder(&state, row.path.clone());
        } else if !row.is_dir {
            open_row(&state, row.clone());
        } else if !filtering.get_untracked() {
            // While a filter is active, folders stay open so that matches are visible.
            set_open(&row.path, !row.open);
        }
        cursor.set(Some(row.path));
    };

    let on_tree_key = move |ev: KeyboardEvent| {
        if ev.alt_key() && ev.key() == "Enter" {
            rows.with_untracked(|rows| pick_at(&state, rows, cursor));
            ev.prevent_default();
            return;
        }
        // With Cmd, Return opens a new tab.
        if (ev.meta_key() || ev.ctrl_key()) && ev.key() != "Enter" || ev.alt_key() {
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

    let cursor_id = move || cursor.with(|c| c.as_deref().map(row_id));

    view! {
        <div class="sidebar">
            {if is_phone() {
                view! { <FilterBox rows cursor activate=Callback::new(activate) /> }.into_any()
            } else {
                view! { <Places /> }.into_any()
            }}
            <Show
                when=move || rows.with(|r| !r.is_empty())
                fallback=move || view! { <div class="file-list-empty">{move || search_query.with(|query| empty_message(&state, query, in_notes.busy.get()))}</div> }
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
            <HiddenFolders />
            {(!is_phone()).then(|| view! { <PanelFoot /> })}
        </div>
    }
}
