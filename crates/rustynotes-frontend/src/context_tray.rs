//! The AI context tray: notes picked in the file list, to copy all at once for
//! an AI chat.

use std::collections::HashMap;

use gloo_storage::{LocalStorage, Storage};
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::folders::is_inside;

use crate::components::navigation::notes_at;
use crate::components::note_panel::{self, Side};
use crate::export::{count, notice, size};
use crate::state::AppState;
use crate::tauri_ipc::{self, is_mac, Copied, PickedNote};

/// The paths in the tray, by the folders that are open. Not in the config, because the
/// settings window saves its own copy of that.
const NOTES_KEY: &str = "context-tray";

/// The most notes in the tray. More would not fit in any chat.
const MOST: usize = 300;

/// How many names of copied notes to show.
const NAMES: usize = 8;

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if is_mac() { "\u{2325}\u{2318}A" } else { "Ctrl+Alt+A" }
}

/// The keys to copy what is in it.
pub fn copy_shortcut() -> &'static str {
    if is_mac() { "\u{2325}\u{21e7}\u{2318}C" } else { "Ctrl+Alt+Shift+C" }
}

/// Bring back the notes of last time, and follow the folder and the menu. Only
/// for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    Effect::new(move |before: Option<Vec<String>>| {
        let folders = state.folder_paths();
        let before = before.unwrap_or_default();
        if before.iter().any(|folder| folders.contains(folder)) {
            if before != folders {
                set(&state, carried(state.context_tray.get_untracked(), &before, &folders));
            }
        } else if before != folders {
            state.context_tray.set(stored().remove(&key(&folders)).unwrap_or_default());
        }
        folders
    });
    tauri_ipc::listen_file_changed(move |paths| {
        if state.context_tray.with_untracked(|tray| paths.iter().any(|path| tray.contains(path))) {
            state.context_changes.update(|changes| *changes += 1);
        }
    });
    tauri_ipc::listen_window_event("menu:context", move || toggle(&state));
    tauri_ipc::listen_window_event("menu:copy-context", move || copy(&state));
}

fn key(folders: &[String]) -> String {
    folders.join("\n")
}

/// What is left of `tray` after `before` became `folders`: all but the notes in
/// a folder that was removed.
fn carried(tray: Vec<String>, before: &[String], folders: &[String]) -> Vec<String> {
    let is_in = |note: &String, folders: &[String]| folders.iter().any(|folder| is_inside(note, folder));
    tray.into_iter().filter(|note| is_in(note, folders) || !is_in(note, before)).collect()
}

fn stored() -> HashMap<String, Vec<String>> {
    LocalStorage::get(NOTES_KEY).unwrap_or_default()
}

/// Change what is in the tray.
pub fn set(state: &AppState, notes: Vec<String>) {
    let folders = untrack(|| state.folder_paths());
    if !folders.is_empty() {
        let mut all = stored();
        if notes.is_empty() {
            all.remove(&key(&folders));
        } else {
            all.insert(key(&folders), notes.clone());
        }
        if let Err(e) = LocalStorage::set(NOTES_KEY, all) {
            web_sys::console::error_1(&format!("remember context tray: {e}").into());
        }
    }
    state.context_tray.set(notes);
}

/// Whether the tray is on screen. The version history takes its place.
pub fn is_shown(state: &AppState) -> bool {
    note_panel::is_shown(state, Side::Context)
}

pub fn toggle(state: &AppState) {
    note_panel::toggle_side(state, Side::Context);
}

/// Whether the note at `path` is in the tray, or all the notes in the folder
/// there.
pub fn has(state: &AppState, path: &str) -> bool {
    state.context_tray.with(|tray| {
        if tray.is_empty() {
            return false;
        }
        let notes = state.file_tree.with(|tree| notes_at(tree, path));
        !notes.is_empty() && notes.iter().all(|note| tray.contains(note))
    })
}

/// `tray` with `notes`, or without them if it has them all.
fn toggled(tray: &[String], notes: &[String]) -> Vec<String> {
    if notes.iter().all(|note| tray.contains(note)) {
        return tray.iter().filter(|note| !notes.contains(note)).cloned().collect();
    }
    let new = notes.iter().filter(|note| !tray.contains(note));
    tray.iter().chain(new).cloned().collect()
}

/// Put the note at `path`, or the notes in the folder there, in the tray, or
/// take them out.
pub fn toggle_notes(state: &AppState, path: &str) {
    let mut notes = state.file_tree.with_untracked(|tree| notes_at(tree, path));
    if notes.is_empty() && state.active_file_path.with_untracked(|open| open.as_deref() == Some(path)) {
        // The open note can be from another folder.
        notes.push(path.to_owned());
    }
    if notes.is_empty() {
        return;
    }
    let tray = state.context_tray.with_untracked(|tray| toggled(tray, &notes));
    put(state, tray);
}

/// `set`, unless that is too much. Shows the tray.
fn put(state: &AppState, tray: Vec<String>) {
    if tray.len() > MOST {
        let detail = format!("The AI context holds up to {MOST}");
        state.notice.set(Some(notice(&format!("{} are too many", count(tray.len(), "note")), &detail)));
        return;
    }
    set(state, tray);
    note_panel::set_side(state, Some(Side::Context));
}

/// The notes in the tray, with the edits that aren't saved yet.
pub fn picked(state: &AppState) -> Vec<PickedNote> {
    let text = |path: &String| {
        if state.active_file_path.with(|open| open.as_ref() == Some(path)) {
            return state.is_dirty.get().then(|| state.active_file_content.get());
        }
        state.tabs.with(|tabs| {
            let tab = tabs.list.iter().find(|tab| tab.path.as_ref() == Some(path))?;
            Some(tab.draft.as_ref()?.content.clone())
        })
    };
    state.context_tray.with(|tray| tray.iter().map(|path| PickedNote { text: text(path), path: path.clone() }).collect())
}

/// Add the notes that the ones in the tray link to.
pub fn add_linked(state: &AppState) {
    let state = *state;
    let folders = untrack(|| state.link_folders());
    let notes = untrack(|| picked(&state));
    spawn_local(async move {
        let found = tauri_ipc::context_links(&notes, &folders).await;
        if untrack(|| state.link_folders()) != folders {
            return;
        }
        match found {
            Ok(found) => {
                let mut tray = state.context_tray.get_untracked();
                let before = tray.len();
                tray.extend(found.into_iter().filter(|path| !state.context_tray.with_untracked(|tray| tray.contains(path))));
                if tray.len() == before {
                    state.notice.set(Some(notice("No more linked notes found", "")));
                } else {
                    put(&state, tray);
                }
            }
            Err(e) => state.notice.set(Some(notice("Could not look for linked notes", &e))),
        }
    });
}

/// Copy everything in the tray.
pub fn copy(state: &AppState) {
    let state = *state;
    let notes = untrack(|| picked(&state));
    if notes.is_empty() {
        state.notice.set(Some(notice("There are no notes in the AI context", "Pick some in the file list first")));
        note_panel::set_side(&state, Some(Side::Context));
        return;
    }
    let folders = untrack(|| state.folder_paths());
    spawn_local(async move {
        let message = match tauri_ipc::copy_context(&notes, &folders).await {
            Ok(copied) => about(&copied, notes.len()),
            Err(e) => notice("Could not copy", &e),
        };
        state.notice.set(Some(message));
    });
}

/// What was copied of `asked` notes.
fn about(copied: &Copied, asked: usize) -> crate::state::Notice {
    let gone = asked - copied.notes.len().min(asked);
    if copied.notes.is_empty() {
        return notice("Nothing was copied", &format!("{} not found", count(gone, "note")));
    }
    let mut names = copied.notes.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", ");
    if copied.notes.len() > NAMES {
        names = format!("{names} and {} more", copied.notes.len() - NAMES);
    }
    let mut detail = vec![names];
    if copied.images > 0 {
        detail.push(format!("{} left out", count(copied.images, "image")));
    }
    if gone > 0 {
        detail.push(format!("{} not found", count(gone, "note")));
    }
    notice(&format!("Copied {}, {}", count(copied.notes.len(), "note"), size(copied.tokens)), &detail.join(". "))
}

/// What to call the notes at `paths`: the name, with the folder if there is
/// another with the same name.
pub fn names(paths: &[String]) -> Vec<String> {
    fn parts(path: &str) -> (&str, &str) {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        (folder.rsplit('/').next().unwrap_or_default(), name.strip_suffix(".md").unwrap_or(name))
    }
    let mut times: HashMap<&str, usize> = HashMap::new();
    for path in paths {
        *times.entry(parts(path).1).or_default() += 1;
    }
    let name = |path: &String| {
        let (folder, name) = parts(path);
        if times[name] > 1 && !folder.is_empty() { format!("{folder}/{name}") } else { name.to_owned() }
    };
    paths.iter().map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn puts_notes_in_and_takes_them_out() {
        let tray = toggled(&[], &list(&["/b", "/a"]));
        assert_eq!(tray, ["/b", "/a"]);
        let tray = toggled(&tray, &list(&["/a", "/c"]));
        assert_eq!(tray, ["/b", "/a", "/c"], "one was missing, so none go");
        assert_eq!(toggled(&tray, &list(&["/a", "/b"])), ["/c"]);
    }

    #[test]
    fn keeps_the_notes_when_folders_come_and_go() {
        let (one, two) = (list(&["/w"]), list(&["/w", "/h"]));
        let tray = list(&["/h/a", "/w/a", "/x/a"]);
        assert_eq!(carried(tray.clone(), &one, &two), tray);
        assert_eq!(carried(tray, &two, &one), ["/w/a", "/x/a"]);
    }

    #[test]
    fn says_what_was_copied() {
        let copied = |notes: usize| Copied { notes: (0..notes).map(|n| format!("{n}.md")).collect(), tokens: 4_000, images: 0 };
        assert_eq!(about(&copied(2), 2), notice("Copied 2 notes, about 4k tokens", "0.md, 1.md"));
        assert_eq!(about(&Copied { images: 1, ..copied(1) }, 2).detail, "0.md. 1 image left out. 1 note not found");
        assert!(about(&copied(10), 10).detail.ends_with("7.md and 2 more"));
        assert_eq!(about(&copied(0), 1), notice("Nothing was copied", "1 note not found"));
    }

    #[test]
    fn the_same_name_gets_its_folder() {
        assert_eq!(names(&list(&["/x/one/a.md", "/x/two/a.md", "/x/b.md"])), ["one/a", "two/a", "b"]);
    }
}
