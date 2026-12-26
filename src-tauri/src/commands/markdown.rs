use crate::markdown_parser::{code_colours, MarkdownParser};

#[tauri::command]
pub fn parse_markdown(content: String) -> String {
    MarkdownParser::parse(&content)
}

/// Off the main thread, because it runs on every key while editing code.
#[tauri::command(async)]
pub fn highlight_code(language: String, code: String) -> Vec<(usize, String)> {
    code_colours(&language, &code)
}
