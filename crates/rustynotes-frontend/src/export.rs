//! Getting the open note out of the app: copying, exporting and printing.

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use crate::state::{AppState, Notice};
use crate::tauri_ipc::{self, Copied, DrawnPicture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CopyMarkdown,
    CopyLinked,
    CopyFormatted,
    CopyPath,
    ExportHtml,
    ExportWord,
    Print,
}

/// The element that holds the note for printing. `base.css` shows it on paper
/// only, in place of everything else.
const SHEET_ID: &str = "print-sheet";

/// How long to wait for the images of a note before printing it anyway.
const IMAGES_MS: u32 = 5_000;

/// Do what the menu bar asks of this window.
pub fn init_menu(state: &AppState) {
    let state = *state;
    for (event, action) in [
        ("menu:copy-markdown", Action::CopyMarkdown),
        ("menu:copy-linked", Action::CopyLinked),
        ("menu:copy-formatted", Action::CopyFormatted),
        ("menu:copy-path", Action::CopyPath),
        ("menu:export", Action::ExportHtml),
        ("menu:export-word", Action::ExportWord),
        ("menu:print", Action::Print),
    ] {
        tauri_ipc::listen_window_event(event, move || run(&state, action));
    }
}

/// Everything here takes the note as it is on screen, saved or not.
pub fn run(state: &AppState, action: Action) {
    let state = *state;
    let path = state.active_file_path.get_untracked();
    let note = state.active_file_content.get_untracked();
    if path.is_none() && note.is_empty() {
        return;
    }
    spawn_local(async move {
        let path = path.as_deref();
        let done = match action {
            Action::CopyMarkdown => {
                let selected = selected(&state);
                let part = selected.is_some();
                let copied = tauri_ipc::copy_markdown(&selected.unwrap_or(note)).await;
                copied.map(|copied| Some(about(if part { "Copied the selection" } else { "Copied the note" }, &copied)))
            }
            Action::CopyLinked => {
                let folder = state.current_folder.get_untracked();
                let copied = tauri_ipc::copy_with_linked_notes(&note, path, folder.as_deref()).await;
                copied.map(|copied| Some(about_linked(&copied)))
            }
            Action::CopyFormatted => {
                let selected = selected(&state);
                let text = if selected.is_some() { "Copied the selection" } else { "Copied the note" };
                let copied = tauri_ipc::copy_formatted(&selected.unwrap_or(note), path).await;
                copied.map(|()| Some(notice(text, "Formatted, for apps such as Mail and Word")))
            }
            Action::CopyPath => match path {
                Some(path) => tauri_ipc::copy_text(path).await.map(|()| Some(notice("Copied the file path", path))),
                None => Ok(Some(notice("This note has no file yet", "Save it first"))),
            },
            Action::ExportHtml => export_html(&note, path).await,
            Action::ExportWord => export_word(&note, path).await,
            Action::Print => print(&note, path).await.map(|()| None),
        };
        match done {
            Ok(None) => {}
            Ok(message) => state.notice.set(message),
            Err(error) => {
                web_sys::console::error_1(&format!("{action:?}: {error}").into());
                let text = match action {
                    Action::ExportHtml | Action::ExportWord => "Could not export",
                    Action::Print => "Could not print",
                    _ => "Could not copy",
                };
                state.notice.set(Some(notice(text, &error)));
            }
        }
    });
}

fn selected(state: &AppState) -> Option<String> {
    let editor = state.editor.get_value()?;
    (editor.selected)().filter(|text| !text.trim().is_empty())
}

pub fn notice(text: &str, detail: &str) -> Notice {
    Notice { text: text.to_owned(), detail: detail.to_owned() }
}

/// `count` of something, in words.
pub fn count(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// A size that doesn't look more exact than it is.
pub fn size(tokens: usize) -> String {
    format!("{} {} tokens", if tokens < 100 { "under" } else { "about" }, short_size(tokens).trim_start_matches('<'))
}

pub fn short_size(tokens: usize) -> String {
    match tokens {
        0..=99 => "<100".into(),
        100..=949 => ((tokens + 50) / 100 * 100).to_string(),
        950..=9_949 => format!("{:.1}k", tokens as f64 / 1000.0).replace(".0k", "k"),
        _ => format!("{}k", (tokens + 500) / 1000),
    }
}

fn left_out(images: usize) -> String {
    format!("{} left out", count(images, "image"))
}

fn about(text: &str, copied: &Copied) -> Notice {
    let detail = if copied.images > 0 { left_out(copied.images) } else { String::new() };
    Notice { text: format!("{text}, {}", size(copied.tokens)), detail }
}

fn about_linked(copied: &Copied) -> Notice {
    if copied.notes.len() < 2 {
        let mut notice = about("Copied the note", copied);
        notice.detail = ["No linked notes found", notice.detail.as_str()].join(". ").trim_end_matches(". ").to_owned();
        return notice;
    }
    // Every name, because a linked note may hold something private.
    let mut detail = copied.notes.join(", ");
    if copied.images > 0 {
        detail = format!("{detail}. {}", left_out(copied.images));
    }
    Notice { text: format!("Copied {}, {}", count(copied.notes.len(), "note"), size(copied.tokens)), detail }
}

/// The last part of a path.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn export_name(path: Option<&str>, extension: &str) -> String {
    let name = path.map_or("Untitled", file_name);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{stem}.{extension}")
}

async fn export_html(note: &str, path: Option<&str>) -> Result<Option<Notice>, String> {
    let Some(output) = tauri_ipc::save_file_dialog(&export_name(path, "html")).await? else {
        return Ok(None);
    };
    let missing = tauri_ipc::export_file(note, path, &output).await?;
    Ok(Some(saved(&output, missing)))
}

fn saved(output: &str, missing: usize) -> Notice {
    let detail = if missing > 0 { format!("{} not found", count(missing, "image")) } else { String::new() };
    Notice { text: format!("Saved {}", file_name(output)), detail }
}

async fn export_word(note: &str, path: Option<&str>) -> Result<Option<Notice>, String> {
    let Some(output) = tauri_ipc::save_file_dialog(&export_name(path, "docx")).await? else {
        return Ok(None);
    };
    let mut drawn = Vec::new();
    for picture in tauri_ipc::pictures_to_draw(note, path).await? {
        // Without it, the diagram's source or the image's name goes in.
        match draw(&picture.url).await {
            Ok((png, width, height)) => drawn.push(DrawnPicture { key: picture.key, png, width, height }),
            Err(e) => web_sys::console::error_1(&e),
        }
    }
    let missing = tauri_ipc::export_word(note, path, &output, &drawn).await?;
    Ok(Some(saved(&output, missing)))
}

/// Dots for each pixel of a drawing, so that it is sharp on paper.
const SHARPNESS: f64 = 2.0;
/// The web view has no room for a bigger drawing.
const MAX_SIDE: f64 = 4_096.0;

/// The picture at `url` as a PNG in base64, and its width and height.
async fn draw(url: &str) -> Result<(String, f64, f64), wasm_bindgen::JsValue> {
    let document = web_sys::window().and_then(|window| window.document()).ok_or("no document")?;
    let image = web_sys::HtmlImageElement::new()?;
    image.set_src(url);
    JsFuture::from(image.decode()).await?;
    let (width, height) = (f64::from(image.natural_width()), f64::from(image.natural_height()));
    if width < 1.0 || height < 1.0 {
        return Err("the picture has no size".into());
    }
    let scale = SHARPNESS.min(MAX_SIDE / width).min(MAX_SIDE / height);
    let canvas: web_sys::HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
    canvas.set_width((width * scale) as u32);
    canvas.set_height((height * scale) as u32);
    let context: web_sys::CanvasRenderingContext2d = canvas.get_context("2d")?.ok_or("no canvas")?.dyn_into()?;
    context.draw_image_with_html_image_element_and_dw_and_dh(&image, 0.0, 0.0, width * scale, height * scale)?;
    let png = canvas.to_data_url()?;
    let data = png.split_once(";base64,").ok_or("no picture")?.1.to_owned();
    Ok((data, width, height))
}

async fn print(note: &str, path: Option<&str>) -> Result<(), String> {
    let html = tauri_ipc::parse_markdown(note, path, None).await?;
    show_sheet(&html).await.map_err(|e| format!("{e:?}"))?;
    // The dialog draws its pages after this returns, so the sheet stays.
    tauri_ipc::print_window(note, path).await
}

/// Put the note on the sheet, and wait for its images.
async fn show_sheet(html: &str) -> Result<(), wasm_bindgen::JsValue> {
    let document = web_sys::window().and_then(|window| window.document()).ok_or("no document")?;
    if let Some(old) = document.get_element_by_id(SHEET_ID) {
        old.remove();
    }
    let sheet = document.create_element("div")?;
    sheet.set_id(SHEET_ID);
    sheet.set_class_name("markdown-content");
    sheet.set_inner_html(html);
    document.body().ok_or("no body")?.append_child(&sheet)?;

    let images = sheet.query_selector_all("img")?;
    let loading: js_sys::Array = (0..images.length())
        .filter_map(|i| images.get(i)?.dyn_into::<web_sys::HtmlImageElement>().ok())
        .map(|image| image.decode())
        .collect();
    let timeout = wasm_bindgen_futures::future_to_promise(async {
        gloo_timers::future::TimeoutFuture::new(IMAGES_MS).await;
        Ok(wasm_bindgen::JsValue::NULL)
    });
    let all = js_sys::Promise::all_settled(&loading);
    JsFuture::from(js_sys::Promise::race(&js_sys::Array::of2(&all, &timeout))).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_round() {
        let words = [12, 240, 960, 4_161, 9_990, 20_257].map(size);
        let sizes = ["under 100", "about 200", "about 1k", "about 4.2k", "about 10k", "about 20k"];
        assert_eq!(words, sizes.map(|size| format!("{size} tokens")));
    }

    #[test]
    fn says_what_was_copied() {
        let copied = Copied { notes: vec!["a.md".into(), "b.md".into()], tokens: 4_000, images: 1 };
        assert_eq!(about_linked(&copied), notice("Copied 2 notes, about 4k tokens", "a.md, b.md. 1 image left out"));
        let alone = Copied { notes: vec!["a.md".into()], tokens: 10, images: 0 };
        assert_eq!(about_linked(&alone), notice("Copied the note, under 100 tokens", "No linked notes found"));
        let alone = Copied { images: 2, ..alone };
        assert_eq!(about_linked(&alone).detail, "No linked notes found. 2 images left out");
    }

    #[test]
    fn pages_are_named_after_the_note() {
        assert_eq!(export_name(Some("/a/b.c/Tide pools.md"), "html"), "Tide pools.html");
        assert_eq!(export_name(None, "docx"), "Untitled.docx");
    }
}
