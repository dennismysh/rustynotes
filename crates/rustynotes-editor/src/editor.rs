//! The state of the editor, and the one way to change it.

use crate::change::{Change, Changes, Side};
use crate::selection::{Range, Selection};
use crate::syntax::Syntax;
use crate::text::Text;

/// Typing that pauses for longer than this starts a new undo step.
const PAUSE_MS: f64 = 500.0;
const MAX_UNDO: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditKind {
    /// Typing and deleting next to the last edit joins its undo step.
    Typing,
    Other,
}

#[derive(Clone, Debug)]
struct Step {
    /// What turns the text back, last edit first.
    undo: Vec<Changes>,
    before: Selection,
    after: Selection,
}

#[derive(Clone, Debug, Default)]
struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// When and where typing was last added to the newest step.
    open: Option<(f64, Changes)>,
}

/// Hidden text: from the end of a line to the end of a later one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    pub from: usize,
    pub to: usize,
}

#[derive(Debug)]
pub struct Editor {
    text: Text,
    selection: Selection,
    syntax: Syntax,
    folds: Vec<Fold>,
    history: History,
    /// Selections before the cursor was last moved, for undoing that.
    moves: Vec<Selection>,
    moves_undone: Vec<Selection>,
    last_move: f64,
    /// Closing brackets the editor added, which can be typed over.
    pub(crate) closers: Vec<usize>,
    /// The note uses Windows line endings throughout.
    crlf: bool,
    revision: u64,
    /// The time, for deciding what one undo step is.
    pub now: f64,
}

impl Editor {
    pub fn new(note: &str) -> Self {
        let crlf = note.contains("\r\n") && note.matches('\n').count() == note.matches("\r\n").count()
            && note.matches('\r').count() == note.matches("\r\n").count();
        let text = Text::new(normalize(note));
        Self {
            syntax: Syntax::new(&text),
            text,
            selection: Selection::cursor(0),
            folds: Vec::new(),
            history: History::default(),
            moves: Vec::new(),
            moves_undone: Vec::new(),
            last_move: f64::NEG_INFINITY,
            closers: Vec::new(),
            crlf,
            revision: 0,
            now: 0.0,
        }
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    /// The note as it should be saved.
    pub fn note(&self) -> String {
        if self.crlf {
            self.text.as_str().replace('\n', "\r\n")
        } else {
            self.text.as_str().to_owned()
        }
    }

    /// Goes up whenever the text changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn syntax(&self) -> &Syntax {
        &self.syntax
    }

    pub fn folds(&self) -> &[Fold] {
        &self.folds
    }

    /// Change the text. Without a `selection`, the current one moves along.
    pub fn edit(&mut self, changes: Changes, selection: Option<Selection>, kind: EditKind) {
        if changes.is_empty() {
            if let Some(selection) = selection {
                self.select(selection);
            }
            return;
        }
        let before = self.selection.clone();
        let after = selection.unwrap_or_else(|| before.map(&changes, Side::After));
        let inverse = self.replace_text(&changes);
        self.set_selection(after.clone());

        let joins = kind == EditKind::Typing
            && self
                .history
                .open
                .as_ref()
                .is_some_and(|(at, last)| self.now - at < PAUSE_MS && next_to(last, &changes));
        self.history.undone.clear();
        match self.history.done.last_mut() {
            Some(step) if joins => {
                step.undo.insert(0, inverse.clone());
                step.after = after;
            }
            _ => {
                self.history.done.push(Step { undo: vec![inverse.clone()], before, after });
                if self.history.done.len() > MAX_UNDO {
                    self.history.done.remove(0);
                }
            }
        }
        self.history.open = (kind == EditKind::Typing).then_some((self.now, inverse));
        self.moves.clear();
        self.moves_undone.clear();
    }

    /// Returns what undoes `changes`.
    fn replace_text(&mut self, changes: &Changes) -> Changes {
        let (text, inverse) = changes.apply(self.text.as_str());
        let text = Text::new(text);
        let first = changes.iter().next().map_or(0, |c| self.text.line_at(c.from));
        let last = changes.iter().last().map_or(0, |c| self.text.line_at(c.to));
        self.syntax = self.syntax.update(&text, first, self.text.line_count() - 1 - last);
        self.text = text;
        self.revision += 1;
        self.folds.retain(|fold| !changes.touches(fold.from, fold.to));
        for fold in &mut self.folds {
            fold.from = changes.map(fold.from, Side::After);
            fold.to = changes.map(fold.to, Side::Before);
        }
        for closer in &mut self.closers {
            *closer = changes.map(*closer, Side::After);
        }
        inverse
    }

    fn set_selection(&mut self, selection: Selection) {
        let selection = selection.each(|range| Range {
            anchor: self.text.clamp(range.anchor),
            head: self.text.clamp(range.head),
            ..*range
        });
        let line = self.text.line_at(selection.main().head);
        self.closers.retain(|pos| *pos < self.text.len() && self.text.line_at(*pos) == line);
        for range in selection.ranges() {
            self.unfold_at(range.head);
        }
        self.selection = selection;
    }

    /// Move the cursors. Unfolds text that a cursor lands in.
    pub fn select(&mut self, selection: Selection) {
        if selection == self.selection {
            return;
        }
        self.history.open = None;
        // Moves in quick succession are undone together.
        let empty = |s: &Selection| s.ranges().iter().map(Range::is_empty).collect::<Vec<_>>();
        let joins = self.now - self.last_move < PAUSE_MS
            && self.moves.last().is_some_and(|last| empty(last) == empty(&selection));
        if !joins {
            self.moves.push(self.selection.clone());
        }
        self.last_move = self.now;
        self.moves_undone.clear();
        self.set_selection(selection);
    }

    /// Move the cursors, passing over folded text.
    pub fn move_to(&mut self, selection: Selection) {
        let old = self.selection.main().head;
        let selection = selection.each(|range| {
            let hidden = self.folds.iter().find(|fold| fold.from < range.head && range.head < fold.to);
            match hidden {
                Some(fold) => {
                    let head = if range.head > old { fold.to } else { fold.from };
                    range.moved(head, range.anchor != range.head)
                }
                None => *range,
            }
        });
        self.select(selection);
    }

    /// Make an edit at each cursor. `f` returns the changes for one of them,
    /// and where it goes if only those changes were made. If it returns `None`
    /// for any, nothing happens.
    pub(crate) fn edit_each(
        &mut self,
        kind: EditKind,
        f: impl Fn(&Self, &Range) -> Option<(Vec<Change>, Range)>,
    ) -> bool {
        let Some(edits) = self.selection.ranges().iter().map(|range| f(self, range)).collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let all = Changes::new(edits.iter().flat_map(|(changes, _)| changes.clone()).collect());
        let ranges = self
            .selection
            .ranges()
            .iter()
            .zip(&edits)
            .map(|(range, (own, result))| {
                let own = Changes::new(own.clone());
                let shift: isize = all
                    .iter()
                    .filter(|c| c.from < range.from() || (c.from == range.from() && c.to == c.from))
                    .filter(|c| !own.iter().any(|o| o == *c))
                    .map(|c| c.insert.len() as isize - (c.to - c.from) as isize)
                    .sum();
                let move_by = |pos: usize| pos.saturating_add_signed(shift);
                Range::new(move_by(result.anchor), move_by(result.head))
            })
            .collect();
        let selection = Selection::new(ranges, self.selection.main_index());
        self.edit(all, Some(selection), kind);
        true
    }

    /// Replace every selection with `text`.
    pub fn replace_selection(&mut self, text: &str, kind: EditKind) {
        self.edit_each(kind, |_, range| {
            let end = range.from() + text.len();
            Some((vec![Change::new(range.from(), range.to(), text)], Range::cursor(end)))
        });
    }

    pub fn undo(&mut self) -> bool {
        self.history.open = None;
        let Some(step) = self.history.done.pop() else { return false };
        let redo = self.revert(step);
        self.history.undone.push(redo);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.history.open = None;
        let Some(step) = self.history.undone.pop() else { return false };
        let undo = self.revert(step);
        self.history.done.push(undo);
        true
    }

    /// Take a step back. Returns the step that would make it again.
    fn revert(&mut self, step: Step) -> Step {
        let mut undo: Vec<Changes> = step.undo.iter().map(|changes| self.replace_text(changes)).collect();
        undo.reverse();
        self.set_selection(step.before.clone());
        self.moves.clear();
        self.moves_undone.clear();
        Step { undo, before: step.after, after: step.before }
    }

    /// Put the cursors back where they were before they last moved.
    pub fn undo_move(&mut self) -> bool {
        let Some(selection) = self.moves.pop() else { return false };
        self.moves_undone.push(self.selection.clone());
        self.set_selection(selection);
        true
    }

    pub fn redo_move(&mut self) -> bool {
        let Some(selection) = self.moves_undone.pop() else { return false };
        self.moves.push(self.selection.clone());
        self.set_selection(selection);
        true
    }

    // ---- Folding ----

    /// The fold that starts on `line`.
    pub fn fold_on(&self, line: usize) -> Option<Fold> {
        let end = self.text.line_end(line);
        self.folds.iter().copied().find(|fold| fold.from == end)
    }

    pub fn fold(&mut self, line: usize) -> bool {
        let Some(end) = self.syntax.fold_end(line) else { return false };
        let fold = Fold { from: self.text.line_end(line), to: self.text.line_end(end) };
        if self.folds.contains(&fold) {
            return false;
        }
        self.folds.push(fold);
        self.folds.sort_by_key(|fold| (fold.from, fold.to));
        // A cursor cannot stay in hidden text.
        let hidden = |pos: usize| fold.from < pos && pos <= fold.to;
        self.selection = self.selection.each(|range| {
            if hidden(range.head) || hidden(range.anchor) {
                let visible = |pos: usize| if hidden(pos) { fold.from } else { pos };
                Range::new(visible(range.anchor), visible(range.head))
            } else {
                *range
            }
        });
        true
    }

    pub fn unfold(&mut self, line: usize) -> bool {
        let end = self.text.line_end(line);
        let count = self.folds.len();
        self.folds.retain(|fold| fold.from != end);
        self.folds.len() != count
    }

    pub fn toggle_fold(&mut self, line: usize) -> bool {
        self.unfold(line) || self.fold(line)
    }

    pub fn fold_all(&mut self) -> bool {
        let mut line = 0;
        let mut any = false;
        while line < self.text.line_count() {
            match self.syntax.fold_end(line) {
                Some(end) => {
                    any |= self.fold(line);
                    line = end + 1;
                }
                None => line += 1,
            }
        }
        any
    }

    pub fn unfold_all(&mut self) -> bool {
        let any = !self.folds.is_empty();
        self.folds.clear();
        any
    }

    fn unfold_at(&mut self, pos: usize) {
        self.folds.retain(|fold| !(fold.from < pos && pos < fold.to));
    }

    /// The lines that are not folded away.
    pub fn visible_lines(&self) -> Vec<usize> {
        let mut lines = Vec::with_capacity(self.text.line_count());
        let mut folds = self.folds.iter().peekable();
        let mut line = 0;
        while line < self.text.line_count() {
            lines.push(line);
            let end = self.text.line_end(line);
            let mut next = line + 1;
            while let Some(fold) = folds.next_if(|fold| fold.from <= end) {
                if fold.from == end {
                    next = next.max(self.text.line_at(fold.to) + 1);
                }
            }
            line = next;
        }
        lines
    }
}

/// Whether `new` starts or ends where `last`, now undone by it, left off.
fn next_to(last: &Changes, new: &Changes) -> bool {
    last.iter().count() == new.iter().count()
        && new.iter().any(|n| last.iter().any(|l| n.from <= l.to && n.to >= l.from))
}

/// `\n` line breaks only.
pub(crate) fn normalize(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}
