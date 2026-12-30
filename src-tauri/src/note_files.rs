//! Renaming notes, and deleting them in a way that can be undone for a while.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustynotes_common::{DeletedNote, Renamed};

use crate::commands::fs::checked_name;
use crate::fs_ops::is_ignored;
use crate::markdown_parser::{references, with_images_at, with_links_at, Link};
use crate::note_links::{beside, Notes};
use crate::{history, images};

/// How long a deleted note can still be put back.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

// ---- Renaming ----

/// Call the note at `path` something else, and put it in `folder` if that is
/// given. The links to it in the notes under `folders` change with it, and so
/// does its first line if that is its name. Its own links and pictures still
/// lead to where they did.
#[tauri::command(async)]
pub fn rename_note(path: String, name: String, folder: Option<String>, folders: Vec<String>) -> Result<Renamed, String> {
    let name = checked_name(&name)?;
    if name.is_empty() {
        return Err("Type a name for the note".into());
    }
    let old = Path::new(&path);
    let new = folder.as_deref().map(Path::new).or(old.parent()).unwrap_or(Path::new("")).join(format!("{name}.md"));
    if new == old {
        return Ok(Renamed { note: history::open(old).map_err(|e| e.to_string())?, path, missed: 0 });
    }
    let notes = Notes::in_folders(&folders);
    let links = Links { after: notes.after_move(old, &new), notes, old, new: &new };

    let mut linking = Vec::new();
    for from in links.notes.mentioning(old) {
        // A note that can't be read has no links.
        let Ok(text) = fs::read_to_string(&from) else { continue };
        let is_wikilink = |link: &Link| link.is_wikilink && links.notes.target(&from, link).as_deref() == Some(old);
        if name.contains(['#', '|', '[', ']']) && references(&text).links.iter().any(is_wikilink) {
            return Err("Notes link to this one, so its name can't have # | [ or ] in it".into());
        }
        if from != old && links.update(&from, &text) != text {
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
    let missed = linking.iter().filter(|from| change(from, &|text| links.update(from, text)).is_err()).count();
    let heading = format!("# {}", old.file_stem().unwrap_or_default().to_string_lossy());
    let own = change(&new, &|text| {
        let text = links.update(old, text);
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

/// The links between the notes while the one at `old` goes to `new`.
struct Links<'a> {
    notes: Notes,
    /// The notes as they are then.
    after: Notes,
    old: &'a Path,
    new: &'a Path,
}

impl Links<'_> {
    /// `text`, which the note at `from` says, with links that lead to the same
    /// notes as before.
    fn update(&self, from: &Path, text: &str) -> String {
        let is_moved = from == self.old && self.old.parent() != self.new.parent();
        let place = if from == self.old { self.new } else { from };
        let text = with_links_at(text, |link| self.changed(from, place, is_moved, link));
        if !is_moved {
            return text;
        }
        with_images_at(&text, |address| Some(images::address(place, &images::find(from.parent(), address)?)))
    }

    /// What to write for `link`, unless it is still right.
    fn changed(&self, from: &Path, place: &Path, is_moved: bool, link: &Link) -> Option<String> {
        let target = self.notes.target(from, link);
        let is_it = target.as_deref() == Some(self.old);
        if !is_it && !is_moved {
            return None;
        }
        let (path, part) = link.target.split_once('#').map_or((link.target.as_str(), None), |(path, part)| (path, Some(part)));
        if !link.is_wikilink {
            // It can be to another file than a note.
            let target = if is_it { self.new.to_owned() } else { beside(from, &link.target).filter(|path| path.exists())? };
            let part = part.map(|part| format!("#{}", images::escaped(part))).unwrap_or_default();
            return Some(images::address(place, &target) + &part);
        }
        let target = if is_it { self.new } else { target.as_deref()? };
        let leads_there = |path: &str| {
            let link = Link { target: path.to_owned(), is_wikilink: true, line: 0 };
            self.after.target(place, &link).as_deref() == Some(target)
        };
        if leads_there(path) {
            return None;
        }
        let ending = if path.to_lowercase().ends_with(".md") { ".md" } else { "" };
        let name = target.file_stem()?.to_string_lossy();
        // As short as it was, if that is clear.
        let folder = path.rfind('/').map_or("", |at| &path[..=at]);
        let whole = self.after.place(target)?.with_extension("").to_string_lossy().into_owned();
        let path = [format!("{folder}{name}"), name.into_owned(), whole].into_iter().find(|path| leads_there(path))?;
        Some(format!("{path}{ending}{}", part.map(|part| format!("#{part}")).unwrap_or_default()))
    }
}

// ---- Folders ----

/// Make a folder called `name` in `parent`. Returns its path.
#[tauri::command(async)]
pub fn new_folder(parent: String, name: String) -> Result<String, String> {
    let name = checked_name(&name)?;
    if name.is_empty() {
        return Err("Type a name for the folder".into());
    }
    if is_ignored(name) {
        return Err(format!("Notes in a folder called {name} would not be shown"));
    }
    let path = Path::new(&parent).join(name);
    match fs::create_dir(&path) {
        Ok(()) => Ok(path.to_string_lossy().into_owned()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(format!("There is a folder called {name} there already")),
        Err(e) => Err(format!("Could not make {name}: {e}")),
    }
}

/// Delete a folder that has nothing in it.
#[tauri::command(async)]
pub fn delete_folder(path: String) -> Result<(), String> {
    fs::remove_dir(&path).map_err(|e| match e.kind() {
        io::ErrorKind::DirectoryNotEmpty => "There are still other files in this folder, such as pictures".into(),
        _ => format!("Could not delete it: {e}"),
    })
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
        let rename = |from: &str, to: &str| rename_note(root.join(from).display().to_string(), to.into(), None, folders.clone());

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
        // Asked by listing, because a Mac finds a file under either case.
        let listed: Vec<_> = fs::read_dir(root).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert!(listed.contains(&"rome.md".into()) && !listed.contains(&"Rome.md".into()));
        rename("rome.md", "C#").unwrap();
        assert!(rename("gone.md", "x").is_err());
    }

    #[test]
    fn a_moved_note_keeps_its_links_both_ways() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let text = |path: &Path| path.display().to_string();
        let trips = new_folder(text(root), " Trips ".into()).unwrap();
        for name in ["Trips", "", "a/b", ".x", "node_modules"] {
            assert!(new_folder(text(root), name.into()).is_err(), "{name}");
        }
        let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
        write("Oslo.md", "![x](Oslo-1.png) [b](b.md#c%20d) [[b]] [pdf](a.pdf) [gone](gone.md) [[Oslo]] ![](https://a.b/c.png)");
        write("Oslo-1.png", "x");
        write("a.pdf", "x");
        write("b.md", "[[Oslo]] [o](Oslo.md)");
        write("Trips/b.md", "[[Trips/b]]");
        let folders = vec![text(root)];
        let done = rename_note(text(&root.join("Oslo.md")), "Oslo".into(), Some(trips.clone()), folders.clone()).unwrap();
        assert_eq!(done.path, text(&root.join("Trips/Oslo.md")));
        // There is a `b` next to it now, and the other one can't be named.
        assert_eq!(
            done.note.content,
            "![x](../Oslo-1.png) [b](../b.md#c%20d) [[b]] [pdf](../a.pdf) [gone](gone.md) [[Oslo]] ![](https://a.b/c.png)"
        );
        assert_eq!(read(root, "b.md"), "[[Oslo]] [o](Trips/Oslo.md)");
        assert_eq!(images::find(Some(&root.join("Trips")), "../Oslo-1.png"), Some(root.join("Oslo-1.png")));

        let back = rename_note(done.path, "b 2".into(), Some(text(root)), folders).unwrap();
        assert_eq!(back.note.content.split(' ').next(), Some("![x](Oslo-1.png)"));
        assert_eq!(read(root, "b.md"), "[[b 2]] [o](b%202.md)");
        assert!(delete_folder(trips.clone()).is_err());
        fs::remove_file(root.join("Trips/b.md")).unwrap();
        delete_folder(trips.clone()).unwrap();
        assert!(!Path::new(&trips).exists());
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
