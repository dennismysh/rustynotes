use super::CommandError;
use base64::Engine;
use crate::fs_ops::{self, FileNode};
use crate::images;
use crate::markdown_parser::Link;
use crate::note_links;
use crate::search;
use rustynotes_common::{NoteMatches, SearchResults, WriteOutcome};
use std::path::Path;
use tauri::{Emitter, Manager};

// The commands that only read run off the main thread (`async`), so that a slow
// disk or a big folder can't freeze the window.

#[tauri::command(async)]
pub fn read_file(path: String) -> Result<String, CommandError> {
    Ok(fs_ops::read_file_content(std::path::Path::new(&path))?)
}

#[tauri::command]
pub fn write_file(
    window: tauri::WebviewWindow,
    path: String,
    content: String,
    expected: Option<String>,
) -> Result<WriteOutcome, CommandError> {
    let outcome = fs_ops::write_file_content(
        std::path::Path::new(&path),
        &content,
        expected.as_deref(),
    )?;
    if matches!(outcome, WriteOutcome::Saved) {
        // Or they would take it for a change by another program.
        for label in window.webview_windows().into_keys().filter(|label| label != window.label()) {
            let _ = window.emit_to(tauri::EventTarget::webview_window(label), "note-saved", (&path, &content));
        }
    }
    Ok(outcome)
}

#[tauri::command(async)]
pub fn list_directory(path: String) -> Result<Vec<FileNode>, CommandError> {
    let notes = fs_ops::list_directory(std::path::Path::new(&path))?;
    let list = notes.clone();
    // The page doesn't wait for this.
    std::thread::spawn(move || crate::remembered::save(path, list));
    Ok(notes)
}

/// Open the main window with this note next time, and these tabs.
#[tauri::command]
pub fn remember_note(path: String, tabs: Vec<String>) {
    crate::remembered::save_note(path, tabs);
}

/// The note that a link in the note at `note_path` leads to.
#[tauri::command(async)]
pub fn find_linked_note(
    note_path: Option<String>,
    folder: Option<String>,
    target: String,
    is_wikilink: bool,
) -> Option<String> {
    let link = Link { target, is_wikilink, line: 0 };
    let path = note_links::follow(note_path.as_deref().map(Path::new), folder.as_deref().map(Path::new), &link)?;
    Some(path.display().to_string())
}

/// The notes under `folder` that link to the one at `note_path`.
#[tauri::command(async)]
pub fn notes_linking_to(note_path: String, folder: String) -> Vec<NoteMatches> {
    note_links::linking_to(Path::new(&note_path), Path::new(&folder))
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

/// The notes under `folder` whose text matches `query`. `open_path` is the open
/// note and `open_note` its text, which may not be saved yet.
#[tauri::command(async)]
pub fn search_notes(
    folder: String,
    query: String,
    open_path: Option<String>,
    open_note: Option<String>,
) -> SearchResults {
    let open = open_path.as_deref().map(Path::new).zip(open_note.as_deref());
    search::search(Path::new(&folder), &query, open)
}
