use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use leptos::prelude::*;
use rustynotes_common::{folders, AppConfig, EditorMode, FileNode, FolderNotes, NavMode, OpenFolder, TaskChange};
use rustynotes_rich::outline::Heading;
use rustynotes_rich::Action;

use crate::changes::Known;
use crate::components::context_menu::ContextMenu;
use crate::components::navigation::{notes_at, panel};
use crate::components::note_panel::{self, Side};
use crate::{history, inbox, phone, share, workspaces};
use crate::review::Session;
use crate::format::{self, Answer};
use crate::shortcuts::Press;
use crate::tabs::Tabs;

#[derive(Clone, Debug, PartialEq)]
pub enum SaveStatus {
    Idle,
    Saving,
    Saved,
    Error(String),
}

/// Something that would replace or close the current document. Held in
/// `AppState::pending_action` while the user decides about unsaved edits.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingAction {
    OpenFile(String),
    NewFile,
    /// The current tab, and these others, which have unsaved edits too.
    CloseTabs(Vec<u32>),
    CloseWindow,
}

/// A short message about something that was just done.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    /// More about it, in smaller letters.
    pub detail: String,
}

/// A line of a note to go to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The note.
    pub path: String,
    /// Counted from 0.
    pub line: usize,
    /// The line itself.
    pub text: String,
    /// What was looked for.
    pub query: String,
    /// If the line is a heading: how many come before it, and what it says.
    pub heading: Option<(usize, String)>,
}

/// The lines that the last search found, to go through one by one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matches {
    pub places: Vec<Place>,
    /// The one to go on from.
    pub at: Option<usize>,
    /// Whether the note was opened there, and not just the cursor put on it.
    pub opened: bool,
}

/// What the rest of the app can ask of the editor on screen. The functions are
/// those of `NoteView`.
pub struct OnScreen {
    pub selected: Box<dyn Fn() -> Option<String>>,
    pub headings_passed: Box<dyn Fn(&[Heading]) -> usize>,
    pub insert: Box<dyn Fn(&str, Option<(f64, f64)>)>,
    pub change_task: Box<dyn Fn(usize, &str, &TaskChange) -> bool>,
    pub paragraph: Box<dyn Fn() -> Option<(f64, f64)>>,
    pub write_at_end: Box<dyn Fn()>,
    pub focus: Box<dyn Fn()>,
    pub press: Box<dyn Fn(&Press)>,
    pub in_table: Box<dyn Fn() -> bool>,
    pub act: Box<dyn Fn(Action)>,
    pub can: Box<dyn Fn(Action) -> bool>,
    pub is_on: Box<dyn Fn(Action) -> bool>,
    pub answer: Box<dyn Fn(Answer)>,
}

// Every field is a signal handle, so copies refer to the same state.
#[derive(Clone, Copy)]
pub struct AppState {
    /// Change them with `workspaces`.
    pub workspaces: workspaces::State,
    /// Change them with `folders`.
    pub folders: RwSignal<Vec<OpenFolder>>,
    /// The notes in each folder that is shown.
    pub folder_lists: RwSignal<Vec<FolderNotes>>,
    /// Whether the menu with the open folders is there.
    pub folder_menu: RwSignal<bool>,
    /// Every note in the folders that are shown. If several are open, each is an
    /// entry at the top. The backend reports changes on disk,
    /// so this is what to list files from.
    pub file_tree: RwSignal<Vec<FileNode>>,
    /// Whether `file_tree` has been read.
    pub tree_loaded: RwSignal<bool>,
    /// Counts the reads of the tree, so that only the latest one is used.
    pub tree_reads: RwSignal<u32>,
    /// Folders that are open in the sidebar.
    pub expanded_folders: RwSignal<HashSet<String>>,
    pub active_file_path: RwSignal<Option<String>>,
    /// `active_file_path` is the path of the current one.
    pub tabs: RwSignal<Tabs>,
    /// The file being read, to replace the active one.
    pub opening_file: RwSignal<Option<String>>,
    pub active_file_content: RwSignal<String>,
    pub editor_mode: RwSignal<EditorMode>,
    /// Where to scroll to in the open note, or in the one being opened. Set it
    /// with `save::open_at`. It lasts until the note is edited, so that another
    /// editor mode starts at the same place.
    pub place: RwSignal<Option<Place>>,
    /// The note being opened, if it is to be ready for typing, and whether that
    /// is at its end.
    pub ready_to_type: RwSignal<Option<(String, bool)>>,
    /// Open it with `daily::pick_template`.
    pub picking_template: RwSignal<bool>,
    /// Go through them with `navigation::step`.
    pub matches: RwSignal<Matches>,
    pub is_dirty: RwSignal<bool>,
    pub rendered_html: RwSignal<String>,
    pub app_config: RwSignal<Option<AppConfig>>,
    pub nav_mode: RwSignal<NavMode>,
    /// Whether the sidebar or Miller columns are hidden. Set it with
    /// `navigation::panel::set_hidden`.
    pub sidebar_hidden: RwSignal<bool>,
    /// Whether the panel with the outline is open. Set it with
    /// `note_panel::toggle`.
    pub note_panel: RwSignal<bool>,
    /// The paths of the notes in the AI context tray. Set it with
    /// `context_tray::set`.
    pub context_tray: RwSignal<Vec<String>>,
    /// What is in place of the outline. Set it with `note_panel::set_side`.
    /// Always `None` in a window that shows a single file.
    pub side: RwSignal<Option<Side>>,
    /// The list of tasks shows only those that are due. Change it with `tasks`.
    pub only_due: RwSignal<bool>,
    /// Counts what other apps change in the notes of the tray.
    pub context_changes: RwSignal<u32>,
    /// Counts what may have changed the tasks in the notes on disk.
    pub task_changes: RwSignal<u32>,
    /// How often the find bar of Rich and Preview was asked for. 0 when it is
    /// closed. Open it with `find_bar::open`.
    pub find_bar: RwSignal<usize>,
    /// Set it with `focus::toggle`.
    pub focus_mode: RwSignal<bool>,
    pub search_query: RwSignal<String>,
    pub show_search: RwSignal<bool>,
    /// The notes that were open last, the latest first. `recent` keeps them.
    pub recent: RwSignal<Vec<String>>,
    /// Whether an empty window shows the start page, and not a new note.
    pub start_page: RwSignal<bool>,
    // Save-related state
    pub save_status: RwSignal<SaveStatus>,
    pub save_in_flight: RwSignal<bool>,
    /// File content as last read from or written to disk. A save is refused
    /// if the file no longer matches it.
    pub disk_content: RwSignal<Option<String>>,
    /// The file changed on disk while the note had unsaved edits. Auto-save
    /// stays paused until the user resolves it.
    pub disk_conflict: RwSignal<bool>,
    pub show_conflict_prompt: RwSignal<bool>,
    /// Every note that was on screen, by its path, to tell what other programs
    /// change in it. For the open note it can be behind: use it through `review`.
    pub known: RwSignal<HashMap<String, Known>>,
    /// Shown in place of the editor. Open it with `review::open`.
    pub review: RwSignal<Option<Session>>,
    /// Shown in place of the editor and the outline. Open it with `history::toggle`.
    pub history: RwSignal<Option<history::Session>>,
    /// Shown in place of the editor. Open it with `inbox::toggle`.
    pub inbox: inbox::State,
    /// Which of these a phone shows. Change it with `phone::go`.
    pub phone: phone::Phone,
    /// What another app shared with the one on a phone.
    pub share: share::State,
    pub pending_action: RwSignal<Option<PendingAction>>,
    pub notice: RwSignal<Option<Notice>>,
    pub format: format::State,
    /// Open it with `context_menu::show`.
    pub context_menu: RwSignal<Option<ContextMenu>, LocalStorage>,
    /// The editor on screen. Preview has none.
    pub editor: StoredValue<Option<Rc<OnScreen>>, LocalStorage>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            workspaces: workspaces::State::new(),
            folders: RwSignal::new(Vec::new()),
            folder_lists: RwSignal::new(Vec::new()),
            folder_menu: RwSignal::new(false),
            file_tree: RwSignal::new(Vec::new()),
            tree_loaded: RwSignal::new(false),
            tree_reads: RwSignal::new(0),
            expanded_folders: RwSignal::new(HashSet::new()),
            active_file_path: RwSignal::new(None),
            tabs: RwSignal::new(Tabs::default()),
            opening_file: RwSignal::new(None),
            active_file_content: RwSignal::new(String::new()),
            editor_mode: RwSignal::new(EditorMode::Wysiwyg),
            place: RwSignal::new(None),
            ready_to_type: RwSignal::new(None),
            picking_template: RwSignal::new(false),
            matches: RwSignal::new(Matches::default()),
            is_dirty: RwSignal::new(false),
            rendered_html: RwSignal::new(String::new()),
            app_config: RwSignal::new(None),
            nav_mode: RwSignal::new(NavMode::Sidebar),
            sidebar_hidden: RwSignal::new(panel::was_hidden()),
            note_panel: RwSignal::new(note_panel::was_open()),
            context_tray: RwSignal::new(Vec::new()),
            side: RwSignal::new(None),
            only_due: RwSignal::new(false),
            context_changes: RwSignal::new(0),
            task_changes: RwSignal::new(0),
            find_bar: RwSignal::new(0),
            focus_mode: RwSignal::new(false),
            search_query: RwSignal::new(String::new()),
            show_search: RwSignal::new(false),
            recent: RwSignal::new(Vec::new()),
            start_page: RwSignal::new(true),
            save_status: RwSignal::new(SaveStatus::Idle),
            save_in_flight: RwSignal::new(false),
            disk_content: RwSignal::new(None),
            disk_conflict: RwSignal::new(false),
            show_conflict_prompt: RwSignal::new(false),
            known: RwSignal::new(HashMap::new()),
            review: RwSignal::new(None),
            history: RwSignal::new(None),
            inbox: inbox::State::new(),
            phone: phone::Phone::new(),
            share: share::State::new(),
            pending_action: RwSignal::new(None),
            notice: RwSignal::new(None),
            format: format::State::new(),
            context_menu: RwSignal::new_local(None),
            editor: StoredValue::new_local(None),
        }
    }

    /// Whether the start page is there in place of a note.
    pub fn shows_start_page(&self) -> bool {
        self.start_page.get()
            && self.has_folder()
            && !self.inbox.is_open.get()
            && self.active_file_path.with(Option::is_none)
            && self.opening_file.with(Option::is_none)
            && self.active_file_content.with(String::is_empty)
    }

    pub fn has_folder(&self) -> bool {
        self.folders.with(|open| !open.is_empty())
    }

    /// Hidden ones count too.
    pub fn has_several_folders(&self) -> bool {
        self.folders.with(|open| open.len() > 1)
    }

    /// The paths of all open folders.
    pub fn folder_paths(&self) -> Vec<String> {
        self.folders.with(|open| open.iter().map(|folder| folder.path.clone()).collect())
    }

    /// The paths of the ones that aren't hidden.
    pub fn shown_folders(&self) -> Vec<String> {
        self.folders.with(|open| open.iter().filter(|folder| !folder.hidden).map(|folder| folder.path.clone()).collect())
    }

    /// Where to look for what a link leads to. A hidden folder comes last.
    pub fn link_folders(&self) -> Vec<String> {
        let mut paths = self.shown_folders();
        self.folders.with(|open| paths.extend(open.iter().filter(|folder| folder.hidden).map(|folder| folder.path.clone())));
        paths
    }

    /// The paths of the notes in a folder, and in the folders in it.
    pub fn notes_in(&self, folder: &str) -> Vec<String> {
        // The only open folder has no row of its own.
        let is_all = self.folders.with(|open| matches!(&open[..], [only] if only.path == folder));
        self.file_tree.with(|tree| {
            if is_all { tree.iter().flat_map(|entry| notes_at(tree, &entry.path)).collect() } else { notes_at(tree, folder) }
        })
    }

    /// The path of the open folder that a note is in.
    pub fn folder_of(&self, path: &str) -> Option<String> {
        self.folders.with(|open| folders::holding(open, path).map(|folder| folder.path.clone()))
    }

    /// Whether this is the path of one of several open folders, which have rows
    /// of their own in the file lists.
    pub fn is_open_folder(&self, path: &str) -> bool {
        self.folders.with(|open| open.len() > 1 && open.iter().any(|folder| folder.path == path))
    }

    /// The note to mark in file lists: the one being opened, so that a click
    /// shows at once, or else the open one. None while the inbox is in its place.
    pub fn current_note(&self) -> Option<String> {
        if self.inbox.is_open.get() {
            return None;
        }
        self.opening_file.get().or_else(|| self.active_file_path.get())
    }
}

pub fn provide_app_state() {
    provide_context(AppState::new());
}

pub fn use_app_state() -> AppState {
    expect_context::<AppState>()
}
