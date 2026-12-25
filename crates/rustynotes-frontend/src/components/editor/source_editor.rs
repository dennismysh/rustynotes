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
        let on_change = move |new_content: String| {
            content.set(new_content.clone());
            if !state.suppress_dirty.get_untracked() {
                state.is_dirty.set(true);
            }
            // Keep the preview up to date.
            leptos::task::spawn_local(async move {
                if let Ok(html) = crate::tauri_ipc::parse_markdown(&new_content).await {
                    state.rendered_html.set(html);
                }
            });
        };
        editor.set_value(Some(SourceView::new(&element, &content.get_untracked(), on_change)));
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

    view! { <div node_ref=container class="editor-container source-editor" /> }
}
