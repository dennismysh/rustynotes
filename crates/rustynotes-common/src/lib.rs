use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub mod clip;
pub mod due;
pub mod folders;
pub mod inbox;
pub mod template;
pub mod workspaces;

pub use folders::OpenFolder;

// ---------------------------------------------------------------------------
// File tree types
// ---------------------------------------------------------------------------

/// A node in the file tree. Uses `String` paths (not `PathBuf`) for wasm32
/// compatibility.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Option<Vec<FileNode>>,
}

/// The notes that were in a folder when it was last read.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FolderNotes {
    pub folder: String,
    pub notes: Vec<FileNode>,
    /// The folder isn't there, or can't be read.
    #[serde(default)]
    pub missing: bool,
}

/// Tabs under one name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TabStack {
    pub name: String,
    /// The folder whose notes it was opened with.
    pub folder: Option<String>,
    /// Only its name shows.
    pub folded: bool,
    /// The notes in its tabs, which are beside each other.
    pub notes: Vec<String>,
}

/// The note that the main window opens with.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StartNote {
    pub path: String,
    pub content: String,
    /// The notes in all the tabs.
    pub tabs: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<TabStack>,
    /// As in `OpenedNote`.
    pub before: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OpenedNote {
    pub content: String,
    /// The note without what another program changed since the person last had
    /// it, if there is anything to review.
    pub before: Option<String>,
}

/// A note that has another name now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Renamed {
    pub path: String,
    pub note: OpenedNote,
    /// How many notes link to it, but could not be changed to the new name.
    pub missed: usize,
}

/// A note that was deleted, and can be put back for a while.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeletedNote {
    /// In milliseconds since 1970. No two of them have the same.
    pub time: u64,
    pub name: String,
}

/// An earlier copy of a note, or the current one.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Version {
    /// In milliseconds since 1970. No two copies of a note have the same.
    pub time: u64,
    pub by: ChangedBy,
}

/// Who made the note say what it does in a copy.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangedBy {
    /// The person, in the app.
    Here,
    /// Another program.
    Elsewhere,
    /// The person went back to an earlier copy, or to part of one.
    Restored,
}

/// The notes whose text matches a search, the best ones first.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SearchResults {
    pub notes: Vec<NoteMatches>,
    /// More notes match than are listed.
    pub more: bool,
}

/// The lines of a note that match a search.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NoteMatches {
    pub path: String,
    /// The first ones.
    pub lines: Vec<LineMatch>,
    /// How many more there are.
    pub more: usize,
}

/// A box in a note that isn't ticked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Task {
    /// Counted from 0.
    pub line: usize,
    /// The whole line.
    pub source: String,
    /// What it says, without its formatting and when it is due.
    pub label: String,
    /// How many unticked tasks it is part of.
    pub depth: usize,
    /// The day it is due, as in `2026-12-31`.
    pub due: Option<String>,
}

/// What to do to a task in a note.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TaskChange {
    /// Tick it, or untick it.
    Done(bool),
    /// The day it is due, as in `2026-12-31`, or none.
    Due(Option<String>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NoteTasks {
    pub path: String,
    pub tasks: Vec<Task>,
}

/// The unticked tasks in the notes of a folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TaskList {
    pub notes: Vec<NoteTasks>,
    /// How many more there are.
    pub more: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LineMatch {
    /// Counted from 0.
    pub line: usize,
    /// The whole line.
    pub text: String,
}

/// Result of a checked file write.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WriteOutcome {
    Saved,
    /// The file on disk no longer holds what the editor last read or wrote.
    /// Nothing was written.
    Conflict,
}

// ---------------------------------------------------------------------------
// Editor / navigation mode enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EditorMode {
    Source,
    Wysiwyg,
    Split,
    Preview,
}

impl Default for EditorMode {
    fn default() -> Self {
        Self::Wysiwyg
    }
}

impl std::fmt::Display for EditorMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source => write!(f, "source"),
            Self::Wysiwyg => write!(f, "wysiwyg"),
            Self::Split => write!(f, "split"),
            Self::Preview => write!(f, "preview"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NavMode {
    Sidebar,
    Miller,
    Breadcrumb,
}

impl Default for NavMode {
    fn default() -> Self {
        Self::Sidebar
    }
}

impl std::fmt::Display for NavMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sidebar => write!(f, "sidebar"),
            Self::Miller => write!(f, "miller"),
            Self::Breadcrumb => write!(f, "breadcrumb"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SaveMode {
    Manual,
    AfterDelay,
    OnFocusLoss,
}

impl Default for SaveMode {
    fn default() -> Self {
        Self::Manual
    }
}

impl std::fmt::Display for SaveMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Manual => write!(f, "manual"),
            Self::AfterDelay => write!(f, "after_delay"),
            Self::OnFocusLoss => write!(f, "on_focus_loss"),
        }
    }
}

// ---------------------------------------------------------------------------
// Configuration types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub theme: ThemeConfig,
    #[serde(default = "default_editor_mode")]
    pub editor_mode: String,
    #[serde(default = "default_nav_mode")]
    pub nav_mode: String,
    #[serde(default)]
    pub editor_font: String,
    #[serde(default = "default_line_height")]
    pub line_height: f64,
    /// How much of the window the text takes: `narrow`, `adaptive` or `full`.
    #[serde(default = "default_text_width")]
    pub text_width: String,
    #[serde(default)]
    pub rendering: RenderingToggles,
    /// The folders that are open. Read them with `open_folders`.
    #[serde(default)]
    pub folders: Vec<OpenFolder>,
    #[serde(default)]
    pub recent_folders: Vec<String>,
    #[serde(default)]
    pub recent_files: Vec<String>,
    #[serde(default)]
    pub save_mode: SaveMode,
    #[serde(default = "default_auto_save_delay_ms")]
    pub auto_save_delay_ms: u64,
    #[serde(default = "default_true")]
    pub auto_update: bool,
    #[serde(default)]
    pub dismissed_version: Option<String>,
    /// The keys that open quick capture from any app, as in `Ctrl+Alt+Cmd+KeyN`:
    /// modifiers in this order, then the `code` of a key event. Blank for none.
    #[serde(default = "default_capture_shortcut")]
    pub capture_shortcut: String,
    /// The note that quick capture adds to. Blank for `Inbox.md` in the first
    /// of the open folders.
    #[serde(default)]
    pub capture_note: String,
    /// Quick capture adds to today's note instead.
    #[serde(default)]
    pub capture_to_daily: bool,
    /// The folder of daily notes. Blank for `Daily` in the first of the open
    /// folders.
    #[serde(default)]
    pub daily_folder: String,
    /// The folder of templates. Blank for `Templates` next to that.
    #[serde(default)]
    pub templates_folder: String,
    /// Start quick capture with what is selected in the app in front.
    #[serde(default = "default_true")]
    pub capture_selection: bool,
    /// The folders that Claude may search and read. None is inside another.
    #[serde(default)]
    pub claude_folders: Vec<String>,
}

impl AppConfig {
    /// The folders to open. Versions before 0.14 kept only the recent ones.
    pub fn open_folders(&self) -> Vec<OpenFolder> {
        if self.folders.is_empty() {
            return self.recent_folders.first().map(OpenFolder::new).into_iter().collect();
        }
        self.folders.clone()
    }
}

/// Something that the app can only do if the Mac lets it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Not on this system.
    #[default]
    Unavailable,
    Off,
    /// It is on, but has to be allowed in System Settings.
    Blocked,
    On,
}

/// Whether the Claude app on this computer starts RustyNotes to reach the notes.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeApp {
    /// There is no Claude app here.
    #[default]
    Missing,
    Off,
    /// It starts another copy of RustyNotes, which may be gone.
    Elsewhere,
    On,
}

/// What Claude can reach, for the settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ClaudeInfo {
    /// The open folders and those that were allowed besides, and whether Claude
    /// may read each.
    pub folders: Vec<(String, bool)>,
    pub app: ClaudeApp,
    /// Why the settings of the Claude app can't be read, if they can't.
    pub problem: Option<String>,
    /// What connects Claude Code when it is run in a terminal.
    pub command: String,
    /// The note that Claude adds to.
    pub inbox: Option<String>,
}

/// Where quick capture saves, for its window and the settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CaptureInfo {
    /// The inbox. None if no folder was ever opened, and no note was chosen.
    pub note: Option<String>,
    /// Today's note, which can be missing.
    pub today: Option<String>,
    /// It goes there, and not to the inbox.
    pub to_today: bool,
    /// Why the shortcut doesn't work, if it doesn't.
    pub problem: Option<String>,
    /// Reading what is selected in other apps.
    pub selection: Access,
}

impl CaptureInfo {
    /// The path of the note that it goes to.
    pub fn place(&self) -> Option<&str> {
        if self.to_today { self.today.as_deref() } else { self.note.as_deref() }
    }
}

/// `note` with `entry` at its end, after an empty line unless it goes on with a
/// list there.
pub fn append_entry(note: &str, entry: &str) -> String {
    let gap = match note {
        "" => "",
        _ if inbox::continues_list(note, entry) => if note.ends_with('\n') { "" } else { "\n" },
        _ if note.ends_with("\n\n") => "",
        _ if note.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    format!("{note}{gap}{entry}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeConfig {
    #[serde(default = "default_active_theme")]
    pub active: String,
    /// The id of a built-in accent, or a `#rrggbb` colour. Blank for the default.
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub overrides: ThemeOverrides,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ThemeOverrides {
    #[serde(default)]
    pub colors: HashMap<String, String>,
    #[serde(default)]
    pub typography: HashMap<String, String>,
    #[serde(default)]
    pub spacing: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RenderingToggles {
    #[serde(default = "default_true")]
    pub render_math: bool,
    #[serde(default = "default_true")]
    pub render_frontmatter: bool,
    #[serde(default = "default_true")]
    pub show_line_numbers: bool,
    #[serde(default = "default_true")]
    pub render_wikilinks: bool,
}

// ---------------------------------------------------------------------------
// Theme data (for loading theme JSON files)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThemeData {
    pub name: String,
    #[serde(default)]
    pub colors: HashMap<String, String>,
    #[serde(default)]
    pub typography: HashMap<String, String>,
    #[serde(default)]
    pub spacing: HashMap<String, String>,
}

// ---------------------------------------------------------------------------
// Serde default helpers
// ---------------------------------------------------------------------------

pub fn default_true() -> bool {
    true
}
pub fn default_editor_mode() -> String {
    "wysiwyg".to_string()
}
pub fn default_nav_mode() -> String {
    "sidebar".to_string()
}
pub fn default_active_theme() -> String {
    "auto".to_string()
}
pub fn default_line_height() -> f64 {
    1.6
}
pub fn default_text_width() -> String {
    "adaptive".to_string()
}
/// All three, because apps leave these to the person.
pub fn default_capture_shortcut() -> String {
    "Ctrl+Alt+Cmd+KeyN".to_string()
}
pub fn default_auto_save_delay_ms() -> u64 {
    1000
}

// ---------------------------------------------------------------------------
// Default impls
// ---------------------------------------------------------------------------

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeConfig::default(),
            editor_mode: default_editor_mode(),
            nav_mode: default_nav_mode(),
            editor_font: String::default(),
            line_height: default_line_height(),
            text_width: default_text_width(),
            rendering: RenderingToggles::default(),
            folders: Vec::new(),
            recent_folders: Vec::new(),
            recent_files: Vec::new(),
            // Only for new people: a config without it is from before there was a choice.
            save_mode: SaveMode::AfterDelay,
            auto_save_delay_ms: default_auto_save_delay_ms(),
            auto_update: true,
            dismissed_version: None,
            capture_shortcut: default_capture_shortcut(),
            capture_note: String::new(),
            capture_to_daily: false,
            daily_folder: String::new(),
            templates_folder: String::new(),
            capture_selection: true,
            claude_folders: Vec::new(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            active: default_active_theme(),
            accent: String::new(),
            overrides: ThemeOverrides::default(),
        }
    }
}

impl Default for RenderingToggles {
    fn default() -> Self {
        Self {
            render_math: true,
            render_frontmatter: true,
            show_line_numbers: true,
            render_wikilinks: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_roundtrip() {
        let config = AppConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.editor_mode, "wysiwyg");
        assert_eq!(parsed.theme.active, "auto");
        assert!(parsed.rendering.render_math);
        assert_eq!(parsed.line_height, 1.6);
    }

    #[test]
    fn test_partial_config_uses_defaults() {
        let json = r#"{"editor_mode":"source"}"#;
        let config: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.editor_mode, "source");
        assert!(config.rendering.render_math);
        assert_eq!(config.theme.active, "auto");
        assert_eq!(config.line_height, 1.6);
    }

    #[test]
    fn test_config_with_overrides() {
        let json = r##"{"theme":{"active":"dark","overrides":{"colors":{"accent":"#ff0000"}}}}"##;
        let config: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.theme.active, "dark");
        assert_eq!(
            config.theme.overrides.colors.get("accent").unwrap(),
            "#ff0000"
        );
    }

    #[test]
    fn test_rendering_toggles_roundtrip() {
        let toggles = RenderingToggles {
            render_math: false,
            render_frontmatter: false,
            show_line_numbers: true,
            render_wikilinks: false,
        };
        let json = serde_json::to_string(&toggles).unwrap();
        let parsed: RenderingToggles = serde_json::from_str(&json).unwrap();
        assert!(!parsed.render_math);
        assert!(!parsed.render_frontmatter);
        assert!(parsed.show_line_numbers);
        assert!(!parsed.render_wikilinks);
    }

    #[test]
    fn test_file_node_roundtrip() {
        let node = FileNode {
            name: "test.md".to_string(),
            path: "/some/path/test.md".to_string(),
            is_dir: false,
            children: None,
        };
        let json = serde_json::to_string(&node).unwrap();
        let parsed: FileNode = serde_json::from_str(&json).unwrap();
        assert_eq!(node, parsed);
    }

    #[test]
    fn test_file_node_with_children() {
        let node = FileNode {
            name: "folder".to_string(),
            path: "/some/folder".to_string(),
            is_dir: true,
            children: Some(vec![FileNode {
                name: "child.md".to_string(),
                path: "/some/folder/child.md".to_string(),
                is_dir: false,
                children: None,
            }]),
        };
        let json = serde_json::to_string(&node).unwrap();
        let parsed: FileNode = serde_json::from_str(&json).unwrap();
        assert_eq!(node, parsed);
        assert_eq!(parsed.children.unwrap().len(), 1);
    }

    #[test]
    fn test_search_results_roundtrip() {
        let line = LineMatch { line: 3, text: "some matching text".to_string() };
        let note = NoteMatches { path: "/path/to/file.md".to_string(), lines: vec![line], more: 2 };
        let result = SearchResults { notes: vec![note], more: true };
        let json = serde_json::to_string(&result).unwrap();
        let parsed: SearchResults = serde_json::from_str(&json).unwrap();
        assert_eq!(result, parsed);
    }

    #[test]
    fn test_editor_mode_serde() {
        let mode = EditorMode::Source;
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, "\"source\"");
        let parsed: EditorMode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, EditorMode::Source);
    }

    #[test]
    fn test_editor_mode_default() {
        assert_eq!(EditorMode::default(), EditorMode::Wysiwyg);
    }

    #[test]
    fn test_nav_mode_serde() {
        let mode = NavMode::Miller;
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, "\"miller\"");
        let parsed: NavMode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, NavMode::Miller);
    }

    /// The config holds modes as text, written with `Display`.
    #[test]
    fn modes_are_written_as_they_are_read() {
        use EditorMode::*;
        for mode in [Source, Wysiwyg, Split, Preview] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{mode}\""));
        }
        for mode in [NavMode::Sidebar, NavMode::Miller, NavMode::Breadcrumb] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{mode}\""));
        }
    }

    #[test]
    fn test_nav_mode_default() {
        assert_eq!(NavMode::default(), NavMode::Sidebar);
    }

    #[test]
    fn test_theme_data_roundtrip() {
        let theme = ThemeData {
            name: "dark".to_string(),
            colors: [("bg".to_string(), "#000".to_string())]
                .into_iter()
                .collect(),
            typography: HashMap::new(),
            spacing: HashMap::new(),
        };
        let json = serde_json::to_string(&theme).unwrap();
        let parsed: ThemeData = serde_json::from_str(&json).unwrap();
        assert_eq!(theme, parsed);
    }

    #[test]
    fn test_save_mode_serde() {
        let mode = SaveMode::AfterDelay;
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, "\"after_delay\"");
        let parsed: SaveMode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, SaveMode::AfterDelay);
    }

    #[test]
    fn test_save_mode_default() {
        assert_eq!(SaveMode::default(), SaveMode::Manual);
    }

    #[test]
    fn test_config_save_mode_defaults() {
        let config: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.save_mode, SaveMode::Manual);
        assert_eq!(config.auto_save_delay_ms, 1000);
        assert_eq!(AppConfig::default().save_mode, SaveMode::AfterDelay);
    }

    #[test]
    fn test_config_with_save_mode() {
        let json = r#"{"save_mode":"after_delay","auto_save_delay_ms":2000}"#;
        let config: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.save_mode, SaveMode::AfterDelay);
        assert_eq!(config.auto_save_delay_ms, 2000);
    }

    #[test]
    fn test_empty_json_gives_defaults() {
        let config: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.editor_mode, "wysiwyg");
        assert_eq!(config.nav_mode, "sidebar");
        assert_eq!(config.theme.active, "auto");
        assert!(config.rendering.render_math);
        assert!(config.rendering.render_frontmatter);
        assert!(config.rendering.show_line_numbers);
        assert!(config.rendering.render_wikilinks);
        assert_eq!(config.line_height, 1.6);
        assert_eq!(config.text_width, "adaptive");
        assert!(config.editor_font.is_empty());
        assert!(config.recent_folders.is_empty());
    }

    #[test]
    fn capture_is_on_in_configs_from_before_it() {
        let config: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.capture_shortcut, default_capture_shortcut());
        let off: AppConfig = serde_json::from_str(r#"{"capture_shortcut":""}"#).unwrap();
        assert_eq!(off.capture_shortcut, "");
    }

    #[test]
    fn a_config_from_before_several_folders_opens_the_last_one() {
        let mut config: AppConfig = serde_json::from_str(r#"{"recent_folders":["/a","/b"]}"#).unwrap();
        assert_eq!(config.open_folders(), [OpenFolder::new("/a")]);
        config.folders = vec![OpenFolder::new("/c"), OpenFolder::new("/a")];
        assert_eq!(config.open_folders(), config.folders);
    }

    #[test]
    fn entries_come_after_an_empty_line() {
        assert_eq!(append_entry("", "b\n"), "b\n");
        for note in ["a", "a\n", "a\n\n"] {
            assert_eq!(append_entry(note, "b\n"), "a\n\nb\n");
        }
    }

    #[test]
    fn test_recent_files_defaults_to_empty() {
        let config: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(config.recent_files.is_empty());
    }

    #[test]
    fn test_recent_files_roundtrip() {
        let json = r#"{"recent_files":["/a/b.md","/c/d.md"]}"#;
        let config: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.recent_files, vec!["/a/b.md", "/c/d.md"]);
    }
}
