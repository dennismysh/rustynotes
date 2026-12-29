//! Pasting and dropping pictures. The file goes next to the note, and the
//! markdown for it in the note.

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{DataTransfer, File, FileReader};

use crate::state::{AppState, Notice};
use crate::tauri_ipc;

/// The file extension for a type of image, such as `png` for `image/png`.
fn extension(media_type: &str) -> Option<&'static str> {
    Some(match media_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "image/heic" => "heic",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        _ => return None,
    })
}

/// Whether what is on the clipboard is a picture and nothing else. Word and
/// spreadsheets add a picture of the text that was copied.
fn is_picture(text: &str, html: &str, file_name: &str) -> bool {
    let text = text.trim();
    // Finder gives the name of the file as text, and browsers the address of
    // the picture.
    let is_name = text == file_name || text.starts_with("http") && !text.contains(char::is_whitespace);
    (text.is_empty() || is_name) && !has_text(html)
}

/// Whether there is any text between the tags of `html`.
fn has_text(html: &str) -> bool {
    let mut parts = html.split('<');
    let before = parts.next().unwrap_or_default();
    let after = parts.filter_map(|part| part.split_once('>'));
    let mut skipped = false;
    let mut found = !before.trim().is_empty();
    for (tag, text) in after {
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric() && c != '/').next().unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "style" | "title" | "script" => skipped = true,
            "/style" | "/title" | "/script" => skipped = false,
            _ => {}
        }
        found |= !skipped && !text.trim().is_empty();
    }
    found
}

/// Take the picture in `data`, if that is what it holds. It arrives in the
/// note a moment later.
pub fn paste(state: &AppState, data: &DataTransfer) -> bool {
    let files = data.files();
    let files = (0..files.as_ref().map_or(0, |files| files.length())).filter_map(|i| files.as_ref()?.item(i));
    let Some((file, extension)) = files.filter_map(|file| Some((extension(&file.type_())?, file))).map(|(e, f)| (f, e)).next() else {
        return false;
    };
    let get = |kind: &str| data.get_data(kind).unwrap_or_default();
    if !is_picture(&get("text/plain"), &get("text/html"), &file.name()) {
        return false;
    }
    let state = *state;
    let Some(note) = note_path(&state) else { return true };
    spawn_local(async move {
        let markdown = match read(&file).await {
            Ok(data) => tauri_ipc::save_image(&note, extension, &data).await,
            Err(e) => Err(format!("{e:?}")),
        };
        insert(&state, &note, markdown.map(|markdown| vec![markdown]), None);
    });
    true
}

/// Put pictures that are dropped on the window in the note.
pub fn init_drop(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_images_dropped(move |paths, at| {
        let Some(note) = note_path(&state) else { return };
        spawn_local(async move {
            let folder = state.current_folder.get_untracked();
            let mut added = Vec::new();
            for path in &paths {
                match tauri_ipc::add_image(&note, folder.as_deref(), path).await {
                    Ok(markdown) => added.push(markdown),
                    Err(e) => return insert(&state, &note, Err(e), None),
                }
            }
            insert(&state, &note, Ok(added), Some(at));
        });
    });
}

fn say(state: &AppState, text: &str, detail: &str) {
    state.notice.set(Some(Notice { text: text.into(), detail: detail.into() }));
}

/// The file of the open note, if a picture can be added to it.
fn note_path(state: &AppState) -> Option<String> {
    if state.editor.with_value(Option::is_none) {
        say(state, "Preview can't be edited", "Switch to Source or Rich to add a picture");
        return None;
    }
    let path = state.active_file_path.get_untracked();
    if path.is_none() {
        say(state, "Save this note first", "The picture goes in the same folder");
    }
    path
}

fn insert(state: &AppState, note: &str, pictures: Result<Vec<String>, String>, at: Option<(f64, f64)>) {
    match pictures {
        Ok(pictures) => {
            // Another note may have been opened meanwhile.
            let is_open = state.active_file_path.with_untracked(|path| path.as_deref() == Some(note));
            if let Some(editor) = state.editor.get_value().filter(|_| is_open) {
                (editor.insert)(&pictures.join("\n\n"), at);
            }
        }
        Err(e) => say(state, "Could not add the picture", &e),
    }
}

/// What is in `file`, in base64.
async fn read(file: &File) -> Result<String, JsValue> {
    let reader = FileReader::new()?;
    let promise = js_sys::Promise::new(&mut |resolve, _| reader.set_onloadend(Some(&resolve)));
    reader.read_as_data_url(file)?;
    JsFuture::from(promise).await?;
    let address = reader.result()?.as_string().unwrap_or_default();
    address.split_once(',').map(|(_, data)| data.to_owned()).ok_or_else(|| "could not be read".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_picture_from_text_with_one() {
        assert!(is_picture("", "", "image.png"));
        assert!(is_picture("cat.png", "", "cat.png"));
        assert!(is_picture("https://x.org/a.png", "<meta charset=utf-8><img src=\"https://x.org/a.png\">", "image.png"));
        assert!(!is_picture("A\tB", "<style>td {}</style><table><tr><td>A</td></tr></table>", "image.png"));
        assert!(!is_picture("", "<style>a {}</style><p>Hi <img src=x></p>", "image.png"));
        assert!(!has_text("<html><style>a {}</style>\n<img src=x></html>"));
    }
}
