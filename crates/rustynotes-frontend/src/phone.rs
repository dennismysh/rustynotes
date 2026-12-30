//! The app on a phone shows one thing at a time: the list of notes, a note, or
//! something about them. This keeps track of which, so that the back button of
//! the phone goes to the one before.

use leptos::prelude::*;
use wasm_bindgen::prelude::*;

use crate::components::note_panel::Side;
use crate::state::AppState;
use crate::{folders, history, inbox, save, share, tauri_ipc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    List,
    /// The list, asking for the name of a new note.
    Naming,
    /// The list, asking for the name of a new folder.
    NamingFolder,
    /// The list, with what can be done with a folder in it.
    Folder,
    Note,
    Outline,
    Versions,
    /// The note, asking for another name for it.
    Renaming,
    Tasks,
    Inbox,
    /// Notes that can be put back.
    Deleted,
    Settings,
    /// What another app shared.
    Share,
}

/// The screens that lead to the one that is shown, which is the last.
#[derive(Clone, Copy)]
pub struct Phone {
    screens: RwSignal<Vec<Screen>>,
    /// The folder that the screens about one are for.
    pub folder: RwSignal<String>,
}

/// Whether this is the app for phones.
pub fn is_phone() -> bool {
    window().navigator().user_agent().is_ok_and(|agent| agent.contains("Android"))
}

impl Phone {
    pub fn new() -> Self {
        Self { screens: RwSignal::new(vec![Screen::List]), folder: RwSignal::new(String::new()) }
    }

    pub fn screen(&self) -> Screen {
        self.screens.with(|screens| screens.last().copied().unwrap_or(Screen::List))
    }

    fn screen_now(&self) -> Screen {
        untrack(|| self.screen())
    }
}

/// `screens` after going to `to`. A screen is never there twice, so that going
/// back always ends.
fn after(screens: &[Screen], to: Screen) -> Vec<Screen> {
    let mut screens = match screens.iter().position(|screen| *screen == to) {
        Some(at) => screens[..at].to_vec(),
        // What is about a note goes when another one comes.
        None if to == Screen::Note => vec![Screen::List],
        None => screens.to_vec(),
    };
    screens.push(to);
    screens
}

/// Show another screen.
pub fn go(state: &AppState, to: Screen) {
    let old = state.phone.screens.get_untracked();
    let new = after(&old, to);
    if old != new {
        state.phone.screens.set(new);
    }
}

/// Show a screen that is about the first of the open folders.
pub fn go_at_top(state: &AppState, to: Screen) {
    state.phone.folder.set(untrack(|| state.folder_paths()).into_iter().next().unwrap_or_default());
    go(state, to);
}

/// Leave the screen for the one before, unless it is the first.
pub fn back(state: &AppState) -> bool {
    let is_first = state.phone.screens.with_untracked(|screens| screens.len() < 2);
    if !is_first {
        state.phone.screens.update(|screens| {
            screens.pop();
        });
    }
    !is_first
}

/// What the back button of the phone does: close what is open on top, or else
/// go back. `false` if there is nothing left to go back to.
fn back_button(state: &AppState) -> bool {
    let shown = |what: &str| document().query_selector(what).ok().flatten();
    if shown(".overflow-menu").is_some() {
        // As a tap beside it.
        let _ = web_sys::Event::new("mousedown").map(|event| window().dispatch_event(&event));
    } else if let Some(dialog) = shown(".modal-overlay:not(.new-note)") {
        let init = web_sys::KeyboardEventInit::new();
        init.set_key("Escape");
        init.set_bubbles(true);
        let _ = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).map(|event| dialog.dispatch_event(&event));
    } else if let Some(close) = shown(".rn-panel .rn-close").and_then(|close| close.dyn_into::<web_sys::HtmlElement>().ok()) {
        close.click();
    } else if state.show_search.get_untracked() && state.phone.screen_now() == Screen::List {
        state.show_search.set(false);
    } else if state.phone.screen_now() == Screen::Share {
        return share::back(state);
    } else {
        return back(state);
    }
    true
}

/// A note was asked for, so it is what to show. Not only on phones, where it
/// does nothing.
pub fn show_note(state: &AppState) {
    if is_phone() {
        go(state, Screen::Note);
    }
}

/// Call once, when the app starts, after the last note is shown.
pub fn init(state: &AppState) {
    if !is_phone() {
        return;
    }
    let state = *state;
    // MainActivity.kt calls this. The history of the page can't do it: Android
    // skips what a page adds to it before the first touch, such as the last note.
    let gone_back = Closure::<dyn Fn() -> bool>::new(move || back_button(&state));
    let _ = js_sys::Reflect::set(&window(), &"rustynotesBack".into(), gone_back.as_ref());
    gone_back.forget();

    // The rest of the app has a signal for each of its panes.
    let screen = Memo::new(move |_| state.phone.screen());
    Effect::new(move |before: Option<Screen>| {
        let now = screen.get();
        state.sidebar_hidden.set(!matches!(now, Screen::List | Screen::Naming | Screen::NamingFolder | Screen::Folder));
        state.side.set((now == Screen::Tasks).then_some(Side::Tasks));
        state.note_panel.set(now == Screen::Outline);
        match now {
            Screen::Versions if !history::is_open(&state) => history::toggle(&state),
            Screen::Versions => {}
            _ => history::close(&state),
        }
        match now {
            Screen::Inbox if !inbox::is_open(&state) => inbox::toggle(&state),
            Screen::Inbox => {}
            _ => inbox::close(&state),
        }
        if before.is_some_and(|before| before != now) {
            hide_keyboard();
        }
        now
    });
    // These can also end by themselves.
    Effect::new(move |was_open: Option<bool>| {
        let is_open = state.inbox.is_open.get();
        if was_open == Some(true) && !is_open && screen.get_untracked() == Screen::Inbox {
            back(&state);
        }
        is_open
    });
    Effect::new(move |_| {
        let is_open = state.history.with(Option::is_some);
        if !is_open && screen.get_untracked() == Screen::Versions {
            back(&state);
        }
    });

    if state.active_file_path.with_untracked(Option::is_some) {
        go(&state, Screen::Note);
    }
    save_when_left(&state);
    share::init(&state);
}

fn hide_keyboard() {
    let focused = document().active_element().and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(focused) = focused {
        let _ = focused.blur();
    }
}

/// The system can end an app that isn't on screen without a word.
fn save_when_left(state: &AppState) {
    let state = *state;
    let left = Closure::<dyn Fn()>::new(move || {
        if document().hidden() && save::can_auto_save(&state) {
            leptos::task::spawn_local(async move {
                save::perform_save(&state).await;
            });
        }
    });
    let _ = document().add_event_listener_with_callback("visibilitychange", left.as_ref().unchecked_ref());
    left.forget();
}

/// Make a note called `name` in `folder` and open it, ready for typing.
pub async fn new_note(state: &AppState, folder: &str, name: &str) -> Result<(), String> {
    let path = tauri_ipc::new_note(folder, name).await?;
    folders::load(state).await;
    save::guard_file_switch(state, path.clone());
    state.ready_to_type.set(Some((path, true)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Screen::*;
    use super::*;

    #[test]
    fn going_back_leads_to_the_list() {
        assert_eq!(after(&[List], Note), [List, Note]);
        assert_eq!(after(&[List, Note], Outline), [List, Note, Outline]);
        // To the note that a heading or a task is in.
        assert_eq!(after(&[List, Note, Outline], Note), [List, Note]);
        assert_eq!(after(&[List, Tasks], Note), [List, Note]);
        assert_eq!(after(&[List, Note], List), [List]);
        assert_eq!(after(&[List, Naming], Note), [List, Note]);
        assert_eq!(after(&[List, Folder, NamingFolder], List), [List]);
        assert_eq!(after(&[List], List), [List]);
        assert_eq!(after(&[List, Note, Renaming], Note), [List, Note]);
        assert_eq!(after(&[List, Note], Share), [List, Note, Share]);
    }
}
