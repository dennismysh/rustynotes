//! The open tabs. Only the note in the current tab is in the editor; the others
//! are kept as a path, along with any edits that weren't saved. Tabs can be
//! stacked: a stack has a name, and its tabs are beside each other. No DOM.

use std::ops::Range;
use std::sync::atomic::{AtomicU32, Ordering};

use rustynotes_common::{EditorMode, TabStack};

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
    /// The stack it is in.
    pub stack: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub id: u32,
    pub name: String,
    /// The folder whose notes it was opened with.
    pub folder: Option<String>,
    /// Only its name shows, and not its tabs.
    pub folded: bool,
}

/// What can be moved along the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Tab(u32),
    Stack(u32),
}

/// Where to move it. Beside a tab that is in a stack is in that stack too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Before(u32),
    After(u32),
    /// In a stack with this tab.
    With(u32),
    /// At the end of a stack.
    In(u32),
    /// Before a stack, and not in it.
    Ahead(u32),
    /// After a stack, and not in it.
    Past(u32),
    End,
}

/// There is always a current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Tabs {
    pub list: Vec<Tab>,
    /// Each has at least two tabs. In no order.
    pub stacks: Vec<Stack>,
    current: u32,
}

impl Default for Tabs {
    fn default() -> Self {
        Self::of(vec![None], 0)
    }
}

/// Ids are for tabs and stacks, and never the same again: a save can end after
/// another workspace came with tabs of its own.
fn new_id() -> u32 {
    static LAST: AtomicU32 = AtomicU32::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn new_tab(path: Option<String>) -> Tab {
    Tab { id: new_id(), path, draft: None, scrolled: None, stack: None }
}

/// What a stack is called that isn't of one folder.
const UNNAMED: &str = "Stack";

/// The folder of a note, and its name.
fn apart(path: &str) -> (&str, &str) {
    path.rsplit_once(['/', '\\']).unwrap_or(("", path))
}

/// The name of the folder at `path`.
pub fn folder_name(path: &str) -> &str {
    apart(path.trim_end_matches(['/', '\\'])).1
}

/// The places of the tab at `at` and the others of its stack.
fn whole(list: &[Tab], at: usize) -> Range<usize> {
    let Some(stack) = list.get(at).map(|tab| tab.stack) else { return at..at };
    let beside = |tab: &&Tab| stack.is_some() && tab.stack == stack;
    let before = list[..at].iter().rev().take_while(beside).count();
    let after = list[at + 1..].iter().take_while(beside).count();
    at - before..at + 1 + after
}

impl Tabs {
    fn of(paths: Vec<Option<String>>, at: usize) -> Self {
        let list: Vec<Tab> = paths.into_iter().map(new_tab).collect();
        Self { current: list[at].id, list, stacks: Vec::new() }
    }

    /// The tabs of last time, with `note` as the current one.
    pub fn remembered(mut paths: Vec<String>, stacks: Vec<TabStack>, note: &str) -> Self {
        let at = paths.iter().position(|path| path == note).unwrap_or_else(|| {
            paths.push(note.to_owned());
            paths.len() - 1
        });
        let mut tabs = Self::of(paths.into_iter().map(Some).collect(), at);
        for TabStack { name, folder, folded, notes } in stacks {
            let is_in = |tab: &Tab| tab.stack.is_none() && tab.path.as_ref().is_some_and(|path| notes.contains(path));
            let Some(first) = tabs.list.iter().position(is_in) else { continue };
            let count = tabs.list[first..].iter().take_while(|tab| is_in(tab)).count();
            let id = tabs.new_stack(name, folder);
            tabs.list[first..first + count].iter_mut().for_each(|tab| tab.stack = Some(id));
            tabs.fold(id, folded);
        }
        tabs.tidy();
        tabs
    }

    /// The stacks, to be remembered.
    pub fn saved_stacks(&self) -> Vec<TabStack> {
        let save = |stack: &Stack| {
            let notes = self.list.iter().filter(|tab| tab.stack == Some(stack.id)).filter_map(|tab| tab.path.clone());
            TabStack { name: stack.name.clone(), folder: stack.folder.clone(), folded: stack.folded, notes: notes.collect() }
        };
        self.stacks.iter().map(save).collect()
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
        self.tidy();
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
            self.tidy();
            if let Some(stack) = self.get(id).and_then(|tab| tab.stack) {
                self.fold(stack, false);
            }
        }
        self.current = id;
        self.get_mut(id)?.draft.take()
    }

    /// Add a tab after the current one, or after its stack, and go to it.
    pub fn add(&mut self) {
        let tab = new_tab(None);
        let (id, at) = (tab.id, whole(&self.list, self.at()).end);
        self.list.insert(at, tab);
        self.go(id);
    }

    /// Take away a tab that isn't the current one.
    pub fn remove(&mut self, id: u32) {
        let current = self.current;
        self.list.retain(|tab| tab.id != id || id == current);
        self.tidy();
    }

    /// Take away those of these tabs that there is nothing to ask about. Gives
    /// the others: the ones with unsaved edits, and the current one.
    pub fn remove_settled(&mut self, mut ids: Vec<u32>) -> Vec<u32> {
        let current = self.current;
        self.list.retain(|tab| tab.id == current || tab.draft.is_some() || !ids.contains(&tab.id));
        self.tidy();
        ids.retain(|id| self.get(*id).is_some());
        ids
    }

    /// Take away the tabs whose note isn't in `there`, but for those with unsaved
    /// edits. If the current one goes, the next one is current.
    pub fn keep_notes(&mut self, there: &[String]) {
        let stays = |tab: &Tab| tab.draft.is_some() || tab.path.as_ref().is_none_or(|path| there.contains(path));
        let at = self.at();
        let next = self.list[at..].iter().chain(self.list[..at].iter().rev()).find(|tab| stays(tab)).map(|tab| tab.id);
        let Some(next) = next else {
            *self = Self::default();
            return;
        };
        self.current = next;
        self.list.retain(stays);
        self.tidy();
    }

    /// The tab to show when the current one closes: one of its stack if there is
    /// one, or else one that can be seen.
    pub fn neighbour(&self) -> Option<u32> {
        let at = self.at();
        let stack = self.list[at].stack;
        let others: Vec<&Tab> = self.list[at + 1..].iter().chain(self.list[..at].iter().rev()).collect();
        let same = others.iter().find(|tab| stack.is_some() && tab.stack == stack);
        let next = same.or_else(|| others.iter().find(|tab| !self.is_folded(tab))).or(others.first());
        next.map(|tab| tab.id)
    }

    /// The next or previous tab, going round at the ends. The ones in folded
    /// stacks are passed over.
    pub fn step(&self, forward: bool) -> u32 {
        let (count, at) = (self.list.len(), self.at());
        let others = (1..count).map(|n| &self.list[(at + if forward { n } else { count - n }) % count]);
        let mut shown = others.filter(|tab| !self.is_folded(tab));
        shown.next().map_or(self.current, |tab| tab.id)
    }

    // ---- Stacks ----

    pub fn stack(&self, id: u32) -> Option<&Stack> {
        self.stacks.iter().find(|stack| stack.id == id)
    }

    /// The stack that the current tab is in.
    pub fn current_stack(&self) -> Option<u32> {
        self.get(self.current)?.stack
    }

    pub fn in_stack(&self, id: u32) -> Vec<u32> {
        self.list.iter().filter(|tab| tab.stack == Some(id)).map(|tab| tab.id).collect()
    }

    /// Whether the tab doesn't show, as its stack is folded.
    pub fn is_folded(&self, tab: &Tab) -> bool {
        tab.stack.and_then(|id| self.stack(id)).is_some_and(|stack| stack.folded)
    }

    pub fn fold(&mut self, id: u32, folded: bool) {
        if let Some(stack) = self.stacks.iter_mut().find(|stack| stack.id == id) {
            stack.folded = folded;
        }
    }

    /// Fold all stacks, or unfold them if they are.
    pub fn fold_all(&mut self) {
        let fold = self.stacks.iter().any(|stack| !stack.folded);
        self.stacks.iter_mut().for_each(|stack| stack.folded = fold);
    }

    pub fn rename_stack(&mut self, id: u32, name: &str) {
        let name = name.trim();
        if let Some(stack) = self.stacks.iter_mut().find(|stack| stack.id == id && !name.is_empty()) {
            stack.name = name.to_owned();
        }
    }

    /// Keep the tabs, but not the stack.
    pub fn unstack(&mut self, id: u32) {
        self.stacks.retain(|stack| stack.id != id);
        self.tidy();
    }

    fn new_stack(&mut self, name: String, folder: Option<String>) -> u32 {
        let id = new_id();
        self.stacks.push(Stack { id, name, folder, folded: false });
        id
    }

    /// One tab is no stack.
    fn tidy(&mut self) {
        let Self { list, stacks, .. } = self;
        stacks.retain(|stack| list.iter().filter(|tab| tab.stack == Some(stack.id)).nth(1).is_some());
        for tab in list {
            tab.stack = tab.stack.filter(|id| stacks.iter().any(|stack| stack.id == *id));
        }
    }

    /// Move a tab or a stack along the bar.
    pub fn move_to(&mut self, piece: Piece, to: Spot) {
        let moves = |tab: &Tab| match piece {
            Piece::Tab(id) => tab.id == id,
            Piece::Stack(id) => tab.stack == Some(id),
        };
        let others: Vec<&Tab> = self.list.iter().filter(|tab| !moves(tab)).collect();
        let tab_at = |id: u32| others.iter().position(|tab| tab.id == id);
        let first_of = |id: u32| others.iter().position(|tab| tab.stack == Some(id));
        let after = |id: u32| Some(others.iter().rposition(|tab| tab.stack == Some(id))? + 1);
        // Where it goes among the others.
        let at = match to {
            Spot::Before(id) => tab_at(id),
            Spot::After(id) | Spot::With(id) => tab_at(id).map(|at| at + 1),
            Spot::Ahead(id) => first_of(id),
            Spot::In(id) | Spot::Past(id) => after(id),
            Spot::End => Some(others.len()),
        };
        // It can't go beside itself.
        let Some(mut at) = at else { return };
        let beside = match to {
            Spot::Before(id) | Spot::After(id) | Spot::With(id) => self.get(id).and_then(|tab| tab.stack),
            Spot::In(id) => Some(id),
            Spot::Ahead(_) | Spot::Past(_) | Spot::End => None,
        };
        let stack = match (piece, to) {
            (Piece::Stack(id), _) => {
                // Not in the middle of another.
                if let Some(other) = beside {
                    at = if matches!(to, Spot::Before(_)) { first_of(other) } else { after(other) }.unwrap_or(at);
                }
                Some(id)
            }
            (Piece::Tab(id), Spot::With(other)) if beside.is_none() => {
                let folder = |id| Some(apart(self.get(id)?.path.as_deref()?).0);
                let shared = folder(id).filter(|own| folder(other) == Some(own)).map(folder_name);
                let name = shared.filter(|name| !name.is_empty()).unwrap_or(UNNAMED).to_owned();
                let stack = self.new_stack(name, None);
                if let Some(other) = self.get_mut(other) {
                    other.stack = Some(stack);
                }
                Some(stack)
            }
            _ => beside,
        };
        let (mut moved, mut list): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut self.list).into_iter().partition(moves);
        moved.iter_mut().for_each(|tab| tab.stack = stack);
        list.splice(at..at, moved);
        self.list = list;
        self.tidy();
    }

    /// Put the notes of a folder in a stack, in this order. Ones with a tab keep
    /// it, and stay in the stack they are in, if any. A stack that the folder
    /// has already gets what it lacks.
    pub fn stack_folder(&mut self, folder: &str, notes: &[String]) {
        let old = self.stacks.iter().find(|stack| stack.folder.as_deref() == Some(folder)).map(|stack| stack.id);
        let stack = old.unwrap_or_else(|| self.new_stack(folder_name(folder).to_owned(), Some(folder.to_owned())));
        let is_note = |tab: &Tab| tab.stack.is_none() && tab.path.as_ref().is_some_and(|path| notes.contains(path));
        // After the current tab, which may be one of them.
        let at = match old {
            Some(id) => self.list.iter().rposition(|tab| tab.stack == Some(id)).map_or(0, |at| at + 1),
            None => whole(&self.list, self.at()).end,
        };
        let at = at - self.list[..at].iter().filter(|tab| is_note(tab)).count();
        let (mut loose, mut list): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut self.list).into_iter().partition(is_note);
        let mut added = Vec::new();
        for path in notes {
            if list.iter().any(|tab| tab.path.as_ref() == Some(path)) {
                continue;
            }
            let own = loose.iter().position(|tab| tab.path.as_ref() == Some(path)).map(|at| loose.swap_remove(at));
            let tab = own.unwrap_or_else(|| new_tab(Some(path.clone())));
            added.push(Tab { stack: Some(stack), ..tab });
        }
        list.splice(at..at, added);
        self.list = list;
        self.fold(stack, false);
        self.tidy();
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
            let (folder, name) = apart(tab.path.as_deref().unwrap_or("Untitled"));
            (folder_name(folder), name)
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
        Tabs::remembered(names.iter().map(|name| (*name).to_owned()).collect(), Vec::new(), names[at])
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

    /// The tabs as they are in the bar: "[name a b]" for a stack.
    fn bar(tabs: &Tabs) -> String {
        let mut text = String::new();
        let mut last = None;
        for tab in &tabs.list {
            if tab.stack != last {
                if last.is_some() {
                    text.push(']');
                }
                if let Some(stack) = tab.stack {
                    text += &format!(" [{}", tabs.stack(stack).unwrap().name);
                }
            }
            last = tab.stack;
            text += &format!(" {}", apart(tab.path.as_deref().unwrap_or("-")).1);
        }
        text + if last.is_some() { "]" } else { "" }
    }

    fn id(tabs: &Tabs, path: &str) -> u32 {
        tabs.with_path(path).unwrap()
    }

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_tab_dropped_on_another_makes_a_stack() {
        let mut tabs = tabs(&["/n/a", "/n/b", "/m/c", "/n/d"], 0);
        let [a, b, c, d] = ["/n/a", "/n/b", "/m/c", "/n/d"].map(|path| id(&tabs, path));
        tabs.move_to(Piece::Tab(d), Spot::With(a));
        assert_eq!(bar(&tabs), " [n a d] b c");
        tabs.move_to(Piece::Tab(c), Spot::Before(d));
        assert_eq!(bar(&tabs), " [n a c d] b");
        tabs.move_to(Piece::Tab(a), Spot::End);
        assert_eq!(bar(&tabs), " [n c d] b a");
        tabs.move_to(Piece::Tab(d), Spot::Ahead(tabs.current_stack().unwrap_or(tabs.stacks[0].id)));
        assert_eq!(bar(&tabs), " d c b a", "one tab is no stack");
        tabs.move_to(Piece::Tab(b), Spot::With(c));
        assert_eq!(bar(&tabs), " d [Stack c b] a");
        tabs.move_to(Piece::Tab(b), Spot::With(b));
        assert_eq!(bar(&tabs), " d [Stack c b] a");
    }

    #[test]
    fn a_stack_moves_as_one() {
        let mut tabs = tabs(&["/n/a", "/n/b", "/m/c", "/m/d", "/x"], 4);
        let [a, b, c, d, x] = ["/n/a", "/n/b", "/m/c", "/m/d", "/x"].map(|path| id(&tabs, path));
        tabs.move_to(Piece::Tab(b), Spot::With(a));
        tabs.move_to(Piece::Tab(d), Spot::With(c));
        let [n, m] = [a, c].map(|id| tabs.get(id).unwrap().stack.unwrap());
        tabs.move_to(Piece::Stack(n), Spot::Before(d));
        assert_eq!(bar(&tabs), " [n a b] [m c d] x");
        tabs.move_to(Piece::Stack(n), Spot::After(c));
        assert_eq!(bar(&tabs), " [m c d] [n a b] x");
        tabs.move_to(Piece::Stack(n), Spot::Ahead(m));
        assert_eq!(bar(&tabs), " [n a b] [m c d] x");
        tabs.move_to(Piece::Stack(n), Spot::After(x));
        assert_eq!(bar(&tabs), " [m c d] x [n a b]");
        tabs.move_to(Piece::Stack(n), Spot::After(a));
        assert_eq!(bar(&tabs), " [m c d] x [n a b]");
        tabs.unstack(m);
        assert_eq!(bar(&tabs), " c d x [n a b]");
    }

    #[test]
    fn a_folder_opens_as_a_stack() {
        let mut tabs = tabs(&["/x", "/n/b", "/y"], 1);
        tabs.stack_folder("/n", &paths(&["/n/a", "/n/b", "/n/c"]));
        assert_eq!(bar(&tabs), " x [n a b c] y");
        assert_eq!(tabs.current(), id(&tabs, "/n/b"));
        // Again, after one was closed and a new one came.
        let (x, a) = (id(&tabs, "/x"), id(&tabs, "/n/a"));
        tabs.go(x);
        tabs.remove(a);
        tabs.fold(tabs.stacks[0].id, true);
        tabs.stack_folder("/n", &paths(&["/n/a", "/n/b", "/n/c", "/n/d"]));
        assert_eq!(bar(&tabs), " x [n b c a d] y");
        assert!(!tabs.stacks[0].folded);
        // One of these is in a stack already, so the other is alone.
        tabs.stack_folder("/n/c", &paths(&["/n/c", "/n/c2"]));
        assert_eq!(bar(&tabs), " x c2 [n b c a d] y");
    }

    #[test]
    fn a_new_tab_stays_out_of_the_stack() {
        let mut tabs = tabs(&["/n/a", "/n/b", "/y"], 0);
        tabs.stack_folder("/n", &paths(&["/n/a", "/n/b"]));
        tabs.add();
        assert_eq!(bar(&tabs), " [n a b] - y");
    }

    #[test]
    fn folded_tabs_are_passed_over() {
        let mut tabs = tabs(&["/x", "/n/a", "/n/b", "/y"], 0);
        tabs.stack_folder("/n", &paths(&["/n/a", "/n/b"]));
        let [x, a, b, y] = ["/x", "/n/a", "/n/b", "/y"].map(|path| id(&tabs, path));
        let n = tabs.stacks[0].id;
        assert_eq!((tabs.step(true), tabs.neighbour()), (a, Some(a)));
        tabs.fold(n, true);
        assert_eq!((tabs.step(true), tabs.step(false), tabs.neighbour()), (y, y, Some(y)));
        tabs.go(b);
        assert!(!tabs.stacks[0].folded, "what is open shows");
        assert_eq!(tabs.neighbour(), Some(a), "the rest of the stack comes first");
        tabs.fold(n, true);
        assert_eq!((tabs.step(true), tabs.step(false)), (y, x));
    }

    #[test]
    fn closing_a_stack_leaves_what_has_edits() {
        let mut tabs = tabs(&["/n/a", "/n/b", "/n/c", "/y"], 0);
        tabs.stack_folder("/n", &paths(&["/n/a", "/n/b", "/n/c"]));
        let [a, c, y] = ["/n/a", "/n/c", "/y"].map(|path| id(&tabs, path));
        tabs.put_away(draft("typed"), None);
        tabs.go(y);
        assert_eq!(tabs.remove_settled(tabs.in_stack(tabs.stacks[0].id)), [a]);
        assert_eq!(bar(&tabs), " a y");
        assert_eq!(tabs.remove_settled(vec![c, y]), [y]);
    }

    #[test]
    fn notes_that_are_gone_lose_their_tab() {
        let mut tabs = tabs(&["/a", "/b", "/c", "/d"], 1);
        let [b, c] = ["/b", "/c"].map(|path| id(&tabs, path));
        tabs.go(c);
        tabs.put_away(draft("typed"), None);
        tabs.go(b);
        tabs.put_away(None, None);
        tabs.keep_notes(&paths(&["/a"]));
        assert_eq!((bar(&tabs).as_str(), tabs.current()), (" a c", c), "it has unsaved edits");
        tabs.go(c);
        tabs.keep_notes(&[]);
        assert_eq!((tabs.list.len(), tabs.paths().len()), (1, 0));
    }

    #[test]
    fn ids_are_of_one_set_of_tabs() {
        let (one, other) = (tabs(&["/a"], 0), tabs(&["/a"], 0));
        assert_ne!(one.current(), other.current());
    }

    #[test]
    fn stacks_come_back() {
        let mut old = tabs(&["/x", "/n/a", "/n/b", "/n/c"], 0);
        old.stack_folder("/n", &paths(&["/n/a", "/n/b", "/n/c"]));
        old.fold(old.stacks[0].id, true);
        old.rename_stack(old.stacks[0].id, " Mine ");
        let back = Tabs::remembered(old.paths(), old.saved_stacks(), "/n/b");
        assert_eq!(bar(&back), " x [Mine a b c]");
        assert!(back.stacks[0].folded && back.stacks[0].folder.as_deref() == Some("/n"));
        // Some of the files are gone, or were never beside each other.
        let back = Tabs::remembered(paths(&["/n/a", "/x"]), old.saved_stacks(), "/n/c");
        assert_eq!(bar(&back), " a x c");
    }
}
