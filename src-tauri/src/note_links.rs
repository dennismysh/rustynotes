//! Which note a link leads to, and which notes link to one.

use std::path::{Path, PathBuf};

use rustynotes_common::{LineMatch, NoteMatches};

use crate::{fs_ops, markdown_parser::{self, Link}};

/// The notes that a link can lead to.
#[derive(Clone)]
pub struct Notes {
    /// By folder, the ones closest to the top first.
    folders: Vec<(PathBuf, Vec<PathBuf>)>,
}

impl Notes {
    pub fn in_folders(folders: &[String]) -> Self {
        let read = |folder: &String| (PathBuf::from(folder), fs_ops::notes_in(Path::new(folder), usize::MAX));
        Self { folders: folders.iter().map(read).collect() }
    }

    /// The ones in `folders`, or only next to the note at `note` if that is
    /// somewhere else.
    pub fn around(note: Option<&Path>, folders: &[String]) -> Self {
        match note.and_then(Path::parent) {
            Some(parent) if !folders.iter().any(|folder| parent.starts_with(folder)) => {
                Self { folders: vec![(parent.to_owned(), fs_ops::notes_in(parent, 1))] }
            }
            _ => Self::in_folders(folders),
        }
    }

    fn all(&self) -> impl Iterator<Item = &PathBuf> {
        self.folders.iter().flat_map(|(_, notes)| notes)
    }

    /// The note that `[[link]]` in the note at `from` means: next to it if there
    /// is one, or else the one closest to the top of its folder, or else of
    /// another.
    fn named(&self, from: Option<&Path>, link: &str) -> Option<&PathBuf> {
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
        let is_own = |folder: &Path| from.is_some_and(|from| from.starts_with(folder));
        let own = self.folders.iter().filter(|(folder, _)| is_own(folder)).flat_map(|(_, notes)| notes);
        self.all()
            .find(|path| Some(path.to_string_lossy().to_lowercase()) == beside)
            .or_else(|| own.chain(self.all()).find(fits))
    }

    /// The same after the note at `old` went to `new`.
    pub fn after_move(&self, old: &Path, new: &Path) -> Self {
        let mut after = self.clone();
        for (folder, notes) in &mut after.folders {
            notes.retain(|path| path != old);
            if new.starts_with(folder) {
                notes.push(new.to_owned());
                notes.sort_by_cached_key(|path| (path.components().count(), path.clone()));
            }
        }
        after
    }

    /// The path of `note` from its open folder on.
    pub fn place<'a>(&self, note: &'a Path) -> Option<&'a Path> {
        self.folders.iter().find_map(|(folder, _)| note.strip_prefix(folder).ok())
    }

    /// The ones that may link to `note`, which can be one of them.
    pub fn mentioning(&self, note: &Path) -> Vec<PathBuf> {
        let name = name_of(note).unwrap_or_default();
        let may = |path: &&PathBuf| std::fs::read_to_string(path).is_ok_and(|text| may_link(&text, &name));
        self.all().filter(may).cloned().collect()
    }

    /// Which of them a link in the note at `from` leads to.
    pub fn target(&self, from: &Path, link: &Link) -> Option<PathBuf> {
        if link.is_wikilink {
            return self.named(Some(from), &link.target).cloned();
        }
        beside(from, &link.target).filter(|path| self.all().any(|note| note == path))
    }
}

/// The file that a link in the note at `from` leads to, by its path. It need
/// not exist.
pub fn beside(from: &Path, link: &str) -> Option<PathBuf> {
    let link = link.split('#').next().filter(|link| !link.is_empty())?;
    Some(normal(&from.parent()?.join(link)))
}

/// `path` without `..`, as written rather than as on disk.
pub fn normal(path: &Path) -> PathBuf {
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

/// The note to open for a link that was clicked in the note at `from`. An
/// ordinary link can lead out of the folders, but only to a note.
pub fn follow(from: Option<&Path>, folders: &[String], link: &Link) -> Option<PathBuf> {
    if !link.is_wikilink {
        let is_note = |path: &PathBuf| {
            path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")) && path.is_file()
        };
        return beside(from?, &link.target).filter(is_note);
    }
    Notes::around(from, folders).named(from, &link.target).cloned()
}

/// Whether `text` may have a link to a note called `name`, in small letters.
/// Most notes don't have the name at all. It can have codes like `%20`.
fn may_link(text: &str, name: &str) -> bool {
    text.contains('%') || text.to_lowercase().contains(name)
}

fn name_of(note: &Path) -> Option<String> {
    note.file_stem().map(|name| name.to_string_lossy().to_lowercase())
}

/// The notes under `folders` that link to the one at `note`, with the lines that
/// do.
pub fn linking_to(note: &Path, folders: &[String]) -> Vec<NoteMatches> {
    let Some(name) = name_of(note) else { return Vec::new() };
    let notes = Notes::in_folders(folders);
    let mut found = Vec::new();
    for path in notes.all().filter(|path| *path != note) {
        // A note that can't be read is left out.
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        if !may_link(&text, &name) {
            continue;
        }
        let links = markdown_parser::references(&text).links;
        let mut lines: Vec<usize> = links
            .iter()
            .filter(|link| link.target.to_lowercase().contains(&name))
            .filter(|link| notes.target(path, link).as_deref() == Some(note))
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

    fn paths(folders: &[&Path]) -> Vec<String> {
        folders.iter().map(|folder| folder.display().to_string()).collect()
    }

    #[test]
    fn links_reach_the_other_folders() {
        let dir = folder(&[
            ("Work/deep/Plan.md", ""), ("Work/a.md", "[[Plan]] [[Home/Plan]] [[Recipe]]"), ("Home/Plan.md", ""), ("Home/Recipe.md", ""),
            ("Home/b.md", "[[Plan]]"),
        ]);
        let folders = paths(&[&dir.path().join("Work"), &dir.path().join("Home")]);
        let go = |from: &str, target: &str| {
            let link = Link { target: target.into(), is_wikilink: true, line: 0 };
            let found = follow(Some(&dir.path().join(from)), &folders, &link)?;
            Some(found.strip_prefix(dir.path()).unwrap().display().to_string())
        };
        assert_eq!(go("Work/a.md", "Recipe").as_deref(), Some("Home/Recipe.md"));
        assert_eq!(go("Work/a.md", "Plan").as_deref(), Some("Work/deep/Plan.md"), "its own folder comes first");
        assert_eq!(go("Work/a.md", "Home/Plan").as_deref(), Some("Home/Plan.md"));
        assert_eq!(go("Home/b.md", "Plan").as_deref(), Some("Home/Plan.md"));

        let to = |note: &str| linking_to(&dir.path().join(note), &folders).len();
        assert_eq!((to("Home/Plan.md"), to("Work/deep/Plan.md"), to("Home/Recipe.md")), (2, 1, 1));
    }

    #[test]
    fn finds_the_note_of_a_link() {
        let dir = folder(&[("a.md", ""), ("My Note.md", ""), ("x/b.md", ""), ("x/y/c.md", ""), ("x/pic.png", "")]);
        let (root, inner) = (dir.path().join("x"), dir.path().join("x/b.md"));
        let go = |from: &str, target: &str, is_wikilink: bool| {
            let link = Link { target: target.into(), is_wikilink, line: 0 };
            let found = follow(Some(&dir.path().join(from)), &paths(&[dir.path()]), &link)?;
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
        assert_eq!(follow(Some(&inner), &paths(&[&root]), &link), Some(dir.path().join("a.md")));
        let link = Link { target: "a".into(), is_wikilink: true, line: 0 };
        assert_eq!(follow(Some(&inner), &paths(&[&root]), &link), None);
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
        let found = linking_to(&dir.path().join("My Note.md"), &paths(&[dir.path()]));
        let found: Vec<_> = found
            .iter()
            .map(|note| (note.path.rsplit('/').next().unwrap(), note.lines.iter().map(|line| line.line).collect::<Vec<_>>()))
            .collect();
        assert_eq!(found, [("a.md", vec![4, 5]), ("c.md", vec![0])]);
    }
}
