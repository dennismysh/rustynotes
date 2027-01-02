//! The workspaces on disk, next to the config. The page decides what is in them.

use rustynotes_common::workspaces::Workspaces;
use std::path::{Path, PathBuf};

fn path() -> PathBuf {
    crate::config::config_dir().join("workspaces.json")
}

/// As they were saved, for the page to read.
pub fn saved() -> Option<String> {
    std::fs::read_to_string(path()).ok()
}

#[tauri::command]
pub fn save_workspaces(workspaces: Workspaces) -> Result<(), String> {
    save_to(&path(), &workspaces).map_err(|e| format!("Could not save the workspaces: {e}"))
}

fn save_to(path: &Path, workspaces: &Workspaces) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A half-written file would lose all of them.
    let new = path.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(workspaces)?)?;
    std::fs::rename(new, path)
}

/// Which of these notes are still there.
#[tauri::command(async)]
pub fn notes_there(mut paths: Vec<String>) -> Vec<String> {
    paths.retain(|path| Path::new(path).is_file());
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_over_the_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rustynotes/workspaces.json");
        let mut all = Workspaces::default();
        for name in ["Work", "Home"] {
            all.add(name, Vec::new());
            save_to(&path, &all).unwrap();
            assert_eq!(Workspaces::read(&std::fs::read_to_string(&path).unwrap()), all);
        }
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }
}
