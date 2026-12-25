//! The Source editor without a screen.
//!
//! Everything that can be decided from the text alone is here, so it can be
//! tested without a browser: cursors, edits, undo, markdown colours, folding,
//! completion. The frontend draws it and passes on what the user does.

mod blocks;
pub mod change;
mod commands;
pub mod complete;
pub mod editor;
mod inline;
mod markup;
pub mod search;
pub mod selection;
pub mod syntax;
pub mod text;
#[cfg(test)]
mod tests;

pub use change::{Change, Changes};
pub use complete::{Completion, Completions};
pub use editor::{EditKind, Editor};
pub use inline::style;
pub use selection::{Range, Selection};
pub use syntax::{Span, Spans};
pub use text::Text;
