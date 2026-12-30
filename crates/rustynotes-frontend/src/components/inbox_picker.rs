//! Picks the note that a capture is added to, or names a new one and picks its
//! folder.

use leptos::html;
use leptos::prelude::*;
use rustynotes_common::inbox::{Capture, Target};
use rustynotes_common::folders::place;
use rustynotes_common::FileNode;
use web_sys::{KeyboardEvent, MouseEvent};

use super::navigation::{search_notes, Query};
use crate::inbox::{self, Picking};
use crate::state::{use_app_state, AppState};

/// Typing finds the rest.
const MAX_ROWS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub path: String,
    pub name: String,
    /// The folder it is in.
    pub location: String,
}

impl Choice {
    /// `place` is its path from the open folder on.
    fn new(path: String, place: &str) -> Self {
        let (location, name) = place.rsplit_once('/').unwrap_or(("", place));
        let name = name.strip_suffix(".md").unwrap_or(name);
        Self { path, name: name.into(), location: location.into() }
    }
}

/// `choices` with the `likely` ones first, in their order.
fn with_first(mut choices: Vec<Choice>, likely: &[String]) -> Vec<Choice> {
    choices.sort_by_key(|choice| likely.iter().position(|path| *path == choice.path).unwrap_or(usize::MAX));
    choices
}

fn notes(state: &AppState, likely: &[String], typed: &str) -> Vec<Choice> {
    let inbox = state.inbox.found.with(|inbox| inbox.path.clone());
    state.file_tree.with(|tree| find_notes(tree, &state.folder_paths(), &inbox.iter().map(String::as_str).collect::<Vec<_>>(), likely, typed))
}

/// The notes in `tree` that fit what was typed, but not `without`. `folders`
/// are all the open ones.
pub fn find_notes(tree: &[FileNode], folders: &[String], without: &[&str], likely: &[String], typed: &str) -> Vec<Choice> {
    let query = Query::new(typed);
    let found = search_notes(tree, &query).into_iter().map(|row| row.path).filter(|path| !without.contains(&path.as_str()));
    let choices = found.map(|path| Choice::new(path.clone(), &place(folders, &path).unwrap_or_else(|| path.clone()))).collect();
    let mut choices = if query.is_empty() { with_first(choices, likely) } else { choices };
    choices.truncate(MAX_ROWS);
    choices
}

fn folders(state: &AppState, likely: &[String], typed: &str) -> Vec<Choice> {
    let all = state.file_tree.with(|tree| inbox::all_folders(tree, &state.shown_folders(), &state.folder_paths()));
    find_folders(all, likely, typed)
}

/// The ones of `all` that fit what was typed.
pub fn find_folders(all: Vec<(String, String)>, likely: &[String], typed: &str) -> Vec<Choice> {
    let words: Vec<String> = typed.split(|c: char| c.is_whitespace() || c == '/').map(str::to_lowercase).collect();
    let fits = |place: &str| words.iter().all(|word| place.contains(word.as_str()));
    let choices = all.into_iter().filter(|(_, place)| fits(&place.to_lowercase()));
    let mut choices = with_first(choices.map(|(path, place)| Choice::new(path, &place)).collect(), likely);
    choices.truncate(MAX_ROWS);
    choices
}

/// Scroll the picked row of `list` into view.
pub fn show_picked(list: &web_sys::HtmlElement) {
    let list = list.clone();
    request_animation_frame(move || {
        let Some(row) = list.query_selector("[aria-selected=true]").ok().flatten() else { return };
        let (area, row) = (list.get_bounding_client_rect(), row.get_bounding_client_rect());
        if row.top() < area.top() {
            list.set_scroll_top(list.scroll_top() + (row.top() - area.top()) as i32);
        } else if row.bottom() > area.bottom() {
            list.set_scroll_top(list.scroll_top() + (row.bottom() - area.bottom()).ceil() as i32);
        }
    });
}

#[component]
pub fn InboxPicker(picking: Picking, capture: Capture) -> impl IntoView {
    let state = use_app_state();
    let is_new = picking == Picking::New;
    let typed = RwSignal::new(if is_new { inbox::suggested_name(&capture.text) } else { String::new() });
    let at = RwSignal::new(0_usize);
    let input = NodeRef::<html::Input>::new();
    let list = NodeRef::<html::Ul>::new();
    // They stay as they are while it is open.
    let likely = if is_new { inbox::likely_folders(&state) } else { inbox::likely_notes(&state) };
    let wanted = Memo::new(move |_| typed.with(|typed| if is_new { inbox::split_name(typed).0.to_owned() } else { typed.clone() }));
    let rows = Memo::new(move |_| wanted.with(|wanted| if is_new { folders(&state, &likely, wanted) } else { notes(&state, &likely, wanted) }));

    // Other rows start with the best one.
    Effect::new(move |_| {
        wanted.track();
        at.set(0);
    });
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
                input.select();
            });
        }
    });
    Effect::new(move |_| {
        (at.track(), rows.track());
        let Some(list) = list.get() else { return };
        show_picked(&list);
    });

    let capture = StoredValue::new(capture);
    let choose = move |index: usize, as_task: bool| {
        let Some(row) = rows.with_untracked(|rows| rows.get(index).cloned()) else { return };
        let to = if is_new {
            let name = typed.with_untracked(|typed| inbox::file_name(inbox::split_name(typed).1));
            if name.is_empty() {
                state.inbox.error.set("Type a name for the note".into());
                return;
            }
            Target::New(format!("{}/{name}.md", row.path.trim_end_matches('/')))
        } else if as_task {
            Target::TaskIn(row.path)
        } else {
            Target::Note(row.path)
        };
        inbox::file(&state, capture.get_value(), to);
    };
    let cancel = move || {
        state.inbox.error.set(String::new());
        state.inbox.picking.set(None);
    };
    let on_key = move |event: KeyboardEvent| {
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        let last = rows.with_untracked(Vec::len).saturating_sub(1);
        match event.key().as_str() {
            "Escape" => cancel(),
            "ArrowDown" => at.update(|at| *at = (*at + 1).min(last)),
            "ArrowUp" => at.update(|at| *at = at.saturating_sub(1)),
            "Enter" if event.repeat() => {}
            "Enter" => choose(at.get_untracked(), event.shift_key()),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };

    let row = move |(index, row): (usize, Choice)| {
        view! {
            <li
                id=format!("inbox-choice-{index}")
                role="option"
                class="inbox-row"
                aria-selected=move || (at.get() == index).to_string()
                title=row.path
                on:mousedown=|event: MouseEvent| event.prevent_default()
                on:click=move |event| choose(index, event.shift_key())
            >
                <span class="inbox-row-name">{row.name}</span>
                <span class="inbox-row-place">{row.location}</span>
            </li>
        }
    };
    let hint = if is_new {
        view! { <kbd>"\u{21a9}"</kbd>" Make the note" <kbd>"\u{2191}\u{2193}"</kbd>" Folder, or type it before a slash" <kbd>"Esc"</kbd>" Back" }.into_any()
    } else {
        view! { <kbd>"\u{21a9}"</kbd>" Add to the end" <kbd>"\u{21e7}\u{21a9}"</kbd>" Add as a task" <kbd>"Esc"</kbd>" Back" }.into_any()
    };
    view! {
        <div class="inbox-picker" on:keydown=on_key>
            <input
                node_ref=input
                type="text"
                role="combobox"
                aria-expanded="true"
                aria-controls="inbox-choices"
                aria-activedescendant=move || format!("inbox-choice-{}", at.get())
                aria-label=if is_new { "Name of the note" } else { "Add to which note" }
                placeholder=if is_new { "Name of the note" } else { "Add to which note?" }
                autocomplete="off"
                spellcheck="false"
                prop:value=move || typed.get()
                on:input=move |event| {
                    state.inbox.error.set(String::new());
                    typed.set(event_target_value(&event));
                }
            />
            <ul class="inbox-rows" id="inbox-choices" role="listbox" node_ref=list>
                {move || rows.get().into_iter().enumerate().map(row).collect_view()}
            </ul>
            <Show when=move || rows.with(Vec::is_empty)>
                <p class="note-panel-empty">{if is_new { "No folders match" } else { "No notes match" }}</p>
            </Show>
            <p class="inbox-keys">{hint}</p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn likely_ones_come_first() {
        let choices = ["a", "b", "c", "d"].map(|name| Choice::new(format!("/n/{name}.md"), &format!("n/{name}.md"))).to_vec();
        let sorted = with_first(choices, &["/n/c.md".into(), "/n/gone.md".into(), "/n/b.md".into()]);
        assert_eq!(sorted.iter().map(|choice| choice.name.as_str()).collect::<Vec<_>>(), ["c", "b", "a", "d"]);
        assert_eq!(sorted[0].location, "n");
    }
}
