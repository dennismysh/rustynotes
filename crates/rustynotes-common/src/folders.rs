//! The folders that are open side by side. None of them is inside another, or
//! their notes would be listed twice.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenFolder {
    pub path: String,
    /// Left out of the file list, search and tasks for now. Never the only one.
    #[serde(default)]
    pub hidden: bool,
}

impl OpenFolder {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), hidden: false }
    }
}

/// Whether `path` is `folder` or somewhere in it.
pub fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || folder.ends_with('/'))
}

/// The one of `folders` that `path` is in.
pub fn holding<'a>(folders: &'a [OpenFolder], path: &str) -> Option<&'a OpenFolder> {
    folders.iter().find(|folder| is_inside(path, &folder.path))
}

fn with_shown(folders: &[OpenFolder], path: &str) -> Vec<OpenFolder> {
    let show = |folder: &OpenFolder| OpenFolder { hidden: folder.hidden && folder.path != path, ..folder.clone() };
    folders.iter().map(show).collect()
}

/// `folders` after opening the one at `path`: only that one, unless it is among
/// them already.
pub fn open(folders: &[OpenFolder], path: &str) -> Vec<OpenFolder> {
    if folders.iter().any(|folder| folder.path == path) {
        return with_shown(folders, path);
    }
    vec![OpenFolder::new(path)]
}

/// `folders` with the one at `path` besides. It takes the place of the ones
/// inside it, and nothing is added if it is inside one itself.
pub fn add(folders: &[OpenFolder], path: &str) -> Vec<OpenFolder> {
    if let Some(folder) = holding(folders, path) {
        return with_shown(folders, &folder.path);
    }
    let mut all = folders.to_vec();
    let at = all.iter().position(|folder| is_inside(&folder.path, path)).unwrap_or(all.len());
    all.retain(|folder| !is_inside(&folder.path, path));
    all.insert(at, OpenFolder::new(path));
    all
}

/// `folders` after opening a note in the folder at `path`. Several folders stay
/// open together.
pub fn open_for_note(folders: &[OpenFolder], path: &str) -> Vec<OpenFolder> {
    if folders.len() > 1 { add(folders, path) } else { open(folders, path) }
}

pub fn remove(folders: &[OpenFolder], path: &str) -> Vec<OpenFolder> {
    let mut left: Vec<OpenFolder> = folders.iter().filter(|folder| folder.path != path).cloned().collect();
    if let [only] = &mut left[..] {
        only.hidden = false;
    }
    left
}

/// What to call the folders at `paths`: the name, with as many of the folders
/// around it as it takes to tell it from the others. Links to notes can start
/// with it.
pub fn names<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let end = |path: &str, parts: usize| {
        let parts: Vec<&str> = path.trim_matches('/').rsplit('/').take(parts).collect();
        parts.into_iter().rev().collect::<Vec<_>>().join("/")
    };
    let paths: Vec<&str> = paths.into_iter().collect();
    let mut names: Vec<String> = paths.iter().map(|path| end(path, 1)).collect();
    let longest = paths.iter().map(|path| path.split('/').count()).max().unwrap_or(0);
    for parts in 2..=longest {
        let mut times: HashMap<String, usize> = HashMap::new();
        names.iter().for_each(|name| *times.entry(name.to_lowercase()).or_default() += 1);
        for (name, path) in names.iter_mut().zip(&paths) {
            if times[&name.to_lowercase()] > 1 {
                *name = end(path, parts);
            }
        }
    }
    names
}

/// Where the note at `path` is in `folders`: its path from there on, which
/// starts with the name of the folder if there are several.
pub fn place(folders: &[String], path: &str) -> Option<String> {
    let at = folders.iter().position(|folder| is_inside(path, folder))?;
    let inside = path[folders[at].len()..].trim_start_matches('/');
    if folders.len() == 1 {
        return Some(inside.to_owned());
    }
    let name = names(folders.iter().map(String::as_str)).swap_remove(at);
    Some(format!("{name}/{inside}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hidden ones in brackets.
    fn paths(folders: &[OpenFolder]) -> Vec<String> {
        folders.iter().map(|f| if f.hidden { format!("({})", f.path) } else { f.path.clone() }).collect()
    }

    fn work_and_home() -> [OpenFolder; 2] {
        [OpenFolder::new("/n/Work"), OpenFolder { hidden: true, ..OpenFolder::new("/n/Home") }]
    }

    #[test]
    fn opening_a_folder_replaces_the_others_unless_it_is_there() {
        let folders = work_and_home();
        assert_eq!(paths(&open(&folders, "/n/Home")), ["/n/Work", "/n/Home"]);
        assert_eq!(paths(&open(&folders, "/n/Work")), ["/n/Work", "(/n/Home)"]);
        assert_eq!(paths(&open(&folders, "/n/Work/a")), ["/n/Work/a"]);
    }

    #[test]
    fn no_folder_is_added_twice() {
        let folders = work_and_home();
        assert_eq!(paths(&add(&folders, "/n/Work 2")), ["/n/Work", "(/n/Home)", "/n/Work 2"]);
        assert_eq!(paths(&add(&folders, "/n/Home/a")), ["/n/Work", "/n/Home"]);
        assert_eq!(paths(&add(&[&[OpenFolder::new("/x")], &folders[..]].concat(), "/n")), ["/x", "/n"]);
    }

    #[test]
    fn a_note_from_elsewhere_keeps_several_folders_open() {
        let folders = work_and_home();
        assert_eq!(paths(&open_for_note(&folders, "/x")), ["/n/Work", "(/n/Home)", "/x"]);
        assert_eq!(paths(&open_for_note(&folders[..1], "/x")), ["/x"]);
    }

    #[test]
    fn the_last_folder_is_never_hidden() {
        assert_eq!(paths(&remove(&work_and_home(), "/n/Work")), ["/n/Home"]);
    }

    #[test]
    fn folders_with_the_same_name_are_told_apart() {
        assert_eq!(names(["/a/Work", "/a/Home"]), ["Work", "Home"]);
        assert_eq!(names(["/a/x/Notes", "/b/x/notes", "/c/Notes", "/d"]), ["a/x/Notes", "b/x/notes", "c/Notes", "d"]);
    }

    #[test]
    fn says_where_a_note_is() {
        let folders = ["/n/Work".to_owned(), "/n/Home".to_owned()];
        assert_eq!(place(&folders, "/n/Home/a/b.md").unwrap(), "Home/a/b.md");
        assert_eq!(place(&folders[..1], "/n/Work/a/b.md").unwrap(), "a/b.md");
        assert_eq!(place(&folders, "/n/Work 2/b.md"), None);
    }
}
