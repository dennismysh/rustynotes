use leptos::prelude::*;
use crate::components::icon::{Icon, IconName};
use crate::inbox::note_name;
use crate::state::{use_app_state, SaveStatus};
use rustynotes_common::{folders::place, NavMode};

/// The name of the note, and whether it is saved. `with_folder` puts the folder
/// it is in before it, and is for the window with the file list.
#[component]
pub fn SaveIndicator(#[prop(optional)] with_folder: bool) -> impl IntoView {
    let state = use_app_state();
    let active_file_path = state.active_file_path;
    let is_dirty = state.is_dirty;
    let save_status = state.save_status;

    let active_filename = Memo::new(move |_| {
        active_file_path
            .get()
            .as_deref()
            .map(note_name)
    });
    let in_inbox = move || with_folder && state.inbox.is_open.get();
    // The breadcrumb says it already.
    let folder = Memo::new(move |_| {
        if !with_folder || in_inbox() || state.nav_mode.get() == NavMode::Breadcrumb {
            return None;
        }
        let inside = place(&state.folder_paths(), &active_file_path.get()?)?;
        let (folders, _) = inside.rsplit_once('/')?;
        folders.rsplit('/').next().map(str::to_owned)
    });

    view! {
        <div class="toolbar-filename">
            <span class="status-slot">
                {move || {
                    let status = save_status.get();
                    let dirty = is_dirty.get();
                    match status {
                        SaveStatus::Saving => {
                            view! { <span class="save-indicator saving" aria-label="Saving"><Icon name=IconName::Refresh /></span> }.into_any()
                        }
                        SaveStatus::Saved => {
                            view! { <span class="save-indicator saved" aria-label="Saved"><Icon name=IconName::Check /></span> }.into_any()
                        }
                        SaveStatus::Error(ref msg) => {
                            let title = msg.clone();
                            view! { <span class="save-indicator error" title=title aria-label="Save error"><Icon name=IconName::Alert /></span> }.into_any()
                        }
                        SaveStatus::Idle if dirty => {
                            view! { <span class="dirty-indicator" aria-label="Unsaved changes" /> }.into_any()
                        }
                        _ => {
                            view! { <span /> }.into_any()
                        }
                    }
                }}
            </span>
            {move || folder.get().map(|folder| view! { <span class="toolbar-folder">{folder}</span> })}
            <span
                class="toolbar-filename-text"
                title=move || active_file_path.get().unwrap_or_default()
            >
                {move || {
                    if in_inbox() {
                        return "Inbox".to_string();
                    }
                    if with_folder && state.shows_start_page() {
                        return String::new();
                    }
                    let name = active_filename.get().unwrap_or_default();
                    let path = active_file_path.get();
                    if path.is_none() && name.is_empty() {
                        "Untitled".to_string()
                    } else {
                        name
                    }
                }}
            </span>
        </div>
    }
}
