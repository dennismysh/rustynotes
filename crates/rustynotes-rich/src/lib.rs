//! The Rich editor without a screen.
//!
//! A note is read into a tree of blocks, edited there, and written back as
//! markdown. Everything that can be decided without a browser is here, so it
//! can be tested without one. The frontend shows the tree and passes on what
//! the user does.
//!
//! What was not edited is written back exactly as it was in the file: each
//! block remembers its own source until it, or something in it, changes.

mod alerts;
mod blocks;
mod commands;
mod delete;
pub mod editor;
mod from_html;
pub mod html;
pub mod inline;
mod links;
mod lists;
pub mod node;
pub mod options;
pub mod outline;
mod paste;
mod read;
mod rules;
mod tables;
pub mod tasks;
#[cfg(test)]
mod tests;
mod write;

pub use alerts::Alert;
pub use from_html::Dom;
pub use editor::{Pos, Rich, Selection};
pub use inline::{Escape, Format, Inline, Link, LinkStyle, Marks, Raw, Run, BREAK};
pub use links::complete_address;
pub use lists::ListKind;
pub use node::{Align, Kind, Node, RawBlock};
pub use options::Action;
pub use paste::Slice;
pub use tables::TableEdit;
