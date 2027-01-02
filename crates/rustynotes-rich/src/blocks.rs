//! Moving, copying and deleting whole blocks, and adding new ones.

use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::alerts::Alert;
use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Inline, Marks, Raw};
use crate::node::{Align, Kind, Node, Path, RawBlock};
use crate::rules::raw_kind;

const NEW_COLUMNS: usize = 3;
const NEW_ROWS: usize = 3;
const NEW_DIAGRAM: &str = "flowchart LR\n  Start --> Finish";

fn is_front_matter(node: &Node) -> bool {
    node.kind == Kind::Raw(RawBlock::FrontMatter)
}

impl Rich {
    /// What the selection is in that can be moved as one: blocks, list items
    /// with all that is in them, or rows of a table.
    fn unit(&self) -> (Path, RangeInclusive<usize>) {
        let (mut path, mut range) = self.selected_blocks();
        loop {
            let node = self.root.at(&path);
            let is_part = match node.kind {
                Kind::Item { .. } | Kind::Row => true,
                // The header stays on top.
                Kind::Table { .. } => *range.start() == 0,
                _ => Alert::of(node).is_some(),
            };
            let Some(index) = path.last().copied().filter(|_| is_part) else { return (path, range) };
            path.pop();
            range = index..=index;
        }
    }

    /// The blocks to move, if they can go that way, and how many leaves they
    /// pass.
    fn way(&self, up: bool) -> Option<(Path, RangeInclusive<usize>, usize)> {
        let (mut path, mut range) = self.unit();
        // All of a quote or list goes as a whole.
        while range.end() - range.start() + 1 == self.root.at(&path).children.len() {
            let index = path.pop()?;
            if matches!(self.root.at(&path).kind, Kind::Item { .. }) {
                return None;
            }
            range = index..=index;
        }
        let node = self.root.at(&path);
        if node.children[range.clone()].iter().any(|node| is_front_matter(node)) {
            return None;
        }
        let next = if up { range.start().checked_sub(1)? } else { range.end() + 1 };
        let other = node.children.get(next)?;
        let is_header = next == 0 && matches!(node.kind, Kind::Table { .. });
        // The paragraph at the end is only there to write in.
        let is_end = node.kind == Kind::Root && next + 1 == node.children.len() && other.is_blank() && other.src.is_none();
        (!is_header && !is_end && !is_front_matter(other)).then(|| (path, range, other.leaf_count()))
    }

    pub fn can_move_block(&self, up: bool) -> bool {
        self.way(up).is_some()
    }

    /// Move the block, list item or table row with the cursor past the one
    /// before or after it.
    pub fn move_block(&mut self, up: bool) -> bool {
        let Some((path, range, passed)) = self.way(up) else { return false };
        let selection = self.selection;
        self.edit(EditKind::Other, |rich| {
            let children = &mut rich.root.change(&path).children;
            let (start, end) = if up { (range.start() - 1, *range.end()) } else { (*range.start(), range.end() + 1) };
            let children = &mut children[start..=end];
            // The space between blocks stays where it is.
            let leads: Vec<_> = children.iter().map(|child| child.lead.clone()).collect();
            if up {
                children.rotate_left(1);
            } else {
                children.rotate_right(1);
            }
            for (child, lead) in children.iter_mut().zip(leads) {
                if child.lead != lead {
                    Rc::make_mut(child).lead = lead;
                }
            }
            let moved = |pos: Pos| Pos::new(if up { pos.leaf - passed } else { pos.leaf + passed }, pos.at);
            Some(Selection { anchor: moved(selection.anchor), head: moved(selection.head) })
        })
    }

    /// Put a copy of the block, list item or table row after it, and go there.
    pub fn duplicate_block(&mut self) -> bool {
        let (path, range) = self.unit();
        let copies: Vec<Rc<Node>> = self.root.at(&path).children[range.clone()]
            .iter()
            .map(|node| Rc::new(Node { lead: None, nth: 0, ..Node::clone(node) }))
            .collect();
        if copies.iter().any(|node| is_front_matter(node)) {
            return false;
        }
        let selection = self.selection;
        let count: usize = copies.iter().map(|node| node.leaf_count()).sum();
        self.edit(EditKind::Other, |rich| {
            let after = range.end() + 1;
            rich.root.change(&path).children.splice(after..after, copies);
            let moved = |pos: Pos| Pos::new(pos.leaf + count, pos.at);
            Some(Selection { anchor: moved(selection.anchor), head: moved(selection.head) })
        })
    }

    pub fn delete_block(&mut self) -> bool {
        let (path, range) = self.unit();
        let first = self.root.leaves_before(&[path.as_slice(), &[*range.start()]].concat());
        self.make(Pos::new(first, 0), |rich| {
            for index in range.rev() {
                rich.root.remove(&[path.as_slice(), &[index]].concat());
            }
        })
    }

    // ---- New blocks ----

    /// Put `node` after the block with the cursor, or in its place if that is
    /// blank. Returns its first leaf.
    fn add_block(&mut self, node: Node) -> usize {
        let leaf = self.selection.to().leaf;
        let mut path = self.leaf_path(leaf);
        if self.root.at(&path).kind == Kind::Cell {
            path.truncate(path.len() - 2);
        }
        let (index, parent) = path.split_last().expect("a leaf is in something");
        // Items start with text, if only an empty one.
        let in_item = *index == 0 && matches!(self.root.at(parent).kind, Kind::Item { .. });
        let old = self.root.at(&path);
        if old.is_blank() && !in_item {
            let lead = old.lead.clone();
            self.root.change(parent).children[*index] = Rc::new(Node { lead, ..node });
            return leaf;
        }
        let after = self.root.leaves_before(&path) + old.leaf_count();
        self.root.change(parent).children.insert(index + 1, Rc::new(node));
        after
    }

    pub fn insert_table(&mut self) -> bool {
        self.edit(EditKind::Other, |rich| {
            let leaf = rich.add_block(new_table(vec![Inline::default(); NEW_COLUMNS], NEW_ROWS));
            Some(Selection::cursor(Pos::new(leaf, 0)))
        })
    }

    /// Enter after `| one | two |` makes it the header of a table.
    pub(crate) fn table_shortcut(&mut self) -> bool {
        let at = self.selection.head;
        let node = self.leaf(at.leaf);
        let text = node.text.text();
        let inside = text.trim_end().strip_prefix('|').and_then(|text| text.strip_suffix('|'));
        let Some(inside) = inside.filter(|_| node.kind == Kind::Paragraph && at.at == text.len()) else { return false };
        let is_plain = node.text.runs().iter().all(|run| run.marks.raw.is_none() && !run.marks.code || !run.text.contains('|'));
        let path = self.leaf_path(at.leaf);
        let (index, parent) = path.split_last().expect("a leaf is in something");
        let in_item = *index == 0 && matches!(self.root.at(parent).kind, Kind::Item { .. });
        if !is_plain || in_item || !inside.contains('|') || inside.contains(['\n', crate::BREAK, '\\']) {
            return false;
        }
        let mut start = 1;
        let mut cells = Vec::new();
        for cell in inside.split('|') {
            let from = start + cell.len() - cell.trim_start().len();
            cells.push(node.text.slice(from..(from + cell.trim().len())));
            start += cell.len() + 1;
        }
        if cells.iter().all(Inline::is_empty) {
            return false;
        }
        let first = Pos::new(at.leaf + cells.len(), 0);
        let (index, parent) = (*index, parent.to_vec());
        let done = self.make(first, |rich| {
            let parent = rich.root.change(&parent);
            let lead = parent.children[index].lead.clone();
            parent.children[index] = Rc::new(Node { lead, ..new_table(cells, 2) });
        });
        self.shortcut = true;
        done
    }

    pub fn insert_rule(&mut self) -> bool {
        self.edit(EditKind::Other, |rich| {
            let leaf = rich.add_block(Node::leaf(Kind::Rule, Inline::default()));
            let path = rich.leaf_path(leaf);
            let (index, parent) = path.split_last().expect("a leaf is in something");
            let parent = rich.root.change(parent);
            if parent.children.get(index + 1).is_none_or(|next| next.kind != Kind::Paragraph) {
                parent.children.insert(index + 1, Rc::new(Node::paragraph(Inline::default())));
            }
            Some(Selection::cursor(Pos::new(leaf + 1, 0)))
        })
    }

    pub fn insert_diagram(&mut self) -> bool {
        self.edit(EditKind::Other, |rich| {
            let leaf = rich.add_block(Node::leaf(Kind::code("mermaid"), Inline::plain(NEW_DIAGRAM)));
            Some(Selection::cursor(Pos::new(leaf, NEW_DIAGRAM.len())))
        })
    }

    /// Make the selected text an equation, or start one on lines of its own.
    pub fn insert_equation(&mut self) -> bool {
        let (from, to) = (self.selection.from(), self.selection.to());
        if from != to && from.leaf == to.leaf && self.leaf(from.leaf).kind.has_format() {
            let text = self.leaf(from.leaf).text.slice(from.at..to.at);
            let equation = format!("${}$", text.text().trim());
            if raw_kind(&equation) != Some(Raw::Math) {
                return false;
            }
            return self.edit(EditKind::Other, |rich| {
                let raw = Inline::styled(&equation, Marks { raw: Some(Raw::Math), ..Marks::default() });
                let new = rich.leaf(from.leaf).text.replace(from.at..to.at, &raw);
                rich.set_text(from.leaf, new);
                Some(Selection::cursor(Pos::new(from.leaf, from.at + equation.len())))
            });
        }
        self.edit(EditKind::Other, |rich| {
            // An empty line between them would make it two paragraphs.
            let leaf = rich.add_block(Node::leaf(Kind::Raw(RawBlock::Math), Inline::plain("$$\n$$")));
            Some(Selection::cursor(Pos::new(leaf, 2)))
        })
    }

    /// Put the mark of a new footnote after the selection, and go to its text
    /// at the end of the note.
    pub fn insert_footnote(&mut self) -> bool {
        let at = self.selection.to();
        if !self.leaf(at.leaf).kind.has_format() {
            return false;
        }
        let note = self.note();
        let label = (1..).find(|n| !note.contains(&format!("[^{n}]"))).expect("numbers go on");
        let mark = format!("[^{label}]");
        self.edit(EditKind::Other, |rich| {
            let raw = Inline::styled(&mark, Marks { raw: Some(Raw::Footnote), ..Marks::default() });
            let new = rich.leaf(at.leaf).text.replace(at.at..at.at, &raw);
            rich.set_text(at.leaf, new);
            let text = format!("{mark}: ");
            let end = text.len();
            let children = &mut rich.root.change(&[]).children;
            let last = children.iter().rposition(|node| !node.is_blank()).map_or(0, |i| i + 1);
            children.insert(last, Rc::new(Node::leaf(Kind::Raw(RawBlock::Footnote), Inline::plain(&text))));
            Some(Selection::cursor(Pos::new(rich.root.leaves_before(&[last]), end)))
        })
    }

    // ---- Code ----

    /// The language of the code block with the cursor.
    pub fn code_language(&self) -> Option<&str> {
        match &self.leaf(self.selection.head.leaf).kind {
            Kind::Code { info, .. } => Some(info.split_whitespace().next().unwrap_or_default()),
            _ => None,
        }
    }

    pub fn set_code_language(&mut self, language: &str) -> bool {
        let language: String = language.chars().filter(|c| !c.is_whitespace() && !"`~".contains(*c)).collect();
        let path = self.leaf_path(self.selection.head.leaf);
        self.edit(EditKind::Other, |rich| {
            let Kind::Code { info, .. } = &mut rich.root.change(&path).kind else { return None };
            // What follows the language, such as a file name, stays.
            let rest = info.split_once(char::is_whitespace).map(|(_, rest)| rest.trim()).filter(|rest| !rest.is_empty() && !language.is_empty());
            let new = rest.map_or(language.clone(), |rest| format!("{language} {rest}"));
            if *info == new {
                return None;
            }
            *info = new;
            rich.keep()
        })
    }
}

/// A table with `header` on top, of `rows` rows in all.
fn new_table(header: Vec<Inline>, rows: usize) -> Node {
    let columns = header.len();
    let row = |cells: Vec<Inline>| Rc::new(Node::parent(Kind::Row, cells.into_iter().map(|text| Rc::new(Node::leaf(Kind::Cell, text))).collect()));
    let mut all = vec![row(header)];
    all.extend((1..rows).map(|_| row(vec![Inline::default(); columns])));
    Node::parent(Kind::Table { aligns: vec![Align::None; columns], even: true, divider: None }, all)
}
