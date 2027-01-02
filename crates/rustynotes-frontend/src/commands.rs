//! Everything the app can do, to be run by typing its name in the search box.
//!
//! What is added to the menu bar or to `shortcuts.rs` belongs here too. A test
//! below finds shortcuts without a command.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::{EditorMode, NavMode};

use crate::changes::Known;
use crate::components::navigation::panel;
use crate::components::{find_bar, focus, note_panel, tab_bar};
use crate::export::{self, notice, Action};
use crate::shortcuts::Press;
use crate::state::{AppState, PendingAction};
use crate::workspaces::Ask;
use crate::{context_tray, daily, folders, history, inbox, review, save, tasks, tauri_ipc, workspaces};

/// Typed first, it leaves only the commands in the list.
pub const ONLY: char = '>';
/// How many are listed among the notes.
const MOST_AMONG_NOTES: usize = 5;

/// When a command can do something.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Always,
    /// There is a note, saved or not.
    Note,
    /// The note has a file.
    File,
    /// The note can be typed in.
    Editor,
    Source,
    Rich,
    /// The cursor is in a table, in Rich.
    Table,
    /// The note can be searched.
    Find,
    /// Another app changed the note.
    Changed,
    Panel,
    Tabs,
    /// The tab is in a stack.
    Stacked,
    /// There are stacks.
    Stacks,
    SeveralFolders,
    SeveralWorkspaces,
}

#[derive(Clone, Copy)]
enum Do {
    Run(fn(&AppState)),
    /// What the editor does for its keys.
    Press,
    /// Something of the menu bar, by its id there.
    Menu(&'static str),
}

struct Command {
    name: &'static str,
    /// Other words to find it by.
    also: &'static str,
    /// As in `shortcuts.rs`, or empty.
    keys: &'static str,
    when: When,
    run: Do,
}

const fn c(name: &'static str, also: &'static str, keys: &'static str, when: When, run: Do) -> Command {
    Command { name, also, keys, when, run }
}

const fn press(name: &'static str, also: &'static str, keys: &'static str, when: When) -> Command {
    c(name, also, keys, when, Do::Press)
}

macro_rules! mode {
    ($mode:ident) => {
        Do::Run(|state| {
            state.editor_mode.set(EditorMode::$mode);
            // Once the other editor is there.
            request_animation_frame(save::focus_editor);
        })
    };
}

macro_rules! browse {
    ($mode:ident) => {
        Do::Run(|state| {
            state.nav_mode.set(NavMode::$mode);
            panel::set_hidden(state, false);
        })
    };
}

macro_rules! export {
    ($action:ident) => {
        Do::Run(|state| export::run(state, Action::$action))
    };
}

/// In the order they are listed in.
const COMMANDS: &[Command] = {
    use Do::{Menu, Run};
    use When::*;
    &[
        c("New File", "note create", "⌘N", Always, Run(|state| save::guard(state, PendingAction::NewFile))),
        c("New from Template…", "note insert", "⇧⌘N", Always, Run(daily::pick_template)),
        c("Today's Note", "open daily journal", "⇧⌘D", Always, Run(daily::open)),
        c("Quick Capture", "thought new", "", Always, Menu("file.capture")),
        c("Open File…", "note", "⌘O", Always, Menu("file.open-file")),
        c("Open Folder…", "", "⇧⌘O", Always, Run(folders::pick_and_open)),
        c("Add Folder…", "open another", "", Always, Run(folders::pick_and_add)),
        c("Hide or Show Folders", "remove choose", "", SeveralFolders, Run(|state| {
            state.focus_mode.set(false);
            panel::set_hidden(state, false);
            state.folder_menu.set(true);
        })),
        c("New Workspace…", "create add set of folders tabs", "", Always, Run(|state| workspaces::ask(state, Ask::New))),
        c("Rename Workspace…", "name", "", SeveralWorkspaces, Run(|state| {
            workspaces::ask(state, Ask::Rename(untrack(|| state.workspaces.current())));
        })),
        c("Remove Workspace…", "delete close", "", SeveralWorkspaces, Run(|state| {
            workspaces::ask(state, Ask::Remove(untrack(|| state.workspaces.current())));
        })),
        c("Save", "", "⌘S", Note, Run(|state| {
            let state = *state;
            spawn_local(async move {
                save::perform_save(&state).await;
            });
        })),
        c("Version History", "show open earlier copies restore", "⇧⌘H", File, Run(history::toggle)),
        c("Review Changes", "another app ai edits", "", Changed, Run(review::open)),
        c("Accept All Changes", "review another app ai edits", "", Changed, Run(review::accept_unseen)),
        c("Copy as Markdown", "note selection", "⇧⌘C", Note, export!(CopyMarkdown)),
        c("Copy with Linked Notes", "ai", "", Note, export!(CopyLinked)),
        c("Copy Formatted", "note selection rich text", "", Note, export!(CopyFormatted)),
        c("Copy File Path", "note", "", File, export!(CopyPath)),
        c("Export Word…", "docx save as", "", Note, export!(ExportWord)),
        c("Export HTML…", "web page save as", "", Note, export!(ExportHtml)),
        c("Print or Save as PDF…", "export", "⌘P", Note, export!(Print)),
        // ---- What is shown ----
        c("Source", "editor mode view switch markdown", "⌘1", Always, mode!(Source)),
        c("Rich", "editor mode view switch text", "⌘2", Always, mode!(Wysiwyg)),
        c("Split", "editor mode view switch", "⌘3", Always, mode!(Split)),
        c("Preview", "editor mode view switch reading", "⌘4", Always, mode!(Preview)),
        c("Focus Mode", "enter distraction zen", "⇧⌘F", Always, Run(focus::toggle)),
        c("Hide or Show Outline", "toggle word count backlinks headings panel", "⌥⌘O", Always, Run(note_panel::toggle)),
        c("Hide or Show Tasks", "toggle todo list panel", "⌥⌘T", Always, Run(tasks::toggle)),
        c("Tasks Due Today", "hide show overdue todo list", "⌥⇧⌘T", Always, Run(tasks::toggle_due)),
        c("Open or Close Inbox", "file captures", "⌥⌘I", Always, Run(inbox::toggle)),
        c("Hide or Show AI Context", "toggle notes panel", "⌥⌘A", Always, Run(context_tray::toggle)),
        c("Add Note to AI Context", "remove take out", "", File, Run(|state| {
            if let Some(path) = state.active_file_path.get_untracked() {
                context_tray::toggle_notes(state, &path);
            }
        })),
        c("Copy AI Context", "notes", "⌥⇧⌘C", Always, Run(context_tray::copy)),
        c("Hide or Show Sidebar", "toggle miller columns files panel", "⌘\\", Panel, Run(panel::toggle)),
        c("Browse in Sidebar", "files navigation tree", "⇧⌘1", Always, browse!(Sidebar)),
        c("Browse in Miller Columns", "files navigation", "⇧⌘2", Always, browse!(Miller)),
        c("Browse in Breadcrumb", "files navigation", "⇧⌘3", Always, browse!(Breadcrumb)),
        c("Theme: Light", "appearance color colour mode", "", Always, Run(|state| set_theme(state, "light"))),
        c("Theme: Dark", "appearance color colour mode night", "", Always, Run(|state| set_theme(state, "dark"))),
        c("Theme: Auto", "appearance color colour mode system", "", Always, Run(|state| set_theme(state, "auto"))),
        // ---- Editing ----
        press("Undo", "", "⌘Z", Editor),
        press("Redo", "", "⇧⌘Z", Editor),
        c("Find in Note", "search replace", "⌘F", Find, Run(|state| {
            if !find_bar::open(state) {
                press_in_editor(state, "⌘F");
            }
        })),
        press("Bold", "format strong", "⌘B", Rich),
        press("Italic", "format emphasis", "⌘I", Rich),
        press("Strikethrough", "format", "⇧⌘S", Rich),
        press("Code", "format inline", "⌘E", Rich),
        press("Heading 1", "format title h1", "⌥⌘1", Rich),
        press("Heading 2", "format title h2", "⌥⌘2", Rich),
        press("Heading 3", "format title h3", "⌥⌘3", Rich),
        press("Heading 4", "format title h4", "⌥⌘4", Rich),
        press("Heading 5", "format title h5", "⌥⌘5", Rich),
        press("Heading 6", "format title h6", "⌥⌘6", Rich),
        press("Plain Paragraph", "format text", "⌥⌘0", Rich),
        press("Bulleted List", "format unordered", "⇧⌘8", Rich),
        press("Numbered List", "format ordered", "⇧⌘7", Rich),
        press("Task List", "format todo checkbox", "⇧⌘9", Rich),
        press("Quote", "format blockquote", "⇧⌘B", Rich),
        press("Code Block", "format", "⌥⌘C", Rich),
        press("Add Table Row Above", "insert", "⌥⌘↑", Table),
        press("Add Table Row Below", "insert", "⌥⌘↓", Table),
        press("Add Table Column Before", "insert left", "⌥⌘←", Table),
        press("Add Table Column After", "insert right", "⌥⌘→", Table),
        press("Delete Table Row", "remove", "⇧⌘⌫", Table),
        press("Delete Table Column", "remove", "⌥⌘⌫", Table),
        press("Go to Line…", "jump number", "⌥⌘G", Source),
        press("Move Line Up", "", "⌥↑", Source),
        press("Move Line Down", "", "⌥↓", Source),
        press("Copy Line Up", "duplicate", "⌥⇧↑", Source),
        press("Copy Line Down", "duplicate", "⌥⇧↓", Source),
        press("Delete Line", "remove", "⇧⌘K", Source),
        press("Indent", "more", "⌘]", Source),
        press("Outdent", "less", "⌘[", Source),
        press("Comment Line", "toggle", "⌘/", Source),
        press("Select Line", "", "⌃L", Source),
        press("Select All Matches", "selection cursors occurrences", "⇧⌘L", Source),
        press("Fold", "collapse section", "⌥⌘[", Source),
        press("Unfold", "expand section", "⌥⌘]", Source),
        press("Fold Everything", "collapse all", "⌃⌥[", Source),
        press("Unfold Everything", "expand all", "⌃⌥]", Source),
        // ---- The app ----
        c("New Tab", "open", "⌘T", Always, Run(save::new_tab)),
        c("Close Tab", "", "⌘W", Tabs, Run(tab_bar::close_current)),
        c("Next Tab", "", "⌃⇥", Tabs, Run(|state| save::step_tab(state, true))),
        c("Previous Tab", "", "⌃⇧⇥", Tabs, Run(|state| save::step_tab(state, false))),
        c("Close Other Tabs", "", "", Tabs, Run(tab_bar::close_others)),
        c("Open All Notes in Folder", "tabs stack", "", File, Run(tab_bar::open_own_folder)),
        c("Stack with Tab on the Left", "tabs group join", "", Tabs, Run(tab_bar::stack_with_left)),
        c("Take Tab Out of Stack", "tabs remove ungroup unstack", "", Stacked, Run(tab_bar::take_out)),
        c("Fold or Unfold Stacks", "tabs hide show collapse expand", "", Stacks, Run(|state| state.tabs.update(crate::tabs::Tabs::fold_all))),
        c("Close Stack", "tabs all", "", Stacked, Run(tab_bar::close_stack)),
        c("Settings", "open preferences options", "⌘,", Always, Run(|state| report(state, tauri_ipc::open_settings()))),
        c("Connect Claude", "ai mcp settings search folders", "", Always, Run(|state| report(state, tauri_ipc::open_claude_settings()))),
        c("Keyboard Shortcuts", "show help keys", "⌥⌘/", Always, Run(|state| report(state, tauri_ipc::open_shortcuts()))),
        c("Check for Updates", "version", "", Always, Run(check_for_updates)),
        c("Minimize Window", "minimise", "⌘M", Always, Menu("window.minimize")),
        c("Full Screen", "enter leave window", "⌃⌘F", Always, Menu("window.full-screen")),
        c("Close Window", "", "⇧⌘W", Always, Menu("window.close")),
        c("Quit RustyNotes", "exit", "⌘Q", Always, Menu("app.quit")),
    ]
};

fn report(state: &AppState, work: impl std::future::Future<Output = Result<(), String>> + 'static) {
    let state = *state;
    spawn_local(async move {
        if let Err(e) = work.await {
            state.notice.set(Some(notice("That didn't work", &e)));
        }
    });
}

fn set_theme(state: &AppState, name: &'static str) {
    report(state, tauri_ipc::set_theme(name));
}

fn check_for_updates(state: &AppState) {
    let state = *state;
    state.notice.set(Some(notice("Checking for updates\u{2026}", "")));
    spawn_local(async move {
        let found = match tauri_ipc::check_for_update_cmd().await {
            Ok(Some(version)) => notice(&format!("Version {version} is available"), "Update it from the toolbar"),
            Ok(None) => notice("RustyNotes is up to date", ""),
            Err(e) => notice("Could not check for updates", &e),
        };
        state.notice.set(Some(found));
    });
}

fn press_in_editor(state: &AppState, keys: &str) {
    if let Some(editor) = state.editor.get_value() {
        (editor.press)(&Press::parse(keys));
    }
}

/// Which kinds of command can do something now.
fn now(state: &AppState) -> impl Fn(When) -> bool {
    let path = state.active_file_path.get();
    let is_covered = state.inbox.is_open.get() || state.history.with(Option::is_some) || state.review.with(Option::is_some);
    let mode = state.editor_mode.get();
    let has_text = state.active_file_content.with(|note| !note.is_empty());
    let changed = path.as_ref().is_some_and(|path| {
        state.disk_conflict.get() || state.known.with(|known| known.get(path).is_some_and(|known| Known::count(known) > 0))
    });
    let has_panel = panel::has_panel(state);
    let (has_tabs, is_stacked, has_stacks) =
        state.tabs.with(|tabs| (tabs.list.len() > 1, tabs.current_stack().is_some(), !tabs.stacks.is_empty()));
    let several = state.has_several_folders();
    let several_workspaces = state.workspaces.are_several();
    let in_table = state.editor.get_value().is_some_and(|editor| (editor.in_table)());
    let has_file = path.is_some();
    move |when| match when {
        When::Always => true,
        When::Note => has_file || has_text,
        When::File => has_file,
        When::Editor => !is_covered && mode != EditorMode::Preview,
        When::Source => !is_covered && matches!(mode, EditorMode::Source | EditorMode::Split),
        When::Rich => !is_covered && mode == EditorMode::Wysiwyg,
        When::Table => !is_covered && mode == EditorMode::Wysiwyg && in_table,
        When::Find => !is_covered,
        When::Changed => changed,
        When::Panel => has_panel,
        When::Tabs => has_tabs,
        When::Stacked => is_stacked,
        When::Stacks => has_stacks,
        When::SeveralFolders => several,
        When::SeveralWorkspaces => several_workspaces,
    }
}

/// The part of what was typed that names a command, if it asks for nothing but
/// commands.
pub fn only(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix(ONLY)
}

/// How well a command fits what was typed, lower being better, or `None` if it
/// doesn't. Each word must start one of the command's.
fn rank(name: &str, also: &str, typed: &str) -> Option<u8> {
    let name = name.to_lowercase();
    let starts = |text: &str, word: &str| text.split(|c: char| !c.is_alphanumeric() && c != '\'').any(|own| own.starts_with(word));
    let mut in_name = true;
    for word in typed.split_whitespace() {
        // "Theme:" and "Export…" can be typed as they are written.
        let word = word.trim_end_matches([':', '\u{2026}', '.']);
        let found = starts(&name, word);
        in_name &= found;
        if !found && !starts(also, word) {
            return None;
        }
    }
    Some(if name.starts_with(typed.trim()) { 0 } else if in_name { 1 } else { 2 })
}

/// What a row in the list does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    /// The command at this place in `COMMANDS`.
    Command(usize),
    /// Goes to the workspace with this id.
    Workspace(u32),
}

/// A command in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub pick: Pick,
    pub name: String,
    pub keys: &'static str,
}

/// The commands that match, the best first. `others` are the workspaces that can
/// be switched to.
fn matching(typed: &str, others: &[(u32, String)], can: impl Fn(When) -> bool) -> Vec<Listed> {
    let typed = typed.to_lowercase();
    let switches = others.iter().filter_map(|(id, label)| {
        let name = format!("Switch to {label}");
        Some((rank(&name, "workspace go open", &typed)?, Listed { pick: Pick::Workspace(*id), name, keys: "" }))
    });
    let commands = COMMANDS
        .iter()
        .enumerate()
        .filter(|(_, command)| can(command.when))
        .filter_map(|(index, command)| Some((rank(command.name, command.also, &typed)?, Listed { pick: Pick::Command(index), name: command.name.into(), keys: command.keys })));
    let mut found: Vec<(u8, Listed)> = switches.chain(commands).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, listed)| listed).collect()
}

/// The commands to list for what is typed in the search box, and how many more
/// there are.
pub fn search(state: &AppState, query: &str) -> (Vec<Listed>, usize) {
    // They come from the menus and shortcuts of a computer.
    if crate::phone::is_phone() {
        return (Vec::new(), 0);
    }
    let mut others = workspaces::labels(state);
    others.retain(|(id, _)| *id != state.workspaces.current());
    if let Some(typed) = only(query) {
        return (matching(typed, &others, now(state)), 0);
    }
    // One letter starts too many words.
    if query.trim().chars().count() < 2 {
        return (Vec::new(), 0);
    }
    let mut found = matching(query, &others, now(state));
    let more = found.len().saturating_sub(MOST_AMONG_NOTES);
    found.truncate(MOST_AMONG_NOTES);
    (found, more)
}

/// Close the search box, go back to the note and do it.
pub fn run(state: &AppState, pick: Pick) {
    state.show_search.set(false);
    if let Some(editor) = state.editor.get_value() {
        (editor.focus)();
    }
    let command = match pick {
        Pick::Command(index) => &COMMANDS[index],
        Pick::Workspace(id) => return workspaces::switch(state, id),
    };
    match command.run {
        Do::Run(run) => run(state),
        Do::Press => press_in_editor(state, command.keys),
        Do::Menu(id) => report(state, tauri_ipc::press_menu_item(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::GROUPS;

    fn found(typed: &str) -> Vec<&'static str> {
        names(matching(typed, &[], |_| true))
    }

    fn names(found: Vec<Listed>) -> Vec<&'static str> {
        let name = |listed: Listed| match listed.pick {
            Pick::Command(index) => COMMANDS[index].name,
            Pick::Workspace(_) => "a workspace",
        };
        found.into_iter().map(name).collect()
    }

    #[test]
    fn workspaces_are_found_by_name() {
        let others = [(3, "Book".to_owned()), (4, "Work".to_owned())];
        let found = |typed| matching(typed, &others, |_| true);
        let first = |typed| (found(typed)[0].pick, found(typed)[0].name.clone());
        assert_eq!(first("book"), (Pick::Workspace(3), "Switch to Book".into()));
        assert_eq!(first("switch to w").0, Pick::Workspace(4));
        assert_eq!(names(found("new work")), ["New Workspace…"]);
    }

    #[test]
    fn finds_by_the_start_of_words() {
        assert_eq!(found("exp wo"), ["Export Word…"]);
        assert_eq!(found("Export Word…"), ["Export Word…"]);
        assert_eq!(found("theme: dark"), ["Theme: Dark"]);
        assert_eq!(found("today's"), ["Today's Note"]);
        assert_eq!(found("preferences"), ["Settings"]);
        assert!(found("xport").is_empty());
        assert_eq!(found("").len(), COMMANDS.len());
    }

    #[test]
    fn the_name_counts_most() {
        assert_eq!(found("copy")[0], "Copy as Markdown");
        assert_eq!(found("line")[0], "Go to Line…");
        assert_eq!(found("outline"), ["Hide or Show Outline"]);
        assert_eq!(found("code")[..2], ["Code", "Code Block"]);
        // "export" is only another word for it.
        assert_eq!(found("export").last(), Some(&"Print or Save as PDF…"));
    }

    #[test]
    fn leaves_out_what_can_do_nothing() {
        assert_eq!(names(matching("heading", &[], |when| when != When::Rich)), ["Hide or Show Outline"]);
    }

    #[test]
    fn a_mark_asks_for_commands_only() {
        assert_eq!(only(" > bold"), Some(" bold"));
        assert_eq!(only("a > b"), None);
    }

    #[test]
    fn names_are_different() {
        let mut names: Vec<_> = COMMANDS.iter().map(|command| command.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
    }

    fn listed_keys() -> Vec<&'static str> {
        GROUPS.iter().flat_map(|group| group.shortcuts).flat_map(|shortcut| shortcut.keys).copied().collect()
    }

    #[test]
    fn keys_are_real() {
        let listed = listed_keys();
        for command in COMMANDS {
            let is_heading = command.name.starts_with("Heading");
            assert!(command.keys.is_empty() || is_heading || listed.contains(&command.keys), "{}", command.name);
            assert!(!matches!(command.run, Do::Press) || !command.keys.is_empty(), "{}", command.name);
        }
    }

    /// A new shortcut needs a command, or a reason here not to have one.
    #[test]
    fn shortcuts_have_commands() {
        let without = [
            "Hide RustyNotes", "Hide other apps", // The system's own.
            "Open a file in a new tab", "Open all notes of a folder in a stack", "Search notes, or run a command by its name", // The list itself.
            "Switch to another workspace, by its place in the list", // Each is in the list by its name.
            "Next match in your notes", "Previous match in your notes", // They go through the list.
        ];
        for group in GROUPS.iter().filter(|group| ["General", "Editor modes", "Folder window"].contains(&group.title)) {
            for shortcut in group.shortcuts.iter().filter(|shortcut| !without.contains(&shortcut.action)) {
                let has_command = COMMANDS.iter().any(|command| shortcut.keys.contains(&command.keys));
                assert!(has_command, "{}", shortcut.action);
            }
        }
    }
}
