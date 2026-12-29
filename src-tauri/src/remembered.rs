//! What the main window showed last, kept on disk so that it can open with the
//! same: the list of notes in its folder, and which note was open. The list is
//! only for show until the folder itself has been read. Losing either does no
//! harm.

use rustynotes_common::{AppConfig, FileNode, RememberedList, StartNote};
use std::path::{Path, PathBuf};

fn dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("rustynotes"))
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("file-list.json"))
}

/// Holds just the path of the note.
fn note_path() -> Option<PathBuf> {
    Some(dir()?.join("last-note"))
}

pub fn save_note(note: &str) {
    let Some(path) = note_path() else { return };
    if let Err(e) = write(&path, note.as_bytes()) {
        eprintln!("remember the open note: {e}");
    }
}

pub fn save(folder: String, notes: Vec<FileNode>) {
    let Some(path) = path() else { return };
    if let Err(e) = save_to(&path, &RememberedList { folder, notes }) {
        eprintln!("remember the list of notes: {e}");
    }
}

fn save_to(path: &Path, list: &RememberedList) -> std::io::Result<()> {
    let json = serde_json::to_vec(list)?;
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

pub fn forget() {
    for path in [path(), note_path()].into_iter().flatten() {
        let _ = std::fs::remove_file(path);
    }
}

/// The last note as it is on disk now, if it is in `folder` and can be read.
fn read_note(folder: &str, path: String) -> Option<StartNote> {
    if !Path::new(&path).starts_with(folder) {
        return None;
    }
    let content = std::fs::read_to_string(&path).ok()?;
    Some(StartNote { path, content })
}

/// A script that gives the page the config, the remembered list and the last
/// note before it starts, so that it doesn't have to ask and wait for them. The page checks
/// that the list is for the right folder.
pub fn start_script(config: &AppConfig) -> String {
    let read = |path: Option<PathBuf>| std::fs::read_to_string(path?).ok();
    let folder = config.recent_folders.first().filter(|f| Path::new(f).is_dir());
    let list = folder.and_then(|_| read(path()));
    let note = folder.and_then(|folder| read_note(folder, read(note_path())?));
    script(config, list.as_deref(), note.as_ref())
}

/// All are JSON inside a string: the page parses that faster than objects, and
/// neither a damaged file nor what a note says can be anything but text.
fn script(config: &AppConfig, list: Option<&str>, note: Option<&StartNote>) -> String {
    let string = |text: &str| serde_json::Value::from(text).to_string();
    let config = serde_json::to_string(config).unwrap_or_default();
    let note = note.and_then(|note| serde_json::to_string(note).ok()).unwrap_or_default();
    format!(
        "window.__RUSTYNOTES_START__ = {{ config: {}, list: {}, note: {} }};",
        string(&config),
        string(list.unwrap_or_default()),
        string(&note),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let list = RememberedList { folder: folder.into(), notes: vec![note] };
            save_to(&path, &list).unwrap();
            let saved = std::fs::read_to_string(&path).unwrap();
            assert_eq!(serde_json::from_str::<RememberedList>(&saved).unwrap(), list);
        }
    }

    #[test]
    fn a_damaged_list_stays_text() {
        let script = script(&AppConfig::default(), Some("\"}; alert(1)\n"), None);
        assert!(script.ends_with(r#"list: "\"}; alert(1)\n", note: "" };"#), "{script}");
    }

    #[test]
    fn the_last_note_is_read_only_from_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notes");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("a.md"), "now").unwrap();
        std::fs::write(dir.path().join("notes 2.md"), "elsewhere").unwrap();
        let folder = root.to_str().unwrap();
        let read = |path: &Path| read_note(folder, path.to_str().unwrap().into());
        assert_eq!(read(&root.join("a.md")).unwrap().content, "now");
        assert_eq!(read(&root.join("gone.md")), None);
        assert_eq!(read(&dir.path().join("notes 2.md")), None);
    }
}
