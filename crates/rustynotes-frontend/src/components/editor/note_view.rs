//! Connects an editor to the open note.

use std::rc::Rc;

use leptos::prelude::*;
use rustynotes_common::TaskChange;
use rustynotes_rich::outline::Heading;
use rustynotes_rich::Action;
use web_sys::HtmlElement;

use crate::format::Answer;
use crate::shortcuts::Press;
use crate::state::{use_app_state, AppState, OnScreen, Place};

/// An editor on screen. Dropping it takes it off the page.
pub trait NoteView: Sized + 'static {
    /// Show `note`, the open one, in `parent`. `on_change` gets it after every
    /// edit.
    fn open(state: AppState, parent: &HtmlElement, note: &str, on_change: impl Fn(String) + 'static) -> Self;

    /// Show another note, unless this one is already showing. Not reported as
    /// a change.
    fn set_note(&self, note: &str);

    /// Scroll to a line of the note, without taking the
    /// keyboard.
    fn show_place(&self, place: &Place);

    /// How many of `headings` are above the top of the window.
    fn headings_passed(&self, headings: &[Heading]) -> usize;

    /// What is selected, as markdown.
    fn selected(&self) -> Option<String>;

    /// Put `markdown` at a point in the window, or without one, in place of
    /// what is selected.
    fn insert(&self, markdown: &str, at: Option<(f64, f64)>);

    /// Change the task on a line of the note, where it says `source`.
    /// Leaves the cursor and what is in view as they are. Returns whether it is
    /// there.
    fn change_task(&self, line: usize, source: &str, change: &TaskChange) -> bool;

    /// Put the cursor at the end of the note, in view, for text of its own.
    fn write_at_end(&self);

    /// Take the keyboard, with the cursor or selection where it was.
    fn focus(&self);

    /// Do what these keys do.
    fn press(&self, keys: &Press);

    /// Whether the cursor is in a table that can be changed as one.
    fn in_table(&self) -> bool {
        false
    }

    /// Do what was picked to what is selected.
    fn act(&self, _: Action) {}

    /// Whether that would do anything now.
    fn can(&self, _: Action) -> bool {
        false
    }

    /// Whether what is selected is already so.
    fn is_on(&self, _: Action) -> bool {
        false
    }

    /// Go on with what was asked in `format::State::ask`.
    fn answer(&self, _: Answer) {}

    /// The top and bottom of the paragraph with the cursor, in the window.
    fn paragraph(&self) -> Option<(f64, f64)>;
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
            state.place.set(None);
        };
        editor.set_value(Some(V::open(state, &element, &content.get_untracked(), on_change)));
    });

    let on_screen = Rc::new(OnScreen {
        selected: Box::new(move || editor.try_with_value(|editor| editor.as_ref().and_then(V::selected)).flatten()),
        headings_passed: Box::new(move |headings| {
            let passed = editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.headings_passed(headings)));
            passed.flatten().unwrap_or(0)
        }),
        insert: Box::new(move |markdown, at| {
            editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.insert(markdown, at)));
        }),
        change_task: Box::new(move |line, source, change| {
            let set = editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.change_task(line, source, change)));
            set.flatten().unwrap_or(false)
        }),
        paragraph: Box::new(move || editor.try_with_value(|editor| editor.as_ref().and_then(V::paragraph)).flatten()),
        write_at_end: Box::new(move || {
            editor.try_with_value(|editor| editor.as_ref().map(V::write_at_end));
        }),
        focus: Box::new(move || {
            editor.try_with_value(|editor| editor.as_ref().map(V::focus));
        }),
        press: Box::new(move |keys| {
            editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.press(keys)));
        }),
        in_table: Box::new(move || editor.try_with_value(|editor| editor.as_ref().is_some_and(V::in_table)).unwrap_or(false)),
        act: Box::new(move |action| {
            editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.act(action)));
        }),
        can: Box::new(move |action| editor.try_with_value(|editor| editor.as_ref().is_some_and(|editor| editor.can(action))).unwrap_or(false)),
        is_on: Box::new(move |action| editor.try_with_value(|editor| editor.as_ref().is_some_and(|editor| editor.is_on(action))).unwrap_or(false)),
        answer: Box::new(move |answer| {
            editor.try_with_value(|editor| editor.as_ref().map(|editor| editor.answer(answer)));
        }),
    });
    state.editor.set_value(Some(on_screen.clone()));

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

    Effect::new(move |_| {
        let place = state.place.get();
        let Some(place) = place.filter(|place| state.active_file_path.get().unwrap_or_default() == place.path) else {
            return;
        };
        editor.with_value(|editor| {
            if let Some(editor) = editor {
                // This can run before the effect above.
                content.with_untracked(|note| editor.set_note(note));
                editor.show_place(&place);
            }
        });
    });

    let on_screen = StoredValue::new_local(on_screen);
    on_cleanup(move || {
        editor.set_value(None);
        // The next editor may already be there.
        state.editor.update_value(|current| {
            if current.as_ref().is_some_and(|current| on_screen.with_value(|own| Rc::ptr_eq(current, own))) {
                *current = None;
            }
        });
    });

    view! { <div node_ref=container class=class /> }
}
