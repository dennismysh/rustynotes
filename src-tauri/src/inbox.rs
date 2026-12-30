//! Filing what quick capture saved: each capture goes from the inbox to another
//! note, or is deleted, and can be put back.

use std::fs;
use std::path::{Path, PathBuf};

use rustynotes_common::folders::holding;
use rustynotes_common::inbox::{self, Capture, Filed, FiledIn, Inbox, Leftover, MovedPicture, Target, Unfiled, Written};
use rustynotes_common::{append_entry, AppConfig, OpenFolder};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::commands::config::ConfigState;
use crate::commands::fs::tell_other_windows;
use crate::fs_ops::FsError;
use crate::markdown_parser::with_images_at;
use crate::{capture_files, capture_note, daily, history, images};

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
pub fn tasks_note(config: &AppConfig, inbox: &Path) -> Option<PathBuf> {
    let open = config.open_folders();
    let shown = open.iter().filter(|folder| !folder.hidden).map(|folder| Path::new(&folder.path));
    let folder = shown.chain(inbox.parent()).find(|folder| folder.is_dir())?;
    let note = capture_note::note_named(folder, TASKS_NAME);
    Some(if is_same(&note, inbox) { capture_note::note_named(folder, OTHER_TASKS_NAME) } else { note })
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
/// in the inbox any more.
fn file(inbox: &Path, capture: Capture, to: &Target, config: &AppConfig) -> Result<Option<Filed>, String> {
    let note = fs::read_to_string(inbox).ok();
    let Some((rest, _)) = note.and_then(|note| inbox::take(&note, &capture)) else { return Ok(None) };
    let place = Place::new(to, config)?;
    if place.as_ref().is_some_and(|place| is_same(&place.path, inbox)) {
        return Err("It is in this note already".into());
    }
    // It is in both notes for a moment, so that it can't get lost.
    let mut pictures = Vec::new();
    let mut run = || -> Result<_, String> {
        let text = bring_pictures(inbox, &capture, place.as_ref().map(|place| place.path.as_path()), &config.open_folders(), &rest, &mut pictures)?;
        let to = place.as_ref().map(|place| add(place, &text, &capture.time)).transpose()?;
        let taken = history::edit(inbox, |note| inbox::take(note, &capture)).map_err(message);
        if !matches!(taken, Ok(Some(_))) {
            if let Some(to) = &to {
                take_back(to)?;
            }
        }
        Ok(taken?.map(|(content, index)| (content, index, to)))
    };
    let result = run();
    if !matches!(result, Ok(Some(_))) {
        pictures.iter().filter(|picture| picture.is_new).for_each(|picture| remove(&picture.to));
    }
    let Some((content, index, to)) = result? else { return Ok(None) };
    pictures.iter().filter(|picture| picture.is_gone).for_each(|picture| remove(&picture.from));
    Ok(Some(Filed { capture, index, inbox: written(inbox, content), to, pictures }))
}

fn remove(path: &str) {
    if let Err(e) = fs::remove_file(path) {
        eprintln!("remove {path}: {e}");
    }
}

/// The text of `capture` for `note`, once its pictures are where the note can
/// show them. Those that quick capture saved go along with it, unless `rest`,
/// what stays in the inbox, has them too. `moved` is what was done.
fn bring_pictures(
    inbox: &Path,
    capture: &Capture,
    note: Option<&Path>,
    folders: &[OpenFolder],
    rest: &str,
    moved: &mut Vec<MovedPicture>,
) -> Result<String, String> {
    let folder = |path: &Path| path.parent().map(|folder| folder.canonicalize().unwrap_or(folder.to_owned()));
    if note.is_some_and(|note| folder(note) == folder(inbox)) {
        return Ok(capture.text.clone());
    }
    let open = |path: &Path| holding(folders, &path.to_string_lossy()).map(|folder| folder.path.clone());
    let mut problem = None;
    let mut bring = |address: &str| -> Result<Option<String>, String> {
        let Some(path) = images::find(inbox.parent(), address) else { return Ok(None) };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let is_own = images::is_from_capture(inbox, &path);
        let is_gone = is_own && !rest.contains(&*name);
        let Some(note) = note else {
            if is_gone {
                let to = capture_files::keep_deleted(&path)?;
                moved.push(MovedPicture { from: path.display().to_string(), to: to.display().to_string(), is_new: true, is_gone });
            }
            return Ok(None);
        };
        if !is_own && open(&path).is_some_and(|folder| open(note) == Some(folder)) {
            return Ok(Some(images::address(note, &path)));
        }
        let bytes = fs::read(&path).map_err(|e| format!("Could not read {name}: {e}"))?;
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let placed = images::place(note, None, &extension, &bytes)?;
        let address = images::address(note, &placed.path);
        moved.push(MovedPicture { from: path.display().to_string(), to: placed.path.display().to_string(), is_new: placed.is_new, is_gone });
        Ok(Some(address))
    };
    let text = with_images_at(&capture.text, |address| match bring(address) {
        Ok(address) => address,
        Err(e) => {
            problem = Some(e);
            None
        }
    });
    problem.map_or(Ok(text), Err)
}

/// Where a capture is added.
pub struct Place {
    pub path: PathBuf,
    is_task: bool,
    /// What the note starts with if it isn't there yet.
    start: Option<String>,
}

impl Place {
    /// `None` if it is to be deleted.
    pub fn new(to: &Target, config: &AppConfig) -> Result<Option<Self>, String> {
        let inbox = capture_note::note(config);
        let (path, is_task, start) = match to {
            Target::Note(path) => (PathBuf::from(path), false, None),
            Target::New(path) => (PathBuf::from(path), false, Some(String::new())),
            Target::TaskIn(path) => (PathBuf::from(path), true, None),
            Target::Tasks => {
                let path = tasks_note(config, inbox.as_deref().unwrap_or(Path::new(""))).ok_or("There is no folder for the tasks")?;
                let start = (!path.exists()).then(|| format!("# {}\n", title(&path)));
                (path, true, start)
            }
            Target::Daily(time) => {
                let (path, start) = daily::prepare(config, time)?;
                (path, false, start)
            }
            Target::Inbox => (inbox.ok_or("There is no inbox")?, false, None),
            Target::Nowhere => return Ok(None),
        };
        if matches!(to, Target::New(_)) && path.exists() {
            return Err(taken(&path));
        }
        Ok(Some(Self { path, is_task, start }))
    }
}

fn title(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn taken(path: &Path) -> String {
    format!("There is a note called {} there already", title(path))
}

/// Add `text`, which was written at `time`.
pub fn add(Place { path, is_task, start }: &Place, text: &str, time: &str) -> Result<FiledIn, String> {
    let entry = if *is_task { inbox::as_task(text, time) } else { format!("{text}\n") };
    let content = if let Some(start) = start {
        let content = append_entry(start, &entry);
        let exists = |e: &std::io::Error| e.kind() == std::io::ErrorKind::AlreadyExists;
        history::create(path, &content).map_err(|e| if exists(&e) { taken(path) } else { format!("Could not save: {e}") })?;
        content
    } else {
        let added = history::edit(path, |note| Some((append_entry(note, &entry), ()))).map_err(message)?;
        added.map(|(content, ())| content).unwrap_or_default()
    };
    Ok(FiledIn { note: written(path, content), entry, is_new: start.is_some() })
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
    for picture in filed.pictures.iter().filter(|picture| picture.is_gone && !Path::new(&picture.from).exists()) {
        fs::copy(&picture.to, &picture.from).map_err(|e| format!("Could not put the picture back: {e}"))?;
    }
    let back = if path.exists() {
        let back = history::edit(path, |note| Some((inbox::put_back(note, &filed.capture, filed.index), ())));
        back.map_err(message)?.map(|(content, ())| content).unwrap_or_default()
    } else {
        let content = inbox::put_back("", &filed.capture, 0);
        history::create(path, &content).map_err(|e| e.to_string())?;
        content
    };
    let note = filed.to.as_ref().map_or(Ok(Leftover::Nothing), take_back)?;
    if note != Leftover::Edited {
        filed.pictures.iter().filter(|picture| picture.is_new).for_each(|picture| remove(&picture.to));
    }
    Ok(Unfiled { inbox: written(path, back), note })
}

// ---- Commands ----

#[tauri::command(async)]
pub fn read_inbox(app: AppHandle) -> Inbox {
    let Some(path) = capture_note::note(&config(&app)) else { return Inbox::default() };
    // There is none until something was captured.
    let captures = fs::read_to_string(&path).map(|note| inbox::captures(&note)).unwrap_or_default();
    Inbox { path: Some(path.display().to_string()), captures }
}

#[tauri::command(async)]
pub fn file_capture(window: WebviewWindow, inbox: String, capture: Capture, to: Target) -> Result<Option<Filed>, String> {
    let inbox = Path::new(&inbox);
    let config = config(window.app_handle());
    let filed = file(inbox, capture, &to, &config)?;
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
            file(&self.path("Inbox.md"), first, &to, &self.config())
        }

        fn config(&self) -> AppConfig {
            AppConfig { folders: vec![OpenFolder::new(self.0.path().display().to_string())], ..Default::default() }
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
            (Target::Daily("2026-12-30 10:00".into()), "Daily/2026-12-30.md", "# Wednesday, December 30, 2026\n\nCall Ann\n"),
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
    fn pictures_go_along_and_come_back() {
        let notes = Notes::new();
        fs::create_dir_all(notes.path("sub")).unwrap();
        fs::write(notes.path("sub/Trip.md"), "Trip\n").unwrap();
        fs::write(notes.path("sub/Trip-1.png"), "other").unwrap();
        let own = "Inbox-2026-12-28-0900.png";
        fs::write(notes.path(own), "own").unwrap();
        fs::write(notes.path("cat.png"), "cat").unwrap();
        let inbox = format!("## 2026-12-28 09:00\n\n![a]({own}) ![](cat.png) ![](gone.png)\n");
        fs::write(notes.path("Inbox.md"), &inbox).unwrap();
        let run = |to| {
            file(&notes.path("Inbox.md"), inbox::captures(&inbox).remove(0), &to, &notes.config()).unwrap().unwrap()
        };
        let filed = run(Target::Note(notes.string("sub/Trip.md")));
        assert_eq!(notes.read("sub/Trip.md").unwrap(), "Trip\n\n![a](Trip-2.png) ![](../cat.png) ![](gone.png)\n");
        assert_eq!((notes.read("sub/Trip-2.png").as_deref(), notes.read(own)), (Some("own"), None));
        unfile(&filed).unwrap();
        assert_eq!((notes.read("sub/Trip-2.png"), notes.read(own).as_deref()), (None, Some("own")));
        assert_eq!((notes.read("sub/Trip.md").as_deref(), notes.read("Inbox.md")), (Some("Trip\n"), Some(inbox.clone())));
        // In the same folder they can stay.
        let filed = run(Target::Note(notes.string("Trip.md")));
        assert!(filed.pictures.is_empty() && notes.read("Trip.md").unwrap().contains(own));
        unfile(&filed).unwrap();
        // Another capture shows it too.
        let more = format!("{inbox}\n## 2026-12-28 09:01\n\n![]({own})\n");
        fs::write(notes.path("Inbox.md"), &more).unwrap();
        run(Target::Note(notes.string("sub/Trip.md")));
        assert_eq!(notes.read(own).as_deref(), Some("own"));
    }

    #[test]
    fn nothing_is_lost_when_it_cannot_be_filed() {
        let notes = Notes::new();
        for to in [Target::New(notes.string("Trip.md")), Target::Note(notes.string("Gone.md")), Target::Note(notes.string("Inbox.md")), Target::Inbox] {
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
