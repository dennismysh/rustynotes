//! Going through what another program changed in the open note.
//!
//! There are two cases. A note without unsaved edits already shows the new text,
//! as the file does: rejecting a change takes it out again. With unsaved edits
//! the editor keeps the person's text, and accepting a change puts it in.

use leptos::prelude::*;
use rustynotes_common::append_entry;

use crate::changes::{lines, merge, Known, Review};
use crate::state::{AppState, Notice, Place, SaveStatus};
use crate::{inbox, save, tauri_ipc};

/// A review on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub review: Review,
    /// What the file says, if the editor holds unsaved edits instead.
    held: Option<String>,
    /// The change that the keys work on.
    pub at: usize,
    /// Whether to save what is decided, as there were no other unsaved edits.
    saves: bool,
}

impl Session {
    pub fn has_unsaved_edits(&self) -> bool {
        self.held.is_some()
    }
}

pub fn is_open(state: &AppState) -> bool {
    state.review.with_untracked(Option::is_some)
}

fn path_of(state: &AppState) -> Option<String> {
    state.active_file_path.get_untracked()
}

// ---- Keeping track of the notes ----

/// The note at `path` was read from disk, and is about to be shown. `before` is
/// what `OpenedNote` says.
pub fn read(state: &AppState, path: &str, content: &str, before: Option<String>) {
    state.known.update(|known| match known.get_mut(path) {
        Some(note) => note.changed(content),
        None => {
            known.insert(path.to_owned(), Known::opened(content, before));
        }
    });
}

/// The person changed the note at `path`.
pub fn edited(state: &AppState, path: &str, content: &str) {
    state.known.update(|known| {
        if let Some(note) = known.get_mut(path) {
            note.edited(content);
        }
    });
}

/// What is left to review in the note at `path` once it is saved as `content`:
/// the note without those changes.
pub fn before_with(state: &AppState, path: &str, content: &str) -> Option<String> {
    let mut known = state.known.with_untracked(|known| known.get(path).cloned())?;
    known.edited(content);
    known.before().map(str::to_owned)
}

/// Remember what is left to review for the next time the note is opened. With
/// unsaved edits, that has to wait until they are saved.
fn remember(state: &AppState) {
    let Some(path) = path_of(state) else { return };
    let before = state.known.with_untracked(|known| known.get(&path)?.before().map(str::to_owned));
    if before.is_some() && state.is_dirty.get_untracked() {
        return;
    }
    leptos::task::spawn_local(async move {
        if let Err(e) = tauri_ipc::set_unreviewed(&path, before.as_deref()).await {
            web_sys::console::error_1(&format!("set_unreviewed: {e}").into());
        }
    });
}

/// The open note is about to be replaced. Edits that aren't on disk are kept in
/// its tab, or were given up.
pub fn leave(state: &AppState) {
    state.review.set(None);
    let (path, disk) = (path_of(state), state.disk_content.get_untracked());
    let (Some(path), Some(disk)) = (path, disk) else { return };
    state.known.update(|known| known.entry(path).or_insert_with(|| Known::new(&disk)).edited(&disk));
}

/// A note was saved in another window of the app, so there is nothing to review.
pub fn saved_in_other_window(state: &AppState, path: &str, content: String) {
    edited(state, path, &content);
    let is_shown = state.active_file_path.with_untracked(|open| open.as_deref() == Some(path));
    // Quick capture only adds to the end, which can't be in the way of unsaved edits.
    let added = state.disk_content.with_untracked(|disk| Some(content.strip_prefix(disk.as_deref()?)?.trim_start_matches('\n').to_owned()));
    let is_held_up = state.save_in_flight.get_untracked() || state.disk_conflict.get_untracked();
    if let (true, true, false, Some(added)) = (is_shown, state.is_dirty.get_untracked(), is_held_up, added) {
        state.disk_content.set(Some(content));
        state.active_file_content.update(|note| *note = append_entry(note, &added));
        return;
    }
    if is_shown && !state.is_dirty.get_untracked() && !state.save_in_flight.get_untracked() {
        state.review.set(None);
        state.disk_content.set(Some(content.clone()));
        state.active_file_content.set(content);
    }
}

// ---- The review ----

/// Go through the changes that haven't been reviewed yet.
pub fn open(state: &AppState) {
    let Some(path) = path_of(state) else { return };
    state.place.set(None);
    state.history.set(None);
    inbox::close(state);
    if state.disk_conflict.get_untracked() {
        let state = *state;
        leptos::task::spawn_local(async move {
            let theirs = tauri_ipc::read_file(&path).await;
            if state.active_file_path.with_untracked(|open| open.as_ref() != Some(&path)) {
                return;
            }
            match theirs {
                Ok(theirs) => open_held(&state, theirs),
                Err(e) => state.save_status.set(SaveStatus::Error(format!("Could not read the file: {e}"))),
            }
        });
        return;
    }

    let content = state.active_file_content.get_untracked();
    edited(state, &path, &content);
    let review = state.known.with_untracked(|known| known.get(&path).and_then(Known::review));
    if review.is_none() {
        state.review.set(None);
        nothing_to_review(state);
        return;
    }
    let saves = !state.is_dirty.get_untracked();
    state.review.set(review.map(|review| Session { review, held: None, at: 0, saves }));
}

/// Review the changes in the file against the unsaved edits.
fn open_held(state: &AppState, theirs: String) {
    let mine = state.active_file_content.get_untracked();
    let base = state.disk_content.get_untracked().unwrap_or_default();
    let merged = merge(&base, &mine, &theirs);
    match Review::new(mine, merged) {
        Some(review) => state.review.set(Some(Session { review, held: Some(theirs), at: 0, saves: false })),
        None => {
            state.review.set(None);
            agree(state, theirs);
            nothing_to_review(state);
        }
    }
}

fn nothing_to_review(state: &AppState) {
    let detail = "Your note already says the same".into();
    state.notice.set(Some(Notice { text: "Nothing left to review".into(), detail }));
}

/// The editor has everything it should have of `theirs`, what the file says. A
/// save may now replace it.
fn agree(state: &AppState, theirs: String) {
    let content = state.active_file_content.get_untracked();
    if let Some(path) = path_of(state) {
        edited(state, &path, &content);
    }
    state.is_dirty.set(content != theirs);
    state.disk_content.set(Some(theirs));
    state.disk_conflict.set(false);
    if matches!(state.save_status.get_untracked(), SaveStatus::Error(_)) {
        state.save_status.set(SaveStatus::Idle);
    }
}

/// The file changed again, to `theirs`, while there are unsaved edits.
pub fn refresh(state: &AppState, theirs: &str) {
    let is_old = state.review.with_untracked(|session| {
        session.as_ref().is_some_and(|session| session.held.as_deref() != Some(theirs))
    });
    if is_old {
        open_held(state, theirs.to_owned());
    }
}

/// The file and the editor no longer disagree.
pub fn close_if_held(state: &AppState) {
    if state.review.with_untracked(|session| session.as_ref().is_some_and(Session::has_unsaved_edits)) {
        state.review.set(None);
    }
}

/// Go to another change, counted from 0.
pub fn go_to(state: &AppState, at: usize) {
    state.review.update(|session| {
        if let Some(session) = session {
            session.at = at.min(session.review.hunks().len().saturating_sub(1));
        }
    });
}

/// Accept or reject the change with this number.
pub fn decide(state: &AppState, index: usize, accept: bool) {
    change(state, |review| {
        review.decide(index, accept);
        true
    });
}

pub fn decide_all(state: &AppState, accept: bool) {
    change(state, |review| {
        review.decide_all(accept);
        true
    });
}

pub fn undo(state: &AppState) {
    change(state, Review::undo);
}

fn change(state: &AppState, f: impl FnOnce(&mut Review) -> bool) {
    let Some(mut session) = state.review.get_untracked() else { return };
    if !f(&mut session.review) {
        return;
    }
    session.at = session.at.min(session.review.hunks().len().saturating_sub(1));

    let review = &session.review;
    let content = if session.held.is_some() { &review.old } else { &review.new };
    let is_new = state.active_file_content.with_untracked(|note| note != content);
    if is_new {
        state.active_file_content.set(content.clone());
        state.is_dirty.set(true);
    }
    if session.held.is_none() {
        if let Some(path) = path_of(state) {
            state.known.update(|known| {
                known.insert(path, Known::reviewed(review));
            });
            remember(state);
        }
    } else if review.is_done() {
        // From here on it goes as if there had been no unsaved edits.
        agree(state, session.held.take().unwrap_or_default());
        // Changes from before the unsaved edits come next, and are apart.
        if state.known.with_untracked(|known| path_of(state).and_then(|path| known.get(&path)?.review()).is_some()) {
            session.review.forget();
        }
    }

    let saves = session.saves && is_new;
    state.review.set(Some(session));
    if saves {
        let state = *state;
        leptos::task::spawn_local(async move {
            // The file can have changed again just now.
            if !save::perform_save(&state).await && state.disk_conflict.get_untracked() && is_open(&state) {
                open(&state);
            }
        });
    }
}

/// Go back to the editor, at the change that was looked at last. What wasn't
/// decided can be reviewed later.
pub fn close(state: &AppState) {
    let Some(session) = state.review.get_untracked() else { return };
    let place = path_of(state).and_then(|path| {
        let line = session.review.hunks().get(session.at)?.new.start;
        state.active_file_content.with_untracked(|note| {
            let mut lines = lines(note).into_iter().enumerate().skip(line);
            let (line, text) = lines.find(|(_, text)| !text.trim().is_empty())?;
            Some(Place { path, line, text: text.to_owned(), query: String::new(), heading: None })
        })
    });
    state.review.set(None);
    state.place.set(place);
}

/// Keep everything without going through it.
pub fn accept_unseen(state: &AppState) {
    let Some(path) = path_of(state) else { return };
    state.known.update(|known| {
        if let Some(note) = known.get_mut(&path) {
            note.accept();
        }
    });
    remember(state);
}
