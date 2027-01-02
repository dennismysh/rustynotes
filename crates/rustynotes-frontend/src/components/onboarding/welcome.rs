use leptos::prelude::*;

use crate::components::icon::{Icon, IconName};
use crate::state::use_app_state;
use crate::tauri_ipc;
use crate::state::AppState;

use super::{create_is_first_run, mark_welcomed};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Extract the last path segment as a folder name.
fn folder_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Extract filename and parent directory from a file path.
fn file_name_and_parent(path: &str) -> (String, String) {
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    let parent = if let Some(pos) = path.rfind('/') {
        path[..pos].to_string()
    } else {
        String::new()
    };
    (name, parent)
}

/// Detect macOS via `navigator.platform`.
pub(super) fn is_mac() -> bool {
    crate::tauri_ipc::is_mac()
}

// ---------------------------------------------------------------------------
// RecentSection sub-component
// ---------------------------------------------------------------------------

/// Renders the "Recent" section with folders and files sub-lists.
/// Extracted as a separate component so each list's closures get their own
/// scope, avoiding `FnOnce` issues from non-Copy state captures in `<Show>`.
#[component]
fn RecentSection(
    state: AppState,
    is_first_run: ReadSignal<bool>,
    set_first_run: WriteSignal<bool>,
    recent_folders: Memo<Vec<String>>,
    recent_files: Memo<Vec<String>>,
) -> impl IntoView {
    let state_for_folders = state.clone();

    view! {
        <div class="recent-folders">
            <h2 class="recent-folders-heading">"Recent"</h2>

            <Show when=move || !recent_folders.get().is_empty()>
                <p class="recent-subheading">"Folders"</p>
                <ul class="recent-folders-list">
                    {
                        let state_for_list = state_for_folders.clone();
                        view! {
                            <For
                                each=move || {
                                    recent_folders.get().into_iter().take(5).collect::<Vec<_>>()
                                }
                                key=|folder| folder.clone()
                                children=move |folder| {
                                    let folder_for_click = folder.clone();
                                    let folder_for_title = folder.clone();
                                    let folder_for_path = folder.clone();
                                    let folder_for_name = folder.clone();
                                    let set_first_run = set_first_run;
                                    let state_for_recent = state_for_list.clone();
                                    let handle_recent = move |_| {
                                        let folder = folder_for_click.clone();
                                        let state = state_for_recent.clone();
                                        leptos::task::spawn_local(async move {
                                            if is_first_run.get_untracked() {
                                                mark_welcomed(set_first_run);
                                            }
                                            crate::folders::open(&state, folder).await;
                                        });
                                    };
                                    let display_name = folder_name(&folder_for_name).to_string();
                                    view! {
                                        <li>
                                            <button
                                                class="recent-folder-item"
                                                on:click=handle_recent
                                                title=folder_for_title.clone()
                                            >
                                                <Icon name=IconName::FolderOpen />
                                                <span class="recent-folder-name">
                                                    {display_name}
                                                </span>
                                                <span class="recent-folder-path">
                                                    {folder_for_path}
                                                </span>
                                            </button>
                                        </li>
                                    }
                                }
                            />
                        }
                    }
                </ul>
            </Show>

            <Show when=move || !recent_files.get().is_empty()>
                <p class="recent-subheading">"Files"</p>
                <ul class="recent-folders-list">
                    <For
                        each=move || {
                            recent_files.get().into_iter().take(5).collect::<Vec<_>>()
                        }
                        key=|file| file.clone()
                        children=move |file| {
                            let file_for_click = file.clone();
                            let file_for_title = file.clone();
                            let (display_name, parent_path) = file_name_and_parent(&file);
                            let handle_file_click = move |_| {
                                let path = file_for_click.clone();
                                leptos::task::spawn_local(async move {
                                    if let Err(e) =
                                        tauri_ipc::open_file_in_new_window(&path).await
                                    {
                                        web_sys::console::error_1(
                                            &format!(
                                                "open_file_in_new_window failed: {e}"
                                            )
                                            .into(),
                                        );
                                    }
                                });
                            };
                            view! {
                                <li>
                                    <button
                                        class="recent-folder-item"
                                        on:click=handle_file_click
                                        title=file_for_title.clone()
                                    >
                                        <Icon name=IconName::File />
                                        <span class="recent-folder-name">
                                            {display_name}
                                        </span>
                                        <span class="recent-folder-path">
                                            {parent_path}
                                        </span>
                                    </button>
                                </li>
                            }
                        }
                    />
                </ul>
            </Show>
        </div>
    }
}

// ---------------------------------------------------------------------------
// WelcomeEmptyState component
// ---------------------------------------------------------------------------

/// Shown when no folder is open. Displays a welcome message, recent folders,
/// recent files, and keyboard shortcut hints.
#[component]
pub fn WelcomeEmptyState() -> impl IntoView {
    let state = use_app_state();
    let (is_first_run, set_first_run) = create_is_first_run();

    let modifier = if is_mac() { "\u{2318}" } else { "Ctrl+" };

    // Derived: recent folders from app config (max 5).
    let recent_folders = Memo::new(move |_| {
        state
            .app_config
            .get()
            .map(|c| c.recent_folders)
            .unwrap_or_default()
    });

    // Derived: recent files from app config.
    let recent_files = Memo::new(move |_| {
        state
            .app_config
            .get()
            .map(|c| c.recent_files)
            .unwrap_or_default()
    });

    // ---- handlers ----

    let state_for_open = state.clone();
    let open_folder = move |_| {
        let set_first_run = set_first_run;
        let state = state_for_open.clone();
        leptos::task::spawn_local(async move {
            if is_first_run.get_untracked() {
                mark_welcomed(set_first_run);
            }
            crate::folders::pick_and_open(&state);
        });
    };

    let open_file = move |_| {
        let set_first_run = set_first_run;
        leptos::task::spawn_local(async move {
            if is_first_run.get_untracked() {
                mark_welcomed(set_first_run);
            }
            if let Err(e) = tauri_ipc::open_file_dialog().await {
                web_sys::console::error_1(
                    &format!("open_file_dialog failed: {e}").into(),
                );
            }
        });
    };

    let open_shortcuts = move |_| {
        leptos::task::spawn_local(async move {
            if let Err(e) = tauri_ipc::open_shortcuts().await {
                web_sys::console::error_1(&format!("open_shortcuts failed: {e}").into());
            }
        });
    };

    // Modifier string needs to be owned for the closures below.
    let mod_k = format!("{modifier}K");
    let mod_modes = format!("{modifier}1\u{2013}4");
    let mod_nav = if is_mac() {
        "\u{21E7}\u{2318}1\u{2013}3".to_string()
    } else {
        "Ctrl+Shift+1\u{2013}3".to_string()
    };
    let mod_comma = format!("{modifier},");

    let state_for_recent = state.clone();

    view! {
        <div class="empty-state">
            <Show
                when=move || is_first_run.get()
                fallback=|| view! { <h1 class="empty-state-title">"RustyNotes"</h1> }
            >
                <h1 class="empty-state-title">"Welcome to RustyNotes"</h1>
                <p class="empty-state-welcome">
                    "A local-first markdown editor. Your files stay on your machine."
                </p>
            </Show>

            <p class="hint">
                "Rich-text editing, live preview, and syntax-highlighted code."
            </p>

            <div class="empty-state-actions">
                <button class="empty-state-cta" on:click=open_folder>
                    "Open Folder"
                </button>
                <button class="empty-state-cta secondary" on:click=open_file>
                    "Open File"
                </button>
            </div>

            // Without folders there is no menu to switch with.
            {move || state.workspaces.are_several().then(|| {
                let current = state.workspaces.current();
                let others = crate::workspaces::labels(&state).into_iter().filter(|(id, _)| *id != current);
                let button = |(id, label): (u32, String)| view! {
                    <li>
                        <button class="recent-folder-item" on:click=move |_| crate::workspaces::switch(&state, id)>
                            <span class="recent-folder-name">{label}</span>
                        </button>
                    </li>
                };
                view! {
                    <div class="recent-folders">
                        <h2 class="recent-folders-heading">"Other workspaces"</h2>
                        <ul class="recent-folders-list">{others.map(button).collect_view()}</ul>
                    </div>
                }
            })}

            <Show when=move || !recent_folders.get().is_empty() || !recent_files.get().is_empty()>
                <RecentSection
                    state=state_for_recent.clone()
                    is_first_run=is_first_run
                    set_first_run=set_first_run
                    recent_folders=recent_folders
                    recent_files=recent_files
                />
            </Show>

            <div class="empty-state-shortcuts">
                <div class="shortcut-row">
                    <kbd>{mod_k.clone()}</kbd>
                    <span>"Search notes"</span>
                </div>
                <div class="shortcut-row">
                    <kbd>{mod_modes.clone()}</kbd>
                    <span>"Editor mode"</span>
                </div>
                <div class="shortcut-row">
                    <kbd>{mod_nav.clone()}</kbd>
                    <span>"Navigation style"</span>
                </div>
                <Show when=move || is_first_run.get()>
                    <div class="shortcut-row">
                        <kbd>{mod_comma.clone()}</kbd>
                        <span>"Open settings"</span>
                    </div>
                </Show>
                <button class="empty-state-more" on:click=open_shortcuts>"All keyboard shortcuts"</button>
            </div>
        </div>
    }
}
