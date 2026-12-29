//! Getting the open note out of the app: copying, exporting and printing.

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

use crate::state::{AppState, Notice};
use crate::tauri_ipc::{self, Copied};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CopyMarkdown,
    CopyLinked,
    CopyFormatted,
    CopyPath,
    ExportHtml,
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
            Action::Print => print(&note, path).await.map(|()| None),
        };
        match done {
            Ok(None) => {}
            Ok(message) => state.notice.set(message),
            Err(error) => {
                web_sys::console::error_1(&format!("{action:?}: {error}").into());
                let text = match action {
                    Action::ExportHtml => "Could not export",
                    Action::Print => "Could not print",
                    _ => "Could not copy",
                };
                state.notice.set(Some(notice(text, &error)));
            }
        }
    });
}

fn selected(state: &AppState) -> Option<String> {
    let selected = state.selected.with_value(Clone::clone)?;
    selected().filter(|text| !text.trim().is_empty())
}

fn notice(text: &str, detail: &str) -> Notice {
    Notice { text: text.to_owned(), detail: detail.to_owned() }
}

/// `count` of something, in words.
fn count(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// A size that doesn't look more exact than it is.
fn tokens(tokens: usize) -> String {
    match tokens {
        0..=99 => "under 100 tokens".into(),
        100..=949 => format!("about {} tokens", (tokens + 50) / 100 * 100),
        950..=9_949 => format!("about {:.1}k tokens", tokens as f64 / 1000.0).replace(".0k", "k"),
        _ => format!("about {}k tokens", (tokens + 500) / 1000),
    }
}

fn left_out(images: usize) -> String {
    format!("{} left out", count(images, "image"))
}

fn about(text: &str, copied: &Copied) -> Notice {
    let detail = if copied.images > 0 { left_out(copied.images) } else { String::new() };
    Notice { text: format!("{text}, {}", tokens(copied.tokens)), detail }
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
    Notice { text: format!("Copied {}, {}", count(copied.notes.len(), "note"), tokens(copied.tokens)), detail }
}

/// The last part of a path.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn page_name(path: Option<&str>) -> String {
    let name = path.map_or("Untitled", file_name);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{stem}.html")
}

async fn export_html(note: &str, path: Option<&str>) -> Result<Option<Notice>, String> {
    let Some(output) = tauri_ipc::save_file_dialog(&page_name(path)).await? else {
        return Ok(None);
    };
    let missing = tauri_ipc::export_file(note, path, &output).await?;
    let detail = if missing > 0 { format!("{} not found", count(missing, "image")) } else { String::new() };
    Ok(Some(Notice { text: format!("Saved {}", file_name(&output)), detail }))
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
        let words = [12, 240, 960, 4_161, 9_990, 20_257].map(tokens);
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
        assert_eq!(page_name(Some("/a/b.c/Tide pools.md")), "Tide pools.html");
        assert_eq!(page_name(None), "Untitled.html");
    }
}
