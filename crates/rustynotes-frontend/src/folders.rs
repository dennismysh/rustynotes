//! Which folders are open, and the list of the notes in them.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::folders::{self, OpenFolder};
use rustynotes_common::{FileNode, FolderNotes};

use crate::export::notice;
use crate::state::AppState;
use crate::{save, tauri_ipc};

/// Follow the disk and the menu. Only for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_window_event("tree-changed", move || spawn_local(async move { load(&state).await }));
    tauri_ipc::listen_window_event("menu:open-folder", move || pick_and_open(&state));
    tauri_ipc::listen_window_event("menu:add-folder", move || pick_and_add(&state));
}

/// What the file list shows: what is in the folder, or the folders themselves
/// if there are several.
pub fn tree(open: &[OpenFolder], lists: &[FolderNotes]) -> Vec<FileNode> {
    let notes = |folder: &OpenFolder| lists.iter().find(|list| list.folder == folder.path).map(|list| list.notes.clone()).unwrap_or_default();
    if let [folder] = open {
        return notes(folder);
    }
    let named = open.iter().zip(folders::names(open.iter().map(|folder| folder.path.as_str())));
    let shown = named.filter(|(folder, _)| !folder.hidden);
    shown.map(|(folder, name)| FileNode { name, path: folder.path.clone(), is_dir: true, children: Some(notes(folder)) }).collect()
}

fn update_tree(state: &AppState) {
    let tree = state.folders.with_untracked(|open| state.folder_lists.with_untracked(|lists| tree(open, lists)));
    // Most changes on disk leave the list as it is: don't redraw for those.
    if state.file_tree.with_untracked(|old| *old != tree) {
        state.file_tree.set(tree);
    }
}

/// Read the lists of notes.
pub async fn load(state: &AppState) {
    let shown = untrack(|| state.shown_folders());
    let read = state.tree_reads.get_untracked() + 1;
    state.tree_reads.set(read);
    let result = if shown.is_empty() { Ok(Vec::new()) } else { tauri_ipc::list_folders(&shown).await };
    if state.tree_reads.get_untracked() != read {
        return;
    }
    match result {
        Ok(lists) => {
            state.folder_lists.set(lists);
            update_tree(state);
        }
        Err(e) => web_sys::console::error_1(&format!("list_folders failed: {e}").into()),
    }
    state.tree_loaded.set(true);
}

/// Show the lists of notes as they were when the app or the workspace was last
/// used, until `start` or `keep` has read them.
pub fn show_remembered(state: &AppState, open: Vec<OpenFolder>, lists: Vec<FolderNotes>) {
    let has = |folder: &OpenFolder| folder.hidden || lists.iter().any(|list| list.folder == folder.path);
    state.tree_loaded.set(open.iter().all(has));
    state.folder_lists.set(lists);
    replace(state, open);
}

/// Open the folders of last time.
pub async fn start(state: &AppState, open: Vec<OpenFolder>) {
    if !open.is_empty() {
        replace(state, open);
        watch_and_load(state).await;
    }
}

/// Whether a folder is in both.
fn overlap(old: &[OpenFolder], new: &[OpenFolder]) -> bool {
    new.iter().any(|folder| old.iter().any(|old| old.path == folder.path))
}

/// Show these folders, with the notes in them as far as they are known.
fn replace(state: &AppState, open: Vec<OpenFolder>) {
    let old = state.folders.get_untracked();
    if !overlap(&old, &open) {
        state.expanded_folders.set(Default::default());
    }
    if open.len() > 1 {
        // A folder that had no row until now starts out open.
        let had_row = |path: &str| old.len() > 1 && old.iter().any(|old| old.path == path && !old.hidden);
        let new = open.iter().filter(|folder| !had_row(&folder.path)).map(|folder| folder.path.clone());
        state.expanded_folders.update(|expanded| expanded.extend(new));
    }
    if old != open {
        state.folders.set(open);
    }
    update_tree(state);
}

async fn watch_and_load(state: &AppState) {
    // Watch first, so that no change can slip in between.
    let paths = untrack(|| state.folder_paths());
    if let Err(e) = tauri_ipc::watch_folders(&paths).await {
        web_sys::console::error_1(&format!("watch_folders failed: {e}").into());
    }
    // The open note may have changed before that, on a start.
    if let Some(note) = state.active_file_path.get_untracked() {
        save::reload_if_changed(state, &[note]);
    }
    load(state).await;
}

/// Keep the folders that are shown, after going to another workspace.
pub async fn keep(state: &AppState) {
    if let Err(e) = tauri_ipc::set_folders(&state.folders.get_untracked(), None).await {
        web_sys::console::error_1(&format!("set_folders failed: {e}").into());
    }
    watch_and_load(state).await;
}

/// Show these folders from now on. `opened` is the one that was asked for.
async fn change(state: &AppState, open: Vec<OpenFolder>, opened: Option<&str>) {
    let paths = |open: &[OpenFolder]| open.iter().map(|folder| folder.path.clone()).collect::<Vec<_>>();
    let old = state.folders.get_untracked();
    if !overlap(&old, &open) {
        state.tree_loaded.set(false);
    }
    replace(state, open.clone());
    if let Err(e) = tauri_ipc::set_folders(&open, opened).await {
        web_sys::console::error_1(&format!("set_folders failed: {e}").into());
    }
    if opened.is_some() || paths(&old) != paths(&open) {
        watch_and_load(state).await;
    } else {
        load(state).await;
    }
}

/// Open a folder in place of the others.
pub async fn open(state: &AppState, path: String) {
    let open = state.folders.with_untracked(|open| folders::open(open, &path));
    change(state, open, Some(&path)).await;
}

/// Open the folder that a note is in.
pub async fn open_for_note(state: &AppState, path: String) {
    let open = state.folders.with_untracked(|open| folders::open_for_note(open, &path));
    let opened = open.iter().any(|folder| folder.path == path).then_some(path.as_str());
    change(state, open, opened).await;
}

/// Open folders beside the ones that are open.
async fn add(state: &AppState, paths: Vec<String>) {
    let mut open = state.folders.get_untracked();
    for path in &paths {
        let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
        if let Some(folder) = folders::holding(&open, path) {
            let text = if folder.path == *path {
                format!("{} is already open", name(path))
            } else {
                format!("{} is already there, in {}", name(path), name(&folder.path))
            };
            state.notice.set(Some(notice(&text, "")));
        }
        open = folders::add(&open, path);
    }
    let opened = paths.iter().rfind(|path| open.iter().any(|folder| folder.path == **path));
    change(state, open, opened.map(String::as_str)).await;
}

/// Take a folder out of the app. Its files stay as they are.
pub fn remove(state: &AppState, path: &str) {
    let open = state.folders.with_untracked(|open| folders::remove(open, path));
    let state = *state;
    spawn_local(async move { change(&state, open, None).await });
}

/// Hide a folder, or show it again.
pub fn toggle_hidden(state: &AppState, path: &str) {
    let mut open = state.folders.get_untracked();
    if let Some(folder) = open.iter_mut().find(|folder| folder.path == path) {
        folder.hidden = !folder.hidden;
    }
    let state = *state;
    spawn_local(async move { change(&state, open, None).await });
}

pub async fn pick(several: bool) -> Vec<String> {
    tauri_ipc::open_folder_dialog(several).await.unwrap_or_else(|e| {
        web_sys::console::error_1(&format!("open_folder_dialog failed: {e}").into());
        Vec::new()
    })
}

/// Ask for a folder and open it in place of the others.
pub fn pick_and_open(state: &AppState) {
    let state = *state;
    spawn_local(async move {
        if let Some(path) = pick(false).await.pop() {
            open(&state, path).await;
        }
    });
}

/// Ask for folders to open beside the others.
pub fn pick_and_add(state: &AppState) {
    let state = *state;
    spawn_local(async move {
        let paths = pick(true).await;
        if !paths.is_empty() {
            add(&state, paths).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_folders_are_listed_by_name() {
        let note = |path: &str| FileNode { name: "a.md".into(), path: path.into(), is_dir: false, children: None };
        let list = |folder: &str| FolderNotes { folder: folder.into(), notes: vec![note(&format!("{folder}/a.md"))], missing: false };
        let lists = [list("/x/Work"), list("/x/Home")];
        let mut open = vec![OpenFolder::new("/x/Work"), OpenFolder::new("/x/Home")];
        assert_eq!(tree(&open[..1], &lists), [note("/x/Work/a.md")]);
        let shown = |open: &[OpenFolder]| tree(open, &lists).into_iter().map(|entry| (entry.name, entry.children.unwrap().len())).collect::<Vec<_>>();
        assert_eq!(shown(&open), [("Work".into(), 1), ("Home".into(), 1)]);
        open[0].hidden = true;
        assert_eq!(shown(&open), [("Home".into(), 1)]);
        // Not read yet.
        open.push(OpenFolder::new("/x/New"));
        assert_eq!(shown(&open), [("Home".into(), 1), ("New".into(), 0)]);
    }
}
