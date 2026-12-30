//! Picks where a capture goes, if not to the inbox: a note, the tasks, or a new
//! note.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::inbox::Target;
use rustynotes_common::{CaptureInfo, FileNode, OpenFolder};
use web_sys::{KeyboardEvent, MouseEvent};

use super::inbox_picker::{find_folders, find_notes, show_picked, Choice};
use crate::inbox::{self, file_name, split_name, RECENT_FOLDERS, RECENT_NOTES};
use crate::capture::short_path;
use crate::{daily, folders, tauri_ipc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Note,
    Task,
    /// The inbox or today's note, whichever Return doesn't save to.
    Inbox,
    Today,
    New,
}

type Row = (Kind, Choice);

/// The notes to choose from.
#[derive(Clone, Default, PartialEq)]
struct Notes {
    open: Vec<OpenFolder>,
    tree: Vec<FileNode>,
}

async fn read() -> Result<Notes, String> {
    let open = tauri_ipc::get_config().await?.open_folders();
    let shown: Vec<String> = open.iter().filter(|folder| !folder.hidden).map(|folder| folder.path.clone()).collect();
    let lists = if shown.is_empty() { Vec::new() } else { tauri_ipc::list_folders(&shown).await? };
    Ok(Notes { tree: folders::tree(&open, &lists), open })
}

fn rows(notes: &Notes, info: &CaptureInfo, recent_notes: &[String], recent_folders: &[String], typed: &str) -> Vec<Row> {
    let paths = |hidden: bool| notes.open.iter().filter(|folder| hidden || !folder.hidden).map(|folder| folder.path.clone()).collect::<Vec<_>>();
    let open = paths(true);
    let own: Vec<&str> = info.note.iter().chain(&info.today).map(String::as_str).collect();
    let found = find_notes(&notes.tree, &open, &own, recent_notes, typed);
    let mut rows: Vec<Row> = found.into_iter().map(|choice| (Kind::Note, choice)).collect();

    let words = typed.to_lowercase();
    let (kind, name, path) = if info.to_today { (Kind::Inbox, "Inbox", &info.note) } else { (Kind::Today, "Today's note", &info.today) };
    let other = path.as_ref().map(|path| (kind, Choice { path: path.clone(), name: name.into(), location: short_path(path) }));
    let task = (Kind::Task, Choice { path: String::new(), name: "New task".into(), location: "Tasks".into() });
    let fits = |name: &str| words.split_whitespace().all(|word| name.to_lowercase().contains(word));
    let fixed: Vec<Row> = other.into_iter().chain((!open.is_empty()).then_some(task)).filter(|(_, choice)| fits(&choice.name)).collect();
    // After the notes that were used last.
    let recent = rows.iter().take_while(|(_, choice)| recent_notes.contains(&choice.path)).count();
    let at = if words.trim().is_empty() { recent } else { 0 };
    rows.splice(at..at, fixed);

    let (folder, name) = split_name(typed);
    let name = file_name(name);
    let own_folder = info.note.as_deref().and_then(|path| path.rsplit_once('/')).map(|(folder, _)| folder.to_owned());
    let likely: Vec<String> = recent_folders.iter().cloned().chain(own_folder).collect();
    let folders = find_folders(inbox::all_folders(&notes.tree, &paths(false), &open), &likely, folder);
    if let Some(folder) = folders.into_iter().next().filter(|_| !name.is_empty()) {
        let location = [folder.location.as_str(), folder.name.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/");
        let path = format!("{}/{name}.md", folder.path.trim_end_matches('/'));
        rows.push((Kind::New, Choice { path, name: format!("New note \u{201c}{name}\u{201d}"), location }));
    }
    rows
}

#[component]
pub fn CapturePicker(
    #[prop(into)]
    info: Signal<CaptureInfo>,
    error: RwSignal<String>,
    choose: Callback<Target>,
    cancel: Callback<()>,
) -> impl IntoView {
    let notes = RwSignal::new(Notes::default());
    let is_read = RwSignal::new(false);
    let typed = RwSignal::new(String::new());
    let at = RwSignal::new(0_usize);
    let input = NodeRef::<html::Input>::new();
    let list = NodeRef::<html::Ul>::new();
    // They stay as they are while it is open.
    let (recent_notes, recent_folders) = (inbox::recent(RECENT_NOTES), inbox::recent(RECENT_FOLDERS));
    let rows = Memo::new(move |_| {
        notes.with(|notes| info.with(|info| typed.with(|typed| rows(notes, info, &recent_notes, &recent_folders, typed))))
    });

    spawn_local(async move {
        match read().await {
            Ok(read) => {
                notes.try_set(read);
            }
            Err(e) => {
                error.try_set(e);
            }
        }
        is_read.try_set(true);
    });
    Effect::new(move |_| {
        typed.track();
        at.set(0);
    });
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
            });
        }
    });
    Effect::new(move |_| {
        (at.track(), rows.track());
        if let Some(list) = list.get() {
            show_picked(&list);
        }
    });

    let pick = move |index: usize, as_task: bool| {
        let Some((kind, choice)) = rows.with_untracked(|rows| rows.get(index).cloned()) else { return };
        choose.run(match kind {
            Kind::Note if as_task => Target::TaskIn(choice.path),
            Kind::Note => Target::Note(choice.path),
            Kind::Task => Target::Tasks,
            Kind::Inbox => Target::Inbox,
            Kind::Today => Target::Daily(daily::now()),
            Kind::New => Target::New(choice.path),
        });
    };
    let on_key = move |event: KeyboardEvent| {
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        let last = rows.with_untracked(Vec::len).saturating_sub(1);
        match event.key().as_str() {
            "Escape" => cancel.run(()),
            "ArrowDown" => at.update(|at| *at = (*at + 1).min(last)),
            "ArrowUp" => at.update(|at| *at = at.saturating_sub(1)),
            "Enter" if event.repeat() => {}
            "Enter" => pick(at.get_untracked(), event.shift_key()),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };

    let row = move |(index, (_, choice)): (usize, Row)| {
        view! {
            <li
                id=format!("capture-choice-{index}")
                role="option"
                class="inbox-row"
                aria-selected=move || (at.get() == index).to_string()
                title=choice.path
                on:mousedown=|event: MouseEvent| event.prevent_default()
                on:click=move |event| pick(index, event.shift_key())
            >
                <span class="inbox-row-name">{choice.name}</span>
                <span class="inbox-row-place">{choice.location}</span>
            </li>
        }
    };
    view! {
        <div class="inbox-picker capture-picker" on:keydown=on_key>
            <input
                node_ref=input
                type="text"
                role="combobox"
                aria-expanded="true"
                aria-controls="capture-choices"
                aria-activedescendant=move || format!("capture-choice-{}", at.get())
                aria-label="Save to which note"
                placeholder="Save to which note? Type a new name to make one"
                autocomplete="off"
                spellcheck="false"
                prop:value=move || typed.get()
                on:input=move |event| {
                    error.set(String::new());
                    typed.set(event_target_value(&event));
                }
            />
            <ul class="inbox-rows" id="capture-choices" role="listbox" node_ref=list>
                {move || rows.get().into_iter().enumerate().map(row).collect_view()}
            </ul>
            <Show when=move || is_read.get() && rows.with(Vec::is_empty)>
                <p class="note-panel-empty">"No notes match"</p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(to_today: bool, typed: &str, recent: &[&str]) -> Vec<String> {
        let file = |name: &str| FileNode { name: name.into(), path: format!("/n/{name}"), is_dir: false, children: None };
        let trips = FileNode { name: "Trips".into(), path: "/n/Trips".into(), is_dir: true, children: Some(Vec::new()) };
        let notes = Notes { open: vec![OpenFolder::new("/n")], tree: vec![trips, file("Ideas.md"), file("Inbox.md"), file("Rome.md")] };
        let recent: Vec<String> = recent.iter().map(|path| (*path).to_owned()).collect();
        let info = CaptureInfo { note: Some("/n/Inbox.md".into()), today: Some("/n/Daily/2026-12-30.md".into()), to_today, ..Default::default() };
        let rows = rows(&notes, &info, &recent, &[], typed);
        rows.into_iter().map(|(_, choice)| format!("{} | {}", choice.name, choice.location)).collect()
    }

    #[test]
    fn suggests_notes_a_task_and_a_new_note() {
        assert_eq!(names(false, "", &["/n/Rome.md"]), ["Rome | ", "Today's note | Daily / 2026-12-30.md", "New task | Tasks", "Ideas | "]);
        assert_eq!(names(false, "id", &[]), ["Ideas | ", "New note \u{201c}id\u{201d} | n"]);
        assert_eq!(names(false, "trip/Oslo", &[]), ["New note \u{201c}Oslo\u{201d} | n/Trips"]);
        assert_eq!(names(false, "task", &[])[0], "New task | Tasks");
        assert_eq!(names(false, "today", &[])[0], "Today's note | Daily / 2026-12-30.md");
        assert_eq!(names(true, "", &[])[..2], ["Inbox | n / Inbox.md", "New task | Tasks"]);
    }
}
