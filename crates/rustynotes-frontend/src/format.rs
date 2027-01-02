//! Formatting the note that is open in Rich, from the menus and the bar on a
//! phone. What there is to pick is in `rustynotes_rich::options`, and
//! `components/format_menu.rs` shows it.

use leptos::prelude::*;
use rustynotes_common::EditorMode;
use rustynotes_rich::{options, Action};

use crate::export::notice;
use crate::phone::is_phone;
use crate::state::AppState;
use crate::tauri_ipc;

/// Something the editor has to know before it can go on.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The text and address so far. There is no text to ask for if some is
    /// selected.
    Link { text: Option<String>, address: String, is_new: bool },
    /// The language of a code block.
    Language(String),
}

/// What was typed.
#[derive(Clone, Debug)]
pub enum Answer {
    Link { text: String, address: String },
    Unlink,
    Language(String),
}

#[derive(Clone, Copy)]
pub struct State {
    /// Whether the menu is open, and if so, whether it has the keyboard.
    pub menu: RwSignal<Option<bool>>,
    /// The question, and where the cursor is in the window: its left, top and
    /// bottom. Answer it with `OnScreen::answer`.
    pub ask: RwSignal<Option<(Ask, (f64, f64, f64))>>,
    /// Changes when something else can be picked, as the cursor moved.
    pub moved: RwSignal<u32>,
}

impl State {
    pub fn new() -> Self {
        Self { menu: RwSignal::new(None), ask: RwSignal::new(None), moved: RwSignal::new(0) }
    }
}

/// Whether a note is open in Rich. Tracks what that depends on.
pub fn is_rich(state: &AppState) -> bool {
    let mode = state.editor_mode.get();
    let covered = state.inbox.is_open.get() || state.history.with(Option::is_some) || state.review.with(Option::is_some);
    // A phone has no room to split.
    !covered && !state.shows_start_page() && (mode == EditorMode::Wysiwyg || (mode == EditorMode::Split && is_phone()))
}

/// Whether it is, or else say so.
fn check(state: &AppState) -> bool {
    let is_rich = untrack(|| is_rich(state));
    if !is_rich {
        state.notice.set(Some(notice("Formatting is for Rich", "Switch to Rich to use it")));
    }
    is_rich
}

/// Do what was picked to what is selected in the note.
pub fn run(state: &AppState, action: Action) {
    if !check(state) {
        return;
    }
    if let Some(editor) = state.editor.get_value() {
        (editor.act)(action);
    }
}

pub fn toggle_menu(state: &AppState, with_keyboard: bool) {
    if state.format.menu.get_untracked().is_some() {
        close_menu(state);
    } else if check(state) {
        state.format.ask.set(None);
        state.format.menu.set(Some(with_keyboard));
    }
}

/// Close the menu, and give the keyboard back to the note if it has it.
pub fn close_menu(state: &AppState) {
    if state.format.menu.get_untracked().is_some() {
        state.format.menu.set(None);
        back_to_note(state);
    }
}

pub fn back_to_note(state: &AppState) {
    if let Some(editor) = state.editor.get_value() {
        (editor.focus)();
    }
}

/// Do what is picked in the Format menu of the menu bar.
pub fn init_menu(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_format(move |name| {
        if let Some(action) = options::named(&name) {
            run(&state, action);
        }
    });
    // What it was about is no longer there.
    Effect::new(move |_| {
        if !is_rich(&state) {
            state.format.menu.set(None);
            state.format.ask.set(None);
        }
        state.active_file_path.track();
        state.format.ask.set(None);
    });
}
