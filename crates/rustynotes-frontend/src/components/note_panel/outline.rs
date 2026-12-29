//! The headings of the note, to jump to.

use leptos::prelude::*;
use rustynotes_rich::outline::{headings, Heading};
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, KeyboardEvent};

use crate::components::editor::dom::{document, Listener};
use crate::components::place;
use crate::state::{use_app_state, AppState, Place};

/// Indent every heading from the highest level that the note has.
fn depths(headings: &[Heading]) -> Vec<u8> {
    let top = headings.iter().map(|heading| heading.level).min().unwrap_or(1);
    headings.iter().map(|heading| heading.level - top).collect()
}

/// Which heading the top of the window is under.
fn current(state: &AppState, headings: &[Heading]) -> Option<usize> {
    let passed = match state.editor.get_value() {
        Some(editor) => (editor.headings_passed)(headings),
        None => {
            let preview = document().query_selector(".preview-container").ok()??;
            place::headings_passed(preview.unchecked_ref(), &preview)
        }
    };
    passed.min(headings.len()).checked_sub(1)
}

#[component]
pub fn Outline(note: RwSignal<String>) -> impl IntoView {
    let state = use_app_state();
    let found = Memo::new(move |_| note.with(|note| headings(note)));
    let here: RwSignal<Option<usize>> = RwSignal::new(None);

    // Once in a frame is enough.
    let waiting = StoredValue::new(false);
    let look = move || {
        if waiting.get_value() {
            return;
        }
        waiting.set_value(true);
        request_animation_frame(move || {
            if waiting.try_set_value(false).is_some() {
                return;
            }
            let now = found.with_untracked(|found| current(&state, found));
            if here.get_untracked() != now {
                here.set(now);
            }
        });
    };
    let listener = StoredValue::new_local(Some(Listener::capture(&document(), "scroll", move |_: Event| look())));
    on_cleanup(move || {
        listener.try_update_value(|listener| *listener = None);
    });
    Effect::new(move |_| {
        found.track();
        state.editor_mode.track();
        state.rendered_html.track();
        look();
    });

    let go_to = move |index: usize| {
        let Some(heading) = found.with_untracked(|found| found.get(index).cloned()) else { return };
        let line = state.active_file_content.with_untracked(|note| note.lines().nth(heading.line).map(str::to_owned));
        state.place.set(Some(Place {
            path: state.active_file_path.get_untracked().unwrap_or_default(),
            line: heading.line,
            text: line.unwrap_or_default(),
            query: String::new(),
            heading: Some((index, heading.text)),
        }));
    };

    let items = move || {
        found.with(|found| {
            let depths = depths(found);
            let named = found.iter().enumerate().filter(|(_, heading)| !heading.text.is_empty());
            named
                .map(|(index, heading)| {
                    let (title, text) = (heading.text.clone(), heading.text.clone());
                    view! {
                        <li>
                            <button
                                class="outline-item"
                                class:active=move || here.get() == Some(index)
                                aria-current=move || (here.get() == Some(index)).then_some("location")
                                style=format!("--depth: {}", depths[index])
                                title=title
                                on:click=move |_| go_to(index)
                            >
                                {text}
                            </button>
                        </li>
                    }
                })
                .collect_view()
        })
    };

    view! {
        <nav class="outline" aria-label="Outline">
            <h2 class="note-panel-heading">"Outline"</h2>
            <Show
                when=move || found.with(|found| found.iter().any(|heading| !heading.text.is_empty()))
                fallback=|| view! { <p class="note-panel-empty">"No headings in this note"</p> }
            >
                <ul on:keydown=move_focus>{items}</ul>
            </Show>
        </nav>
    }
}

/// Up and down go through the list, as in the list of files.
fn move_focus(event: KeyboardEvent) {
    let down = match event.key().as_str() {
        "ArrowDown" => true,
        "ArrowUp" => false,
        _ => return,
    };
    event.prevent_default();
    let item = document().active_element().and_then(|button| button.parent_element());
    let next = item.and_then(|item| if down { item.next_element_sibling() } else { item.previous_element_sibling() });
    if let Some(button) = next.and_then(|item| item.first_element_child()) {
        let _ = button.unchecked_into::<HtmlElement>().focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_from_the_highest_heading() {
        let list = headings("## A\n#### B\n### C\n");
        assert_eq!(depths(&list), [0, 2, 1]);
        assert!(depths(&[]).is_empty());
    }
}
