//! Going through what quick capture saved, one at a time: each goes to another
//! note or is deleted. The notes are changed by `src-tauri/src/inbox.rs`.

use gloo_storage::{LocalStorage as Stored, Storage};
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::inbox::{captures, put_back, take, take_out, Capture, Filed, FiledIn, Inbox, Leftover, Target, Written};
use rustynotes_common::{append_entry, folders, FileNode};
use rustynotes_rich::outline;

use crate::components::navigation::notes_at;
use crate::export::notice;
use crate::state::{AppState, Place};
use crate::tauri_ipc::{self, is_mac};
use crate::{history, review, save};

/// The notes that captures went to last, and the folders of new ones.
pub const RECENT_NOTES: &str = "inbox-notes";
pub const RECENT_FOLDERS: &str = "inbox-folders";
const MAX_RECENT: usize = 5;

/// The longest name to suggest for a new note, in characters.
const MAX_NAME: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picking {
    /// The note to add to.
    Note,
    /// The name and the folder of a new note.
    New,
}

/// Every field is a signal, so copies refer to the same state.
#[derive(Clone, Copy)]
pub struct State {
    pub found: RwSignal<Inbox>,
    /// Open it with `toggle`.
    pub is_open: RwSignal<bool>,
    /// The capture on screen, counted from 0.
    pub at: RwSignal<usize>,
    pub picking: RwSignal<Option<Picking>>,
    /// Why the last thing didn't work.
    pub error: RwSignal<String>,
    /// What was filed, and how to say it. The last one can be undone first.
    done: RwSignal<Vec<(Filed, String)>>,
    /// Something is being filed or put back.
    busy: RwSignal<bool>,
    /// Counts the reads, so that only the latest one is used.
    reads: StoredValue<u32>,
}

impl State {
    pub fn new() -> Self {
        Self {
            found: RwSignal::new(Inbox::default()),
            is_open: RwSignal::new(false),
            at: RwSignal::new(0),
            picking: RwSignal::new(None),
            error: RwSignal::new(String::new()),
            done: RwSignal::new(Vec::new()),
            busy: RwSignal::new(false),
            reads: StoredValue::new(0),
        }
    }

    pub fn count(&self) -> usize {
        self.found.with(|inbox| inbox.captures.len())
    }

    pub fn capture(&self) -> Option<Capture> {
        self.found.with(|inbox| inbox.captures.get(self.at.get()).cloned())
    }

    /// What was filed last.
    pub fn last(&self) -> Option<String> {
        self.done.with(|done| done.last().map(|(_, text)| text.clone()))
    }

    /// Show these captures, staying at the same one.
    fn set(&self, inbox: Inbox) {
        if self.found.with_untracked(|old| *old == inbox) {
            return;
        }
        let at = untrack(|| self.capture()).and_then(|old| place_of(&inbox.captures, &old));
        let at = at.unwrap_or(self.at.get_untracked()).min(inbox.captures.len().saturating_sub(1));
        if at != self.at.get_untracked() {
            self.at.set(at);
        }
        self.found.set(inbox);
    }
}

fn place_of(captures: &[Capture], wanted: &Capture) -> Option<usize> {
    let same = captures.iter().enumerate().filter(|(_, capture)| capture.source == wanted.source);
    same.min_by_key(|(_, capture)| capture.line.abs_diff(wanted.line)).map(|(at, _)| at)
}

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if is_mac() { "\u{2325}\u{2318}I" } else { "Ctrl+Alt+I" }
}

/// Follow the menu and the disk. Only for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_window_event("menu:inbox", move || toggle(&state));
    let is_inbox = move |path: &str| {
        let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_lowercase();
        // The watcher can give another path for the same note, without links in it.
        state.inbox.found.with_untracked(|inbox| inbox.path.as_ref().is_some_and(|inbox| name(inbox) == name(path)))
    };
    tauri_ipc::listen_file_changed(move |paths| {
        if paths.iter().any(|path| is_inbox(path)) {
            load(&state);
        }
    });
    tauri_ipc::listen_note_saved(move |path, _| {
        if is_inbox(&path) {
            load(&state);
        }
    });
    // Another folder can have another inbox, and it can be chosen in Settings.
    let from = Memo::new(move |_| {
        let chosen = state.app_config.with(|config| config.as_ref().map(|config| config.capture_note.clone()));
        (state.folder_paths(), chosen, state.tree_loaded.get())
    });
    Effect::new(move |_| {
        // Not before the notes are on screen.
        if from.get().2 {
            load(&state);
        }
    });
}

fn load(state: &AppState) {
    let inbox = state.inbox;
    inbox.reads.update_value(|reads| *reads = reads.wrapping_add(1));
    let own = inbox.reads.get_value();
    spawn_local(async move {
        let read = tauri_ipc::read_inbox().await;
        if inbox.reads.get_value() != own {
            return;
        }
        match read {
            Ok(read) => inbox.set(read),
            Err(e) => web_sys::console::error_1(&e.into()),
        }
    });
}

pub fn is_open(state: &AppState) -> bool {
    state.inbox.is_open.get_untracked()
}

pub fn toggle(state: &AppState) {
    if is_open(state) {
        close(state);
        // Once it is there.
        request_animation_frame(save::focus_editor);
        return;
    }
    if !untrack(|| state.has_folder()) {
        return;
    }
    let state = *state;
    spawn_local(async move {
        let path = state.inbox.found.with_untracked(|inbox| inbox.path.clone());
        // Or they would be left behind when their capture goes.
        let has_edits = path.is_some() && state.active_file_path.get_untracked() == path && state.is_dirty.get_untracked();
        if has_edits && !save::perform_save(&state).await {
            return;
        }
        history::close(&state);
        state.review.set(None);
        state.place.set(None);
        state.focus_mode.set(false);
        state.inbox.picking.set(None);
        state.inbox.error.set(String::new());
        state.inbox.is_open.set(true);
        load(&state);
    });
}

pub fn close(state: &AppState) {
    if is_open(state) {
        state.inbox.is_open.set(false);
    }
}

pub fn step(state: &AppState, down: bool) {
    let inbox = state.inbox;
    let (at, last) = (inbox.at.get_untracked(), untrack(|| inbox.count()).saturating_sub(1));
    let next = if down { (at + 1).min(last) } else { at.saturating_sub(1) };
    if next != at {
        inbox.at.set(next);
        inbox.error.set(String::new());
    }
}

/// Open the inbox at the capture on screen.
pub fn edit(state: &AppState) {
    let Some(path) = state.inbox.found.with_untracked(|inbox| inbox.path.clone()) else { return };
    let Some(capture) = untrack(|| state.inbox.capture()) else { return };
    let text = capture.source.lines().next().unwrap_or_default().to_owned();
    save::open_at(state, Place { path, line: capture.line, text, query: String::new(), heading: None });
}

/// Run `f`, which changes notes on disk, while nothing else is saved.
async fn alone<T>(state: &AppState, f: impl std::future::Future<Output = T>) -> T {
    while state.save_in_flight.get_untracked() {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    state.save_in_flight.set(true);
    let result = f.await;
    state.save_in_flight.set(false);
    result
}

fn note_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

fn describe(to: &Target, filed: &Filed) -> String {
    let name = filed.to.as_ref().map(|to| note_name(&to.note.path)).unwrap_or_default();
    match to {
        Target::Nowhere => "Deleted".into(),
        Target::Note(_) | Target::Daily(_) | Target::Inbox => format!("Added to {name}"),
        Target::TaskIn(_) | Target::Tasks => format!("Task added to {name}"),
        Target::New(_) => format!("New note {name}"),
    }
}

/// Move `capture` out of the inbox.
pub fn file(state: &AppState, capture: Capture, to: Target) {
    let state = *state;
    let inbox = state.inbox;
    let Some(path) = inbox.found.with_untracked(|inbox| inbox.path.clone()) else { return };
    if inbox.busy.get_untracked() {
        return;
    }
    inbox.busy.set(true);
    spawn_local(async move {
        let result = alone(&state, async {
            let filed = tauri_ipc::file_capture(&path, &capture, &to).await;
            if let Ok(Some(filed)) = &filed {
                if let Some(FiledIn { note, entry, is_new: false }) = &filed.to {
                    adopt(&state, note, |note| Some(append_entry(note, entry)));
                }
                adopt(&state, &filed.inbox, |note| take(note, &filed.capture).map(|(note, _)| note));
            }
            filed
        })
        .await;
        inbox.busy.set(false);
        match result {
            Ok(Some(filed)) => {
                remember_target(&to);
                inbox.error.set(String::new());
                inbox.picking.set(None);
                let text = describe(&to, &filed);
                inbox.set(after(&filed.inbox));
                inbox.done.update(|done| done.push((filed, text)));
            }
            Ok(None) => {
                inbox.picking.set(None);
                inbox.error.set("This one was changed or removed in the inbox".into());
            }
            Err(e) => inbox.error.set(e),
        }
        load(&state);
    });
}

/// Put back what was filed last.
pub fn undo(state: &AppState) {
    let state = *state;
    let inbox = state.inbox;
    if inbox.busy.get_untracked() {
        return;
    }
    let Some((filed, text)) = inbox.done.try_update(Vec::pop).flatten() else { return };
    inbox.busy.set(true);
    spawn_local(async move {
        let result = alone(&state, async {
            let unfiled = tauri_ipc::unfile_capture(&filed).await;
            if let Ok(unfiled) = &unfiled {
                adopt(&state, &unfiled.inbox, |note| Some(put_back(note, &filed.capture, filed.index)));
                if let (Leftover::Note(note), Some(to)) = (&unfiled.note, &filed.to) {
                    adopt(&state, note, |note| take_out(note, &to.entry));
                }
            }
            unfiled
        })
        .await;
        inbox.busy.set(false);
        match result {
            Ok(unfiled) => {
                inbox.error.set(String::new());
                // Show the one that came back.
                inbox.found.set(after(&unfiled.inbox));
                inbox.at.set(filed.index);
                if let (Leftover::Edited, Some(to)) = (unfiled.note, &filed.to) {
                    let name = note_name(&to.note.path);
                    state.notice.set(Some(notice("Back in the inbox", &format!("{name} was edited since, so it is still there too"))));
                }
            }
            Err(e) => {
                inbox.error.set(format!("Could not undo: {e}"));
                inbox.done.update(|done| done.push((filed, text)));
            }
        }
        load(&state);
    });
}

/// What is in the inbox once it was written.
fn after(inbox: &Written) -> Inbox {
    Inbox { path: Some(inbox.path.clone()), captures: captures(&inbox.content) }
}

/// `note` was changed on disk by `change`. Have the app go on from there, also
/// if there are unsaved edits. If the app had something else, that is a
/// change by another program, and is found as usual.
fn adopt(state: &AppState, note: &Written, change: impl Fn(&str) -> Option<String>) {
    let Written { path, content } = note;
    let fits = |disk: &Option<String>| disk.as_deref().and_then(&change).as_ref() == Some(content);
    if state.active_file_path.with_untracked(|open| open.as_ref() == Some(path)) {
        if !state.disk_content.with_untracked(fits) || state.disk_conflict.get_untracked() {
            return;
        }
        let new = if state.is_dirty.get_untracked() {
            state.active_file_content.with_untracked(|mine| change(mine))
        } else {
            Some(content.clone())
        };
        if let Some(new) = new {
            review::edited(state, path, content);
            state.disk_content.set(Some(content.clone()));
            state.active_file_content.set(new);
        }
        return;
    }
    review::edited(state, path, content);
    state.tabs.update(|tabs| {
        let tab = tabs.list.iter_mut().find(|tab| tab.path.as_ref() == Some(path));
        let Some(draft) = tab.and_then(|tab| tab.draft.as_mut()) else { return };
        if let Some(new) = change(&draft.content).filter(|_| fits(&draft.disk_content)) {
            (draft.content, draft.disk_content) = (new, Some(content.clone()));
        }
    });
}

// ---- Where to ----

pub fn recent(key: &str) -> Vec<String> {
    Stored::get(key).unwrap_or_default()
}

pub fn remember(key: &str, path: &str) {
    let mut paths = recent(key);
    paths.retain(|old| old != path);
    paths.insert(0, path.to_owned());
    paths.truncate(MAX_RECENT);
    let _ = Stored::set(key, paths);
}

/// Suggest this place first next time.
pub fn remember_target(to: &Target) {
    match to {
        Target::Note(path) | Target::TaskIn(path) => remember(RECENT_NOTES, path),
        Target::New(path) => remember(RECENT_FOLDERS, path.rsplit_once('/').map_or("", |(folder, _)| folder)),
        Target::Tasks | Target::Daily(_) | Target::Inbox | Target::Nowhere => {}
    }
}

/// The notes to suggest first: the last ones, then the ones in tabs.
pub fn likely_notes(state: &AppState) -> Vec<String> {
    let mut paths = recent(RECENT_NOTES);
    for path in state.tabs.with_untracked(|tabs| tabs.paths()) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    state.file_tree.with_untracked(|tree| paths.retain(|path| notes_at(tree, path).len() == 1));
    paths
}

/// The folder to suggest first for a new note.
pub fn likely_folders(state: &AppState) -> Vec<String> {
    let mut paths = recent(RECENT_FOLDERS);
    let inbox = state.inbox.found.with_untracked(|inbox| inbox.path.clone());
    paths.extend(inbox.and_then(|path| Some(path.rsplit_once('/')?.0.to_owned())));
    paths
}

/// Every folder in `tree` that new notes can go in, and where it is. `shown`
/// are the open folders in it, and `open` all of them.
pub fn all_folders(tree: &[FileNode], shown: &[String], open: &[String]) -> Vec<(String, String)> {
    fn add(found: &mut Vec<(String, String)>, entries: &[FileNode], place: &str) {
        for entry in entries.iter().filter(|entry| entry.is_dir) {
            let place = if place.is_empty() { entry.name.clone() } else { format!("{place}/{}", entry.name) };
            found.push((entry.path.clone(), place.clone()));
            add(found, entry.children.as_deref().unwrap_or_default(), &place);
        }
    }
    let mut found = Vec::new();
    // With several, they are in the tree themselves.
    let own = if let ([only], [_]) = (shown, open) { folders::names([only.as_str()]).pop() } else { None };
    if let (Some(name), Some(path)) = (own, shown.first()) {
        found.push((path.clone(), name.clone()));
        add(&mut found, tree, &name);
    } else {
        add(&mut found, tree, "");
    }
    found
}

/// `name` as the name of a file, without its ending. Blank if nothing is left.
pub fn file_name(name: &str) -> String {
    let name = name.trim();
    let name = name.strip_suffix(".md").unwrap_or(name);
    let name: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { '-' } else { c }).collect();
    // One that starts with a dot is hidden.
    name.trim_start_matches(['.', ' ']).trim_end().to_owned()
}

/// What to call a new note that says `text`: its first line.
pub fn suggested_name(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let line = match line.trim_start_matches('#') {
        heading if heading.starts_with(' ') => heading.trim_start(),
        _ => line,
    };
    let line = ["> ", "- ", "* ", "+ ", "[ ] ", "[x] ", "https://", "http://"].iter().fold(line, |line, start| line.strip_prefix(start).unwrap_or(line));
    // Without its formatting.
    let plain = outline::headings(&format!("# {line}")).pop().map(|heading| heading.text).unwrap_or_default();
    // As a colon can't be in the name of a file.
    let name = file_name(&plain.replace(": ", " - "));
    let Some((end, _)) = name.char_indices().nth(MAX_NAME) else { return name };
    let whole_words = name[..end].rfind(' ').unwrap_or(end);
    name[..whole_words].trim_end().to_owned()
}

/// What was typed for a new note: the words to find its folder by, and its name.
pub fn split_name(typed: &str) -> (&str, &str) {
    typed.rsplit_once('/').unwrap_or(("", typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_name_for_a_note() {
        assert_eq!(suggested_name("\n## **Swing** clocks: [a guide](https://x.y)\n\nmore"), "Swing clocks - a guide");
        assert_eq!(suggested_name("- [ ] Call `Ann`"), "Call Ann");
        assert_eq!(suggested_name("https://example.com/a"), "example.com-a");
        assert_eq!(suggested_name("..."), "");
        assert_eq!(suggested_name(&"word ".repeat(20)), "word ".repeat(12).trim_end());
        assert_eq!(suggested_name(&"é".repeat(80)), "é".repeat(60));
    }

    #[test]
    fn names_are_safe_for_files() {
        assert_eq!(file_name(" ../a:b.md "), "-a-b");
        assert_eq!(file_name(" .md"), "");
        assert_eq!(split_name("trips it/Rome"), ("trips it", "Rome"));
        assert_eq!(split_name("Rome"), ("", "Rome"));
    }

    #[test]
    fn lists_folders_with_the_open_ones() {
        let dir = |path: &str, children: Vec<FileNode>| FileNode {
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            is_dir: true,
            children: Some(children),
        };
        let trips = || vec![dir("/n/Home/Trips", Vec::new())];
        let places = |found: Vec<(String, String)>| found.into_iter().map(|(_, place)| place).collect::<Vec<_>>();
        let home = ["/n/Home".to_owned()];
        assert_eq!(places(all_folders(&trips(), &home, &home)), ["Home", "Home/Trips"]);
        // Another one is open too, but hidden.
        let open = ["/n/Home".to_owned(), "/n/Work".to_owned()];
        assert_eq!(places(all_folders(&[dir("/n/Home", trips())], &home, &open)), ["Home", "Home/Trips"]);
    }

    #[test]
    fn stays_at_the_same_capture() {
        let capture = |source: &str, line| Capture { time: String::new(), text: String::new(), from_claude: false, line, source: source.into() };
        let all = [capture("a", 0), capture("b", 4), capture("a", 8)];
        assert_eq!(place_of(&all, &capture("a", 6)), Some(2));
        assert_eq!(place_of(&all, &capture("c", 6)), None);
    }
}
