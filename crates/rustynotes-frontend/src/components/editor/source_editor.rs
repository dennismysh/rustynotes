use leptos::prelude::*;

use super::source_view::SourceView;
use crate::state::use_app_state;

/// The Source editor: the note's markdown as text.
#[component]
pub fn SourceEditor() -> impl IntoView {
    let state = use_app_state();
    let content = state.active_file_content;
    let container = NodeRef::<leptos::html::Div>::new();
    let editor: StoredValue<Option<SourceView>, LocalStorage> = StoredValue::new_local(None);

    Effect::new(move |_| {
        let Some(element) = container.get() else { return };
        // Preview renders the note itself, when it is there.
        let on_change = move |note: String| {
            content.set(note);
            if !state.suppress_dirty.get_untracked() {
                state.is_dirty.set(true);
            }
        };
        editor.set_value(Some(SourceView::new(&element, &content.get_untracked(), on_change)));
    });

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

    on_cleanup(move || editor.set_value(None));

    view! { <div node_ref=container class="editor-container source-editor" /> }
}
