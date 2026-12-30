//! The list of unticked tasks in all notes, in place of the outline.

use leptos::prelude::*;
use rustynotes_common::{folders, NoteTasks};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

use super::editor::dom::document;
use super::icon::{Icon, IconName};
use super::note_panel::{is_shown, Side};
use super::resizer::{Pane, Resizer};
use crate::context_tray::names;
use crate::save;
use crate::state::{use_app_state, Place};
use crate::tasks::{self, search, List, Row};

/// The most tasks on screen, as each slows down typing in the note a little. The
/// search box looks through all.
const MAX_ROWS: usize = 200;

#[component]
pub fn TasksToggle() -> impl IntoView {
    let state = use_app_state();
    let shown = move || is_shown(&state, Side::Tasks);
    let label = move || if shown() { "Hide Tasks" } else { "Show Tasks" };
    view! {
        <button
            class="toolbar-icon-btn"
            class:active=shown
            prop:disabled=move || !state.has_folder()
            on:click=move |_| tasks::toggle(&state)
            title=move || format!("{} ({})", label(), tasks::shortcut())
            aria-label=label
            aria-expanded=move || shown().to_string()
        >
            <Icon name=IconName::ListTodo />
        </button>
    }
}

/// A line of the list.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Item {
    /// The notes after it are in this folder.
    Folder(String),
    Note { path: String, name: String },
    Task(Row),
}

/// `folders` are the open ones.
fn items(notes: Vec<NoteTasks>, folders: &[String]) -> Vec<Item> {
    let folder_names = folders::names(folders.iter().map(String::as_str));
    let folder_of = |path: &str| folders.iter().position(|folder| folders::is_inside(path, folder));
    let mut last = None;
    let paths: Vec<String> = notes.iter().map(|note| note.path.clone()).collect();
    let mut left = MAX_ROWS;
    let mut items = Vec::new();
    for (note, name) in notes.into_iter().zip(names(&paths)) {
        if left == 0 {
            break;
        }
        let folder = folder_of(&note.path).filter(|_| folders.len() > 1);
        if folder != last {
            items.extend(folder.map(|at| Item::Folder(folder_names[at].clone())));
            last = folder;
        }
        items.push(Item::Note { path: note.path.clone(), name });
        let tasks = note.tasks.into_iter().take(left);
        left -= tasks.len();
        items.extend(tasks.map(|task| Item::Task(Row { path: note.path.clone(), task })));
    }
    items
}

/// Move the keyboard to the next or previous task. Up from the first is the
/// search box.
fn step(down: bool) {
    let Ok(found) = document().query_selector_all(".todo-open") else { return };
    let tasks: Vec<Element> = (0..found.length()).filter_map(|i| found.item(i)?.dyn_into().ok()).collect();
    let at = document().active_element().and_then(|active| {
        let row = active.closest(".todo").ok()??;
        tasks.iter().position(|task| row.contains(Some(task)))
    });
    let next = match (at, down) {
        (None, true) => tasks.first().cloned(),
        (None, false) => None,
        (Some(at), true) => tasks.get(at + 1).cloned(),
        (Some(0), false) => document().get_element_by_id(tasks::SEARCH_ID),
        (Some(at), false) => tasks.get(at - 1).cloned(),
    };
    if let Some(next) = next.and_then(|next| next.dyn_into::<HtmlElement>().ok()) {
        let _ = next.focus();
    }
}

#[component]
pub fn TaskList() -> impl IntoView {
    let state = use_app_state();
    let list = List::new(&state);
    let query = RwSignal::new(String::new());
    let searching = Memo::new(move |_| query.with(|query| !query.trim().is_empty()));
    let found = Memo::new(move |_| {
        let folders = state.folder_paths();
        list.notes.with(|notes| query.with(|query| search(notes, query, &folders)))
    });
    let rows = Memo::new(move |_| items(found.get(), &state.folder_paths()));
    let hidden = move || {
        let count: usize = found.with(|notes| notes.iter().map(|note| note.tasks.len()).sum());
        count.saturating_sub(MAX_ROWS) + list.more.get()
    };

    let on_key = move |event: KeyboardEvent| {
        if event.is_composing() || event.meta_key() || event.ctrl_key() || event.alt_key() {
            return;
        }
        match event.key().as_str() {
            "ArrowDown" => step(true),
            "ArrowUp" => step(false),
            "Escape" if searching.get_untracked() => query.set(String::new()),
            "Escape" => save::focus_editor(),
            _ => return,
        }
        event.prevent_default();
    };

    let row = move |row: Row| {
        let depth = row.task.depth.min(6);
        let label = row.task.label.clone();
        let row = StoredValue::new(row);
        let done = Memo::new(move |_| row.with_value(|row| list.is_done(row)));
        let toggle = move || list.toggle(&state, row.get_value());
        let open = move |_| {
            let Row { path, task } = row.get_value();
            save::open_at(&state, Place { path, line: task.line, text: task.source, query: String::new(), heading: None });
        };
        view! {
            <li class="todo" class:done=done style=format!("--depth: {depth}")>
                <button
                    class="todo-box"
                    role="checkbox"
                    aria-checked=move || done.get().to_string()
                    aria-label=label.clone()
                    // Space does it from the task itself.
                    tabindex="-1"
                    // The keyboard stays where it is.
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| toggle()
                >
                    <span>{move || done.get().then(|| view! { <Icon name=IconName::Check /> })}</span>
                </button>
                <button
                    class="todo-open"
                    on:click=open
                    on:keydown=move |event| {
                        if event.key() == " " {
                            event.prevent_default();
                            if !event.repeat() {
                                toggle();
                            }
                        }
                    }
                    // Or this would count as a click.
                    on:keyup=|event| if event.key() == " " { event.prevent_default() }
                >
                    {label}
                </button>
            </li>
        }
    };
    let item = move |item: Item| match item {
        Item::Folder(name) => view! { <li class="tasks-folder">{name}</li> }.into_any(),
        Item::Note { path, name } => view! { <li class="tasks-note" title=path>{name}</li> }.into_any(),
        Item::Task(task) => row(task).into_any(),
    };

    let is_empty = move || rows.with(Vec::is_empty);
    view! {
        <Resizer pane=Pane::NotePanel />
        <aside class="note-panel" aria-label="Tasks" on:keydown=on_key>
            <div class="context-heading">
                <h2 class="note-panel-heading">"Tasks"</h2>
                <Show
                    when=move || list.has_done()
                    fallback=move || view! {
                        <span class="tasks-count" role="status">{move || list.is_read().then(|| list.count()).filter(|count| *count > 0)}</span>
                    }
                >
                    <button class="context-clear" on:mousedown=|event| event.prevent_default() on:click=move |_| list.hide_done()>
                        "Hide done"
                    </button>
                </Show>
            </div>
            <div class="tasks-search">
                <input
                    id=tasks::SEARCH_ID
                    type="text"
                    placeholder="Search tasks"
                    aria-label="Search tasks"
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=move || query.get()
                    on:input=move |event| query.set(event_target_value(&event))
                />
            </div>
            <Show when=move || is_empty() && list.is_read()>
                <p class="note-panel-empty">
                    {move || if searching.get() {
                        "No tasks match your search"
                    } else {
                        "Nothing left to do. Start a line with \"- [ ]\" in any note to add a task."
                    }}
                </p>
            </Show>
            <ul class="tasks">
                <For each=move || rows.get() key=Clone::clone children=item />
            </ul>
            <Show when=move || { hidden() > 0 }>
                <p class="note-length">{move || format!("{} more. Search to narrow it down.", hidden())}</p>
            </Show>
        </aside>
    }
}
