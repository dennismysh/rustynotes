pub use rustynotes_common::{FileNode, WriteOutcome};

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Path not found: {0}")]
    NotFound(String),
}

pub fn read_file_content(path: &Path) -> Result<String, FsError> {
    if !path.exists() {
        return Err(FsError::NotFound(path.display().to_string()));
    }
    Ok(std::fs::read_to_string(path)?)
}

/// Write `content` to `path`. When `expected` is given and the file holds
/// anything else, another program changed it: report a conflict and leave the
/// file alone. A file that no longer exists is simply recreated.
pub fn write_file_content(
    path: &Path,
    content: &str,
    expected: Option<&str>,
) -> Result<WriteOutcome, FsError> {
    if let Some(expected) = expected {
        match std::fs::read(path) {
            Ok(current) if current != expected.as_bytes() => return Ok(WriteOutcome::Conflict),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    std::fs::write(path, content)?;
    Ok(WriteOutcome::Saved)
}

/// The notes under `path`, folders first. Folders without any notes are left
/// out unless `with_empty`, and so are the ones that hold installed packages or build output:
/// `node_modules`, and folders marked with a `CACHEDIR.TAG` file
/// (https://bford.info/cachedir/), as Cargo's `target` is.
pub fn list_directory(path: &Path, with_empty: bool) -> Result<Vec<FileNode>, FsError> {
    if !path.exists() {
        return Err(FsError::NotFound(path.display().to_string()));
    }
    let mut entries: Vec<FileNode> = Vec::new();
    for entry in std::fs::read_dir(path)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_ignored(&name) {
            continue;
        }
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        let children = if is_dir {
            let dir = entry.path();
            if dir.join("CACHEDIR.TAG").exists() {
                continue;
            }
            // A folder that can't be read is left out like an empty one.
            let children = list_directory(&dir, with_empty).unwrap_or_default();
            if children.is_empty() && !with_empty {
                continue;
            }
            Some(children)
        } else if name.ends_with(".md") {
            None
        } else {
            continue;
        };
        entries.push(FileNode {
            name,
            path: entry.path().display().to_string(),
            is_dir,
            children,
        });
    }

    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(entries)
}

/// Whether the file list leaves out everything with this name.
pub fn is_ignored(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// Every note under `folder`, the ones closest to the top first. Leaves out
/// what the file list leaves out, so nothing hidden turns up.
pub fn notes_in(folder: &Path, depth: usize) -> Vec<PathBuf> {
    let shown = |entry: &walkdir::DirEntry| {
        entry.depth() == 0
            || !is_ignored(&entry.file_name().to_string_lossy())
                && !(entry.file_type().is_dir() && entry.path().join("CACHEDIR.TAG").exists())
    };
    let mut notes: Vec<PathBuf> = walkdir::WalkDir::new(folder)
        .max_depth(depth)
        .into_iter()
        .filter_entry(shown)
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && entry.path().extension().is_some_and(|e| e == "md"))
        .map(walkdir::DirEntry::into_path)
        .collect();
    notes.sort_by_cached_key(|path| (path.components().count(), path.clone()));
    notes
}

/// Every note under `folders`, the ones closest to the top of theirs first.
pub fn notes_in_all(folders: &[String]) -> Vec<PathBuf> {
    let mut notes = Vec::new();
    for folder in folders.iter().map(Path::new) {
        let top = folder.components().count();
        notes.extend(notes_in(folder, usize::MAX).into_iter().map(|path| (path.components().count() - top, path)));
    }
    notes.sort_by_key(|(depth, _)| *depth);
    notes.into_iter().map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup_test_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();

        fs::create_dir_all(base.join("subfolder")).unwrap();
        fs::write(base.join("hello.md"), "# Hello\nWorld").unwrap();
        fs::write(base.join("notes.md"), "Some notes").unwrap();
        fs::write(base.join("subfolder/nested.md"), "Nested content").unwrap();
        fs::write(base.join("readme.txt"), "not markdown").unwrap();
        fs::write(base.join(".hidden"), "hidden file").unwrap();

        dir
    }

    #[test]
    fn empty_folders_are_listed_if_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        assert!(list_directory(dir.path(), false).unwrap().is_empty());
        let found = list_directory(dir.path(), true).unwrap();
        assert_eq!((found[0].name.as_str(), found[0].children.as_ref().unwrap()[0].name.as_str()), ("a", "b"));
    }

    #[test]
    fn test_read_file_content() {
        let dir = setup_test_dir();
        let content = read_file_content(&dir.path().join("hello.md")).unwrap();
        assert_eq!(content, "# Hello\nWorld");
    }

    #[test]
    fn test_read_file_not_found() {
        let result = read_file_content(Path::new("/nonexistent/file.md"));
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), FsError::NotFound(_)));
    }

    #[test]
    fn test_write_file_content() {
        let dir = setup_test_dir();
        let path = dir.path().join("new.md");
        write_file_content(&path, "New content", None).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "New content");
    }

    #[test]
    fn test_write_when_disk_matches_expected() {
        let dir = setup_test_dir();
        let path = dir.path().join("notes.md");
        let outcome = write_file_content(&path, "Edited", Some("Some notes")).unwrap();
        assert_eq!(outcome, WriteOutcome::Saved);
        assert_eq!(fs::read_to_string(&path).unwrap(), "Edited");
    }

    #[test]
    fn test_write_refuses_to_clobber_external_change() {
        let dir = setup_test_dir();
        let path = dir.path().join("notes.md");
        fs::write(&path, "Changed elsewhere").unwrap();
        let outcome = write_file_content(&path, "Edited", Some("Some notes")).unwrap();
        assert_eq!(outcome, WriteOutcome::Conflict);
        assert_eq!(fs::read_to_string(&path).unwrap(), "Changed elsewhere");
    }

    #[test]
    fn test_write_recreates_deleted_file() {
        let dir = setup_test_dir();
        let path = dir.path().join("notes.md");
        fs::remove_file(&path).unwrap();
        let outcome = write_file_content(&path, "Edited", Some("Some notes")).unwrap();
        assert_eq!(outcome, WriteOutcome::Saved);
        assert_eq!(fs::read_to_string(&path).unwrap(), "Edited");
    }

    #[test]
    fn test_list_directory() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path(), false).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "subfolder");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "hello.md");
        assert_eq!(entries[2].name, "notes.md");
    }

    #[test]
    fn test_list_directory_skips_hidden() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path(), false).unwrap();
        assert!(!entries.iter().any(|e| e.name.starts_with('.')));
    }

    #[test]
    fn test_list_directory_only_markdown_files() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path(), false).unwrap();
        for entry in &entries {
            if !entry.is_dir {
                assert!(entry.name.ends_with(".md"));
            }
        }
    }

    #[test]
    fn test_list_directory_nested() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path(), false).unwrap();
        let subfolder = &entries[0];
        let children = subfolder.children.as_ref().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name, "nested.md");
    }

    #[test]
    fn notes_of_several_folders_are_mixed_by_depth() {
        let (one, two) = (setup_test_dir(), setup_test_dir());
        let folders = [&one, &two].map(|dir| dir.path().display().to_string());
        let names: Vec<_> = notes_in_all(&folders).iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["hello.md", "notes.md", "hello.md", "notes.md", "nested.md", "nested.md"]);
    }

    #[test]
    fn test_list_directory_leaves_out_folders_without_notes() {
        let dir = setup_test_dir();
        let base = dir.path();
        fs::create_dir_all(base.join("empty/inside")).unwrap();
        fs::create_dir_all(base.join("node_modules/pkg")).unwrap();
        fs::write(base.join("node_modules/pkg/README.md"), "").unwrap();
        fs::create_dir_all(base.join("target/doc")).unwrap();
        fs::write(base.join("target/CACHEDIR.TAG"), "").unwrap();
        fs::write(base.join("target/doc/notes.md"), "").unwrap();
        let names: Vec<_> = list_directory(base, false).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["subfolder", "hello.md", "notes.md"]);
    }
}
