//! What the main window showed last, kept on disk so that it can open with the
//! same: the list of notes in its folders, and which note was open. The list is
//! only for show until the folders themselves have been read. Losing either does no
//! harm.

use rustynotes_common::folders::{self, OpenFolder};
use rustynotes_common::{AppConfig, FolderNotes, StartNote, TabStack};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::history;

fn dir() -> Option<PathBuf> {
    Some(crate::paths::cache_dir()?.join("rustynotes"))
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("file-list.json"))
}

/// Holds a `LastNote`, or from older versions just the path of the note.
fn note_path() -> Option<PathBuf> {
    Some(dir()?.join("last-note"))
}

#[derive(Serialize, Deserialize, Default)]
struct LastNote {
    note: String,
    /// The notes in all the tabs.
    tabs: Vec<String>,
    /// Older versions have none.
    #[serde(default)]
    stacks: Vec<TabStack>,
}

fn last_note(saved: String) -> LastNote {
    serde_json::from_str(&saved).unwrap_or(LastNote { note: saved, ..LastNote::default() })
}

pub fn save_note(note: String, tabs: Vec<String>, stacks: Vec<TabStack>) {
    save_last(&LastNote { note, tabs, stacks });
}

fn save_last(last: &LastNote) {
    let Some(path) = note_path() else { return };
    let json = serde_json::to_vec(last).unwrap_or_default();
    if let Err(e) = write(&path, &json) {
        eprintln!("remember the open note: {e}");
    }
}

#[cfg(desktop)]
/// Start with this note, in a tab beside the ones of last time.
pub fn open_note_next(note: String) {
    let saved = note_path().and_then(|path| std::fs::read_to_string(path).ok());
    save_last(&LastNote { note, ..saved.map(last_note).unwrap_or_default() });
}

pub fn save(lists: &[FolderNotes]) {
    let Some(path) = path() else { return };
    if let Err(e) = save_to(&path, lists) {
        eprintln!("remember the list of notes: {e}");
    }
}

fn save_to(path: &Path, lists: &[FolderNotes]) -> std::io::Result<()> {
    let json = serde_json::to_vec(lists)?;
    // Mostly nothing changed since the last start.
    if std::fs::read(path).is_ok_and(|old| old == json) {
        return Ok(());
    }
    write(path, &json)
}

fn write(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
}

#[cfg(desktop)]
pub fn forget() {
    for path in [path(), note_path()].into_iter().flatten() {
        let _ = std::fs::remove_file(path);
    }
}

/// The last note as it is on disk now, if it is in one of `folders` and can be read.
/// If it can't, the first of its tabs that can.
fn read_note(folders: &[OpenFolder], last: LastNote) -> Option<StartNote> {
    let is_in_one = |path: &String| folders::holding(folders, path).is_some();
    let LastNote { note, mut tabs, stacks } = last;
    tabs.retain(|tab| is_in_one(tab) && Path::new(tab).is_file());
    let mut paths = std::iter::once(&note).chain(&tabs).filter(|path| is_in_one(path));
    let (path, content) = paths.find_map(|path| Some((path.clone(), std::fs::read_to_string(path).ok()?)))?;
    Some(StartNote { path, content, tabs, stacks, before: None })
}

/// A script that gives the page the config, the workspaces, the remembered lists and the last
/// note before it starts, so that it doesn't have to ask and wait for them. The page checks
/// that the lists are for the right folders.
pub fn start_script(config: &AppConfig) -> String {
    let read = |path: Option<PathBuf>| std::fs::read_to_string(path?).ok();
    let mut folders = config.open_folders();
    folders.retain(|folder| Path::new(&folder.path).is_dir());
    let lists = read(path()).filter(|_| !folders.is_empty());
    let mut note = read(note_path()).and_then(|saved| read_note(&folders, last_note(saved)));
    if let Some(note) = &mut note {
        if let Ok(opened) = history::open(Path::new(&note.path)) {
            (note.content, note.before) = (opened.content, opened.before);
        }
    }
    script(config, crate::workspaces::saved().as_deref(), lists.as_deref(), note.as_ref())
}

/// All are JSON inside a string: the page parses that faster than objects, and
/// neither a damaged file nor what a note says can be anything but text.
fn script(config: &AppConfig, workspaces: Option<&str>, lists: Option<&str>, note: Option<&StartNote>) -> String {
    let string = |text: &str| serde_json::Value::from(text).to_string();
    let config = serde_json::to_string(config).unwrap_or_default();
    let note = note.and_then(|note| serde_json::to_string(note).ok()).unwrap_or_default();
    format!(
        "window.__RUSTYNOTES_START__ = {{ config: {}, workspaces: {}, lists: {}, note: {} }};",
        string(&config),
        string(workspaces.unwrap_or_default()),
        string(lists.unwrap_or_default()),
        string(&note),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::FileNode;

    #[test]
    fn the_list_is_the_last_one_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rustynotes/file-list.json");
        for folder in ["/one", "/two"] {
            let note = FileNode {
                name: "a.md".into(),
                path: format!("{folder}/a.md"),
                is_dir: false,
                children: None,
            };
            let lists = [FolderNotes { folder: folder.into(), notes: vec![note], missing: false }];
            save_to(&path, &lists).unwrap();
            let saved = std::fs::read_to_string(&path).unwrap();
            assert_eq!(serde_json::from_str::<Vec<FolderNotes>>(&saved).unwrap(), lists);
        }
    }

    #[test]
    fn a_damaged_list_stays_text() {
        let script = script(&AppConfig::default(), None, Some("\"}; alert(1)\n"), None);
        assert!(script.ends_with(r#"lists: "\"}; alert(1)\n", note: "" };"#), "{script}");
    }

    #[test]
    fn the_last_note_is_read_only_from_the_open_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notes");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("a.md"), "now").unwrap();
        std::fs::write(dir.path().join("notes 2.md"), "elsewhere").unwrap();
        let folders = [OpenFolder::new("/gone"), OpenFolder::new(root.to_str().unwrap())];
        let read = |path: &Path| read_note(&folders, last_note(path.to_str().unwrap().into()));
        assert_eq!(read(&root.join("a.md")).unwrap().content, "now");
        assert_eq!(read(&root.join("gone.md")), None);
        assert_eq!(read(&dir.path().join("notes 2.md")), None);

        // As it is saved now, with a note that has gone since.
        let paths = ["gone.md", "a.md"].map(|name| root.join(name).to_str().unwrap().to_owned());
        let saved = serde_json::to_string(&LastNote { note: paths[0].clone(), tabs: paths.to_vec(), stacks: Vec::new() }).unwrap();
        let note = read_note(&folders, last_note(saved)).unwrap();
        assert_eq!((note.path, note.tabs), (paths[1].clone(), vec![paths[1].clone()]));

        // From before there were stacks.
        let saved = serde_json::json!({ "note": paths[1], "tabs": [paths[1]] }).to_string();
        assert_eq!(last_note(saved).tabs, [paths[1].clone()]);
    }
}
