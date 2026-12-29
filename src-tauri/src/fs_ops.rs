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
/// out, and so are the ones that hold installed packages or build output:
/// `node_modules`, and folders marked with a `CACHEDIR.TAG` file
/// (https://bford.info/cachedir/), as Cargo's `target` is.
pub fn list_directory(path: &Path) -> Result<Vec<FileNode>, FsError> {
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
            let children = list_directory(&dir).unwrap_or_default();
            if children.is_empty() {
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

/// Find a markdown file by name (without .md extension) in a directory tree.
pub fn find_file_by_name(root: &Path, name: &str) -> Option<PathBuf> {
    let target = if name.ends_with(".md") {
        name.to_string()
    } else {
        format!("{}.md", name)
    };

    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if entry.file_type().is_file() {
            if let Some(file_name) = entry.path().file_name() {
                if file_name.to_string_lossy().eq_ignore_ascii_case(&target) {
                    return Some(entry.path().to_path_buf());
                }
            }
        }
    }
    None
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
        let entries = list_directory(dir.path()).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "subfolder");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].name, "hello.md");
        assert_eq!(entries[2].name, "notes.md");
    }

    #[test]
    fn test_list_directory_skips_hidden() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path()).unwrap();
        assert!(!entries.iter().any(|e| e.name.starts_with('.')));
    }

    #[test]
    fn test_list_directory_only_markdown_files() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path()).unwrap();
        for entry in &entries {
            if !entry.is_dir {
                assert!(entry.name.ends_with(".md"));
            }
        }
    }

    #[test]
    fn test_list_directory_nested() {
        let dir = setup_test_dir();
        let entries = list_directory(dir.path()).unwrap();
        let subfolder = &entries[0];
        let children = subfolder.children.as_ref().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name, "nested.md");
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
        let names: Vec<_> = list_directory(base).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["subfolder", "hello.md", "notes.md"]);
    }

    #[test]
    fn test_find_file_by_name() {
        let dir = setup_test_dir();
        let result = find_file_by_name(dir.path(), "hello");
        assert!(result.is_some());
        assert!(result.unwrap().ends_with("hello.md"));
    }

    #[test]
    fn test_find_file_by_name_nested() {
        let dir = setup_test_dir();
        let result = find_file_by_name(dir.path(), "nested");
        assert!(result.is_some());
    }

    #[test]
    fn test_find_file_by_name_not_found() {
        let dir = setup_test_dir();
        let result = find_file_by_name(dir.path(), "nonexistent");
        assert!(result.is_none());
    }
}
