//! Workspaces: sets of folders and tabs, one of which is on screen.

use serde::{Deserialize, Serialize};

use crate::folders::{names, OpenFolder};
use crate::TabStack;

/// What it shows when it is switched to.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Workspace {
    pub id: u32,
    /// Blank to go by its folders.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub folders: Vec<OpenFolder>,
    /// The note in the current tab.
    #[serde(default)]
    pub note: Option<String>,
    /// The notes in all the tabs.
    #[serde(default)]
    pub tabs: Vec<String>,
    #[serde(default)]
    pub stacks: Vec<TabStack>,
    /// The folders that are open in the sidebar. None if it was never on screen.
    #[serde(default)]
    pub expanded: Option<Vec<String>>,
}

/// There is always one. What the current one shows is kept elsewhere, and only
/// put here when it is left.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Workspaces {
    pub current: u32,
    pub list: Vec<Workspace>,
}

impl Default for Workspaces {
    fn default() -> Self {
        Self { current: 1, list: vec![Workspace { id: 1, ..Workspace::default() }] }
    }
}

/// What to call a workspace without a name.
fn by_folders(folders: &[OpenFolder]) -> String {
    let first = names(folders.iter().map(|folder| folder.path.as_str())).into_iter().next();
    match (first, folders.len()) {
        (None, _) => "No folders".to_owned(),
        (Some(name), 1) => name,
        (Some(name), count) => format!("{name} and {} more", count - 1),
    }
}

impl Workspaces {
    /// What was saved, or a single one if that is damaged.
    pub fn read(saved: &str) -> Self {
        let read: Option<Self> = serde_json::from_str(saved).ok();
        read.filter(|all| all.get(all.current).is_some()).unwrap_or_default()
    }

    pub fn get(&self, id: u32) -> Option<&Workspace> {
        self.list.iter().find(|one| one.id == id)
    }

    pub fn are_several(&self) -> bool {
        self.list.len() > 1
    }

    /// The id of each and what to call it. `open` are the folders on screen.
    pub fn labels(&self, open: &[OpenFolder]) -> Vec<(u32, String)> {
        let label = |one: &Workspace| match one.name.as_str() {
            "" => by_folders(if one.id == self.current { open } else { &one.folders }),
            name => name.to_owned(),
        };
        self.list.iter().map(|one| (one.id, label(one))).collect()
    }

    /// Add one at the end, without tabs. Gives its id.
    pub fn add(&mut self, name: &str, folders: Vec<OpenFolder>) -> u32 {
        let id = self.list.iter().map(|one| one.id).max().unwrap_or_default() + 1;
        self.list.push(Workspace { id, name: name.trim().to_owned(), folders, ..Workspace::default() });
        id
    }

    pub fn rename(&mut self, id: u32, name: &str) {
        if let Some(one) = self.list.iter_mut().find(|one| one.id == id) {
            one.name = name.trim().to_owned();
        }
    }

    /// Go to another one. `left` is what the current one shows; it keeps its name.
    pub fn switch(&mut self, left: Workspace, to: u32) {
        let current = self.current;
        if self.get(to).is_none() {
            return;
        }
        if let Some(one) = self.list.iter_mut().find(|one| one.id == current) {
            *one = Workspace { id: one.id, name: std::mem::take(&mut one.name), ..left };
        }
        self.current = to;
    }

    /// The one to show when the one with this id goes.
    pub fn beside(&self, id: u32) -> Option<u32> {
        let at = self.list.iter().position(|one| one.id == id)?;
        let next = self.list.get(at + 1).or_else(|| self.list.get(at.checked_sub(1)?))?;
        Some(next.id)
    }

    /// Take away one that isn't the current one.
    pub fn remove(&mut self, id: u32) {
        let current = self.current;
        self.list.retain(|one| one.id != id || id == current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(paths: &[&str]) -> Vec<OpenFolder> {
        paths.iter().map(|path| OpenFolder::new(*path)).collect()
    }

    fn names(all: &Workspaces, on_screen: &[&str]) -> Vec<String> {
        all.labels(&open(on_screen)).into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn goes_by_its_folders_until_it_has_a_name() {
        let mut all = Workspaces::default();
        assert_eq!(names(&all, &["/n/Notes"]), ["Notes"]);
        let book = all.add(" Book ", open(&["/n/Book"]));
        all.add("", open(&["/n/Work", "/n/Home", "/n/x"]));
        assert_eq!(names(&all, &[]), ["No folders", "Book", "Work and 2 more"]);
        all.rename(book, "");
        assert_eq!(names(&all, &["/a"]), ["a", "Book", "Work and 2 more"]);
    }

    #[test]
    fn what_is_left_comes_back() {
        let mut all = Workspaces::default();
        all.rename(1, "Home");
        let work = all.add("Work", open(&["/w"]));
        let left = Workspace { folders: open(&["/h"]), note: Some("/h/a.md".into()), tabs: vec!["/h/a.md".into()], ..Workspace::default() };
        all.switch(left.clone(), 9);
        assert_eq!(all.current, 1);
        all.switch(left.clone(), work);
        assert_eq!(all.current, work);
        assert_eq!(all.get(1), Some(&Workspace { id: 1, name: "Home".into(), ..left }));
        assert_eq!(Workspaces::read(&serde_json::to_string(&all).unwrap()), all);
    }

    #[test]
    fn the_last_one_stays() {
        let mut all = Workspaces::default();
        let (b, c) = (all.add("b", Vec::new()), all.add("c", Vec::new()));
        assert_eq!((all.beside(1), all.beside(b), all.beside(c)), (Some(b), Some(c), Some(b)));
        all.remove(b);
        all.remove(c);
        all.remove(1);
        assert_eq!((all.list.len(), all.beside(1)), (1, None));
        assert_eq!(all.add("d", Vec::new()), 2);
    }

    #[test]
    fn damaged_ones_start_again() {
        for saved in ["", "{", r#"{"current":3,"list":[{"id":1}]}"#, r#"{"current":1,"list":[]}"#] {
            assert_eq!(Workspaces::read(saved), Workspaces::default());
        }
    }
}
