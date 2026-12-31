//! The notes that were open last, for the start page and the search box. Like
//! the sidebar's state, they are not in the config, which the settings window
//! saves its own copy of.

use gloo_storage::{LocalStorage, Storage};
use leptos::prelude::*;

use crate::components::navigation::notes_at;
use crate::state::AppState;

const STORAGE_KEY: &str = "recent-notes";
/// More than are shown, as some can be gone or in a hidden folder.
const KEPT: usize = 30;

/// `recent` after opening `note`.
fn after(mut recent: Vec<String>, note: String) -> Vec<String> {
    recent.retain(|other| *other != note);
    recent.insert(0, note);
    recent.truncate(KEPT);
    recent
}

/// Call once, before the first note opens. Only for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    state.recent.set(LocalStorage::get(STORAGE_KEY).unwrap_or_default());
    Effect::new(move |_| {
        let Some(note) = state.active_file_path.get() else { return };
        state.recent.update(|recent| *recent = after(std::mem::take(recent), note));
        if let Err(e) = LocalStorage::set(STORAGE_KEY, state.recent.get_untracked()) {
            web_sys::console::error_1(&format!("remember recent notes: {e}").into());
        }
    });
}

/// The latest ones that are in the file list, without the open one.
pub fn list(state: &AppState, most: usize) -> Vec<String> {
    let open = state.active_file_path.get();
    state.file_tree.with(|tree| {
        state.recent.with(|recent| {
            let is_there = |note: &&String| Some(*note) != open.as_ref() && !notes_at(tree, note).is_empty();
            recent.iter().filter(is_there).take(most).cloned().collect()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_the_latest_first() {
        let list = |notes: &[&str]| notes.iter().map(|note| note.to_string()).collect::<Vec<_>>();
        assert_eq!(after(list(&["a", "b", "c"]), "c".into()), list(&["c", "a", "b"]));
        assert_eq!(after(list(&["a"]), "b".into()), list(&["b", "a"]));
        assert_eq!(after((0..KEPT).map(|n| n.to_string()).collect(), "a".into()).len(), KEPT);
    }
}
