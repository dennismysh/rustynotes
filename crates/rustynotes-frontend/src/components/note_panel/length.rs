//! How long the note is, or what is selected in it.

use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use rustynotes_rich::outline::{length, Length};
use web_sys::Event;

use crate::components::editor::dom::{document, Listener};
use crate::state::{use_app_state, AppState};

const PAUSE_MS: u32 = 120;

/// `12345` as `12,345`.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn words(count: usize) -> String {
    format!("{} {}", grouped(count), if count == 1 { "word" } else { "words" })
}

fn main_line(all: Length, selected: Option<Length>) -> String {
    match selected {
        Some(selected) => format!("{} of {}", grouped(selected.words), words(all.words)),
        None => words(all.words),
    }
}

fn small_line(all: Length, selected: Option<Length>) -> String {
    let length = selected.unwrap_or(all);
    let characters = if length.characters == 1 { "character" } else { "characters" };
    let time = if length.words == 0 { String::new() } else { format!(" \u{b7} {} min read", length.minutes()) };
    format!("{} {characters}{time}", grouped(length.characters))
}

/// What is selected, in an editor or in Preview.
fn selection(state: &AppState) -> Option<Length> {
    let text = match state.selected.with_value(Clone::clone) {
        Some(selected) => selected(),
        None => {
            let selection = web_sys::window()?.get_selection().ok()??;
            let node = selection.anchor_node()?;
            let preview = document().query_selector(".preview-container").ok()??;
            preview.contains(Some(&node)).then(|| String::from(selection.to_string()))
        }
    };
    text.filter(|text| !text.trim().is_empty()).map(|text| length(&text))
}

#[component]
pub fn NoteLength(note: RwSignal<String>) -> impl IntoView {
    let state = use_app_state();
    let all = Memo::new(move |_| note.with(|note| length(note)));
    let selected: RwSignal<Option<Length>> = RwSignal::new(None);

    // The Source editor draws its own selection, so the browser doesn't always
    // say that it changed.
    let timer: StoredValue<Option<Timeout>, LocalStorage> = StoredValue::new_local(None);
    let look = move |_: Event| {
        let look = move || {
            let now = selection(&state);
            if selected.try_get_untracked().is_some_and(|before| before != now) {
                selected.set(now);
            }
        };
        timer.set_value(Some(Timeout::new(PAUSE_MS, look)));
    };
    let listeners = ["selectionchange", "keyup", "mouseup"].map(|event| Listener::capture(&document(), event, look));
    let listeners = StoredValue::new_local(Some(listeners));
    on_cleanup(move || {
        listeners.try_update_value(|listeners| *listeners = None);
    });

    view! {
        <footer class="note-length">
            <div>{move || main_line(all.get(), selected.get())}</div>
            <div class="note-length-more">{move || small_line(all.get(), selected.get())}</div>
        </footer>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_it_is() {
        let all = Length { words: 12_345, characters: 61_000 };
        assert_eq!((main_line(all, None), small_line(all, None)), ("12,345 words".into(), "61,000 characters \u{b7} 52 min read".into()));
        let part = Length { words: 1, characters: 1 };
        assert_eq!((main_line(all, Some(part)), small_line(all, Some(part))), ("1 of 12,345 words".into(), "1 character \u{b7} 1 min read".into()));
        assert_eq!(small_line(Length::default(), None), "0 characters");
        assert_eq!(grouped(999), "999");
    }
}
