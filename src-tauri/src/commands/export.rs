use std::path::Path;

use tauri::AppHandle;

use crate::clipboard::{set_formatted, set_text};
use crate::export::{docx, html};
use crate::export::links::{self, Copied, Picked, Sizes};
use crate::markdown_parser;

/// Save the note as a web page. Returns how many of its images were not found.
#[tauri::command(async)]
pub fn export_file(markdown: String, note_path: Option<String>, output_path: String) -> Result<usize, String> {
    let page = html::page(&markdown, note_path.as_deref().map(Path::new));
    std::fs::write(&output_path, page.html).map_err(|e| format!("Failed to write export file: {e}"))?;
    Ok(page.missing)
}

/// The pictures in the note that Word can't show. The window turns them into
/// ones it can, for `export_word`.
#[tauri::command(async)]
pub fn pictures_to_draw(markdown: String, note_path: Option<String>) -> Vec<docx::ToDraw> {
    docx::to_draw(&markdown, note_path.as_deref().map(Path::new))
}

/// Save the note as a Word document. Returns how many of its images were not
/// found.
#[tauri::command(async)]
pub fn export_word(
    markdown: String,
    note_path: Option<String>,
    output_path: String,
    drawn: Vec<docx::DrawnPicture>,
) -> Result<usize, String> {
    let failed = |e| format!("Failed to write export file: {e}");
    let document = docx::document(&markdown, note_path.as_deref().map(Path::new), drawn).map_err(failed)?;
    std::fs::write(&output_path, document.bytes).map_err(failed)?;
    Ok(document.missing)
}

#[tauri::command(async)]
pub fn copy_markdown(app: AppHandle, markdown: String) -> Result<Copied, String> {
    set_text(&app, &markdown)?;
    Ok(Copied::new(&markdown, Vec::new(), markdown_parser::references(&markdown).images))
}

/// Copy the note and the notes in `folders` that it links to.
#[tauri::command(async)]
pub fn copy_with_linked_notes(
    app: AppHandle,
    markdown: String,
    note_path: Option<String>,
    folders: Vec<String>,
) -> Result<Copied, String> {
    let (text, copied) = links::with_linked_notes(&markdown, note_path.as_deref().map(Path::new), &folders);
    set_text(&app, &text)?;
    Ok(copied)
}

#[tauri::command(async)]
pub fn context_sizes(notes: Vec<Picked>, folders: Vec<String>) -> Sizes {
    links::together(&notes, &folders).2
}

/// Copy the notes in the context tray. If none can be read, the clipboard stays
/// as it is.
#[tauri::command(async)]
pub fn copy_context(app: AppHandle, notes: Vec<Picked>, folders: Vec<String>) -> Result<Copied, String> {
    let (text, copied, _) = links::together(&notes, &folders);
    if !copied.notes.is_empty() {
        set_text(&app, &text)?;
    }
    Ok(copied)
}

/// The paths of the notes that `notes` link to.
#[tauri::command(async)]
pub fn context_links(notes: Vec<Picked>, folders: Vec<String>) -> Vec<String> {
    let found = links::linked_from(&notes, &folders);
    found.iter().map(|path| path.to_string_lossy().into_owned()).collect()
}

/// Copy as formatted text, with the markdown for apps that take only text.
#[tauri::command(async)]
pub fn copy_formatted(app: AppHandle, markdown: String, note_path: Option<String>) -> Result<(), String> {
    let html = html::formatted(&markdown, note_path.as_deref().map(Path::new));
    set_formatted(&app, html, markdown)
}

#[tauri::command(async)]
pub fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    set_text(&app, &text)
}

/// Print what the window shows on paper, which `@media print` in `base.css`
/// decides. The note's title becomes the name of a saved PDF.
#[cfg(desktop)]
#[tauri::command]
pub fn print_window(window: tauri::WebviewWindow, markdown: String, note_path: Option<String>) -> Result<(), String> {
    crate::print::print(&window, html::title(&markdown, note_path.as_deref().map(Path::new))).map_err(|e| e.to_string())
}
