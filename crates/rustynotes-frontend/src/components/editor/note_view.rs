//! Connects an editor to the open note.

use std::rc::Rc;

use leptos::prelude::*;
use web_sys::HtmlElement;

use crate::state::{use_app_state, Selected};

/// An editor on screen. Dropping it takes it off the page.
pub trait NoteView: Sized + 'static {
    /// Show `note` in `parent`. `on_change` gets the note after every edit.
    fn open(parent: &HtmlElement, note: &str, on_change: impl Fn(String) + 'static) -> Self;

    /// Show another note, unless this one is already showing. Not reported as
    /// a change.
    fn set_note(&self, note: &str);

    /// What is selected, as markdown.
    fn selected(&self) -> Option<String>;
}

pub fn note_view<V: NoteView>(class: &'static str) -> impl IntoView {
    let state = use_app_state();
    let content = state.active_file_content;
    let container = NodeRef::<leptos::html::Div>::new();
    let editor: StoredValue<Option<V>, LocalStorage> = StoredValue::new_local(None);

    Effect::new(move |_| {
        let Some(element) = container.get() else { return };
        // Preview renders the note itself, when it is there.
        let on_change = move |note: String| {
            // Not everything the user does in Rich shows in the markdown.
            if content.with_untracked(|old| *old == note) {
                return;
            }
            content.set(note);
            state.is_dirty.set(true);
        };
        editor.set_value(Some(V::open(&element, &content.get_untracked(), on_change)));
    });

    let selected: Selected =
        Rc::new(move || editor.try_with_value(|editor| editor.as_ref().and_then(V::selected)).flatten());
    state.selected.set_value(Some(selected.clone()));

    // Show a note that was opened or reloaded.
    Effect::new(move |_| {
        content.with(|note| {
            editor.with_value(|editor| {
                if let Some(editor) = editor {
                    editor.set_note(note);
                }
            });
        });
    });

    let selected = StoredValue::new_local(selected);
    on_cleanup(move || {
        editor.set_value(None);
        // The next editor may already be there.
        state.selected.update_value(|current| {
            if current.as_ref().is_some_and(|current| selected.with_value(|own| Rc::ptr_eq(current, own))) {
                *current = None;
            }
        });
    });

    view! { <div node_ref=container class=class /> }
}
