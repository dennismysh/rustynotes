//! The open tabs. Only the note in the current tab is in the editor; the others
//! are kept as a path, along with any edits that weren't saved. No DOM.

use rustynotes_common::EditorMode;

/// Edits that weren't saved when their tab was left.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub content: String,
    pub disk_content: Option<String>,
    pub disk_conflict: bool,
}

/// How far down a note was, in the editor mode it was in.
pub type Scrolled = (EditorMode, Vec<(&'static str, i32)>);

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: u32,
    /// None for a note that has no file yet.
    pub path: Option<String>,
    /// Always None for the current tab.
    pub draft: Option<Draft>,
    pub scrolled: Option<Scrolled>,
}

/// There is always a current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Tabs {
    pub list: Vec<Tab>,
    current: u32,
    last_id: u32,
}

impl Default for Tabs {
    fn default() -> Self {
        Self::of(vec![None], 0)
    }
}

impl Tabs {
    fn of(paths: Vec<Option<String>>, at: usize) -> Self {
        let last_id = paths.len() as u32;
        let list = paths.into_iter().zip(1..).map(|(path, id)| Tab { id, path, draft: None, scrolled: None });
        Self { list: list.collect(), current: at as u32 + 1, last_id }
    }

    /// The tabs of last time, with `note` as the current one.
    pub fn remembered(mut paths: Vec<String>, note: &str) -> Self {
        let at = paths.iter().position(|path| path == note).unwrap_or_else(|| {
            paths.push(note.to_owned());
            paths.len() - 1
        });
        Self::of(paths.into_iter().map(Some).collect(), at)
    }

    pub fn current(&self) -> u32 {
        self.current
    }

    pub fn get(&self, id: u32) -> Option<&Tab> {
        self.list.iter().find(|tab| tab.id == id)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut Tab> {
        self.list.iter_mut().find(|tab| tab.id == id)
    }

    fn at(&self) -> usize {
        self.list.iter().position(|tab| tab.id == self.current).unwrap_or_default()
    }

    pub fn with_path(&self, path: &str) -> Option<u32> {
        self.list.iter().find(|tab| tab.path.as_deref() == Some(path)).map(|tab| tab.id)
    }

    /// The first tab with unsaved edits, but for the current one.
    pub fn with_draft(&self) -> Option<u32> {
        self.list.iter().find(|tab| tab.draft.is_some()).map(|tab| tab.id)
    }

    /// The current tab shows another note.
    pub fn set_path(&mut self, path: Option<String>) {
        let current = self.current;
        // One tab for a note, also after a new one was saved over another.
        self.list.retain(|tab| tab.id == current || path.is_none() || tab.path != path);
        if let Some(tab) = self.get_mut(current) {
            tab.path = path;
        }
    }

    /// Keep what the current tab needs to come back to.
    pub fn put_away(&mut self, draft: Option<Draft>, scrolled: Option<Scrolled>) {
        let current = self.current;
        if let Some(tab) = self.get_mut(current) {
            (tab.draft, tab.scrolled) = (draft, scrolled);
        }
    }

    /// Go to a tab. Gives the edits that were kept for it. An empty tab goes
    /// away when it is left.
    pub fn go(&mut self, id: u32) -> Option<Draft> {
        let left = self.current;
        if id != left {
            self.list.retain(|tab| tab.id != left || tab.path.is_some() || tab.draft.is_some());
        }
        self.current = id;
        self.get_mut(id)?.draft.take()
    }

    /// Add a tab after the current one, and go to it.
    pub fn add(&mut self) {
        self.last_id += 1;
        let tab = Tab { id: self.last_id, path: None, draft: None, scrolled: None };
        self.list.insert(self.at() + 1, tab);
        self.go(self.last_id);
    }

    /// Take away a tab that isn't the current one.
    pub fn remove(&mut self, id: u32) {
        let current = self.current;
        self.list.retain(|tab| tab.id != id || id == current);
    }

    /// The tab to show when the current one closes.
    pub fn neighbour(&self) -> Option<u32> {
        let at = self.at();
        let next = self.list.get(at + 1).or_else(|| self.list.get(at.checked_sub(1)?));
        next.map(|tab| tab.id)
    }

    /// The next or previous tab, going round at the ends.
    pub fn step(&self, forward: bool) -> u32 {
        let count = self.list.len();
        self.list[(self.at() + if forward { 1 } else { count - 1 }) % count].id
    }

    /// A note was written to disk after its tab was left.
    pub fn saved(&mut self, id: u32, path: String, content: &str) {
        let Some(tab) = self.get_mut(id) else { return };
        tab.path = Some(path);
        if tab.draft.as_ref().is_some_and(|draft| draft.content == content) {
            tab.draft = None;
        }
        if let Some(draft) = &mut tab.draft {
            (draft.disk_content, draft.disk_conflict) = (Some(content.to_owned()), false);
        }
    }

    pub fn paths(&self) -> Vec<String> {
        self.list.iter().filter_map(|tab| tab.path.clone()).collect()
    }

    /// What to call the tabs. Notes with the same name go by their folder too.
    pub fn names(&self) -> Vec<String> {
        fn parts(tab: &Tab) -> (&str, &str) {
            let path = tab.path.as_deref().unwrap_or("Untitled");
            let (folder, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
            (folder.rsplit(['/', '\\']).next().unwrap_or_default(), name)
        }
        let all: Vec<_> = self.list.iter().map(parts).collect();
        let name = |(folder, name): &(&str, &str)| {
            let same = all.iter().filter(|other| other.1 == *name).count();
            if same > 1 && !folder.is_empty() { format!("{folder}/{name}") } else { (*name).to_owned() }
        };
        all.iter().map(name).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &[&str], at: usize) -> Tabs {
        Tabs::remembered(names.iter().map(|name| (*name).to_owned()).collect(), names[at])
    }

    fn draft(content: &str) -> Option<Draft> {
        Some(Draft { content: content.into(), disk_content: Some("old".into()), disk_conflict: false })
    }

    #[test]
    fn a_new_tab_goes_after_the_current_one() {
        let mut tabs = tabs(&["/a", "/b"], 0);
        tabs.add();
        tabs.set_path(Some("/c".into()));
        assert_eq!(tabs.paths(), ["/a", "/c", "/b"]);
    }

    #[test]
    fn an_empty_tab_goes_away_when_it_is_left() {
        let mut tabs = tabs(&["/a"], 0);
        let a = tabs.current();
        tabs.add();
        assert_eq!(tabs.list.len(), 2);
        tabs.go(a);
        assert_eq!(tabs.list.len(), 1);
        tabs.add();
        tabs.put_away(draft("typed"), None);
        let untitled = tabs.current();
        tabs.go(a);
        assert_eq!(tabs.with_draft(), Some(untitled));
        assert_eq!(tabs.go(untitled), draft("typed"));
        assert_eq!(tabs.with_draft(), None);
    }

    #[test]
    fn the_tab_after_a_closed_one_shows() {
        let mut tabs = tabs(&["/a", "/b", "/c"], 1);
        let closed = tabs.current();
        tabs.go(tabs.neighbour().unwrap());
        tabs.remove(closed);
        assert_eq!(tabs.paths(), ["/a", "/c"]);
        assert_eq!(tabs.get(tabs.current()).unwrap().path.as_deref(), Some("/c"));
        assert_eq!(tabs.neighbour(), tabs.with_path("/a"));
        assert_eq!(tabs.step(true), tabs.step(false));
    }

    #[test]
    fn a_save_that_ends_after_its_tab_was_left() {
        let mut tabs = tabs(&["/a", "/b"], 0);
        let (a, b) = (tabs.current(), tabs.step(true));
        tabs.put_away(draft("one"), None);
        tabs.go(b);
        tabs.saved(a, "/a".into(), "on");
        assert_eq!(tabs.get(a).unwrap().draft.as_ref().unwrap().disk_content.as_deref(), Some("on"));
        tabs.saved(a, "/a".into(), "one");
        assert_eq!(tabs.with_draft(), None);
    }

    #[test]
    fn a_note_has_one_tab() {
        let mut tabs = tabs(&["/a", "/b"], 0);
        tabs.set_path(Some("/b".into()));
        assert_eq!(tabs.paths(), ["/b"]);
    }

    #[test]
    fn the_same_name_gets_its_folder() {
        let tabs = tabs(&["/x/one/a.md", "/x/two/a.md", "/x/b.md"], 0);
        assert_eq!(tabs.names(), ["one/a.md", "two/a.md", "b.md"]);
    }
}
