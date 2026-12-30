//! Picks a template, for a new note or to put in the open one.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::template::{Template, Templates};
use web_sys::{KeyboardEvent, MouseEvent};

use super::inbox_picker::{find_folders, show_picked, Choice};
use crate::state::{use_app_state, AppState};
use crate::{daily, inbox, tauri_ipc};

/// The folders that a new note can go in, the one of the open note first.
fn folders(state: &AppState, typed: &str) -> Vec<Choice> {
    let own = state.active_file_path.with_untracked(|path| Some(path.as_ref()?.rsplit_once('/')?.0.to_owned()));
    let likely: Vec<String> = own.into_iter().chain(inbox::likely_folders(state)).collect();
    let all = state.file_tree.with(|tree| inbox::all_folders(tree, &state.shown_folders(), &state.folder_paths()));
    find_folders(all, &likely, inbox::split_name(typed).0)
}

/// A line of the list: what it is, and where.
#[derive(Clone, PartialEq)]
struct Line {
    name: String,
    place: String,
}

#[component]
pub fn TemplatePicker() -> impl IntoView {
    let state = use_app_state();
    let found: RwSignal<Option<Templates>> = RwSignal::new(None);
    // The new note gets its name once there is a template.
    let chosen: RwSignal<Option<Template>> = RwSignal::new(None);
    let typed = RwSignal::new(String::new());
    let at = RwSignal::new(0_usize);
    let error = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let input = NodeRef::<html::Input>::new();
    let list = NodeRef::<html::Ul>::new();
    let can_insert = daily::can_insert(&state);

    spawn_local(async move {
        match tauri_ipc::list_templates().await {
            Ok(templates) => {
                found.try_set(Some(templates));
            }
            Err(e) => {
                error.try_set(e);
            }
        }
    });

    let is_naming = move || chosen.with(Option::is_some);
    let is_empty = move || found.with(|found| found.as_ref().is_some_and(|found| found.list.is_empty()));
    let templates = Memo::new(move |_| {
        found.with(|found| typed.with(|typed| found.as_ref().map(|found| daily::matching(&found.list, typed)).unwrap_or_default()))
    });
    let places = Memo::new(move |_| if is_naming() { typed.with(|typed| folders(&state, typed)) } else { Vec::new() });
    let lines = Memo::new(move |_| -> Vec<Line> {
        if is_naming() {
            return places.with(|places| places.iter().map(|place| Line { name: place.name.clone(), place: place.location.clone() }).collect());
        }
        let line = |template: &Template| {
            let (place, name) = template.name.rsplit_once('/').unwrap_or(("", &template.name));
            Line { name: name.to_owned(), place: place.to_owned() }
        };
        templates.with(|templates| templates.iter().map(line).collect())
    });

    // Other lines start with the best one.
    Effect::new(move |_| {
        lines.track();
        at.set(0);
    });
    Effect::new(move |_| {
        (at.track(), lines.track());
        if let Some(list) = list.get() {
            show_picked(&list);
        }
    });
    Effect::new(move |_| {
        chosen.track();
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
            });
        }
    });

    let run = move |work: std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>>>>| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            if let Err(e) = work.await {
                error.try_set(e);
            }
            // It is gone if that worked.
            busy.try_set(false);
        });
    };
    let go_to = move |template: Option<Template>| {
        typed.set(String::new());
        error.set(String::new());
        chosen.set(template);
    };
    let pick = move |index: usize, insert: bool| {
        let Some(template) = chosen.get_untracked() else {
            let Some(template) = templates.with_untracked(|templates| templates.get(index).cloned()) else { return };
            if !insert {
                go_to(Some(template));
            } else if can_insert {
                run(Box::pin(async move { daily::insert(&state, &template).await }));
            } else {
                error.set("Open a note in Source, Rich or Split to insert into it".into());
            }
            return;
        };
        let Some(folder) = places.with_untracked(|places| places.get(index).cloned()) else { return };
        let name = typed.with_untracked(|typed| inbox::file_name(inbox::split_name(typed).1));
        if name.is_empty() {
            error.set("Type a name for the note".into());
            return;
        }
        let path = format!("{}/{name}.md", folder.path.trim_end_matches('/'));
        run(Box::pin(async move { daily::make_note(&state, &template, path).await }));
    };
    let make_example = move || run(Box::pin(async move { daily::make_example(&state).await }));

    let on_key = move |event: KeyboardEvent| {
        // Nothing typed here may reach the shortcuts of the window behind.
        event.stop_propagation();
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        let last = lines.with_untracked(Vec::len).saturating_sub(1);
        match event.key().as_str() {
            "Escape" if chosen.with_untracked(Option::is_some) => go_to(None),
            "Escape" => daily::stop_picking(&state),
            "ArrowDown" => at.update(|at| *at = (*at + 1).min(last)),
            "ArrowUp" => at.update(|at| *at = at.saturating_sub(1)),
            "Enter" if event.repeat() => {}
            "Enter" if untrack(is_empty) => make_example(),
            "Enter" => pick(at.get_untracked(), event.shift_key()),
            // There is nothing else to go to.
            "Tab" => {}
            _ => return,
        }
        event.prevent_default();
    };

    let row = move |(index, line): (usize, Line)| {
        view! {
            <li
                id=format!("template-choice-{index}")
                role="option"
                class="inbox-row"
                aria-selected=move || (at.get() == index).to_string()
                on:mousedown=|event: MouseEvent| event.prevent_default()
                on:click=move |event| pick(index, event.shift_key())
            >
                <span class="inbox-row-name">{line.name}</span>
                <span class="inbox-row-place">{line.place}</span>
            </li>
        }
    };
    let label = move || match chosen.get() {
        Some(template) => format!("Name of the new note, from {}", template.name),
        None => "Which template?".to_owned(),
    };
    let nothing = move || if is_naming() { "No folders match" } else { "No templates match" };
    view! {
        <div class="modal-overlay template-overlay" on:keydown=on_key on:mousedown=move |_| daily::stop_picking(&state)>
            <div
                class="modal-dialog inbox-picker template-picker"
                role="dialog"
                aria-modal="true"
                aria-label="Templates"
                on:mousedown=|event| event.stop_propagation()
            >
                <input
                    node_ref=input
                    type="text"
                    role="combobox"
                    aria-expanded="true"
                    aria-controls="template-choices"
                    aria-activedescendant=move || format!("template-choice-{}", at.get())
                    aria-label=label
                    placeholder=label
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=move || typed.get()
                    on:input=move |event| {
                        error.set(String::new());
                        typed.set(event_target_value(&event));
                    }
                />
                <Show
                    when=is_empty
                    fallback=move || view! {
                        <ul class="inbox-rows" id="template-choices" role="listbox" node_ref=list>
                            {move || lines.get().into_iter().enumerate().map(row).collect_view()}
                        </ul>
                        <Show when=move || found.with(Option::is_some) && lines.with(Vec::is_empty)>
                            <p class="note-panel-empty">{nothing}</p>
                        </Show>
                    }
                >
                    <div class="template-none">
                        <p>"No templates yet. Every note in your Templates folder is one, and other notes can start from it."</p>
                        <button class="modal-btn primary" on:click=move |_| make_example()>"Make an example"</button>
                    </div>
                </Show>
                <p class="capture-error" role="alert">{error}</p>
                <Show when=move || !is_empty()>
                    <p class="inbox-keys">
                        <kbd>"\u{21a9}"</kbd>{move || if is_naming() { " Make the note" } else { " New note" }}
                        <Show
                            when=is_naming
                            fallback=move || can_insert.then(|| view! { <kbd>"\u{21e7}\u{21a9}"</kbd>" Insert in the open note" })
                        >
                            <kbd>"\u{2191}\u{2193}"</kbd>" Folder, or type it before a slash"
                        </Show>
                        <kbd>"Esc"</kbd>{move || if is_naming() { " Back" } else { " Close" }}
                    </p>
                </Show>
            </div>
        </div>
    }
}
