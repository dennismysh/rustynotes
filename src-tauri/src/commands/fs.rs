use super::CommandError;
use base64::Engine;
use crate::fs_ops;
use crate::history;
use crate::images;
use crate::markdown_parser::Link;
use crate::note_links;
use crate::search;
use crate::tasks;
use rustynotes_common::{ChangedBy, FolderNotes, NoteMatches, OpenedNote, SearchResults, TaskChange, TaskList, Version, WriteOutcome};
use std::path::Path;
use tauri::{Emitter, Manager};

// The commands that only read run off the main thread (`async`), so that a slow
// disk or a big folder can't freeze the window.

#[tauri::command(async)]
pub fn read_file(path: String) -> Result<String, CommandError> {
    Ok(history::open(Path::new(&path))?.content)
}

/// Read a note to show it, along with what to compare it to.
#[tauri::command(async)]
pub fn open_note(path: String) -> Result<OpenedNote, CommandError> {
    Ok(history::open(Path::new(&path))?)
}

#[tauri::command]
pub fn write_file(
    window: tauri::WebviewWindow,
    path: String,
    content: String,
    expected: Option<String>,
    before: Option<String>,
    restored: Option<bool>,
) -> Result<WriteOutcome, CommandError> {
    let by = if restored.unwrap_or(false) { ChangedBy::Restored } else { ChangedBy::Here };
    let outcome = history::save(Path::new(&path), &content, expected.as_deref(), before.as_deref(), by)?;
    if matches!(outcome, WriteOutcome::Saved) {
        tell_other_windows(&window, &path, &content);
    }
    Ok(outcome)
}

/// Make a note called `name` in `folder`. A blank name becomes one that isn't
/// taken yet. Returns its path.
#[tauri::command(async)]
pub fn new_note(folder: String, name: String) -> Result<String, String> {
    let name = checked_name(&name)?;
    let names: Vec<String> = match name {
        "" => std::iter::once("Untitled".to_owned()).chain((2..1000).map(|n| format!("Untitled {n}"))).collect(),
        name => vec![name.to_owned()],
    };
    for title in names {
        let path = Path::new(&folder).join(format!("{title}.md"));
        let content = if name.is_empty() { String::new() } else { format!("# {title}\n\n") };
        match history::create(&path, &content) {
            Ok(()) => return Ok(path.to_string_lossy().into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Could not make {title}: {e}")),
        }
    }
    Err(format!("There is a note called {name} there already"))
}

/// `name` as it was typed, without the ending of the file.
pub fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim().trim_end_matches(".md").trim();
    if name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) {
        return Err("A name can't start with a dot, or have / \\ or : in it".into());
    }
    Ok(name)
}

/// Or they would take it for a change by another program.
pub fn tell_other_windows(window: &tauri::WebviewWindow, path: &str, content: &str) {
    for label in window.webview_windows().into_keys().filter(|label| label != window.label()) {
        let _ = window.emit_to(tauri::EventTarget::webview_window(label), "note-saved", (path, content));
    }
}

/// The unticked tasks in the notes under `folders`.
#[tauri::command(async)]
pub fn list_tasks(folders: Vec<String>, state: tauri::State<super::config::ConfigState>) -> TaskList {
    let config = state.config.lock().unwrap().clone();
    tasks::list(&folders, crate::daily::templates_folder(&config).as_deref())
}

/// Change the task that is on `line` of a note, where it says `source`. Returns what the note says now, and the line of the task, unless the task
/// isn't there any more.
#[tauri::command(async)]
pub fn change_task(
    window: tauri::WebviewWindow,
    path: String,
    line: usize,
    source: String,
    change: TaskChange,
) -> Result<Option<(String, usize)>, CommandError> {
    let changed = tasks::change(Path::new(&path), line, &source, &change)?;
    if let Some((content, _)) = &changed {
        tell_other_windows(&window, &path, content);
    }
    Ok(changed)
}

/// Remember the note without the changes that are still to be reviewed.
#[tauri::command(async)]
pub fn set_unreviewed(path: String, before: Option<String>) {
    history::set_unreviewed(Path::new(&path), before.as_deref());
}

/// The copies of a note, the newest first.
#[tauri::command(async)]
pub fn note_versions(path: String) -> Vec<Version> {
    history::list(Path::new(&path))
}

#[tauri::command(async)]
pub fn read_version(path: String, version: Version) -> Result<String, CommandError> {
    Ok(history::read(Path::new(&path), version)?)
}

/// The notes in each of these folders. A phone also wants the folders without any.
#[tauri::command(async)]
pub fn list_folders(paths: Vec<String>, with_empty: bool) -> Vec<FolderNotes> {
    let read = |folder: String| match fs_ops::list_directory(Path::new(&folder), with_empty) {
        Ok(notes) => FolderNotes { folder, notes, missing: false },
        Err(e) => {
            eprintln!("list {folder}: {e}");
            FolderNotes { folder, notes: Vec::new(), missing: true }
        }
    };
    let lists: Vec<FolderNotes> = paths.into_iter().map(read).collect();
    let remembered = lists.clone();
    // The page doesn't wait for this.
    std::thread::spawn(move || crate::remembered::save(&remembered));
    lists
}

/// Open the main window with this note next time, and these tabs.
#[tauri::command]
pub fn remember_note(path: String, tabs: Vec<String>, stacks: Vec<rustynotes_common::TabStack>) {
    crate::remembered::save_note(path, tabs, stacks);
}

/// The note that a link in the note at `note_path` leads to. If several fit, the
/// ones in its own folder come first, then as `folders` are in order.
#[tauri::command(async)]
pub fn find_linked_note(
    note_path: Option<String>,
    folders: Vec<String>,
    target: String,
    is_wikilink: bool,
) -> Option<String> {
    let link = Link { target, is_wikilink, line: 0 };
    let path = note_links::follow(note_path.as_deref().map(Path::new), &folders, &link)?;
    Some(path.display().to_string())
}

/// The notes under `folders` that link to the one at `note_path`.
#[tauri::command(async)]
pub fn notes_linking_to(note_path: String, folders: Vec<String>) -> Vec<NoteMatches> {
    note_links::linking_to(Path::new(&note_path), &folders)
}

/// Save a picture that was pasted into the note at `note_path`. Returns the
/// markdown that shows it. `data` is in base64.
#[tauri::command(async)]
pub fn save_image(note_path: String, extension: String, data: String) -> Result<String, String> {
    if !images::is_image(Path::new(&format!("x.{extension}"))) {
        return Err("This kind of picture is not supported".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    images::save_new(Path::new(&note_path), &extension, &bytes)
}

/// Returns the markdown that shows the picture at `path` in the note at
/// `note_path`, next to which it is copied if needed.
#[tauri::command(async)]
pub fn add_image(note_path: String, folder: Option<String>, path: String) -> Result<String, String> {
    images::add(Path::new(&note_path), folder.as_deref().map(Path::new), Path::new(&path))
}

/// The notes under `folders` whose text matches `query`. `open_path` is the open
/// note and `open_note` its text, which may not be saved yet.
#[tauri::command(async)]
pub fn search_notes(
    folders: Vec<String>,
    query: String,
    open_path: Option<String>,
    open_note: Option<String>,
) -> SearchResults {
    let open = open_path.as_deref().map(Path::new).zip(open_note.as_deref());
    search::search(&folders, &query, open)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_note_never_replaces_one() {
        let dir = tempfile::tempdir().unwrap();
        let new = |name: &str| new_note(dir.path().to_str().unwrap().into(), name.into());
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        new(" Trip.md ").unwrap();
        assert_eq!(read("Trip.md"), "# Trip\n\n");
        assert_eq!(new("Trip").unwrap_err(), "There is a note called Trip there already");
        new("").unwrap();
        assert!(new(" ").unwrap().ends_with("Untitled 2.md"));
        assert_eq!(read("Untitled.md"), "");
        for name in ["../x", ".hidden", "a:b"] {
            assert!(new(name).is_err(), "{name}");
        }
    }
}
