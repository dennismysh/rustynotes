//! The toolbar menu with the open folders, and the ways to hide one.

use leptos::prelude::*;
use rustynotes_common::folders::names;

use crate::components::export_menu::close_on_click_outside;
use crate::components::icon::{Icon, IconName};
use crate::state::use_app_state;
use crate::{export, folders, tauri_ipc};

/// The row of a folder: a click shows or hides it.
#[component]
fn FolderItem(path: String, name: String) -> impl IntoView {
    let state = use_app_state();
    let path = StoredValue::new(path);
    let is_hidden = move || state.folders.with(|open| open.iter().any(|f| f.hidden && path.with_value(|path| f.path == *path)));
    let is_missing = move || state.folder_lists.with(|lists| lists.iter().any(|l| l.missing && path.with_value(|path| l.folder == *path)));
    let remove = format!("Remove {name} from this list. Its files stay where they are");
    view! {
        <div class="folder-row" role="presentation">
            <button
                class="overflow-item folder-item"
                class:off=is_hidden
                role="menuitemcheckbox"
                aria-checked=move || (!is_hidden()).to_string()
                title=move || format!("{}: {}", if is_hidden() { "Show" } else { "Hide" }, path.get_value())
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| path.with_value(|path| folders::toggle_hidden(&state, path))
            >
                <span class="folder-check">{move || (!is_hidden()).then(|| view! { <Icon name=IconName::Check /> })}</span>
                <span class="folder-name">{name}</span>
                <span class="overflow-keys">
                    {move || if is_missing() { "Not found" } else if is_hidden() { "Hidden" } else { "" }}
                </span>
            </button>
            <button
                class="folder-remove"
                role="menuitem"
                title=remove.clone()
                aria-label=remove
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| path.with_value(|path| folders::remove(&state, path))
            >
                <Icon name=IconName::Close />
            </button>
        </div>
    }
}

/// The button with the menu. It has the name of the open folder, or only an icon if `small`.
#[component]
pub fn FolderButton(#[prop(optional)] small: bool) -> impl IntoView {
    let state = use_app_state();
    let open = state.folder_menu;
    let wrapper = NodeRef::<leptos::html::Div>::new();
    close_on_click_outside(open, wrapper);

    let rows = move || {
        let paths = state.folder_paths();
        if paths.len() < 2 {
            return Vec::new();
        }
        let names = names(paths.iter().map(String::as_str));
        paths.into_iter().zip(names).collect()
    };
    let several = Memo::new(move |_| state.has_several_folders());
    let shown = Memo::new(move |_| {
        let paths = state.folder_paths();
        match paths.len() {
            1 => names(paths.iter().map(String::as_str)).swap_remove(0),
            several => export::count(several, "folder"),
        }
    });
    let keys = if tauri_ipc::is_mac() { "\u{21e7}\u{2318}O" } else { "Ctrl+Shift+O" };

    view! {
        <div
            class="overflow-menu-wrapper"
            node_ref=wrapper
            on:keydown=move |event| {
                if event.key() == "Escape" && open.get_untracked() {
                    event.stop_propagation();
                    open.set(false);
                }
            }
        >
            <button
                class=if small { "toolbar-icon-btn" } else { "folder-button" }
                class:active=move || open.get()
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| open.update(|open| *open = !*open)
                title="Folders"
                aria-label=move || format!("Folders: {}", shown.get())
                aria-haspopup="menu"
                aria-expanded=move || open.get().to_string()
            >
                {if small {
                    view! { <Icon name=IconName::FolderOpen /> }.into_any()
                } else {
                    view! { <span class="name">{shown}</span><Icon name=IconName::ChevronDown /> }.into_any()
                }}
            </button>
            <Show when=move || open.get()>
                <div class="overflow-menu folder-menu" role="menu" aria-label="Folders">
                    <For
                        each=rows
                        key=Clone::clone
                        children=|(path, name): (String, String)| view! { <FolderItem path name /> }
                    />
                    <Show when=move || several.get()>
                        <div class="overflow-sep" />
                    </Show>
                    <button
                        class="overflow-item"
                        role="menuitem"
                        title="Open more folders next to this one"
                        on:mousedown=|event| event.prevent_default()
                        on:click=move |_| {
                            open.set(false);
                            folders::pick_and_add(&state);
                        }
                    >
                        "Add Folder\u{2026}"
                    </button>
                    <button
                        class="overflow-item"
                        role="menuitem"
                        on:mousedown=|event| event.prevent_default()
                        on:click=move |_| {
                            open.set(false);
                            folders::pick_and_open(&state);
                        }
                    >
                        {move || if several.get() { "Open Just One Folder\u{2026}" } else { "Open Another Folder\u{2026}" }}
                        <span class="overflow-keys" aria-hidden="true">{keys}</span>
                    </button>
                </div>
            </Show>
        </div>
    }
}

/// The button in the row of an open folder in a file list, if there are several.
#[component]
pub fn HideButton(path: String) -> impl IntoView {
    let state = use_app_state();
    let shown = state.is_open_folder(&path);
    shown.then(|| view! {
        <button
            class="pick"
            tabindex="-1"
            title="Hide this folder"
            aria-label="Hide this folder"
            // The keyboard stays where it is.
            on:mousedown=|event| event.prevent_default()
            on:click=move |event| {
                event.stop_propagation();
                folders::toggle_hidden(&state, &path);
            }
        >
            <Icon name=IconName::EyeOff />
        </button>
    })
}

/// Below the file list, so that a folder isn't forgotten.
#[component]
pub fn HiddenFolders() -> impl IntoView {
    let state = use_app_state();
    let hidden = Memo::new(move |_| state.folders.with(|open| open.iter().filter(|folder| folder.hidden).count()));
    view! {
        <Show when=move || { hidden.get() > 0 }>
            <button class="hidden-folders" title="Choose which folders to show" on:click=move |_| state.folder_menu.set(true)>
                <Icon name=IconName::EyeOff />
                {move || format!("{} hidden", export::count(hidden.get(), "folder"))}
            </button>
        </Show>
    }
}
