//! Deleting, and joining what is left.

use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Inline, Marks};
use crate::node::{Kind, Node, Path};

impl Rich {
    /// Delete what is selected. Returns whether anything was.
    pub fn delete_selection(&mut self) -> bool {
        let selection = self.selection;
        !selection.is_empty() && self.delete(selection.from(), selection.to())
    }

    pub fn delete(&mut self, from: Pos, to: Pos) -> bool {
        let (from, to) = (self.clamp(from.min(to)), self.clamp(from.max(to)));
        if from == to {
            return false;
        }
        // Deleting letters one by one is one step, like typing.
        let kind = if from.leaf == to.leaf && self.selection.is_empty() { EditKind::Typing } else { EditKind::Other };
        self.edit(kind, |rich| Some(Selection::cursor(rich.delete_between(from, to))))
    }

    /// The table that a leaf is in.
    pub(crate) fn table_of(&self, path: &Path) -> Option<Path> {
        (self.root.at(path).kind == Kind::Cell).then(|| path[..path.len() - 2].to_vec())
    }

    pub(crate) fn delete_between(&mut self, from: Pos, to: Pos) -> Pos {
        if from.leaf == to.leaf {
            let text = self.leaf(from.leaf).text.replace(from.at..to.at, &Inline::default());
            self.set_text(from.leaf, text);
            return from;
        }
        let (first, last) = (self.leaf_path(from.leaf), self.leaf_path(to.leaf));
        let (from_table, to_table) = (self.table_of(&first), self.table_of(&last));
        if from_table.is_some() || to_table.is_some() {
            // Cells are emptied, not joined.
            for (leaf, part) in self.parts_of(from, to).into_iter().rev() {
                let table = self.table_of(&self.leaf_path(leaf));
                let edge = leaf == from.leaf || leaf == to.leaf;
                if edge || table.is_some() && (table == from_table || table == to_table) {
                    let text = self.leaf(leaf).text.replace(part, &Inline::default());
                    self.set_text(leaf, text);
                } else {
                    self.root.remove(&self.leaf_path(leaf));
                }
            }
            return from;
        }

        let tail = &self.leaf(to.leaf).text;
        let tail = tail.slice(to.at..tail.len());
        // What else is in the last list item goes along with its text.
        let (index, parent) = last.split_last().expect("a leaf is in something");
        let mut rest = Vec::new();
        if matches!(self.root.at(parent).kind, Kind::Item { .. }) && *index == 0 && !first.starts_with(parent) {
            rest = self.root.change(parent).children.split_off(1);
        }
        for leaf in (from.leaf + 1..=to.leaf).rev() {
            self.root.remove(&self.leaf_path(leaf));
        }
        let node = self.root.change(&first);
        let tail = if node.kind.is_verbatim() { Inline::plain(&tail.text()) } else { tail };
        if node.kind == Kind::Rule {
            node.kind = Kind::Paragraph;
        }
        node.text = node.text.slice(0..from.at).join(&tail);
        let (index, parent) = first.split_last().expect("a leaf is in something");
        self.root.change(parent).children.splice(index + 1..index + 1, rest);
        from
    }

    /// Backspace with the cursor at the start of a leaf, or anywhere right
    /// after a typing shortcut, which takes that back.
    pub fn delete_backward_at_start(&mut self) -> bool {
        let leaf = self.selection.head.leaf;
        let path = self.leaf_path(leaf);
        let node = self.root.at(&path).clone();
        let here = Pos::new(leaf, 0);
        let (index, parent) = path.split_last().map(|(i, p)| (*i, p.to_vec())).expect("a leaf is in something");
        let parent_kind = self.root.at(&parent).kind.clone();
        let previous = leaf.checked_sub(1).map(|leaf| (Pos::new(leaf, self.leaf(leaf).text.len()), self.leaf(leaf).clone()));

        match node.kind {
            Kind::Cell => return false,
            Kind::Heading(_) => return self.make(here, |rich| rich.root.change(&path).kind = Kind::Paragraph),
            Kind::Code { .. } | Kind::Raw(_) if node.text.is_empty() => {
                return self.make(here, |rich| rich.root.change(&path).kind = Kind::Paragraph);
            }
            Kind::Rule => {
                return self.make(here, |rich| *rich.root.change(&path) = Node::paragraph(Inline::default()));
            }
            _ => {}
        }
        if matches!(parent_kind, Kind::Item { .. }) && index == 0 {
            let (item, list) = parent.split_last().map(|(i, p)| (*i, p.to_vec())).expect("an item is in a list");
            if item == 0 {
                return self.make(here, |rich| rich.lift_item(&parent));
            }
            if node.text.is_empty() && self.root.at(&parent).children.len() == 1 {
                let end = previous.map_or(here, |(end, _)| end);
                return self.make(end, |rich| rich.root.remove(&parent));
            }
            // Its text goes on as another paragraph of the item before.
            return self.make(here, |rich| {
                let list = rich.root.change(&list);
                let children = list.children.remove(item).children.clone();
                Rc::make_mut(&mut list.children[item - 1]).children.extend(children);
            });
        }
        if parent_kind == Kind::Quote && index == 0 {
            return self.make(here, |rich| rich.lift_blocks(&parent, 0..=0));
        }
        let Some((end, previous)) = previous else { return false };
        let before = Pos::new(leaf - 1, 0);
        if previous.kind == Kind::Rule || previous.is_blank() && self.leaf_path(leaf - 1).len() == path.len() {
            return self.make(before, |rich| rich.root.remove(&rich.leaf_path(before.leaf)));
        }
        if previous.kind == Kind::Cell || previous.kind.is_verbatim() || node.kind.is_verbatim() {
            if node.is_blank() {
                return self.make(end, |rich| rich.root.remove(&path));
            }
            self.select(Selection::cursor(end));
            return true;
        }
        self.edit(EditKind::Other, |rich| Some(Selection::cursor(rich.delete_between(end, here))))
    }

    /// Delete with the cursor at the end of a leaf.
    pub fn delete_forward_at_end(&mut self) -> bool {
        let here = self.selection.head;
        if here.leaf + 1 >= self.root.leaf_count() {
            return false;
        }
        let path = self.leaf_path(here.leaf);
        let (node, next) = (self.leaf(here.leaf).clone(), self.leaf(here.leaf + 1).clone());
        if node.kind == Kind::Cell {
            return false;
        }
        if node.is_blank() && self.root.at(&path[..path.len() - 1]).children.len() > 1 || node.kind == Kind::Rule {
            return self.make(Pos::new(here.leaf, 0), |rich| rich.root.remove(&path));
        }
        if next.kind == Kind::Rule || next.is_blank() {
            return self.make(here, |rich| rich.root.remove(&rich.leaf_path(here.leaf + 1)));
        }
        if next.kind == Kind::Cell || next.kind.is_verbatim() || node.kind.is_verbatim() {
            return false;
        }
        self.edit(EditKind::Other, |rich| Some(Selection::cursor(rich.delete_between(here, Pos::new(here.leaf + 1, 0)))))
    }

    /// An edit that leaves the cursor at `cursor`.
    pub(crate) fn make(&mut self, cursor: Pos, f: impl FnOnce(&mut Self)) -> bool {
        self.edit(EditKind::Other, |rich| {
            f(rich);
            Some(Selection::cursor(cursor))
        })
    }

    /// The formatting that text typed over a part of a leaf gets.
    pub(crate) fn marks_over(&self, leaf: usize, from: usize, to: usize) -> Marks {
        let node = self.leaf(leaf);
        if !node.kind.has_format() {
            return Marks::default();
        }
        if from == to {
            return node.text.marks_at(from);
        }
        let first = node.text.slice(from..to).runs().first().map(|run| run.marks.clone()).unwrap_or_default();
        Marks { raw: node.text.marks_at(from).raw.filter(|raw| first.raw == Some(*raw)), escape: Default::default(), ..first }
    }
}
