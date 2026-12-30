//! Going back to an earlier copy of the open note, or to part of one. The
//! copies are kept by `src-tauri/src/history.rs`.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::Version;

use crate::changes::Review;
use crate::state::{AppState, Notice, SaveStatus};
use crate::{inbox, save, tauri_ipc};

/// The history on screen, in place of the editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// The newest first. That one is what the file says.
    pub versions: Vec<Version>,
    /// Whether `versions` has been read.
    pub loaded: bool,
    pub picked: Option<Version>,
    /// What the picked version says, once it has been read.
    pub copy: Option<String>,
    /// The note before and after each time something was restored.
    undo: Vec<(String, String)>,
}

impl Session {
    /// The version to start with: the last one that isn't on screen already.
    fn first_pick(&self, is_dirty: bool) -> Option<Version> {
        self.versions.get(usize::from(!is_dirty)).copied()
    }

    /// The version after the picked one in the list, or before it.
    fn next_pick(&self, down: bool) -> Option<Version> {
        let at = self.versions.iter().position(|version| Some(*version) == self.picked);
        let at = match at {
            Some(at) if down => at + 1,
            Some(at) => at.checked_sub(1)?,
            None => 0,
        };
        self.versions.get(at).copied()
    }

    /// What the note said before the last thing that was restored, if nothing
    /// has changed it since.
    fn undone(&self, note: &str) -> Option<&str> {
        self.undo.last().filter(|(_, after)| after == note).map(|(before, _)| before.as_str())
    }

    pub fn can_undo(&self, note: &str) -> bool {
        self.undone(note).is_some()
    }
}

/// `note` with one of its differences from `copy` made as in `copy`, or all.
fn restored(note: &str, copy: &str, change: Option<usize>) -> String {
    match (change, Review::new(note.to_owned(), copy.to_owned())) {
        (Some(index), Some(mut review)) => {
            review.decide(index, true);
            review.old
        }
        _ => copy.to_owned(),
    }
}

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if tauri_ipc::is_mac() { "\u{21e7}\u{2318}H" } else { "Ctrl+Shift+H" }
}

pub fn is_open(state: &AppState) -> bool {
    state.history.with_untracked(Option::is_some)
}

pub fn toggle(state: &AppState) {
    if is_open(state) {
        close(state);
    } else if state.active_file_path.with_untracked(Option::is_some) {
        inbox::close(state);
        state.review.set(None);
        state.place.set(None);
        state.focus_mode.set(false);
        state.history.set(Some(Session::default()));
    }
}

pub fn close(state: &AppState) {
    if is_open(state) {
        state.history.set(None);
    }
}

/// Read which versions there are.
pub fn load(state: &AppState) {
    let state = *state;
    let Some(path) = state.active_file_path.get_untracked() else { return };
    spawn_local(async move {
        let versions = tauri_ipc::note_versions(&path).await;
        if state.active_file_path.with_untracked(|open| open.as_ref() != Some(&path)) || !is_open(&state) {
            return;
        }
        match versions {
            Ok(versions) => {
                state.history.update(|session| {
                    if let Some(session) = session {
                        (session.versions, session.loaded) = (versions, true);
                    }
                });
                let first = state.history.with_untracked(|session| {
                    session.as_ref().filter(|session| session.picked.is_none())?.first_pick(state.is_dirty.get_untracked())
                });
                if let Some(first) = first {
                    pick(&state, first);
                }
            }
            Err(e) => state.save_status.set(SaveStatus::Error(format!("Could not read the history: {e}"))),
        }
    });
}

pub fn pick(state: &AppState, version: Version) {
    let state = *state;
    let Some(path) = state.active_file_path.get_untracked() else { return };
    let is_picked = move || state.history.with_untracked(|session| session.as_ref().is_some_and(|s| s.picked == Some(version)));
    if is_picked() {
        return;
    }
    state.history.update(|session| {
        if let Some(session) = session {
            (session.picked, session.copy) = (Some(version), None);
        }
    });
    spawn_local(async move {
        let copy = tauri_ipc::read_version(&path, version).await;
        if !is_picked() || state.active_file_path.with_untracked(|open| open.as_ref() != Some(&path)) {
            return;
        }
        match copy {
            Ok(copy) => state.history.update(|session| {
                if let Some(session) = session {
                    session.copy = Some(copy);
                }
            }),
            Err(e) => {
                web_sys::console::error_1(&format!("read_version: {e}").into());
                let detail = "It may have been thinned out just now".into();
                state.notice.set(Some(Notice { text: "This copy could not be read".into(), detail }));
                load(&state);
            }
        }
    });
}

pub fn step(state: &AppState, down: bool) {
    if let Some(version) = state.history.with_untracked(|session| session.as_ref()?.next_pick(down)) {
        pick(state, version);
    }
}

/// Bring back what the picked version says: all of it, or only the change with
/// this number.
pub fn restore(state: &AppState, change: Option<usize>) {
    let Some(copy) = state.history.with_untracked(|session| session.as_ref()?.copy.clone()) else { return };
    put(state, move |note| {
        let new = restored(note, &copy, change);
        (new != note).then_some(new)
    }, true);
}

pub fn undo(state: &AppState) {
    let state_now = *state;
    put(state, move |note| {
        state_now.history.with_untracked(|session| session.as_ref()?.undone(note).map(str::to_owned))
    }, false);
}

/// Replace the note and save it. Unsaved edits are saved first, so that there
/// is a copy with them too.
fn put(state: &AppState, new: impl FnOnce(&str) -> Option<String> + 'static, can_undo: bool) {
    let state = *state;
    let path = state.active_file_path.get_untracked();
    spawn_local(async move {
        if state.is_dirty.get_untracked() && !save::perform_save(&state).await {
            return;
        }
        if !is_open(&state) || state.active_file_path.get_untracked() != path {
            return;
        }
        let note = state.active_file_content.get_untracked();
        let Some(new) = new(&note) else { return };
        state.history.update(|session| {
            let Some(session) = session else { return };
            if can_undo {
                session.undo.push((note, new.clone()));
            } else {
                session.undo.pop();
            }
        });
        state.active_file_content.set(new);
        state.is_dirty.set(true);
        save::save_restored(&state).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::ChangedBy;

    #[test]
    fn restores_a_part_or_everything() {
        let (note, copy) = ("One.\n\nTwo now.\n\nThree now.\n", "One.\n\nTwo.\n\nThree.\n");
        assert_eq!(restored(note, copy, Some(0)), "One.\n\nTwo.\n\nThree now.\n");
        assert_eq!(restored(note, copy, Some(1)), "One.\n\nTwo now.\n\nThree.\n");
        assert_eq!(restored(note, copy, None), copy);
        assert_eq!(restored("a", "a\n", None), "a\n");
    }

    #[test]
    fn picks_versions() {
        let versions: Vec<_> = [3, 2, 1].map(|time| Version { time, by: ChangedBy::Here }).into();
        let mut session = Session { versions: versions.clone(), ..Default::default() };
        assert_eq!(session.first_pick(false), Some(versions[1]));
        assert_eq!(session.first_pick(true), Some(versions[0]));
        assert_eq!(session.next_pick(true), Some(versions[0]));
        session.picked = Some(versions[1]);
        assert_eq!((session.next_pick(false), session.next_pick(true)), (Some(versions[0]), Some(versions[2])));
        session.picked = Some(versions[2]);
        assert_eq!(session.next_pick(true), None);
        assert_eq!(Session { versions: vec![versions[0]], ..Default::default() }.first_pick(false), None);
    }

    #[test]
    fn undoes_only_what_it_restored() {
        let session = Session { undo: vec![("a".into(), "b".into())], ..Default::default() };
        assert_eq!(session.undone("b"), Some("a"));
        assert!(!session.can_undo("changed since"));
    }
}
