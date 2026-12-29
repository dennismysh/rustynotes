pub mod dom;
mod note_view;
pub mod pictures;
mod rich_view;
mod source_view;
mod suggestions;
pub mod split_pane;

use leptos::prelude::*;

pub use split_pane::SplitPane;

/// The Source editor: the note's markdown as text.
#[component]
pub fn SourceEditor() -> impl IntoView {
    note_view::note_view::<source_view::SourceView>("editor-container source-editor")
}

/// The Rich editor: the note with its formatting, edited in place.
#[component]
pub fn WysiwygEditor() -> impl IntoView {
    note_view::note_view::<rich_view::RichView>("editor-container wysiwyg-editor")
}
