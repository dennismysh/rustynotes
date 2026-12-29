//! Which note a link leads to, and which notes link to one.

use std::path::{Path, PathBuf};

use rustynotes_common::{LineMatch, NoteMatches};

use crate::{fs_ops, markdown_parser::{self, Link}};

/// The note that `[[link]]` in the note at `from` means: next to it if there is
/// one, or else the one closest to the top of the folder.
fn named<'a>(notes: &'a [PathBuf], from: Option<&Path>, link: &str) -> Option<&'a PathBuf> {
    let link = link.split('#').next()?.trim().replace('\\', "/");
    let link = link.trim_start_matches("./").trim_end_matches('/').to_lowercase();
    if link.is_empty() {
        return None;
    }
    let file = if link.ends_with(".md") { link } else { format!("{link}.md") };
    let fits = |path: &&PathBuf| {
        let path = path.to_string_lossy().to_lowercase();
        path.strip_suffix(&file).is_some_and(|before| before.ends_with('/'))
    };
    let beside = from.and_then(Path::parent).map(|folder| folder.join(&file).to_string_lossy().to_lowercase());
    notes
        .iter()
        .find(|path| Some(path.to_string_lossy().to_lowercase()) == beside)
        .or_else(|| notes.iter().find(fits))
}

/// The file that a link in the note at `from` leads to, by its path. It need
/// not exist.
fn beside(from: &Path, link: &str) -> Option<PathBuf> {
    let link = link.split('#').next().filter(|link| !link.is_empty())?;
    Some(normal(&from.parent()?.join(link)))
}

/// `path` without `..`, as written rather than as on disk.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// Which of `notes` a link in the note at `from` leads to.
pub fn target(notes: &[PathBuf], from: &Path, link: &Link) -> Option<PathBuf> {
    if link.is_wikilink {
        return named(notes, Some(from), &link.target).cloned();
    }
    beside(from, &link.target).filter(|path| notes.contains(path))
}

/// The folder to look for notes in, and how deep: the open folder, or only next
/// to the note at `note` if that is somewhere else.
pub fn around<'a>(note: Option<&'a Path>, folder: Option<&'a Path>) -> (Option<&'a Path>, usize) {
    match (folder, note.and_then(Path::parent)) {
        (Some(folder), Some(parent)) if parent.starts_with(folder) => (Some(folder), usize::MAX),
        (Some(folder), None) => (Some(folder), usize::MAX),
        (_, parent) => (parent, 1),
    }
}

/// The note to open for a link that was clicked in the note at `from`. An
/// ordinary link can lead out of the folder, but only to a note.
pub fn follow(from: Option<&Path>, folder: Option<&Path>, link: &Link) -> Option<PathBuf> {
    if !link.is_wikilink {
        let is_note = |path: &PathBuf| {
            path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")) && path.is_file()
        };
        return beside(from?, &link.target).filter(is_note);
    }
    let (folder, depth) = around(from, folder);
    named(&fs_ops::notes_in(folder?, depth), from, &link.target).cloned()
}

/// The notes under `folder` that link to the one at `note`, with the lines that
/// do.
pub fn linking_to(note: &Path, folder: &Path) -> Vec<NoteMatches> {
    let Some(name) = note.file_stem().map(|name| name.to_string_lossy().to_lowercase()) else { return Vec::new() };
    let notes = fs_ops::notes_in(folder, usize::MAX);
    let mut found = Vec::new();
    for path in notes.iter().filter(|path| *path != note) {
        // A note that can't be read is left out.
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        // Most notes don't have the name at all. It can have codes like `%20`.
        if !text.contains('%') && !text.to_lowercase().contains(&name) {
            continue;
        }
        let links = markdown_parser::references(&text).links;
        let mut lines: Vec<usize> = links
            .iter()
            .filter(|link| link.target.to_lowercase().contains(&name))
            .filter(|link| target(&notes, path, link).as_deref() == Some(note))
            .map(|link| link.line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        if !lines.is_empty() {
            let all: Vec<&str> = text.lines().collect();
            let line = |line: usize| LineMatch { line, text: all.get(line).copied().unwrap_or_default().to_owned() };
            found.push(NoteMatches { path: path.display().to_string(), lines: lines.into_iter().map(line).collect(), more: 0 });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn finds_the_note_of_a_link() {
        let dir = folder(&[("a.md", ""), ("My Note.md", ""), ("x/b.md", ""), ("x/y/c.md", ""), ("x/pic.png", "")]);
        let (root, inner) = (dir.path().join("x"), dir.path().join("x/b.md"));
        let go = |from: &str, target: &str, is_wikilink: bool| {
            let link = Link { target: target.into(), is_wikilink, line: 0 };
            let found = follow(Some(&dir.path().join(from)), Some(dir.path()), &link)?;
            Some(found.strip_prefix(dir.path()).unwrap().display().to_string())
        };
        assert_eq!(go("a.md", "my note#Part", true).as_deref(), Some("My Note.md"));
        assert_eq!(go("a.md", "y/c", true).as_deref(), Some("x/y/c.md"));
        assert_eq!(go("a.md", "x/b.md#part", false).as_deref(), Some("x/b.md"));
        assert_eq!(go("x/y/c.md", "../../My Note.md", false).as_deref(), Some("My Note.md"));
        for gone in ["b", "b.md", "x/pic.png", "", "x"] {
            assert_eq!(go("a.md", gone, false), None, "{gone}");
        }
        // Out of the folder that is open.
        let link = Link { target: "../a.md".into(), is_wikilink: false, line: 0 };
        assert_eq!(follow(Some(&inner), Some(&root), &link), Some(dir.path().join("a.md")));
        let link = Link { target: "a".into(), is_wikilink: true, line: 0 };
        assert_eq!(follow(Some(&inner), Some(&root), &link), None);
    }

    #[test]
    fn finds_the_notes_that_link_to_one() {
        let dir = folder(&[
            ("My Note.md", "[[My Note]]"),
            ("a.md", "---\ntitle: A\n---\n\nSee [[my note|this]] and\n[that](My%20Note.md#x).\n\n`[[My Note]]`\n"),
            ("b.md", "My Note, not linked"),
            ("x/c.md", "- [up](<../My Note.md>)\n"),
            ("x/My Note.md", ""),
            ("x/d.md", "[[My Note]]"),
        ]);
        let found = linking_to(&dir.path().join("My Note.md"), dir.path());
        let found: Vec<_> = found
            .iter()
            .map(|note| (note.path.rsplit('/').next().unwrap(), note.lines.iter().map(|line| line.line).collect::<Vec<_>>()))
            .collect();
        assert_eq!(found, [("a.md", vec![4, 5]), ("c.md", vec![0])]);
    }
}
