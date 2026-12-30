//! Opening today's note, and starting notes from templates. The notes are made
//! by `src-tauri/src/daily.rs`.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::template::{Moment, Template};

use crate::export::notice;
use crate::state::AppState;
use crate::tauri_ipc::{self, is_mac};
use crate::{history, inbox, save};

/// The date and time here, as in `2026-12-29 15:06`.
pub fn now() -> String {
    let now = js_sys::Date::new_0();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date(),
        now.get_hours(),
        now.get_minutes(),
    )
}

/// The same, to count with.
pub fn moment() -> Moment {
    Moment::parse(&now()).expect("the clock has a real time")
}

/// The keys for today's note, as this system writes them.
pub fn shortcut() -> &'static str {
    if is_mac() { "\u{21e7}\u{2318}D" } else { "Ctrl+Shift+D" }
}

pub fn template_shortcut() -> &'static str {
    if is_mac() { "\u{21e7}\u{2318}N" } else { "Ctrl+Shift+N" }
}

/// Follow the menu. Only for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_window_event("menu:daily", move || open(&state));
    tauri_ipc::listen_window_event("menu:template", move || pick_template(&state));
}

fn say(state: &AppState, problem: &str) {
    state.notice.set(Some(notice(problem, "")));
}

/// Open today's note, ready to add to its end.
pub fn open(state: &AppState) {
    if !untrack(|| state.has_folder()) {
        return;
    }
    let state = *state;
    spawn_local(async move {
        match tauri_ipc::open_daily_note(&now()).await {
            Ok(path) => {
                let is_open = state.active_file_path.with_untracked(|open| open.as_ref() == Some(&path));
                let has_tab = state.tabs.with_untracked(|tabs| tabs.with_path(&path).is_some());
                show(&state, path.clone());
                if is_open {
                    request_animation_frame(save::focus_editor);
                } else if !has_tab {
                    // One with a tab is shown as it was left.
                    state.ready_to_type.set(Some((path, true)));
                }
            }
            Err(e) => say(&state, &e),
        }
    });
}

/// Open a note, whatever is in place of the editor.
fn show(state: &AppState, path: String) {
    history::close(state);
    state.review.set(None);
    save::guard_file_switch(state, path);
}

// ---- Templates ----

/// Ask for a template, and what to do with it.
pub fn pick_template(state: &AppState) {
    if untrack(|| state.has_folder()) && state.pending_action.with_untracked(Option::is_none) {
        state.picking_template.set(true);
    }
}

pub fn stop_picking(state: &AppState) {
    state.picking_template.set(false);
    request_animation_frame(save::focus_editor);
}

/// Whether there is an editor to put a template in.
pub fn can_insert(state: &AppState) -> bool {
    let is_covered = inbox::is_open(state) || state.history.with_untracked(Option::is_some) || state.review.with_untracked(Option::is_some);
    !is_covered && state.editor.with_value(Option::is_some)
}

/// Put `template` in the open note, at the cursor.
pub async fn insert(state: &AppState, template: &Template) -> Result<(), String> {
    let note = state.active_file_path.get_untracked();
    let text = tauri_ipc::fill_template(&template.path, note.as_deref(), &now()).await?;
    if state.active_file_path.with_untracked(|open| *open != note) {
        return Ok(());
    }
    state.picking_template.set(false);
    if let Some(editor) = state.editor.get_value() {
        (editor.insert)(&text, None);
    }
    Ok(())
}

/// Make a note at `path` from `template`, and open it.
pub async fn make_note(state: &AppState, template: &Template, path: String) -> Result<(), String> {
    tauri_ipc::new_from_template(&template.path, &path, &now()).await?;
    inbox::remember(inbox::RECENT_FOLDERS, path.rsplit_once('/').map_or("", |(folder, _)| folder));
    state.picking_template.set(false);
    show(state, path.clone());
    state.ready_to_type.set(Some((path, false)));
    Ok(())
}

/// Make a template to begin with, and open it.
pub async fn make_example(state: &AppState) -> Result<(), String> {
    let path = tauri_ipc::make_template(false).await?;
    state.picking_template.set(false);
    show(state, path);
    Ok(())
}

/// The ones of `list` that have every word that was typed in their name.
pub fn matching(list: &[Template], typed: &str) -> Vec<Template> {
    let typed = typed.to_lowercase();
    let fits = |name: &str| typed.split_whitespace().all(|word| name.contains(word));
    list.iter().filter(|template| fits(&template.name.to_lowercase())).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_templates_by_name() {
        let list = ["Daily", "Work/Meeting", "Work/Call"].map(|name| Template { path: name.into(), name: name.into() });
        let names = |typed: &str| matching(&list, typed).into_iter().map(|template| template.name).collect::<Vec<_>>();
        assert_eq!(names(" meet WORK"), ["Work/Meeting"]);
        assert_eq!(names("").len(), 3);
        assert!(names("x").is_empty());
    }
}
