//! Renaming notes, and deleting them in a way that can be undone for a while.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustynotes_common::{DeletedNote, Renamed};

use crate::commands::fs::checked_name;
use crate::markdown_parser::{with_links_at, Link};
use crate::note_links::Notes;
use crate::{history, images};

/// How long a deleted note can still be put back.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

// ---- Renaming ----

/// Call the note at `path` something else. The links to it in the notes under
/// `folders` change with it, and so does its first line if that is its name.
#[tauri::command(async)]
pub fn rename_note(path: String, name: String, folders: Vec<String>) -> Result<Renamed, String> {
    let name = checked_name(&name)?;
    if name.is_empty() {
        return Err("Type a name for the note".into());
    }
    let old = Path::new(&path);
    let new = old.with_file_name(format!("{name}.md"));
    let notes = Notes::in_folders(&folders);
    let relink = |from: &Path, text: &str| with_links_at(text, |link| (notes.target(from, link)? == old).then(|| renamed(link, name)));

    let mut linking = Vec::new();
    for from in notes.mentioning(old) {
        // A note that can't be read has no links.
        let Ok(text) = fs::read_to_string(&from) else { continue };
        let mut has_wikilink = false;
        let after = with_links_at(&text, |link| {
            let is_it = notes.target(&from, link)? == old;
            has_wikilink |= is_it && link.is_wikilink;
            is_it.then(|| renamed(link, name))
        });
        if has_wikilink && name.contains(['#', '|', '[', ']']) {
            return Err("Other notes link to this one, so its name can't have # | [ or ] in it".into());
        }
        if after != text && from != old {
            linking.push(from);
        }
    }

    history::rename(old, &new).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => format!("There is a note called {name} there already"),
        io::ErrorKind::NotFound => "This note isn't there any more".into(),
        _ => format!("Could not rename it: {e}"),
    })?;
    let change = |path: &Path, change: &dyn Fn(&str) -> String| {
        history::edit(path, |text| Some(change(text)).filter(|new| new != text).map(|new| (new, ())))
    };
    let missed = linking.iter().filter(|from| change(from, &|text| relink(from, text)).is_err()).count();
    let heading = format!("# {}", old.file_stem().unwrap_or_default().to_string_lossy());
    let own = change(&new, &|text| {
        let text = relink(old, text);
        match text.strip_prefix(&heading) {
            Some(rest) if rest.is_empty() || rest.starts_with(['\n', '\r']) => format!("# {name}{rest}"),
            _ => text,
        }
    });
    if let Err(e) = own {
        eprintln!("rename: {e}");
    }
    let note = history::open(&new).map_err(|e| e.to_string())?;
    Ok(Renamed { path: new.to_string_lossy().into_owned(), note, missed })
}

/// What to write for `link` once its note is called `name`.
fn renamed(link: &Link, name: &str) -> String {
    let (path, part) = link.target.split_once('#').map_or((link.target.as_str(), None), |(path, part)| (path, Some(part)));
    let (folder, file) = path.rfind('/').map_or(("", path), |at| path.split_at(at + 1));
    let ending = if file.to_lowercase().ends_with(".md") { ".md" } else { "" };
    let write = |text: &str| if link.is_wikilink { text.to_owned() } else { images::escaped(text) };
    let part = part.map(|part| format!("#{}", write(part))).unwrap_or_default();
    format!("{}{part}", write(&format!("{folder}{name}{ending}")))
}

// ---- Deleting ----

/// Each deleted note has a folder in here that is named after the time. It
/// holds the note under its own name, and its old path.
fn trash() -> Option<PathBuf> {
    // As in `history.rs`.
    let data = if cfg!(test) { std::env::temp_dir().join("rustynotes-tests") } else { crate::paths::data_local_dir()? };
    Some(data.join("rustynotes/deleted-notes"))
}

const PATH: &str = "path";
const NOTE: &str = "note";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

/// Copied, as the notes can be on another disk than what is the app's own.
fn delete(trash: &Path, note: &Path, now: u64) -> io::Result<()> {
    fs::create_dir_all(trash)?;
    let mut time = now;
    let folder = loop {
        let folder = trash.join(time.to_string());
        match fs::create_dir(&folder) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => time += 1,
            made => break made.map(|()| folder)?,
        }
    };
    let result = fs::copy(note, folder.join(NOTE))
        .and_then(|_| fs::write(folder.join(PATH), note.to_string_lossy().as_bytes()))
        .and_then(|()| fs::remove_file(note));
    if result.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    result
}

/// The newest first. The ones that are too old are gone for good after this.
fn deleted(trash: &Path, now: u64) -> Vec<DeletedNote> {
    let mut notes = Vec::new();
    for folder in fs::read_dir(trash).into_iter().flatten().flatten() {
        let Some(time) = folder.file_name().to_str().and_then(|name| name.parse::<u64>().ok()) else { continue };
        if u128::from(now.saturating_sub(time)) > KEPT.as_millis() {
            let _ = fs::remove_dir_all(folder.path());
        } else if let Ok(path) = fs::read_to_string(folder.path().join(PATH)) {
            let name = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            notes.push(DeletedNote { time, name });
        }
    }
    notes.sort_by_key(|note| std::cmp::Reverse(note.time));
    notes
}

/// Put a deleted note back where it was, or else in the first of `folders`,
/// under a name that is free. Returns its path.
fn put_back(trash: &Path, time: u64, folders: &[String]) -> io::Result<PathBuf> {
    let folder = trash.join(time.to_string());
    let old = PathBuf::from(fs::read_to_string(folder.join(PATH))?);
    let bytes = fs::read(folder.join(NOTE))?;
    let own = old.parent().filter(|own| folders.iter().any(|folder| own.starts_with(folder)));
    let home = own.or(folders.first().map(Path::new)).ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(home)?;
    let name = old.file_stem().unwrap_or_default().to_string_lossy();
    let names = std::iter::once(format!("{name}.md")).chain((2..).map(|n| format!("{name} {n}.md")));
    for path in names.map(|name| home.join(name)) {
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                if let Err(e) = io::Write::write_all(&mut file, &bytes) {
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                let _ = fs::remove_dir_all(&folder);
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[tauri::command(async)]
pub fn delete_note(path: String) -> Result<(), String> {
    let trash = trash().ok_or("There is no place to keep deleted notes")?;
    delete(&trash, Path::new(&path), now()).map_err(|e| format!("Could not delete it: {e}"))
}

#[tauri::command(async)]
pub fn deleted_notes() -> Vec<DeletedNote> {
    trash().map(|trash| deleted(&trash, now())).unwrap_or_default()
}

#[tauri::command(async)]
pub fn put_back_note(time: u64, folders: Vec<String>) -> Result<String, String> {
    let trash = trash().ok_or("There are no deleted notes")?;
    let path = put_back(&trash, time, &folders).map_err(|e| format!("Could not put it back: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    #[test]
    fn links_follow_a_renamed_note() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("x")).unwrap();
        let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
        write("Old Trip.md", "# Old Trip\n\nSee [[Old Trip#Day 1]].\n");
        write("a.md", "[[old trip|this]] ü [[Old Trip.md]] and [that](Old%20Trip.md#day \"T\"), `[[Old Trip]]`, [[Old Trips]]\n\n| a |\n|---|\n| [[Old Trip\\|x]] |\n");
        write("x/b.md", "[up](<../Old Trip.md>) [web](https://a.b/Old%20Trip.md)");
        write("Old Trips.md", "");
        write("Rome.md", "");
        let folders = vec![root.display().to_string()];
        let rename = |from: &str, to: &str| rename_note(root.join(from).display().to_string(), to.into(), folders.clone());

        for name in ["Rome", "", "a/b", ".x", "C#"] {
            assert!(rename("Old Trip.md", name).is_err(), "{name}");
        }
        let done = rename("Old Trip.md", " New (1) ").unwrap();
        assert_eq!(done.path, root.join("New (1).md").display().to_string());
        assert_eq!((done.note.content.as_str(), done.note.before, done.missed), ("# New (1)\n\nSee [[New (1)#Day 1]].\n", None, 0));
        assert!(!root.join("Old Trip.md").exists());
        assert_eq!(
            read(root, "a.md"),
            "[[New (1)|this]] ü [[New (1).md]] and [that](New%20%281%29.md#day \"T\"), `[[Old Trip]]`, [[Old Trips]]\n\n| a |\n|---|\n| [[New (1)\\|x]] |\n"
        );
        assert_eq!(read(root, "x/b.md"), "[up](../New%20%281%29.md) [web](https://a.b/Old%20Trip.md)");
        // Its history came along.
        assert!(history::list(&root.join("New (1).md")).len() > 1);

        rename("Rome.md", "rome").unwrap();
        assert!(root.join("rome.md").exists() && !root.join("Rome.md").exists());
        rename("rome.md", "C#").unwrap();
        assert!(rename("gone.md", "x").is_err());
    }

    #[test]
    fn deleted_notes_can_be_put_back_for_a_month() {
        let dir = tempfile::tempdir().unwrap();
        let (trash, notes) = (dir.path().join("trash"), dir.path().join("notes"));
        let day = 24 * 60 * 60 * 1000;
        let folders = vec![notes.display().to_string()];
        fs::create_dir_all(notes.join("x")).unwrap();
        fs::write(notes.join("x/a.md"), "one").unwrap();
        delete(&trash, &notes.join("x/a.md"), 5).unwrap();
        fs::write(notes.join("b.md"), "two").unwrap();
        delete(&trash, &notes.join("b.md"), 5).unwrap();
        assert!(delete(&trash, &notes.join("gone.md"), 7).is_err());
        let names = |now| deleted(&trash, now).into_iter().map(|note| (note.time, note.name)).collect::<Vec<_>>();
        assert_eq!(names(day), [(6, "b".into()), (5, "a".into())]);

        // The folder can be gone, and the name taken.
        fs::remove_dir(notes.join("x")).unwrap();
        assert_eq!(put_back(&trash, 5, &folders).unwrap(), notes.join("x/a.md"));
        fs::write(notes.join("b.md"), "new").unwrap();
        assert_eq!(put_back(&trash, 6, &folders).unwrap(), notes.join("b 2.md"));
        assert_eq!((read(&notes, "x/a.md"), read(&notes, "b.md"), read(&notes, "b 2.md")), ("one".into(), "new".into(), "two".into()));
        assert!(names(day).is_empty() && put_back(&trash, 5, &folders).is_err());

        delete(&trash, &notes.join("b.md"), 9).unwrap();
        // The app's folder moved.
        let other = dir.path().join("other").display().to_string();
        assert_eq!(put_back(&trash, 9, &[other.clone()]).unwrap(), Path::new(&other).join("b.md"));
        delete(&trash, &notes.join("b 2.md"), 9).unwrap();
        assert!(names(31 * day).is_empty() && !trash.join("9").exists());
    }
}
