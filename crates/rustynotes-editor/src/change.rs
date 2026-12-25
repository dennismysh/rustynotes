//! Edits to the text, and how positions move across them.

/// Replace `from..to` with `insert`.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}

impl Change {
    pub fn new(from: usize, to: usize, insert: impl Into<String>) -> Self {
        Self { from, to, insert: insert.into() }
    }

    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self::new(at, at, text)
    }

    pub fn delete(from: usize, to: usize) -> Self {
        Self::new(from, to, "")
    }
}

/// Which side of text inserted at a position the position ends up on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Before,
    After,
}

/// Changes made at the same time. Positions all refer to the text before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes(Vec<Change>);

impl Changes {
    /// Sorts `changes`. Any that repeats or overlaps an earlier one is dropped.
    pub fn new(mut changes: Vec<Change>) -> Self {
        changes.retain(|c| c.from < c.to || !c.insert.is_empty());
        changes.sort_by_key(|c| (c.from, c.to));
        let mut kept: Vec<Change> = Vec::with_capacity(changes.len());
        for change in changes {
            if kept.last().is_none_or(|last| change.from >= last.to && *last != change) {
                kept.push(change);
            }
        }
        Self(kept)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Change> {
        self.0.iter()
    }

    /// The changed text, and the changes that turn it back.
    pub fn apply(&self, text: &str) -> (String, Changes) {
        let grown: usize = self.0.iter().map(|c| c.insert.len()).sum();
        let mut out = String::with_capacity(text.len() + grown);
        let mut inverse = Vec::with_capacity(self.0.len());
        let mut done = 0;
        for change in &self.0 {
            out.push_str(&text[done..change.from]);
            let from = out.len();
            out.push_str(&change.insert);
            inverse.push(Change::new(from, out.len(), &text[change.from..change.to]));
            done = change.to;
        }
        out.push_str(&text[done..]);
        (out, Changes(inverse))
    }

    /// Where `pos` is afterwards.
    pub fn map(&self, pos: usize, side: Side) -> usize {
        let mut added = 0;
        let mut removed = 0;
        for change in &self.0 {
            if change.from > pos || (change.from == pos && change.to == pos && side == Side::Before) {
                break;
            }
            let start = change.from + added - removed;
            if pos < change.to || (pos == change.from && change.from < change.to) {
                return if side == Side::Before || pos == change.from { start } else { start + change.insert.len() };
            }
            added += change.insert.len();
            removed += change.to - change.from;
        }
        pos + added - removed
    }

    /// Whether anything strictly inside `from..to`, or `to` itself, changes.
    pub fn touches(&self, from: usize, to: usize) -> bool {
        self.0.iter().any(|c| c.to > from && c.from <= to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_and_undo() {
        let changes = Changes::new(vec![Change::insert(5, "!"), Change::new(0, 1, "J")]);
        let (text, inverse) = changes.apply("hello world");
        assert_eq!(text, "Jello! world");
        assert_eq!(inverse.apply(&text).0, "hello world");
    }

    #[test]
    fn positions_move() {
        let changes = Changes::new(vec![Change::insert(2, "xx"), Change::delete(4, 6)]);
        assert_eq!(changes.map(1, Side::After), 1);
        assert_eq!(changes.map(2, Side::Before), 2);
        assert_eq!(changes.map(2, Side::After), 4);
        assert_eq!(changes.map(5, Side::After), 6);
        assert_eq!(changes.map(7, Side::Before), 7);
    }

    #[test]
    fn overlapping_changes_are_dropped() {
        let changes = Changes::new(vec![Change::delete(0, 4), Change::delete(2, 6), Change::delete(0, 4)]);
        assert_eq!(changes.iter().count(), 1);
    }
}
