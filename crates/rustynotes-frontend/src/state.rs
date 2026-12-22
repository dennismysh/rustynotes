use leptos::prelude::*;
use rustynotes_common::{AppConfig, EditorMode, FileNode, NavMode};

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
    CloseWindow,
}

// Every field is a signal handle, so copies refer to the same state.
#[derive(Clone, Copy)]
pub struct AppState {
    pub current_folder: RwSignal<Option<String>>,
    pub file_tree: RwSignal<Vec<FileNode>>,
    pub active_file_path: RwSignal<Option<String>>,
    pub active_file_content: RwSignal<String>,
    pub editor_mode: RwSignal<EditorMode>,
    pub is_dirty: RwSignal<bool>,
    pub rendered_html: RwSignal<String>,
    pub app_config: RwSignal<Option<AppConfig>>,
    pub nav_mode: RwSignal<NavMode>,
    pub search_query: RwSignal<String>,
    pub show_search: RwSignal<bool>,
    // Save-related state
    pub save_status: RwSignal<SaveStatus>,
    pub save_in_flight: RwSignal<bool>,
    /// File content as last read from or written to disk. A save is refused
    /// if the file no longer matches it.
    pub disk_content: RwSignal<Option<String>>,
    /// The last save was refused because the file changed on disk. Auto-save
    /// stays paused until the user resolves it.
    pub disk_conflict: RwSignal<bool>,
    pub show_conflict_prompt: RwSignal<bool>,
    pub pending_action: RwSignal<Option<PendingAction>>,
    /// When true, editor onChange callbacks should not mark the document dirty.
    /// Set during programmatic content updates (file load, sync effects).
    pub suppress_dirty: RwSignal<bool>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            current_folder: RwSignal::new(None),
            file_tree: RwSignal::new(Vec::new()),
            active_file_path: RwSignal::new(None),
            active_file_content: RwSignal::new(String::new()),
            editor_mode: RwSignal::new(EditorMode::Wysiwyg),
            is_dirty: RwSignal::new(false),
            rendered_html: RwSignal::new(String::new()),
            app_config: RwSignal::new(None),
            nav_mode: RwSignal::new(NavMode::Sidebar),
            search_query: RwSignal::new(String::new()),
            show_search: RwSignal::new(false),
            save_status: RwSignal::new(SaveStatus::Idle),
            save_in_flight: RwSignal::new(false),
            disk_content: RwSignal::new(None),
            disk_conflict: RwSignal::new(false),
            show_conflict_prompt: RwSignal::new(false),
            pending_action: RwSignal::new(None),
            suppress_dirty: RwSignal::new(false),
        }
    }
}

pub fn provide_app_state() {
    provide_context(AppState::new());
}

pub fn use_app_state() -> AppState {
    expect_context::<AppState>()
}
