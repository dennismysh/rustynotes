//! Connects an editor to the open note.

use leptos::prelude::*;
use web_sys::HtmlElement;

use crate::state::use_app_state;

/// An editor on screen. Dropping it takes it off the page.
pub trait NoteView: Sized + 'static {
    /// Show `note` in `parent`. `on_change` gets the note after every edit.
    fn open(parent: &HtmlElement, note: &str, on_change: impl Fn(String) + 'static) -> Self;

    /// Show another note, unless this one is already showing. Not reported as
    /// a change.
    fn set_note(&self, note: &str);
}

pub fn note_view<V: NoteView>(class: &'static str) -> impl IntoView {
    let state = use_app_state();
    let content = state.active_file_content;
    let container = NodeRef::<leptos::html::Div>::new();
    let editor: StoredValue<Option<V>, LocalStorage> = StoredValue::new_local(None);

    Effect::new(move |_| {
        let Some(element) = container.get() else { return };
        let on_change = move |new_content: String| {
            // Not everything the user does in Rich shows in the markdown.
            if content.with_untracked(|old| *old == new_content) {
                return;
            }
            content.set(new_content.clone());
            state.is_dirty.set(true);
            // Keep the preview up to date.
            leptos::task::spawn_local(async move {
                if let Ok(html) = crate::tauri_ipc::parse_markdown(&new_content).await {
                    state.rendered_html.set(html);
                }
            });
        };
        editor.set_value(Some(V::open(&element, &content.get_untracked(), on_change)));
    });

    // Show a note that was opened or reloaded.
    Effect::new(move |_| {
        let note = content.get();
        editor.with_value(|editor| {
            if let Some(editor) = editor {
                editor.set_note(&note);
            }
        });
    });

    on_cleanup(move || editor.set_value(None));

    view! { <div node_ref=container class=class /> }
}
