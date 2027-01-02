//! Pasting, dropping and picking pictures. The file goes next to the note, and the
//! markdown for it in the note.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::clip::is_picture;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{DataTransfer, File, FileReader, HtmlInputElement};

use crate::phone::is_phone;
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

/// The picture in `data` and its file extension, if that is what it holds.
pub fn pasted(data: &DataTransfer) -> Option<(File, &'static str)> {
    let files = data.files();
    let files = (0..files.as_ref().map_or(0, |files| files.length())).filter_map(|i| files.as_ref()?.item(i));
    let (file, extension) = files.filter_map(|file| extension(&file.type_()).map(|extension| (file, extension))).next()?;
    let get = |kind: &str| data.get_data(kind).unwrap_or_default();
    is_picture(&get("text/plain"), &get("text/html"), &file.name()).then_some((file, extension))
}

/// Take the picture in `data`, if that is what it holds. It arrives in the
/// note a moment later.
pub fn paste(state: &AppState, data: &DataTransfer) -> bool {
    let Some((file, extension)) = pasted(data) else { return false };
    let state = *state;
    let Some(note) = note_path(&state) else { return true };
    spawn_local(save(state, note, file, extension));
    true
}

/// Have the person pick pictures for the note.
pub fn pick(state: &AppState) {
    let state = *state;
    let Some(note) = note_path(&state) else { return };
    if !is_phone() {
        spawn_local(async move {
            match tauri_ipc::open_pictures_dialog().await {
                Ok(paths) => add(&state, &note, &paths, None).await,
                Err(e) => say(&state, "Could not add the picture", &e),
            }
        });
        return;
    }
    // The phone's own picker, which gives the picture and not its path.
    let input: HtmlInputElement = super::dom::element("input", "");
    input.set_type("file");
    input.set_accept("image/*");
    let picked = input.clone();
    let on_change = Closure::once_into_js(move || {
        let Some(file) = picked.files().and_then(|files| files.item(0)) else { return };
        let Some(extension) = extension(&file.type_()) else {
            return say(&state, "Could not add the picture", "Notes can't show this kind of file");
        };
        spawn_local(save(state, note, file, extension));
    });
    input.set_onchange(Some(on_change.unchecked_ref()));
    input.click();
}

/// Save the picture in `file` next to the note, and put it in there.
async fn save(state: AppState, note: String, file: File, extension: &'static str) {
    let markdown = match read(&file).await {
        Ok(data) => tauri_ipc::save_image(&note, extension, &data).await,
        Err(e) => Err(format!("{e:?}")),
    };
    insert(&state, &note, markdown.map(|markdown| vec![markdown]), None);
}

/// Put the pictures at `paths` in the note.
async fn add(state: &AppState, note: &str, paths: &[String], at: Option<(f64, f64)>) {
    let folder = untrack(|| state.folder_of(note));
    let mut added = Vec::new();
    for path in paths {
        match tauri_ipc::add_image(note, folder.as_deref(), path).await {
            Ok(markdown) => added.push(markdown),
            Err(e) => return insert(state, note, Err(e), None),
        }
    }
    if !added.is_empty() {
        insert(state, note, Ok(added), at);
    }
}

/// Put pictures that are dropped on the window in the note.
pub fn init_drop(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_images_dropped(move |paths, at| {
        let Some(note) = note_path(&state) else { return };
        spawn_local(async move { add(&state, &note, &paths, Some(at)).await });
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
pub async fn read(file: &File) -> Result<String, JsValue> {
    let reader = FileReader::new()?;
    let promise = js_sys::Promise::new(&mut |resolve, _| reader.set_onloadend(Some(&resolve)));
    reader.read_as_data_url(file)?;
    JsFuture::from(promise).await?;
    let address = reader.result()?.as_string().unwrap_or_default();
    address.split_once(',').map(|(_, data)| data.to_owned()).ok_or_else(|| "could not be read".into())
}
