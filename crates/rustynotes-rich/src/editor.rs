//! The state of the editor: the note, the selection and the history.

use std::ops::Range;
use std::rc::Rc;

use rustynotes_common::template::Moment;
use rustynotes_common::TaskChange;

use crate::inline::{Inline, Marks};
use crate::node::{Kind, Node, Path};
use crate::read::{read, Definitions};
use crate::rules::check_raw;
use crate::tasks;
use crate::write::Writer;

/// Typing that pauses for longer than this starts a new undo step.
const PAUSE_MS: f64 = 500.0;
const MAX_UNDO: usize = 1000;

/// A place in the text: which leaf, counting from the start of the note, and
/// how many bytes into its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub leaf: usize,
    pub at: usize,
}

impl Pos {
    pub fn new(leaf: usize, at: usize) -> Self {
        Self { leaf, at }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// The end that stays when the selection is extended.
    pub anchor: Pos,
    pub head: Pos,
}

impl Selection {
    pub fn cursor(pos: Pos) -> Self {
        Self { anchor: pos, head: pos }
    }

    pub fn from(&self) -> Pos {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> Pos {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditKind {
    /// Typing and deleting right after the last such edit joins its step.
    Typing,
    Other,
}

#[derive(Clone)]
struct Step {
    root: Node,
    selection: Selection,
}

pub struct Rich {
    pub(crate) root: Node,
    pub(crate) selection: Selection,
    /// Formatting that was turned on or off for what is typed next.
    pub(crate) stored: Option<Marks>,
    head: Rc<str>,
    tail: Rc<str>,
    definitions: Definitions,
    /// The note uses Windows line endings throughout.
    crlf: bool,
    /// What was opened, and the tree for it.
    opened: String,
    opened_blocks: Vec<Rc<Node>>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// When and where the last typing was.
    typing: Option<(f64, Pos)>,
    /// The last thing that happened was a typing shortcut.
    pub(crate) shortcut: bool,
    /// Typing shortcuts are off, while an input method is composing.
    pub composing: bool,
    /// The time, for deciding what one undo step is.
    pub now: f64,
    /// What day it is. Without it, words like `due:friday` stay as they are.
    pub today: Option<Moment>,
}

impl Rich {
    pub fn new(note: &str) -> Self {
        let breaks = note.matches('\n').count();
        let crlf = breaks > 0 && note.matches("\r\n").count() == breaks && note.matches('\r').count() == breaks;
        let source = if note.contains('\r') { note.replace("\r\n", "\n").replace('\r', "\n") } else { note.to_owned() };
        let found = read(&source, None);
        let mut rich = Self {
            opened_blocks: found.root.children.clone(),
            root: found.root,
            selection: Selection::default(),
            stored: None,
            head: found.head,
            tail: if source.is_empty() { "\n".into() } else { found.tail },
            definitions: found.definitions,
            crlf,
            opened: note.to_owned(),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            shortcut: false,
            composing: false,
            now: 0.0,
            today: None,
        };
        rich.tidy();
        rich
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    pub fn just_ran_shortcut(&self) -> bool {
        self.shortcut
    }

    /// Whether formatting was chosen for what is typed next.
    pub fn has_stored_format(&self) -> bool {
        self.stored.is_some()
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// The note as it should be saved.
    pub fn note(&self) -> String {
        // Blank paragraphs for writing in are not part of it.
        let count = self.root.children.iter().rposition(|n| !n.is_blank() || n.src.is_some()).map_or(0, |i| i + 1);
        let blocks = &self.root.children[..count];
        let same = |(a, b): (&Rc<Node>, &Rc<Node>)| Rc::ptr_eq(a, b);
        if count == self.opened_blocks.len() && blocks.iter().zip(&self.opened_blocks).all(same) {
            return self.opened.clone();
        }
        let note = Writer { definitions: &self.definitions }.note(&self.root, &self.head, &self.tail);
        if self.crlf { note.replace('\n', "\r\n") } else { note }
    }

    /// Change the task on `line` of the note, where it says `source`.
    /// Nothing else changes, also not how the task is written.
    pub fn change_task(&mut self, line: usize, source: &str, change: &TaskChange) -> bool {
        let note = self.note().replace("\r\n", "\n").replace('\r', "\n");
        let Some((note, _)) = tasks::change(&note, line, source, change) else { return false };
        self.edit(EditKind::Other, |rich| {
            let mut root = read(&note, Some(&rich.definitions)).root;
            // The page draws only the blocks that aren't the same ones.
            for (new, old) in root.children.iter_mut().zip(&rich.root.children) {
                if new.src.is_some() && new.src == old.src {
                    *new = old.clone();
                }
            }
            rich.root = root;
            rich.keep()
        })
    }

    pub fn leaf_path(&self, leaf: usize) -> Path {
        let mut path = Vec::new();
        let mut node = &self.root;
        let mut left = leaf;
        while !node.kind.is_leaf() {
            let mut index = 0;
            while index + 1 < node.children.len() && left >= node.children[index].leaf_count() {
                left -= node.children[index].leaf_count();
                index += 1;
            }
            path.push(index);
            node = &node.children[index];
        }
        path
    }

    pub fn leaf(&self, leaf: usize) -> &Node {
        self.root.at(&self.leaf_path(leaf))
    }

    pub(crate) fn clamp(&self, pos: Pos) -> Pos {
        let leaf = pos.leaf.min(self.root.leaf_count() - 1);
        let text = self.leaf(leaf).text.text();
        let mut at = pos.at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        Pos { leaf, at }
    }

    /// The user moved the cursor or selected something.
    pub fn select(&mut self, selection: Selection) {
        let selection = Selection { anchor: self.clamp(selection.anchor), head: self.clamp(selection.head) };
        if selection != self.selection {
            self.selection = selection;
            self.stored = None;
            self.typing = None;
            self.shortcut = false;
        }
    }

    /// Make a change that can be undone. `f` returns the new selection, or
    /// `None` if there was nothing to do.
    pub(crate) fn edit(&mut self, kind: EditKind, f: impl FnOnce(&mut Self) -> Option<Selection>) -> bool {
        let before = Step { root: self.root.clone(), selection: self.selection };
        let Some(selection) = f(self) else {
            self.root = before.root;
            return false;
        };
        self.tidy();
        self.selection = Selection { anchor: self.clamp(selection.anchor), head: self.clamp(selection.head) };
        let joins = kind == EditKind::Typing
            && self.typing.is_some_and(|(at, pos)| self.now - at < PAUSE_MS && pos == before.selection.head)
            && !self.undo.is_empty();
        if !joins {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing = (kind == EditKind::Typing).then_some((self.now, self.selection.head));
        self.stored = None;
        self.shortcut = false;
        true
    }

    pub fn undo(&mut self) -> bool {
        let step = self.undo.pop();
        let Some(now) = step.map(|step| self.go_to(step)) else { return false };
        self.redo.push(now);
        true
    }

    pub fn redo(&mut self) -> bool {
        let step = self.redo.pop();
        let Some(now) = step.map(|step| self.go_to(step)) else { return false };
        self.undo.push(now);
        true
    }

    fn go_to(&mut self, step: Step) -> Step {
        let now = Step { root: std::mem::replace(&mut self.root, step.root), selection: self.selection };
        self.selection = step.selection;
        self.typing = None;
        self.stored = None;
        self.shortcut = false;
        now
    }

    /// There is always a paragraph at the end to write in.
    fn tidy(&mut self) {
        self.root.repair();
        check_raw(&mut self.root);
        if self.root.children.last().is_none_or(|last| last.kind != Kind::Paragraph) {
            self.root.children.push(Rc::new(Node::paragraph(Inline::default())));
        }
    }

    // ---- For the commands ----

    /// Put `text` in a leaf.
    pub(crate) fn set_text(&mut self, leaf: usize, text: Inline) {
        let path = self.leaf_path(leaf);
        self.root.change(&path).text = text;
    }

    /// The part of each leaf that is selected.
    pub(crate) fn parts(&self) -> Vec<(usize, Range<usize>)> {
        self.parts_of(self.selection.from(), self.selection.to())
    }

    pub(crate) fn parts_of(&self, from: Pos, to: Pos) -> Vec<(usize, Range<usize>)> {
        (from.leaf..=to.leaf)
            .map(|leaf| {
                let start = if leaf == from.leaf { from.at } else { 0 };
                let end = if leaf == to.leaf { to.at } else { self.leaf(leaf).text.len() };
                (leaf, start..end)
            })
            .collect()
    }
}
