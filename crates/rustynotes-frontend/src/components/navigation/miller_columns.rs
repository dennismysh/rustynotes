use leptos::html;
use leptos::prelude::*;
use rustynotes_common::{FileNode, OpenFolder};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlElement, KeyboardEvent};

use super::file_list::{on_note_opened, request_animation_frame, FileList};
use super::filter::{empty_message, is_filtering, FilterBox};
use super::found::{command_rows, follow_search, open_row, text_search};
use super::tree::{contents, folders_to, search, Query, Row};
use crate::components::context_tray::PickButton;
use crate::components::folder_menu::{HiddenFolders, HideButton};
use crate::components::icon::{Icon, IconName};
use crate::components::resizer::{Pane, Resizer};
use crate::{context_tray, save};
use crate::state::use_app_state;

/// Focus the open folder in column `index`, or its first row.
fn focus_column(panel: NodeRef<html::Div>, index: usize) {
    let Some(column) = panel
        .get_untracked()
        .and_then(|p| p.query_selector_all(".miller-column").ok())
        .and_then(|cols| cols.item(index as u32))
    else {
        return;
    };
    let column: web_sys::Element = column.unchecked_into();
    let find = |selector: &str| column.query_selector(selector).ok().flatten();
    if let Some(row) = find(".miller-item.open").or_else(|| find(".miller-item")) {
        let _ = row.unchecked_into::<HtmlElement>().focus();
    }
}

fn last_part(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

/// One column: the contents of the last folder in `folders`.
#[component]
fn Column(
    folders: Vec<String>,
    tree: RwSignal<Vec<FileNode>>,
    open: RwSignal<Vec<String>>,
    panel: NodeRef<html::Div>,
) -> impl IntoView {
    let state = use_app_state();

    let index = folders.len();
    let folder = folders.last().cloned();
    let title = move || {
        match &folder {
            Some(folder) if state.is_open_folder(folder) => state.file_tree.with(|tree| {
                tree.iter().find(|entry| entry.path == *folder).map(|entry| entry.name.clone()).unwrap_or_default()
            }),
            Some(folder) => last_part(folder),
            None if state.has_several_folders() => "Folders".to_owned(),
            None => state.folder_paths().first().map(|path| last_part(path)).unwrap_or_default(),
        }
    };
    let label = title.clone();
    // The innermost column is the selected folder. The heading of any other
    // selects that one, by closing the columns after it.
    let is_selected = Memo::new(move |_| open.with(|o| o.len() == index));
    let select = move |_| {
        open.update(|o| o.truncate(index));
        request_animation_frame(move || focus_column(panel, index));
    };
    let heading = move || {
        let title = title.clone();
        if is_selected.get() {
            return view! {
                <div class="miller-heading selected"><span class="name">{title}</span></div>
            }
            .into_any();
        }
        let name = title.clone();
        view! {
            <button
                class="miller-heading"
                title="Go back to this folder"
                aria-label=move || format!("Go back to {}", name())
                on:click=select
            >
                {(index > 0).then(|| view! { <Icon name=IconName::ChevronLeft /> })}
                <span class="name">{title}</span>
            </button>
        }
        .into_any()
    };

    // Open a folder in the next column, or open a file.
    let activate = move |path: &str, is_dir: bool| {
        open.update(|o| {
            o.truncate(index);
            if is_dir {
                o.push(path.to_string());
            }
        });
        if !is_dir {
            save::guard_file_switch(&state, path.to_string());
        }
    };

    let row = move |entry: FileNode| {
        let FileNode { name, path, is_dir, .. } = entry;
        let path = StoredValue::new(path);
        let is_open =
            Memo::new(move |_| is_dir && open.with(|o| o.get(index) == Some(&path.get_value())));
        let is_active =
            Memo::new(move |_| state.current_note() == Some(path.get_value()));

        let on_keydown = move |ev: KeyboardEvent| {
            let row: Option<HtmlElement> = ev.current_target().map(|t| t.unchecked_into());
            let focus = |el: Option<web_sys::Element>| {
                if let Some(el) = el {
                    let _ = el.unchecked_into::<HtmlElement>().focus();
                }
            };
            match ev.key().as_str() {
                "Enter" if ev.alt_key() => context_tray::toggle_notes(&state, &path.get_value()),
                "Enter" | " " => activate(&path.get_value(), is_dir),
                "ArrowDown" => focus(row.and_then(|r| r.next_element_sibling())),
                "ArrowUp" => focus(row.and_then(|r| r.previous_element_sibling())),
                "ArrowRight" if is_dir => {
                    if !is_open.get_untracked() {
                        activate(&path.get_value(), true);
                    }
                    request_animation_frame(move || focus_column(panel, index + 1));
                }
                "ArrowLeft" if index > 0 => focus_column(panel, index - 1),
                _ => return,
            }
            ev.prevent_default();
        };

        view! {
            <div
                class="miller-item"
                class:root=untrack(|| state.is_open_folder(&path.get_value()))
                class:open=is_open
                class:active=is_active
                on:click=move |_| activate(&path.get_value(), is_dir)
                on:keydown=on_keydown
                tabindex=0
                role="option"
                aria-selected=move || (is_open.get() || is_active.get()).to_string()
                aria-label=format!("{}: {}", if is_dir { "Folder" } else { "File" }, name)
            >
                <span class="name" title=name.clone()>{name.clone()}</span>
                <HideButton path=path.get_value() />
                <PickButton path=path.get_value() is_dir />
                {is_dir.then(|| view! { <Icon name=IconName::ChevronRight /> })}
            </div>
        }
    };

    view! {
        <div class="miller-column">
            {heading}
            <div class="miller-list" role="listbox" aria-label=label>
                <For
                    each=move || {
                        tree.with(|t| match folders.last() {
                            Some(folder) => contents(t, folder).to_vec(),
                            None => t.clone(),
                        })
                    }
                    key=|entry| entry.path.clone()
                    children=row
                />
            </div>
        </div>
    }
}

/// Folders side by side, at most two in view. Opening a folder shows it in the
/// next column and scrolls the outer ones off to the left.
#[component]
pub fn MillerColumns() -> impl IntoView {
    let state = use_app_state();
    let tree = state.file_tree;
    // The folders opened so far. Column 0 is the top level, so there is
    // always one more column than there are open folders.
    let open: RwSignal<Vec<String>> = RwSignal::new(Vec::new());
    let panel: NodeRef<html::Div> = NodeRef::new();

    // While something is typed in the filter, the notes that match are listed in
    // place of the columns.
    let filtering = is_filtering(&state);
    let cursor: RwSignal<Option<String>> = RwSignal::new(None);
    let in_notes = text_search(&state, state.search_query.into(), Signal::derive(move || state.shown_folders()));
    let commands = command_rows(&state, state.search_query.into());
    let found = Memo::new(move |_| {
        if !filtering.get() {
            return Vec::new();
        }
        let query = state.search_query.with(|q| Query::new(q));
        let mut rows = tree.with(|tree| search(tree, &query));
        commands.with(|commands| rows.extend_from_slice(commands));
        in_notes.rows.with(|found| rows.extend_from_slice(found));
        rows
    });
    follow_search(&state, found, cursor, filtering.into());
    // Opening a note from the matches opens its folders too, but the panel keeps
    // its width until the columns are back, so that the note doesn't move.
    let is_wide = Memo::new(move |was: Option<&bool>| match was {
        Some(was) if filtering.get() => *was,
        _ => open.with(|o| !o.is_empty()),
    });
    let is_empty = move || {
        if filtering.get() { found.with(Vec::is_empty) } else { tree.with(Vec::is_empty) }
    };
    let activate = move |row: Row| {
        cursor.set(Some(row.path.clone()));
        open_row(&state, row);
    };

    // Show where the open note is, whichever way it was opened.
    on_note_opened(&state, move |folders, _| open.set(folders));

    // The first column is another one when a second folder opens, or closes.
    Effect::new(move |before: Option<Vec<OpenFolder>>| {
        let folders = state.folders.get();
        if before.is_some_and(|before| before != folders) {
            let note = state.active_file_path.get_untracked();
            let to_note = note.and_then(|note| tree.with_untracked(|tree| folders_to(tree, &note)));
            open.set(to_note.unwrap_or_default());
        }
        folders
    });

    // Keep the innermost column in view, also when the columns come back.
    Effect::new(move || {
        open.track();
        filtering.track();
        request_animation_frame(move || {
            if let Some(panel) = panel.get_untracked() {
                panel.set_scroll_left(panel.scroll_width());
            }
        });
    });

    view! {
        <div class="sidebar miller-panel" class:two=is_wide>
            <FilterBox rows=found cursor activate=Callback::new(activate) />
            <Show when=move || filtering.get() && found.with(|f| !f.is_empty())>
                <div class="file-tree" role="listbox" aria-label="Matching files">
                    <FileList rows=found cursor item_role="option" activate=Callback::new(activate) />
                </div>
            </Show>
            <Show when=is_empty>
                <div class="file-list-empty">{move || state.search_query.with(|query| empty_message(&state, query, in_notes.busy.get()))}</div>
            </Show>
            <Show when=move || !filtering.get() && tree.with(|t| !t.is_empty())>
                <div class="miller-columns" role="group" aria-label="Column file browser" node_ref=panel>
                    // Keyed by folder, so that opening another folder draws its own column.
                    <For
                        each=move || {
                            let open = open.get();
                            (0..=open.len()).map(|n| open[..n].to_vec()).collect::<Vec<_>>()
                        }
                        key=|folders| folders.clone()
                        children=move |folders| view! {
                            {(!folders.is_empty()).then(|| view! { <Resizer pane=Pane::OuterColumn /> })}
                            <Column folders tree open panel />
                        }
                    />
                </div>
            </Show>
            <HiddenFolders />
        </div>
        // One column and two each have their own width.
        {move || view! { <Resizer pane=if is_wide.get() { Pane::Columns } else { Pane::Sidebar } /> }}
    }
}
