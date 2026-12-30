//! The list of unticked tasks in all notes, in place of the outline.

use std::collections::HashMap;

use gloo_timers::callback::Timeout;
use leptos::html;
use leptos::prelude::*;
use rustynotes_common::template::Moment;
use rustynotes_common::{due, folders, NoteTasks};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, KeyboardEvent};

use super::editor::dom::document;
use super::icon::{Icon, IconName};
use super::note_panel::{is_shown, Side};
use super::resizer::{Pane, Resizer};
use crate::context_tray::names;
use crate::save;
use crate::state::{use_app_state, Place};
use crate::tasks::{self, due_by, search, List, Row};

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
    /// The tasks after it are due then.
    Due(&'static str),
    /// With the name of its note, if that isn't above it.
    Task(Row, Option<String>),
}

/// The tasks in `notes` that are due, the earliest first.
fn due_items(notes: &[NoteTasks], today: Moment) -> Vec<Item> {
    let rows = due_by(notes, today);
    let paths: Vec<String> = notes.iter().map(|note| note.path.clone()).collect();
    let names: HashMap<String, String> = paths.iter().cloned().zip(names(&paths)).collect();
    let today = today.date();
    let mut last = None;
    let mut items = Vec::new();
    for row in rows.into_iter().take(MAX_ROWS) {
        let title = if row.task.due.as_ref() == Some(&today) { "Today" } else { "Overdue" };
        if last.replace(title) != Some(title) {
            items.push(Item::Due(title));
        }
        let name = names.get(&row.path).cloned();
        items.push(Item::Task(row, name));
    }
    items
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
        items.extend(tasks.map(|task| Item::Task(Row { path: note.path.clone(), task }, None)));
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

/// Give the keyboard to a task, once it is on screen. If it has left the list,
/// the first one gets it.
fn focus_task(path: String, line: usize) {
    Timeout::new(0, move || {
        let find = |selector: &str| document().query_selector(selector).ok().flatten();
        let rows = document().query_selector_all(".todo");
        let mut rows = rows.iter().flat_map(|rows| (0..rows.length()).filter_map(|i| rows.item(i)?.dyn_into::<Element>().ok()));
        let line = line.to_string();
        let is_it = |row: &Element| row.get_attribute("data-path").as_ref() == Some(&path) && row.get_attribute("data-line").as_ref() == Some(&line);
        let own = rows.find(is_it).and_then(|row| row.query_selector(".todo-open").ok().flatten());
        let to = own.or_else(|| find(".todo-open")).or_else(|| document().get_element_by_id(tasks::SEARCH_ID));
        if let Some(to) = to.and_then(|to| to.dyn_into::<HtmlElement>().ok()) {
            let _ = to.focus();
        }
    })
    .forget();
}

/// Asks when a task is due. `done` gets the day, or none for no date, or
/// nothing if it stays as it is.
#[component]
fn DatePicker(#[prop(into)] today: Signal<Moment>, has_date: bool, done: Callback<Option<Option<Moment>>>) -> impl IntoView {
    let words = RwSignal::new(String::new());
    let day = Memo::new(move |_| words.with(|words| due::read(words, today.get())));
    let is_empty = move || words.with(|words| words.trim().is_empty());
    let input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            let _ = input.focus();
        }
    });
    let on_key = move |event: KeyboardEvent| {
        if event.is_composing() {
            return;
        }
        match event.key().as_str() {
            "Escape" => done.run(None),
            "Enter" if event.target() == input.get_untracked().map(|input| input.unchecked_into()) => {
                if untrack(is_empty) {
                    done.run(None);
                } else if let Some(day) = day.get_untracked() {
                    done.run(Some(Some(day)));
                }
            }
            "ArrowUp" | "ArrowDown" => {
                event.stop_propagation();
                return;
            }
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };
    let choice = move |words: &'static str, label: &'static str| {
        let day = move || due::read(words, today.get()).unwrap_or(today.get());
        view! {
            <button class="todo-day" title=move || day().format("dddd, MMMM D") on:click=move |_| done.run(Some(Some(untrack(day))))>{label}</button>
        }
    };
    view! {
        <div class="todo-dates" role="group" aria-label="When it is due" on:keydown=on_key>
            <input
                node_ref=input
                type="text"
                placeholder="fri, jan 5, 2 weeks"
                aria-label="When it is due"
                autocomplete="off"
                spellcheck="false"
                on:input=move |event| words.set(event_target_value(&event))
            />
            <Show when=move || !is_empty()>
                <p class="todo-hint" role="status">
                    {move || day.get().map_or("Not a day yet. Try fri, jan 5 or 2 weeks.".to_owned(), |day| day.format("dddd, MMMM D, YYYY"))}
                </p>
            </Show>
            <div class="todo-days">
                {choice("today", "Today")}
                {choice("tomorrow", "Tomorrow")}
                {choice("next week", "Next Monday")}
                {has_date.then(|| view! { <button class="todo-day" on:click=move |_| done.run(Some(None))>"No date"</button> })}
            </div>
        </div>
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
    let rows = Memo::new(move |_| {
        if state.only_due.get() {
            found.with(|notes| due_items(notes, list.today.get()))
        } else {
            items(found.get(), &state.folder_paths())
        }
    });
    // The task whose date is being set.
    let dating: RwSignal<Option<Row>> = RwSignal::new(None);
    let hidden = move || {
        if state.only_due.get() {
            return found.with(|notes| due_by(notes, list.today.get()).len()).saturating_sub(MAX_ROWS);
        }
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

    let row = move |row: Row, note: Option<String>| {
        let depth = row.task.depth.min(6);
        let label = row.task.label.clone();
        let (path, line, date) = (row.path.clone(), row.task.line, row.task.due.clone());
        let row = StoredValue::new(row);
        let done = Memo::new(move |_| row.with_value(|row| list.is_done(row)));
        let toggle = move || list.toggle(&state, row.get_value());
        let open = move |_| {
            let Row { path, task } = row.get_value();
            save::open_at(&state, Place { path, line: task.line, text: task.source, query: String::new(), heading: None });
        };
        let is_dating = Memo::new(move |_| dating.with(|dating| dating.as_ref().is_some_and(|dating| row.with_value(|row| row == dating))));
        let ask_date = move || {
            // One that is ticked stays as it is.
            if !done.get_untracked() {
                dating.set((!is_dating.get_untracked()).then(|| row.get_value()));
            }
        };
        let set_date = move |day: Option<Option<Moment>>| {
            let own = row.get_value();
            let (path, line) = (own.path.clone(), own.task.line);
            let focus = move || focus_task(path, line);
            dating.set(None);
            match day.map(|day| day.map(Moment::date)) {
                Some(day) if day != own.task.due => list.set_due(&state, own, day, focus),
                _ => focus(),
            }
        };
        let has_date = date.is_some();
        let says = {
            let date = date.clone();
            move || date.as_ref().map(|date| due::say(date, list.today.get()))
        };
        let label_of_date = {
            let says = says.clone();
            move || says().map_or("Set when it is due".to_owned(), |day| format!("Due: {day}"))
        };
        let title_of_date = {
            let label = label_of_date.clone();
            move || format!("{} (D)", label())
        };
        let (is_late, is_today) = {
            let days = Memo::new(move |_| date.as_ref().and_then(|date| Some(list.today.get().days_until(Moment::on(date)?))));
            (move || days.get().is_some_and(|days| days < 0), move || days.get() == Some(0))
        };
        view! {
            <li class="todo" class:done=done style=format!("--depth: {depth}") data-path=path data-line=line.to_string()>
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
                        let has_modifier = event.meta_key() || event.ctrl_key() || event.alt_key() || event.shift_key();
                        match event.key().to_lowercase().as_str() {
                            " " if !event.repeat() => toggle(),
                            "d" if !event.repeat() && !has_modifier => ask_date(),
                            " " => {}
                            _ => return,
                        }
                        event.prevent_default();
                    }
                    // Or this would count as a click.
                    on:keyup=|event| if event.key() == " " { event.prevent_default() }
                >
                    {label}
                    {note.map(|note| view! { <span class="todo-note">{note}</span> })}
                </button>
                <button
                    class="todo-due"
                    class:unset=!has_date
                    class:late=is_late
                    class:now=is_today
                    // D does it from the task itself.
                    tabindex="-1"
                    prop:disabled=done
                    title=title_of_date
                    aria-label=label_of_date
                    aria-expanded=move || is_dating.get().to_string()
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| ask_date()
                >
                    {move || says().map_or_else(|| view! { <Icon name=IconName::Calendar /> }.into_any(), |day| day.into_any())}
                </button>
                <Show when=move || is_dating.get()>
                    <DatePicker today=list.today has_date=has_date done=Callback::new(set_date) />
                </Show>
            </li>
        }
    };
    let item = move |item: Item| match item {
        Item::Folder(name) => view! { <li class="tasks-folder">{name}</li> }.into_any(),
        Item::Note { path, name } => view! { <li class="tasks-note" title=path>{name}</li> }.into_any(),
        Item::Due(title) => view! { <li class="tasks-note" class:late=title == "Overdue">{title}</li> }.into_any(),
        Item::Task(task, note) => row(task, note).into_any(),
    };

    let is_empty = move || rows.with(Vec::is_empty);
    let view_button = move |only_due: bool, label: &'static str| {
        let is_on = move || state.only_due.get() == only_due;
        view! {
            <button class:active=is_on aria-pressed=move || is_on().to_string() on:click=move |_| tasks::set_only_due(&state, only_due)>{label}</button>
        }
    };
    view! {
        <Resizer pane=Pane::NotePanel />
        <aside class="note-panel" aria-label="Tasks" on:keydown=on_key>
            <div class="context-heading">
                <h2 class="note-panel-heading">"Tasks"</h2>
                <Show
                    when=move || list.has_done()
                    fallback=move || view! {
                        <span class="tasks-count" role="status">{move || list.is_read().then(|| list.count(state.only_due.get())).filter(|count| *count > 0)}</span>
                    }
                >
                    <button class="context-clear" on:mousedown=|event| event.prevent_default() on:click=move |_| list.hide_done()>
                        "Hide done"
                    </button>
                </Show>
            </div>
            <div class="mode-switcher tasks-views" role="group" aria-label="Which tasks to show">
                {view_button(false, "All")}
                {view_button(true, "Today")}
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
                    } else if state.only_due.get() {
                        "Nothing is due. To give a task a date, press D on it here, or end it with a day in the note, such as \"due:friday\"."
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
