//! Switching between workspaces. The one on screen is in `AppState::folders` and
//! `AppState::tabs`, like when there is only one. The others wait here.

use std::collections::HashMap;

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::workspaces::{Workspace, Workspaces};
use rustynotes_common::{FolderNotes, OpenFolder, OpenedNote};

use crate::export::notice;
use crate::state::{AppState, Matches};
use crate::tabs::Tabs;
use crate::{folders, history, inbox, phone, save, tauri_ipc};

/// What a workspace had on screen, with the edits that aren't saved. Only for
/// those that were left since the app started.
#[derive(Clone)]
struct Parked {
    tabs: Tabs,
    lists: Vec<FolderNotes>,
}

/// What the dialog asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    New,
    Rename(u32),
    Remove(u32),
}

#[derive(Clone, Copy)]
pub struct State {
    all: RwSignal<Workspaces>,
    parked: RwSignal<HashMap<u32, Parked>>,
    /// Counts the switches, so that the last one wins.
    switches: RwSignal<u32>,
    pub dialog: RwSignal<Option<Ask>>,
}

impl State {
    pub fn new() -> Self {
        Self {
            all: RwSignal::new(Workspaces::default()),
            parked: RwSignal::new(HashMap::new()),
            switches: RwSignal::new(0),
            dialog: RwSignal::new(None),
        }
    }

    pub fn current(&self) -> u32 {
        self.all.with(|all| all.current)
    }

    pub fn are_several(&self) -> bool {
        self.all.with(Workspaces::are_several)
    }

    /// The name that was given to one, or blank.
    pub fn name(&self, id: u32) -> String {
        self.all.with(|all| all.get(id).map(|one| one.name.clone()).unwrap_or_default())
    }

    /// One that isn't on screen and has unsaved edits.
    pub fn with_draft(&self) -> Option<u32> {
        self.parked.with(|parked| parked.iter().find(|(_, one)| one.tabs.with_draft().is_some()).map(|(id, _)| *id))
    }
}

/// Call once, before the last note shows. Only for the window with the file list.
pub fn init(state: &AppState, saved: Workspaces) {
    let state = *state;
    state.workspaces.all.set(saved);
    tauri_ipc::listen_window_event("menu:new-workspace", move || ask(&state, Ask::New));
}

/// The id of each and what to call it.
pub fn labels(state: &AppState) -> Vec<(u32, String)> {
    state.workspaces.all.with(|all| state.folders.with(|open| all.labels(open)))
}

pub fn label(state: &AppState, id: u32) -> String {
    labels(state).into_iter().find(|(other, _)| *other == id).map(|(_, label)| label).unwrap_or_default()
}

pub fn ask(state: &AppState, what: Ask) {
    if !phone::is_phone() {
        state.folder_menu.set(false);
        if let Ask::Remove(id) = what {
            if has_drafts(state, id) {
                return refuse(state, id);
            }
        }
        state.workspaces.dialog.set(Some(what));
    }
}

async fn keep(state: &AppState) {
    if let Err(e) = tauri_ipc::save_workspaces(&state.workspaces.all.get_untracked()).await {
        state.notice.set(Some(notice("Your workspaces were not saved", &e)));
    }
}

pub fn switch(state: &AppState, id: u32) {
    let state = *state;
    spawn_local(async move {
        go(&state, id).await;
    });
}

/// Go to the one at this place in the list, counted from 0.
pub fn switch_to_place(state: &AppState, at: usize) {
    let id = state.workspaces.all.with_untracked(|all| all.list.get(at).map(|one| one.id));
    if let Some(id) = id.filter(|_| !phone::is_phone()) {
        switch(state, id);
    }
}

/// The tabs of a workspace, and the note of the current one as it is on disk,
/// unless it has unsaved edits. Notes that are gone lose their tab.
async fn tabs_of(state: &AppState, one: &Workspace) -> (Tabs, Option<(String, OpenedNote)>) {
    let parked = state.workspaces.parked.with_untracked(|parked| parked.get(&one.id).map(|parked| parked.tabs.clone()));
    let mut tabs = parked.unwrap_or_else(|| match one.note.as_ref().or(one.tabs.first()) {
        Some(note) => Tabs::remembered(one.tabs.clone(), one.stacks.clone(), note),
        None => Tabs::default(),
    });
    let mut there = tabs.paths();
    if !there.is_empty() {
        there = tauri_ipc::notes_there(&there).await.unwrap_or(there);
    }
    loop {
        tabs.keep_notes(&there);
        let current = tabs.get(tabs.current()).cloned();
        let Some(path) = current.filter(|tab| tab.draft.is_none()).and_then(|tab| tab.path) else {
            return (tabs, None);
        };
        match tauri_ipc::open_note(&path).await {
            Ok(note) => return (tabs, Some((path, note))),
            // It can't be read, so try the next.
            Err(_) => there.retain(|other| *other != path),
        }
    }
}

/// Show another workspace. Says whether it is on screen now. Nothing is asked
/// about unsaved edits: they stay in their tabs, in the workspace that is left.
pub async fn go(state: &AppState, id: u32) -> bool {
    let own = state.workspaces;
    let turn = own.switches.get_untracked() + 1;
    own.switches.set(turn);
    if own.all.with_untracked(|all| all.current) == id {
        return true;
    }
    let Some(to) = own.all.with_untracked(|all| all.get(id).cloned()) else { return false };
    // All of it first, so that the window changes at once.
    let (tabs, note) = tabs_of(state, &to).await;
    if !save::settle(state).await || own.switches.get_untracked() != turn {
        return false;
    }

    inbox::close(state);
    history::close(state);
    state.place.set(None);
    state.ready_to_type.set(None);
    state.opening_file.set(None);
    state.matches.set(Matches::default());
    save::put_away(state);
    let left = state.tabs.get_untracked();
    let leaving = Workspace {
        folders: state.folders.get_untracked(),
        note: state.active_file_path.get_untracked(),
        tabs: left.paths(),
        stacks: left.saved_stacks(),
        expanded: Some(state.expanded_folders.with_untracked(|open| open.iter().cloned().collect())),
        ..Workspace::default()
    };
    let parked = Parked { tabs: left, lists: state.folder_lists.get_untracked() };
    let mut lists = Vec::new();
    own.parked.update(|all| {
        all.insert(own.all.with_untracked(|all| all.current), parked);
        lists = all.remove(&id).map(|parked| parked.lists).unwrap_or_default();
    });
    own.all.update(|all| all.switch(leaving, id));

    state.tabs.set(tabs);
    folders::show_remembered(state, to.folders, lists);
    if let Some(expanded) = to.expanded {
        state.expanded_folders.set(expanded.into_iter().collect());
    }
    save::show_current(state, note);
    keep(state).await;
    folders::keep(state).await;
    true
}

/// Make a workspace and go to it.
pub async fn make(state: &AppState, name: &str, folders: Vec<OpenFolder>) {
    let mut id = 0;
    state.workspaces.all.update(|all| id = all.add(name, folders));
    if !go(state, id).await {
        keep(state).await;
    }
}

/// Make one with the folders that are open now.
pub fn make_here(state: &AppState, name: &str) {
    let name = match name.trim() {
        // By its folders, it would be called the same as this one.
        "" => format!("Workspace {}", state.workspaces.all.with_untracked(|all| all.list.len() + 1)),
        name => name.to_owned(),
    };
    let state = *state;
    spawn_local(async move { make(&state, &name, state.folders.get_untracked()).await });
}

/// Ask for folders and make one with them.
pub fn make_elsewhere(state: &AppState, name: String) {
    let state = *state;
    spawn_local(async move {
        let picked = folders::pick(true).await;
        if picked.is_empty() {
            return;
        }
        let open = picked.iter().fold(Vec::new(), |open, path| rustynotes_common::folders::add(&open, path));
        state.workspaces.dialog.set(None);
        make(&state, &name, open).await;
    });
}

pub fn rename(state: &AppState, id: u32, name: &str) {
    let state = *state;
    state.workspaces.all.update(|all| all.rename(id, name));
    spawn_local(async move { keep(&state).await });
}

fn has_drafts(state: &AppState, id: u32) -> bool {
    if state.workspaces.all.with_untracked(|all| all.current) == id {
        return state.tabs.with_untracked(|tabs| tabs.with_draft().is_some()) || state.is_dirty.get_untracked() && !save::saves_itself(state);
    }
    state.workspaces.parked.with_untracked(|parked| parked.get(&id).is_some_and(|one| one.tabs.with_draft().is_some()))
}

fn refuse(state: &AppState, id: u32) {
    let name = untrack(|| label(state, id));
    state.notice.set(Some(notice(&format!("{name} has unsaved edits"), "Save them or close their tabs first")));
}

/// Forget a workspace. Its folders and notes stay as they are.
pub fn remove(state: &AppState, id: u32) {
    let state = *state;
    let own = state.workspaces;
    spawn_local(async move {
        if own.all.with_untracked(|all| all.current) == id {
            let Some(next) = own.all.with_untracked(|all| all.beside(id)) else { return };
            if !go(&state, next).await {
                return;
            }
            // Typed in the meantime.
            if has_drafts(&state, id) {
                return refuse(&state, id);
            }
        }
        own.all.update(|all| all.remove(id));
        own.parked.update(|parked| {
            parked.remove(&id);
        });
        keep(&state).await;
    });
}
