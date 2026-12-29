use std::path::Path;

use tauri::{AppHandle, Manager};

use crate::diagrams::Colors;
use crate::images;
use crate::markdown_parser::{code_colours, MarkdownParser};

/// The note as HTML for the app's own page. Images next to the note at
/// `note_path` are shown from disk. Diagrams get the `colors` of a theme, or
/// without them those for paper.
#[tauri::command]
pub fn parse_markdown(app: AppHandle, content: String, note_path: Option<String>, colors: Option<Colors>) -> String {
    let folder = note_path.as_deref().map(Path::new).and_then(Path::parent).map(Path::to_path_buf);
    let scope = app.asset_protocol_scope();
    MarkdownParser::parse_with_images(&content, &colors.unwrap_or_default(), move |src| {
        let path = images::find(folder.as_deref(), src)?;
        // The page can load only the files that are allowed one by one.
        if !scope.is_allowed(&path) {
            scope.allow_file(&path).ok()?;
        }
        Some(images::asset_url(&path))
    })
}

/// Off the main thread, because it runs on every key while editing code.
#[tauri::command(async)]
pub fn highlight_code(language: String, code: String) -> Vec<(usize, String)> {
    code_colours(&language, &code)
}
