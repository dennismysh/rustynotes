//! Pictures that quick capture has taken but not saved yet, and those of
//! captures that were deleted, in folders of the app's own.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustynotes_common::clip::Picture;

/// How long the pictures of deleted captures can still be put back.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn dir(name: &str) -> Option<PathBuf> {
    // As in `history.rs`.
    let data = if cfg!(test) { std::env::temp_dir().join("rustynotes-tests") } else { crate::paths::data_local_dir()? };
    Some(data.join("rustynotes").join(name))
}

pub fn drafts() -> Option<PathBuf> {
    dir("capture-drafts")
}

fn write(folder: Option<PathBuf>, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let folder = folder.ok_or("There is no place for the picture")?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(format!("{}.{extension}", uuid::Uuid::new_v4()));
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Keep a picture until it is saved. `name` is that of its file, without the
/// ending, or blank.
pub fn draft(name: &str, extension: &str, bytes: &[u8]) -> Result<Picture, String> {
    let path = write(drafts(), extension, bytes)?;
    Ok(Picture { path: path.display().to_string(), name: name.to_owned() })
}

pub fn is_draft(path: &Path) -> bool {
    path.parent().is_some_and(|folder| drafts().as_deref() == Some(folder))
}

pub fn forget(path: &Path) {
    if is_draft(path) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(desktop)]
/// Forget all pictures but these.
pub fn keep_only(paths: &[String]) {
    for file in drafts().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
        let path = file.path();
        if !paths.iter().any(|kept| Path::new(kept) == path) {
            forget(&path);
        }
    }
}

/// Copy the picture of a capture that is being deleted, so that it can be put
/// back. Returns where to.
pub fn keep_deleted(path: &Path) -> Result<PathBuf, String> {
    let folder = dir("deleted-pictures");
    let is_old = |file: &fs::DirEntry| {
        let time = file.metadata().and_then(|file| file.modified()).ok();
        time.and_then(|time| time.elapsed().ok()).is_some_and(|age| age > KEPT)
    };
    let files = folder.as_ref().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    for file in files.filter(is_old) {
        let _ = fs::remove_file(file.path());
    }
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    write(folder, &extension, &fs::read(path).map_err(|e| e.to_string())?)
}
