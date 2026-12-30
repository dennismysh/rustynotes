//! Renaming, deleting and putting back notes. `src-tauri/src/note_files.rs`
//! changes the files.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::export::{count, notice};
use crate::phone::{self, Screen};
use crate::state::{AppState, PendingAction};
use crate::{folders, inbox, save, tauri_ipc};

/// Have everything typed on disk, so that the file is all there is.
async fn settle(state: &AppState) -> bool {
    !state.is_dirty.get_untracked() || save::perform_save(state).await
}

/// The folder that a note is in.
pub fn folder_of(path: &str) -> String {
    path.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned()
}

/// Make a folder called `name` in `parent`, and show it.
pub async fn new_folder(state: &AppState, parent: &str, name: &str) -> Result<(), String> {
    let path = tauri_ipc::new_folder(parent, name).await?;
    state.expanded_folders.update(|open| open.extend([parent.to_owned(), path]));
    folders::load(state).await;
    phone::go(state, Screen::List);
    Ok(())
}

pub fn delete_folder(state: &AppState, path: String) {
    let state = *state;
    spawn_local(async move {
        let result = tauri_ipc::delete_folder(&path).await;
        folders::load(&state).await;
        phone::go(&state, Screen::List);
        if let Err(e) = result {
            state.notice.set(Some(notice(&e, "")));
        }
    });
}

/// Call the open note `name`, and have it in `folder`.
pub async fn rename(state: &AppState, name: &str, folder: &str) -> Result<(), String> {
    let path = state.active_file_path.get_untracked().ok_or("No note is open")?;
    if !settle(state).await {
        return Err("The note could not be saved first".into());
    }
    let folders = untrack(|| state.folder_paths());
    let renamed = save::alone(state, async {
        let renamed = tauri_ipc::rename_note(&path, name, folder, &folders).await?;
        // Before anything can be saved under the old name.
        save::show_document(state, renamed.path.clone(), renamed.note.content.clone(), renamed.note.before.clone());
        Ok::<_, String>(renamed)
    })
    .await?;
    folders::load(state).await;
    phone::go(state, Screen::Note);
    if renamed.missed > 0 {
        let detail = format!("{} could not be changed, and still links to the old name", count(renamed.missed, "note"));
        state.notice.set(Some(notice("Renamed", &detail)));
    }
    Ok(())
}

/// Delete the open note. It can be put back for a while.
pub fn delete(state: &AppState) {
    let state = *state;
    spawn_local(async move {
        let Some(path) = state.active_file_path.get_untracked() else { return };
        // If that doesn't work, the bar says why.
        if !settle(&state).await {
            return;
        }
        let deleted = save::alone(&state, async {
            tauri_ipc::delete_note(&path).await?;
            save::run_action(&state, PendingAction::NewFile);
            Ok::<_, String>(())
        })
        .await;
        let text = match deleted {
            Ok(()) => {
                folders::load(&state).await;
                phone::go(&state, Screen::List);
                notice(&format!("Deleted {}", inbox::note_name(&path)), "It stays in Recently deleted for 30 days")
            }
            Err(e) => notice(&e, ""),
        };
        state.notice.set(Some(text));
    });
}
