//! The unticked tasks in all the notes of the folders that are shown. A tick goes straight
//! into the note it is in, and so does the day that one is due.

use std::collections::BTreeMap;

use gloo_storage::{LocalStorage as Stored, Storage};
use gloo_timers::callback::{Interval, Timeout};
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::folders::{is_inside, place};
use rustynotes_common::template::Moment;
use rustynotes_common::{NoteTasks, Task, TaskChange};
use rustynotes_rich::tasks::{self as in_note, to_do};

use crate::components::navigation::notes_at;
use crate::components::note_panel::{self, Side};
use crate::export::notice;
use crate::state::AppState;
use crate::tauri_ipc::{self, is_mac};
use crate::{daily, review, save};

/// How long to wait for more changes on disk before reading the notes again.
const PAUSE_MS: u32 = 300;

/// How often to see whether it is another day.
const DAY_CHECK_MS: u32 = 30_000;

pub const SEARCH_ID: &str = "task-search";
const ONLY_DUE_KEY: &str = "tasks-only-due";

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if is_mac() { "\u{2325}\u{2318}T" } else { "Ctrl+Alt+T" }
}

/// The keys for those that are due.
pub fn due_shortcut() -> &'static str {
    if is_mac() { "\u{2325}\u{21e7}\u{2318}T" } else { "Ctrl+Alt+Shift+T" }
}

/// Whether the list showed only what is due when the app was last used.
pub fn was_only_due() -> bool {
    Stored::get(ONLY_DUE_KEY).unwrap_or(false)
}

pub fn set_only_due(state: &AppState, only_due: bool) {
    state.only_due.set(only_due);
    if let Err(e) = Stored::set(ONLY_DUE_KEY, only_due) {
        web_sys::console::error_1(&format!("remember which tasks to show: {e}").into());
    }
}

/// Show the tasks that are due, or close the list if it shows them.
pub fn toggle_due(state: &AppState) {
    if !untrack(|| state.has_folder()) {
        return;
    }
    let is_shown = untrack(|| note_panel::is_shown(state, Side::Tasks));
    let was_only_due = state.only_due.get_untracked();
    set_only_due(state, true);
    if !is_shown || was_only_due {
        toggle(state);
    }
}

/// Follow the menu and the disk. Only for the window with the file list.
pub fn init(state: &AppState) {
    let state = *state;
    tauri_ipc::listen_file_changed(move |_| reload(&state));
    tauri_ipc::listen_window_event("menu:tasks", move || toggle(&state));
    tauri_ipc::listen_window_event("menu:due", move || toggle_due(&state));
}

fn reload(state: &AppState) {
    state.task_changes.update(|changes| *changes = changes.wrapping_add(1));
}

/// Show the list, ready for typing in its search box, or close it.
pub fn toggle(state: &AppState) {
    note_panel::toggle_side(state, Side::Tasks);
    if !untrack(|| note_panel::is_shown(state, Side::Tasks)) {
        save::focus_editor();
        return;
    }
    // Once it is there.
    Timeout::new(0, || {
        if let Some(input) = crate::components::editor::dom::document().get_element_by_id(SEARCH_ID) {
            use wasm_bindgen::JsCast;
            let _ = input.unchecked_into::<web_sys::HtmlElement>().focus();
        }
    })
    .forget();
}

/// A task in the list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub path: String,
    /// As it was before it was ticked.
    pub task: Task,
}

/// A task that was ticked in the list. It stays there for as long as the list
/// is open, so that a slip can be undone.
#[derive(Clone, Debug, PartialEq)]
struct Done {
    row: Row,
    /// What its line says now.
    source: String,
}

/// What the list shows. It goes when the list is closed.
#[derive(Clone, Copy)]
pub struct List {
    /// The tasks in the files. `None` until they have been read.
    disk: RwSignal<Option<Vec<NoteTasks>>>,
    /// How many tasks there are besides.
    pub more: RwSignal<usize>,
    done: RwSignal<Vec<Done>>,
    /// Counts the reads, so that only the latest one is used.
    latest: StoredValue<u32>,
    /// Every task to show, by note.
    pub notes: Memo<Vec<NoteTasks>>,
    pub today: RwSignal<Moment>,
}

/// Whether two are the same task in the same note.
fn same(a: &Task, b: &Task) -> bool {
    a.line == b.line && a.source == b.source
}

/// `disk` with the notes in `now` as they are there, and the tasks that were
/// ticked. They come folder by folder, the notes closest to the top first.
fn merged(folders: &[String], disk: &[NoteTasks], now: Vec<NoteTasks>, done: &[Done]) -> Vec<NoteTasks> {
    let folder = |path: &str| folders.iter().position(|folder| is_inside(path, folder));
    let key = |path: &str| (folder(path), path.matches('/').count(), path.to_owned());
    let mut notes: BTreeMap<_, Vec<Task>> = disk.iter().map(|note| (key(&note.path), note.tasks.clone())).collect();
    notes.extend(now.into_iter().map(|note| (key(&note.path), note.tasks)));
    for Done { row, .. } in done {
        let tasks = notes.entry(key(&row.path)).or_default();
        if !tasks.iter().any(|task| same(task, &row.task)) {
            let at = tasks.partition_point(|task| task.line <= row.task.line);
            tasks.insert(at, row.task.clone());
        }
    }
    notes.into_iter().filter(|(_, tasks)| !tasks.is_empty()).map(|((_, _, path), tasks)| NoteTasks { path, tasks }).collect()
}

/// The tasks in the open note, and in tabs with unsaved edits, as they are in
/// the app.
fn in_app(state: &AppState) -> Vec<NoteTasks> {
    let mut notes = Vec::new();
    let mut add = |path: &String, note: &str| {
        // One from elsewhere isn't in the list.
        if state.file_tree.with(|tree| !notes_at(tree, path).is_empty()) {
            notes.push(NoteTasks { path: path.clone(), tasks: to_do(note) });
        }
    };
    state.active_file_path.with(|path| {
        if let Some(path) = path {
            state.active_file_content.with(|note| add(path, note));
        }
    });
    state.tabs.with(|tabs| {
        for tab in &tabs.list {
            if let (Some(path), Some(draft)) = (&tab.path, &tab.draft) {
                add(path, &draft.content);
            }
        }
    });
    notes
}

impl List {
    /// Read the tasks, and keep up with the notes. Call it in a component.
    pub fn new(state: &AppState) -> Self {
        let state = *state;
        let disk = RwSignal::new(None);
        let done = RwSignal::new(Vec::new());
        let own = Memo::new(move |_| in_app(&state));
        let folders = Memo::new(move |_| state.shown_folders());
        let to_do = Memo::new(move |_| disk.with(|disk| folders.with(|folders| merged(folders, disk.as_deref().unwrap_or_default(), own.get(), &[]))));
        let notes = Memo::new(move |_| to_do.with(|to_do| done.with(|done| folders.with(|folders| merged(folders, to_do, Vec::new(), done)))));
        // Unticked in its note, or by dropping the edits it was ticked in.
        Effect::new(move || {
            to_do.track();
            let is_to_do = |Done { row, .. }: &Done| {
                to_do.with_untracked(|notes| notes.iter().any(|note| note.path == row.path && note.tasks.iter().any(|task| same(task, &row.task))))
            };
            if done.with_untracked(|done| done.iter().any(is_to_do)) {
                done.update(|done| done.retain(|done| !is_to_do(done)));
            }
        });
        let today = RwSignal::new(daily::moment());
        let check = move || {
            let now = daily::moment();
            if today.try_with_untracked(|today| today.days_until(now) != 0) == Some(true) {
                today.set(now);
            }
        };
        // It goes with the list.
        StoredValue::new_local(Interval::new(DAY_CHECK_MS, check));
        let list = Self { disk, more: RwSignal::new(0), done, latest: StoredValue::new(0), notes, today };
        list.follow(&state);
        list
    }

    fn follow(self, state: &AppState) {
        let state = *state;
        let timer: StoredValue<Option<Timeout>, LocalStorage> = StoredValue::new_local(None);
        Effect::new(move |before: Option<Vec<String>>| {
            (state.file_tree.track(), state.task_changes.track());
            let folders = state.shown_folders();
            self.skip_reads();
            let own = self.latest.get_value();
            if before.as_ref().is_some_and(|before| *before != folders) {
                self.disk.set(None);
                self.done.set(Vec::new());
            }
            if folders.is_empty() {
                return folders;
            }
            let wanted = folders.clone();
            let read = move || {
                spawn_local(async move {
                    let read = tauri_ipc::list_tasks(&wanted).await;
                    // The list can be gone by now.
                    if self.latest.try_get_value() != Some(own) {
                        return;
                    }
                    match read {
                        Ok(read) => {
                            self.disk.set(Some(read.notes));
                            self.more.set(read.more);
                        }
                        Err(e) => web_sys::console::error_1(&e.into()),
                    }
                });
            };
            if self.disk.with_untracked(Option::is_none) {
                read();
            } else {
                timer.set_value(Some(Timeout::new(PAUSE_MS, read)));
            }
            folders
        });
    }

    /// Don't use what is being read: it can be from before a change.
    fn skip_reads(self) {
        self.latest.try_update_value(|latest| *latest = latest.wrapping_add(1));
    }

    pub fn is_read(self) -> bool {
        self.disk.with(Option::is_some)
    }

    pub fn is_done(self, row: &Row) -> bool {
        self.done.with(|done| done.iter().any(|done| done.row == *row))
    }

    /// How many tasks are left to do, or are due.
    pub fn count(self, only_due: bool) -> usize {
        if only_due {
            let rows = self.notes.with(|notes| due_by(notes, self.today.get()));
            return rows.iter().filter(|row| !self.is_done(row)).count();
        }
        let shown: usize = self.notes.with(|notes| notes.iter().map(|note| note.tasks.len()).sum());
        shown - self.done.with(Vec::len).min(shown) + self.more.get()
    }

    pub fn has_done(self) -> bool {
        self.done.with(|done| !done.is_empty())
    }

    pub fn hide_done(self) {
        self.done.set(Vec::new());
    }

    /// Tick a task, or untick it if it was ticked here.
    pub fn toggle(self, state: &AppState, row: Row) {
        let state = *state;
        let was_done = self.done.with_untracked(|done| done.iter().find(|done| done.row == row).map(|done| done.source.clone()));
        let done = was_done.is_none();
        let source = was_done.unwrap_or_else(|| row.task.source.clone());
        spawn_local(async move {
            let Some((note, line)) = self.change(&state, &row, &source, TaskChange::Done(done)).await else { return };
            self.disk.try_update(|disk| {
                let Some(notes) = disk else { return };
                if let Some(note) = notes.iter_mut().find(|note| note.path == row.path) {
                    note.tasks.retain(|task| !same(task, &row.task));
                    if !done {
                        let at = note.tasks.partition_point(|task| task.line < row.task.line);
                        note.tasks.insert(at, row.task.clone());
                    }
                } else if !done {
                    notes.push(NoteTasks { path: row.path.clone(), tasks: vec![row.task.clone()] });
                }
            });
            self.done.try_update(|all| {
                all.retain(|done| done.row != row);
                if done {
                    let source = note.lines().nth(line).unwrap_or_default().to_owned();
                    all.push(Done { row, source });
                }
            });
            reload(&state);
        });
    }

    /// Set the day that a task is due, as in `2026-12-31`, or none. `then` runs
    /// when the list shows it.
    pub fn set_due(self, state: &AppState, row: Row, due: Option<String>, then: impl FnOnce() + 'static) {
        let state = *state;
        spawn_local(async move {
            if let Some((note, _)) = self.change(&state, &row, &row.task.source, TaskChange::Due(due)).await {
                self.disk.try_update(|disk| {
                    if let Some(own) = disk.iter_mut().flatten().find(|own| own.path == row.path) {
                        own.tasks = to_do(&note);
                    }
                });
                reload(&state);
            }
            then();
        });
    }

    /// Change a task in its note. If that can't be done, the person is told why.
    async fn change(self, state: &AppState, row: &Row, source: &str, to: TaskChange) -> Option<(String, usize)> {
        match change(state, row, source, &to).await {
            Ok(Some(changed)) => {
                self.skip_reads();
                Some(changed)
            }
            Ok(None) => {
                self.done.try_update(|all| all.retain(|done| done.row != *row));
                reload(state);
                state.notice.set(Some(notice("This task was changed or removed", "The list shows what is in your notes now")));
                None
            }
            Err(e) => {
                state.notice.set(Some(notice("Could not change the note", &e)));
                None
            }
        }
    }
}

/// The tasks that are due on `today` or were before, the earliest first.
pub fn due_by(notes: &[NoteTasks], today: Moment) -> Vec<Row> {
    let today = today.date();
    let of_note = |note: &NoteTasks| {
        let due = note.tasks.iter().filter(|task| task.due.as_ref().is_some_and(|due| *due <= today));
        due.map(|task| Row { path: note.path.clone(), task: task.clone() }).collect::<Vec<_>>()
    };
    let mut rows: Vec<Row> = notes.iter().flat_map(of_note).collect();
    rows.sort_by(|a, b| a.task.due.cmp(&b.task.due));
    rows
}

/// Change a task where its note is: in the editor, in a tab, or only on
/// disk. Returns the note and the line of the task, or `None` if it has gone.
async fn change(state: &AppState, row: &Row, source: &str, to: &TaskChange) -> Result<Option<(String, usize)>, String> {
    let (path, line) = (&row.path, row.task.line);
    if state.active_file_path.with_untracked(|open| open.as_ref() == Some(path)) {
        let Some(changed) = state.active_file_content.with_untracked(|note| in_note::change(note, line, source, to)) else {
            return Ok(None);
        };
        let reviewing = review::is_open(state);
        // Other unsaved edits are left for the person to save.
        let saves = !state.is_dirty.get_untracked();
        // In the editor, so that it keeps its place and can undo it.
        let on_screen = state.editor.get_value();
        let is_set = on_screen.is_some_and(|editor| (editor.change_task)(line, source, to));
        if !is_set {
            state.active_file_content.set(changed.0.clone());
            state.is_dirty.set(true);
        }
        let changed = (state.active_file_content.get_untracked(), changed.1);
        let state = *state;
        let path = path.clone();
        spawn_local(async move {
            if saves {
                save::perform_save(&state).await;
            }
            // It has to go on from what the note says now.
            if reviewing && review::is_open(&state) && state.active_file_path.with_untracked(|open| open.as_ref() == Some(&path)) {
                review::open(&state);
            }
        });
        return Ok(Some(changed));
    }
    let draft = state.tabs.with_untracked(|tabs| {
        let tab = tabs.list.iter().find(|tab| tab.path.as_ref() == Some(path))?;
        Some((tab.id, tab.draft.as_ref()?.content.clone()))
    });
    if let Some((id, note)) = draft {
        let changed = in_note::change(&note, line, source, to);
        if let Some((note, _)) = &changed {
            state.tabs.update(|tabs| {
                let tab = tabs.list.iter_mut().find(|tab| tab.id == id);
                if let Some(draft) = tab.and_then(|tab| tab.draft.as_mut()) {
                    draft.content = note.clone();
                }
            });
        }
        return Ok(changed);
    }
    let changed = tauri_ipc::change_task(path, line, source, to).await?;
    if let Some((note, _)) = &changed {
        review::edited(state, path, note);
    }
    Ok(changed)
}

/// The tasks in `notes` that have every word of `query` in what they say or in
/// the path of their note from its folder on.
pub fn search(notes: &[NoteTasks], query: &str, folders: &[String]) -> Vec<NoteTasks> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let fitting = |note: &NoteTasks| {
        let path = place(folders, &note.path).unwrap_or_default().to_lowercase();
        let left: Vec<&String> = words.iter().filter(|word| !path.contains(word.as_str())).collect();
        let fits = |task: &&Task| {
            let label = if left.is_empty() { String::new() } else { task.label.to_lowercase() };
            left.iter().all(|word| label.contains(word.as_str()))
        };
        let tasks: Vec<Task> = note.tasks.iter().filter(fits).cloned().collect();
        (!tasks.is_empty()).then(|| NoteTasks { path: note.path.clone(), tasks })
    };
    notes.iter().filter_map(fitting).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLDERS: [String; 0] = [];

    fn task(line: usize, label: &str) -> Task {
        Task { line, source: format!("- [ ] {label}"), label: label.into(), depth: 0, due: None }
    }

    fn note(path: &str, tasks: &[(usize, &str)]) -> NoteTasks {
        NoteTasks { path: path.into(), tasks: tasks.iter().map(|(line, label)| task(*line, label)).collect() }
    }

    fn ticked(path: &str, line: usize, label: &str) -> Done {
        Done { row: Row { path: path.into(), task: task(line, label) }, source: format!("- [x] {label}") }
    }

    #[test]
    fn unsaved_notes_replace_the_files() {
        let disk = [note("/n/b.md", &[(0, "old")]), note("/n/x/a.md", &[(1, "a")])];
        let now = vec![note("/n/b.md", &[]), note("/n/c.md", &[(0, "new")])];
        assert_eq!(merged(&FOLDERS, &disk, now, &[]), [note("/n/c.md", &[(0, "new")]), note("/n/x/a.md", &[(1, "a")])]);
    }

    #[test]
    fn ticked_tasks_stay_in_place() {
        let disk = [note("/n/b.md", &[(0, "one"), (4, "three")])];
        let done = [ticked("/n/b.md", 2, "two"), ticked("/n/a.md", 0, "last")];
        let expected = [note("/n/a.md", &[(0, "last")]), note("/n/b.md", &[(0, "one"), (2, "two"), (4, "three")])];
        assert_eq!(merged(&FOLDERS, &disk, Vec::new(), &done), expected);
        // Unticked in the note since.
        assert_eq!(merged(&FOLDERS, &expected, Vec::new(), &done), expected);
    }

    #[test]
    fn folders_stay_together() {
        let folders = ["/w".to_owned(), "/h".to_owned()];
        let disk = [note("/h/a.md", &[(0, "a")]), note("/w/x/b.md", &[(0, "b")])];
        let merged = merged(&folders, &disk, Vec::new(), &[]);
        assert_eq!(merged.iter().map(|note| note.path.as_str()).collect::<Vec<_>>(), ["/w/x/b.md", "/h/a.md"]);
        assert_eq!(search(&disk, "w", &folders).len(), 1, "the name of the folder counts");
    }

    #[test]
    fn finds_what_is_due() {
        let due = |line: usize, date: &str| Task { due: Some(date.into()), ..task(line, date) };
        let a = NoteTasks { path: "a".into(), tasks: vec![due(0, "2026-12-30"), due(1, "2026-12-31"), task(2, "x")] };
        let b = NoteTasks { path: "b".into(), tasks: vec![due(0, "2026-12-30"), due(1, "2025-12-31")] };
        let found = due_by(&[a, b], Moment::on("2026-12-30").unwrap());
        assert_eq!(found.iter().map(|row| (row.path.as_str(), row.task.line)).collect::<Vec<_>>(), [("b", 1), ("a", 0), ("b", 0)]);
    }

    #[test]
    fn searches_what_tasks_say_and_where_they_are() {
        let notes = [note("/me/Trip.md", &[(0, "Book train"), (1, "Pack")]), note("/me/Work.md", &[(0, "Train new hire")])];
        let me = ["/me".to_owned()];
        assert_eq!(search(&notes, "TRAIN", &me).len(), 2);
        assert_eq!(search(&notes, "trip book", &me), [note("/me/Trip.md", &[(0, "Book train")])]);
        assert!(search(&notes, "me", &me).is_empty());
        assert_eq!(search(&notes, " ", &me), notes);
    }
}
