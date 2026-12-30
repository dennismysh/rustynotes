//! The notes that link to this one.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::{folders, NoteMatches};

use crate::components::resizer::{Pane, Resizer};
use crate::save;
use crate::state::{use_app_state, Place};
use crate::tauri_ipc;

/// Shown for one note.
const MAX_LINES: usize = 3;

fn name(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

#[component]
pub fn Backlinks() -> impl IntoView {
    let state = use_app_state();
    let found: RwSignal<Vec<NoteMatches>> = RwSignal::new(Vec::new());

    // Only what is saved counts, so other notes can't change without the list
    // of files being read again.
    Effect::new(move |before: Option<Option<String>>| {
        state.file_tree.track();
        let (path, folders) = (state.active_file_path.get(), state.link_folders());
        if before.is_some_and(|before| before != path) {
            found.set(Vec::new());
        }
        if let Some(note) = path.clone().filter(|_| !folders.is_empty()) {
            spawn_local(async move {
                match tauri_ipc::notes_linking_to(&note, &folders).await {
                    Ok(mut notes) if state.active_file_path.get_untracked().as_ref() == Some(&note) => {
                        // Links count as they lead with the hidden folders too, but
                        // what is in those stays out of sight.
                        notes.retain(|note| !state.folders.with_untracked(|open| folders::holding(open, &note.path).is_some_and(|f| f.hidden)));
                        if found.try_with_untracked(|old| *old != notes).unwrap_or(false) {
                            found.set(notes);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => web_sys::console::error_1(&e.into()),
                }
            });
        }
        path
    });

    let items = move || {
        let notes = found.get().into_iter().map(|note| {
            let lines = note.lines.into_iter().take(MAX_LINES).map(|line| {
                let text = line.text.trim().to_owned();
                let place = Place { path: note.path.clone(), line: line.line, text: line.text, query: String::new(), heading: None };
                view! {
                    <button class="backlink" on:click=move |_| save::open_at(&state, place.clone())>
                        {text}
                    </button>
                }
            });
            let lines = lines.collect_view();
            view! {
                <li>
                    <div class="backlink-note" title=note.path.clone()>{name(&note.path)}</div>
                    {lines}
                </li>
            }
        });
        notes.collect_view()
    };

    view! {
        <Show when=move || found.with(|found| !found.is_empty())>
            <Resizer pane=Pane::Backlinks />
            <nav class="backlinks" aria-label="Notes that link here">
                <div class="note-panel-heading">"Linked from"</div>
                <ul>{items}</ul>
            </nav>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_a_note() {
        assert_eq!(super::name("/a/b c.md"), "b c");
        assert_eq!(super::name("plain"), "plain");
    }
}
