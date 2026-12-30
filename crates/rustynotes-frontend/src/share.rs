//! What other apps share with the one on a phone, until it is saved or dropped.
//! `src-tauri/src/shared.rs` has it from `Shared.kt`, and `share_view.rs` shows it.

use gloo_storage::{LocalStorage as Stored, Storage};
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::clip::{Clip, Shared};
use rustynotes_common::inbox::Target;
use wasm_bindgen::prelude::*;

use crate::daily::now;
use crate::export::{count, notice};
use crate::phone::{self, Screen};
use crate::state::AppState;
use crate::{inbox, tauri_ipc};

/// Hold what wasn't saved yet, as the system can end the app at any time.
const TEXT: &str = "rustynotes:share";
const CLIPS: &str = "rustynotes:share-clips";

/// Every field is a signal, so copies refer to the same state.
#[derive(Clone, Copy)]
pub struct State {
    pub text: RwSignal<String>,
    pub clips: RwSignal<Vec<Clip>>,
    pub error: RwSignal<String>,
    /// Choosing another place than the inbox.
    pub is_picking: RwSignal<bool>,
    pub saving: RwSignal<bool>,
    /// The person changed the text.
    is_edited: RwSignal<bool>,
    /// They know that this would be lost.
    is_warned: RwSignal<bool>,
    /// Another app is behind this one, to go back to.
    came_from_app: RwSignal<bool>,
}

impl State {
    pub fn new() -> Self {
        Self {
            text: RwSignal::new(String::new()),
            clips: RwSignal::new(Vec::new()),
            error: RwSignal::new(String::new()),
            is_picking: RwSignal::new(false),
            saving: RwSignal::new(false),
            is_edited: RwSignal::new(false),
            is_warned: RwSignal::new(false),
            came_from_app: RwSignal::new(false),
        }
    }

    pub fn is_blank(&self) -> bool {
        self.text.with(|text| text.trim().is_empty()) && self.clips.with(Vec::is_empty)
    }

    fn keep(&self) {
        let _ = self.text.with_untracked(|text| Stored::set(TEXT, text));
        let _ = self.clips.with_untracked(|clips| Stored::set(CLIPS, clips));
    }

    pub fn write(&self, text: String) {
        self.text.set(text);
        self.is_edited.set(true);
        self.is_warned.set(false);
        self.error.set(String::new());
        self.keep();
    }

    pub fn leave_out(&self, clip: &Clip) {
        self.clips.update(|clips| clips.retain(|other| other != clip));
        self.keep();
        forget(clip);
    }

    fn clear(&self) {
        self.text.set(String::new());
        self.clips.set(Vec::new());
        self.error.set(String::new());
        self.is_picking.set(false);
        self.is_edited.set(false);
        self.is_warned.set(false);
        self.keep();
    }
}

fn forget(clip: &Clip) {
    if let Some(picture) = &clip.picture {
        tauri_ipc::forget_capture_picture(picture.path.clone());
    }
}

/// `text` with `more` after it.
fn joined(text: &str, more: &str) -> String {
    let parts = [text.trim_end(), more.trim()];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Call once, when the app starts on a phone.
pub fn init(state: &AppState) {
    let state = *state;
    let share = state.share;
    // MainActivity.kt calls this.
    let shared = Closure::<dyn Fn()>::new(move || take(&state, None));
    let _ = js_sys::Reflect::set(&window(), &"rustynotesShared".into(), shared.as_ref());
    shared.forget();

    share.text.set(Stored::get(TEXT).unwrap_or_default());
    share.clips.set(Stored::get(CLIPS).unwrap_or_default());
    if !untrack(|| share.is_blank()) {
        share.is_edited.set(true);
        phone::go(&state, Screen::Share);
    }
    let pictures = share.clips.with_untracked(|clips| clips.iter().filter_map(|clip| Some(clip.picture.as_ref()?.path.clone())).collect());
    take(&state, Some(pictures));
}

/// Show what was shared since the last time, if anything.
fn take(state: &AppState, kept: Option<Vec<String>>) {
    let state = *state;
    spawn_local(async move {
        let shared = match tauri_ipc::take_shared(kept).await {
            Ok(shared) => shared,
            Err(e) => return web_sys::console::error_1(&e.into()),
        };
        let share = state.share;
        if shared == Shared::default() {
            return;
        }
        share.error.set(if shared.missed > 0 { format!("{} could not be read", count(shared.missed, "file")) } else { String::new() });
        if shared.text.is_empty() && shared.clips.is_empty() {
            state.notice.set(Some(notice("Nothing to save", &share.error.get_untracked())));
            return;
        }
        share.text.update(|text| *text = joined(text, &shared.text));
        share.clips.update(|clips| clips.extend(shared.clips));
        share.is_picking.set(false);
        share.came_from_app.set(true);
        share.keep();
        phone::go(&state, Screen::Share);
    });
}

/// The person went back. `true` if there is still something to show here, and
/// `false` to go to the other app.
pub fn back(state: &AppState) -> bool {
    let share = state.share;
    if share.is_picking.get_untracked() {
        share.is_picking.set(false);
        share.error.set(String::new());
        return true;
    }
    if share.is_edited.get_untracked() && !share.is_warned.get_untracked() && !untrack(|| share.is_blank()) {
        share.is_warned.set(true);
        share.error.set("This isn't saved. Go back again to drop it.".into());
        return true;
    }
    share.clips.with_untracked(|clips| clips.iter().for_each(forget));
    share.clear();
    phone::back(state);
    !share.came_from_app.get_untracked()
}

/// The place that `to` is, for people.
fn name(to: Option<&Target>) -> String {
    match to {
        None | Some(Target::Inbox | Target::Nowhere) => "Inbox".into(),
        Some(Target::Tasks) => "Tasks".into(),
        Some(Target::Daily(_)) => "today's note".into(),
        Some(Target::Note(path) | Target::TaskIn(path) | Target::New(path)) => inbox::note_name(path),
    }
}

/// Save it, in the inbox if `to` is `None`, and go back to the other app.
pub fn save(state: &AppState, to: Option<Target>) {
    let state = *state;
    let share = state.share;
    if share.saving.get_untracked() || untrack(|| share.is_blank()) {
        return;
    }
    share.saving.set(true);
    spawn_local(async move {
        let (text, clips) = (share.text.get_untracked(), share.clips.get_untracked());
        let result = tauri_ipc::save_capture(&text, &clips, &now(), to.as_ref()).await;
        share.saving.set(false);
        if let Err(e) = result {
            share.error.set(e);
            return;
        }
        if let Some(to) = &to {
            inbox::remember_target(to);
        }
        share.clear();
        phone::back(&state);
        let message = format!("Saved to {}", name(to.as_ref()));
        if share.came_from_app.get_untracked() {
            tauri_ipc::leave_app(&message);
        } else {
            state.notice.set(Some(notice(&message, "")));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_where_it_went() {
        assert_eq!(name(None), "Inbox");
        assert_eq!(name(Some(&Target::New("/n/Trips/Rome.md".into()))), "Rome");
    }

    #[test]
    fn another_share_comes_after_the_first() {
        assert_eq!(joined("", "a\n"), "a");
        assert_eq!(joined("a\n", "b"), "a\n\nb");
        assert_eq!(joined("a ", ""), "a");
    }
}
