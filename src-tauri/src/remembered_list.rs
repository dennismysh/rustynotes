//! The list of notes in the folder that was open last, kept on disk so that the
//! window can open with it. It is only for show until the folder itself has
//! been read, so losing it does no harm.

use rustynotes_common::{AppConfig, FileNode, RememberedList};
use std::path::{Path, PathBuf};

fn path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("rustynotes").join("file-list.json"))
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
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, json)
}

pub fn forget() {
    if let Some(path) = path() {
        let _ = std::fs::remove_file(path);
    }
}

/// A script that gives the page the config and the remembered list before it
/// starts, so that it doesn't have to ask and wait for them. The page checks
/// that the list is for the right folder.
pub fn start_script(config: &AppConfig) -> String {
    let folder_exists = config.recent_folders.first().is_some_and(|f| Path::new(f).is_dir());
    let list = folder_exists
        .then(path)
        .flatten()
        .and_then(|path| std::fs::read_to_string(path).ok());
    script(config, list.as_deref())
}

/// Both are JSON inside a string: the page parses that faster than objects,
/// and a damaged file can't be anything but text.
fn script(config: &AppConfig, list: Option<&str>) -> String {
    let string = |text: &str| serde_json::Value::from(text).to_string();
    let config = serde_json::to_string(config).unwrap_or_default();
    format!(
        "window.__RUSTYNOTES_START__ = {{ config: {}, list: {} }};",
        string(&config),
        string(list.unwrap_or_default()),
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
        let script = script(&AppConfig::default(), Some("\"}; alert(1)\n"));
        assert!(script.ends_with(r#"list: "\"}; alert(1)\n" };"#), "{script}");
    }
}
