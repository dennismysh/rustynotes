//! Filing what quick capture saved: each capture goes from the inbox to another
//! note, or is deleted, and can be put back.

use std::fs;
use std::path::{Path, PathBuf};

use rustynotes_common::inbox::{self, Capture, Filed, FiledIn, Inbox, Leftover, Target, Unfiled, Written};
use rustynotes_common::{append_entry, AppConfig};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::commands::config::ConfigState;
use crate::commands::fs::tell_other_windows;
use crate::fs_ops::FsError;
use crate::{capture, history};

const TASKS_NAME: &str = "Tasks.md";
/// If that is the inbox itself.
const OTHER_TASKS_NAME: &str = "To do.md";

fn config(app: &AppHandle) -> AppConfig {
    app.state::<ConfigState>().config.lock().unwrap().clone()
}

fn written(path: &Path, content: String) -> Written {
    Written { path: path.display().to_string(), content }
}

/// The note for tasks: in the first folder that isn't hidden, as the list of
/// tasks leaves out hidden ones, or else next to the inbox.
fn tasks_note(config: &AppConfig, inbox: &Path) -> Option<PathBuf> {
    let open = config.open_folders();
    let shown = open.iter().filter(|folder| !folder.hidden).map(|folder| Path::new(&folder.path));
    let folder = shown.chain(inbox.parent()).find(|folder| folder.is_dir())?;
    let note = capture::note_named(folder, TASKS_NAME);
    Some(if is_same(&note, inbox) { capture::note_named(folder, OTHER_TASKS_NAME) } else { note })
}

fn is_same(one: &Path, other: &Path) -> bool {
    one == other || matches!((one.canonicalize(), other.canonicalize()), (Ok(one), Ok(other)) if one == other)
}

fn message(e: FsError) -> String {
    match e {
        FsError::NotFound(path) => format!("{path} isn't there any more"),
        e => e.to_string(),
    }
}

/// Take `capture` out of the inbox and add it where it goes. `None` if it isn't
/// in the inbox any more. `tasks` is the note for tasks.
fn file(inbox: &Path, capture: Capture, to: &Target, tasks: Option<PathBuf>) -> Result<Option<Filed>, String> {
    let is_there = fs::read_to_string(inbox).is_ok_and(|note| inbox::take(&note, &capture).is_some());
    if !is_there {
        return Ok(None);
    }
    // It is in both notes for a moment, so that it can't get lost.
    let to = add(inbox, &capture, to, tasks)?;
    let taken = history::edit(inbox, |note| inbox::take(note, &capture)).map_err(message);
    if !matches!(taken, Ok(Some(_))) {
        if let Some(to) = &to {
            take_back(to)?;
        }
    }
    Ok(taken?.map(|(content, index)| Filed { capture, index, inbox: written(inbox, content), to }))
}

fn add(inbox: &Path, capture: &Capture, to: &Target, tasks: Option<PathBuf>) -> Result<Option<FiledIn>, String> {
    let (path, is_task) = match to {
        Target::Note(path) | Target::New(path) => (PathBuf::from(path), false),
        Target::TaskIn(path) => (PathBuf::from(path), true),
        Target::Tasks => (tasks.ok_or("There is no folder for the tasks")?, true),
        Target::Nowhere => return Ok(None),
    };
    if is_same(&path, inbox) {
        return Err("It is in this note already".into());
    }
    let entry = if is_task { inbox::as_task(&capture.text, &capture.time) } else { format!("{}\n", capture.text) };
    let is_new = match to {
        Target::New(_) => true,
        Target::Tasks => !path.exists(),
        _ => false,
    };
    let content = if is_new {
        let title = path.file_stem().unwrap_or_default().to_string_lossy();
        let content = if is_task { append_entry(&format!("# {title}\n"), &entry) } else { entry.clone() };
        let exists = |e: &std::io::Error| e.kind() == std::io::ErrorKind::AlreadyExists;
        history::create(&path, &content)
            .map_err(|e| if exists(&e) { format!("There is a note called {title} there already") } else { format!("Could not save: {e}") })?;
        content
    } else {
        let added = history::edit(&path, |note| Some((append_entry(note, &entry), ()))).map_err(message)?;
        added.map(|(content, ())| content).unwrap_or_default()
    };
    Ok(Some(FiledIn { note: written(&path, content), entry, is_new }))
}

/// Take what was added out of its note again. A note that was made for it, and
/// says nothing else, goes away.
fn take_back(to: &FiledIn) -> Result<Leftover, String> {
    let path = Path::new(&to.note.path);
    if to.is_new && fs::read_to_string(path).is_ok_and(|now| now == to.note.content) {
        fs::remove_file(path).map_err(|e| e.to_string())?;
        return Ok(Leftover::Nothing);
    }
    match history::edit(path, |note| Some((inbox::take_out(note, &to.entry)?, ()))) {
        Ok(Some((content, ()))) => Ok(Leftover::Note(written(path, content))),
        Ok(None) => Ok(Leftover::Edited),
        Err(FsError::NotFound(_)) => Ok(Leftover::Nothing),
        Err(e) => Err(message(e)),
    }
}

/// Undo `file`.
fn unfile(filed: &Filed) -> Result<Unfiled, String> {
    let path = Path::new(&filed.inbox.path);
    let back = if path.exists() {
        let back = history::edit(path, |note| Some((inbox::put_back(note, &filed.capture, filed.index), ())));
        back.map_err(message)?.map(|(content, ())| content).unwrap_or_default()
    } else {
        let content = inbox::put_back("", &filed.capture, 0);
        history::create(path, &content).map_err(|e| e.to_string())?;
        content
    };
    let note = filed.to.as_ref().map_or(Ok(Leftover::Nothing), take_back)?;
    Ok(Unfiled { inbox: written(path, back), note })
}

// ---- Commands ----

#[tauri::command(async)]
pub fn read_inbox(app: AppHandle) -> Inbox {
    let Some(path) = capture::note(&config(&app)) else { return Inbox::default() };
    // There is none until something was captured.
    let captures = fs::read_to_string(&path).map(|note| inbox::captures(&note)).unwrap_or_default();
    Inbox { path: Some(path.display().to_string()), captures }
}

#[tauri::command(async)]
pub fn file_capture(window: WebviewWindow, inbox: String, capture: Capture, to: Target) -> Result<Option<Filed>, String> {
    let inbox = Path::new(&inbox);
    let tasks = tasks_note(&config(window.app_handle()), inbox);
    let filed = file(inbox, capture, &to, tasks)?;
    if let Some(filed) = &filed {
        tell(&window, filed.to.as_ref().map(|to| &to.note).into_iter().chain([&filed.inbox]));
    }
    Ok(filed)
}

#[tauri::command(async)]
pub fn unfile_capture(window: WebviewWindow, filed: Filed) -> Result<Unfiled, String> {
    let unfiled = unfile(&filed)?;
    let note = if let Leftover::Note(note) = &unfiled.note { Some(note) } else { None };
    tell(&window, note.into_iter().chain([&unfiled.inbox]));
    Ok(unfiled)
}

fn tell<'a>(window: &WebviewWindow, notes: impl Iterator<Item = &'a Written>) {
    notes.for_each(|note| tell_other_windows(window, &note.path, &note.content));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::OpenFolder;

    const INBOX: &str = "# Inbox\n\n## 2026-12-28 09:00\n\nCall Ann\n\n## 2026-12-28 09:01\n\nMilk\n";

    struct Notes(tempfile::TempDir);

    impl Notes {
        fn new() -> Self {
            let notes = Self(tempfile::tempdir().unwrap());
            fs::write(notes.path("Inbox.md"), INBOX).unwrap();
            fs::write(notes.path("Trip.md"), "Trip\n").unwrap();
            notes
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }

        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.path(name)).ok()
        }

        /// File the first capture.
        fn file(&self, to: Target) -> Result<Option<Filed>, String> {
            let first = inbox::captures(INBOX).remove(0);
            file(&self.path("Inbox.md"), first, &to, Some(self.path("Tasks.md")))
        }

        fn string(&self, name: &str) -> String {
            self.path(name).display().to_string()
        }
    }

    #[test]
    fn files_a_capture_and_puts_it_back() {
        let notes = Notes::new();
        let left = "# Inbox\n\n## 2026-12-28 09:01\n\nMilk\n";
        let cases = [
            (Target::Note(notes.string("Trip.md")), "Trip.md", "Trip\n\nCall Ann\n"),
            (Target::TaskIn(notes.string("Trip.md")), "Trip.md", "Trip\n\n- [ ] Call Ann\n"),
            (Target::Tasks, "Tasks.md", "# Tasks\n\n- [ ] Call Ann\n"),
            (Target::New(notes.string("Ann.md")), "Ann.md", "Call Ann\n"),
            (Target::Nowhere, "Trip.md", "Trip\n"),
        ];
        for (to, name, expected) in cases {
            let before = notes.read(name);
            let filed = notes.file(to).unwrap().unwrap();
            assert_eq!((notes.read(name).as_deref(), notes.read("Inbox.md").as_deref()), (Some(expected), Some(left)));
            unfile(&filed).unwrap();
            assert_eq!((notes.read(name), notes.read("Inbox.md").as_deref()), (before, Some(INBOX)));
        }
    }

    #[test]
    fn nothing_is_lost_when_it_cannot_be_filed() {
        let notes = Notes::new();
        for to in [Target::New(notes.string("Trip.md")), Target::Note(notes.string("Gone.md")), Target::Note(notes.string("Inbox.md"))] {
            assert!(notes.file(to).is_err());
        }
        assert_eq!((notes.read("Inbox.md").as_deref(), notes.read("Trip.md").as_deref()), (Some(INBOX), Some("Trip\n")));
        notes.file(Target::Nowhere).unwrap().unwrap();
        assert_eq!(notes.file(Target::Note(notes.string("Trip.md"))), Ok(None));
        assert_eq!(notes.read("Trip.md").as_deref(), Some("Trip\n"));
    }

    #[test]
    fn putting_back_keeps_what_was_edited_since() {
        let notes = Notes::new();
        let filed = notes.file(Target::New(notes.string("Ann.md"))).unwrap().unwrap();
        fs::write(notes.path("Ann.md"), "Call Ann today\n").unwrap();
        assert_eq!(unfile(&filed).unwrap().note, Leftover::Edited);
        assert_eq!(notes.read("Ann.md").as_deref(), Some("Call Ann today\n"));
        assert_eq!(notes.read("Inbox.md").as_deref(), Some(INBOX));
    }

    #[test]
    fn tasks_go_where_the_list_of_tasks_looks() {
        let notes = Notes::new();
        fs::create_dir(notes.path("b")).unwrap();
        let inbox = notes.path("Inbox.md");
        let folders = [OpenFolder { hidden: true, ..OpenFolder::new(notes.string("")) }, OpenFolder::new(notes.string("b"))];
        let mut config = AppConfig { folders: folders.into(), ..Default::default() };
        assert_eq!(tasks_note(&config, &inbox), Some(notes.path("b/Tasks.md")));
        assert_eq!(tasks_note(&config, &notes.path("b/Tasks.md")), Some(notes.path("b/To do.md")));
        config.folders.clear();
        assert_eq!(tasks_note(&config, &inbox), Some(notes.path("Tasks.md")));
    }
}
