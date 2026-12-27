//! Copying and pasting.

use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Inline, Marks, BREAK};
use crate::node::{Kind, Node};
use crate::read::{read, Definitions};
use crate::write::Writer;

/// A piece of a note.
#[derive(Clone, Debug, PartialEq)]
pub enum Slice {
    Text(Inline),
    Blocks(Vec<Rc<Node>>),
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.text == other.text && self.children == other.children
    }
}

impl Node {
    /// The text without formatting, with a line for each block.
    pub fn plain_text(&self) -> String {
        if self.kind.is_leaf() {
            return self.text.text().replace(BREAK, "\n");
        }
        let between = match self.kind {
            Kind::Row => "\t",
            Kind::Root | Kind::Quote => "\n\n",
            _ => "\n",
        };
        self.children.iter().map(|child| child.plain_text()).collect::<Vec<_>>().join(between)
    }
}

impl Slice {
    pub fn plain_text(&self) -> String {
        match self {
            Slice::Text(text) => text.text().replace(BREAK, "\n"),
            Slice::Blocks(blocks) => Node::parent(Kind::Root, blocks.clone()).plain_text(),
        }
    }

    /// `blocks` as a slice: only text, if it is one paragraph.
    pub fn new(blocks: Vec<Rc<Node>>) -> Self {
        match blocks.as_slice() {
            [only] if only.kind == Kind::Paragraph => Slice::Text(only.text.clone()),
            _ => Slice::Blocks(blocks),
        }
    }

    /// Markdown, or text that may as well be.
    pub fn from_markdown(text: &str) -> Self {
        let source = text.replace("\r\n", "\n").replace('\r', "\n");
        let blocks: Vec<Rc<Node>> = read(&source, None).root.children.iter().map(|node| Rc::new(node.forget())).collect();
        if blocks.is_empty() {
            return Slice::Text(Inline::plain(&source.replace('\n', " ")));
        }
        match Slice::new(blocks) {
            // Markdown leaves out spaces at the ends, which matter in text.
            Slice::Text(inline) => {
                let trimmed = source.trim_matches([' ', '\t']);
                let start = source.len() - source.trim_start_matches([' ', '\t']).len();
                let end = if trimmed.is_empty() { 0 } else { source.len() - source.trim_end_matches([' ', '\t']).len() };
                let (before, after) = (Inline::plain(&source[..start]), Inline::plain(&source[source.len() - end..]));
                Slice::Text(before.join(&inline).join(&after))
            }
            blocks => blocks,
        }
    }
}

impl Rich {
    /// What is selected.
    pub fn copied(&self) -> Option<Slice> {
        let (from, to) = (self.selection.from(), self.selection.to());
        if from == to {
            return None;
        }
        if from.leaf == to.leaf {
            let node = self.leaf(from.leaf);
            return Some(Slice::Text(node.text.slice(from.at..to.at)));
        }
        let mut root = self.root.clone();
        let leaves = root.leaves();
        for (leaf, path) in leaves.iter().enumerate().rev() {
            if leaf == from.leaf || leaf == to.leaf {
                let text = &root.at(path).text;
                let start = if leaf == from.leaf { from.at } else { 0 };
                let end = if leaf == to.leaf { to.at } else { text.len() };
                let text = text.slice(start..end);
                root.change(path).text = text;
            } else if leaf < from.leaf || leaf > to.leaf {
                let row = &path[..path.len() - 1];
                let first = self.root.leaves_before(row);
                let last = first + self.root.at(row).children.len() - 1;
                if self.root.at(path).kind == Kind::Cell && first <= to.leaf && last >= from.leaf {
                    // Keep the columns of a row that is partly selected.
                    root.change(path).text = Inline::default();
                } else {
                    root.remove(path);
                }
            }
        }
        root.repair();
        Some(Slice::Blocks(root.children.iter().map(|node| Rc::new(node.forget())).collect()))
    }

    /// What is selected, as markdown that stands on its own.
    pub fn copied_markdown(&self) -> Option<String> {
        let blocks = match self.copied()? {
            Slice::Text(text) if self.leaf(self.selection.from().leaf).kind.is_verbatim() => return Some(text.text()),
            Slice::Text(text) => vec![Rc::new(Node::paragraph(text))],
            Slice::Blocks(blocks) => blocks,
        };
        // Without the definitions of the note, links are written out in full.
        Some(Writer { definitions: &Definitions::default() }.note(&Node::parent(Kind::Root, blocks), "", ""))
    }

    /// Whether pasting `text` would make the selection a link.
    fn would_link(&self, text: &str) -> bool {
        let (selection, address) = (self.selection, text.trim());
        let is_address = ["http://", "https://", "mailto:"].iter().any(|scheme| address.starts_with(scheme))
            && !address.contains(char::is_whitespace);
        is_address
            && !selection.is_empty()
            && selection.anchor.leaf == selection.head.leaf
            && self.leaf(selection.head.leaf).kind.has_format()
    }

    /// Whether to paste `text`, even if there is a formatted version of it.
    pub fn wants_text(&self, text: &str) -> bool {
        self.would_link(text) || self.leaf(self.selection.from().leaf).kind.is_verbatim()
    }

    pub fn paste_text(&mut self, text: &str) -> bool {
        let selection = self.selection;
        if self.would_link(text) {
            return self.link(text.trim());
        }
        if self.leaf(selection.from().leaf).kind.is_verbatim() {
            return self.paste(Slice::Text(Inline::plain(&text.replace("\r\n", "\n").replace('\r', "\n"))));
        }
        self.paste(Slice::from_markdown(text))
    }

    /// Put `slice` in place of the selection.
    pub fn paste(&mut self, slice: Slice) -> bool {
        let (from, to) = (self.selection.from(), self.selection.to());
        self.edit(EditKind::Other, |rich| {
            let at = rich.delete_between(from, to);
            let kind = rich.leaf(at.leaf).kind.clone();
            if kind.is_verbatim() || kind == Kind::Rule {
                return Some(rich.put(at, &slice.plain_text(), Marks::default()));
            }
            let blocks = match slice {
                Slice::Text(text) => return Some(rich.put_inline(at, &text)),
                Slice::Blocks(blocks) if kind == Kind::Cell => {
                    let text = Node::parent(Kind::Root, blocks).plain_text();
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    return Some(rich.put_inline(at, &Inline::plain(&text)));
                }
                Slice::Blocks(blocks) => blocks,
            };
            Some(Selection::cursor(rich.put_blocks(at, blocks)))
        })
    }

    fn put_inline(&mut self, at: Pos, text: &Inline) -> Selection {
        let node = self.leaf(at.leaf);
        let mut text = text.clone();
        if node.kind != Kind::Paragraph {
            text = text.one_line();
        }
        let new = node.text.replace(at.at..at.at, &text);
        self.set_text(at.leaf, new);
        Selection::cursor(Pos::new(at.leaf, at.at + text.len()))
    }

    fn put_blocks(&mut self, at: Pos, mut blocks: Vec<Rc<Node>>) -> Pos {
        let path = self.leaf_path(at.leaf);
        let node = self.root.at(&path).clone();
        let (index, parent) = path.split_last().expect("a leaf is in something");
        let tail = node.text.slice(at.at..node.text.len());

        // Items pasted at the end of an item go on with its list.
        if let ([only], Kind::Item { .. }) = (blocks.as_slice(), &self.root.at(parent).kind) {
            if matches!(only.kind, Kind::List { .. }) && tail.is_empty() {
                let items = only.children.clone();
                let count: usize = items.iter().map(|item| item.leaf_count()).sum();
                let end = last_leaf(&items).map_or(0, |leaf| leaf.text.len());
                let (item, list) = parent.split_last().expect("an item is in a list");
                let blank = node.text.is_empty() && self.root.at(parent).children.len() == 1;
                let after = self.root.leaves_before(parent) + if blank { 0 } else { self.root.at(parent).leaf_count() };
                let list = self.root.change(list);
                if blank {
                    list.children.splice(item..=item, items);
                } else {
                    list.children.splice(item + 1..item + 1, items);
                }
                return Pos::new(after + count - 1, end);
            }
        }

        let mut leaf = at.leaf;
        let mut head = Node { text: node.text.slice(0..at.at), ..node.clone() };
        let mut end = at.at;
        // The first paragraph goes on from the text before the cursor, and
        // any block takes the place of a blank one.
        let first_of_item = *index == 0 && matches!(self.root.at(parent).kind, Kind::Item { .. });
        let mut new: Vec<Rc<Node>> = Vec::new();
        if head.text.is_empty() && (!first_of_item || blocks[0].kind == Kind::Paragraph) {
            Rc::make_mut(&mut blocks[0]).lead = node.lead.clone();
            leaf = at.leaf.wrapping_sub(1);
        } else {
            if blocks[0].kind == Kind::Paragraph {
                head.text = head.text.join(&blocks.remove(0).text);
                end = head.text.len();
            }
            if head.text != node.text {
                head.src = None;
            }
            new.push(Rc::new(head));
        }
        leaf = leaf.wrapping_add(blocks.iter().map(|block| block.leaf_count()).sum());
        if let Some(last) = last_leaf(&blocks) {
            end = last.text.len();
        }
        new.extend(blocks);
        if !tail.is_empty() {
            match new.last_mut().filter(|last| last.kind.has_format()) {
                Some(last) => {
                    let last = Rc::make_mut(last);
                    last.text = last.text.join(&tail);
                    last.src = None;
                }
                None => new.push(Rc::new(Node::paragraph(tail))),
            }
        }
        self.root.change(parent).children.splice(index..=index, new);
        Pos::new(leaf, end)
    }

    /// Move or copy what is selected to `to`.
    pub fn drop_at(&mut self, to: Pos, copy: bool) -> bool {
        let (from, end) = (self.selection.from(), self.selection.to());
        let Some(slice) = self.copied() else { return false };
        if from <= to && to <= end {
            self.select(Selection::cursor(to));
            return true;
        }
        let inline = matches!(slice, Slice::Text(_));
        self.edit(EditKind::Other, |rich| {
            let mut target = to;
            if !copy {
                if to > end {
                    let before = rich.root.leaf_count();
                    rich.delete_between(from, end);
                    if to.leaf == end.leaf {
                        target = Pos::new(from.leaf, to.at - end.at + from.at);
                    } else {
                        target.leaf -= before - rich.root.leaf_count();
                    }
                } else {
                    rich.delete_between(from, end);
                }
            }
            target = rich.clamp(target);
            let kind = rich.leaf(target.leaf).kind.clone();
            let text = match slice {
                Slice::Blocks(blocks) if kind == Kind::Paragraph || matches!(kind, Kind::Heading(_)) => {
                    return Some(Selection::cursor(rich.put_blocks(target, blocks)));
                }
                Slice::Text(text) if kind.has_format() => text,
                other => Inline::plain(&other.plain_text()),
            };
            let after = if kind.is_verbatim() || kind == Kind::Rule {
                rich.put(target, &text.text(), Marks::default())
            } else {
                rich.put_inline(target, &text)
            };
            Some(if inline { Selection { anchor: target, head: after.head } } else { after })
        })
    }
}

fn last_leaf(blocks: &[Rc<Node>]) -> Option<&Node> {
    let last = blocks.last()?;
    if last.kind.is_leaf() { Some(last) } else { last_leaf(&last.children) }
}
