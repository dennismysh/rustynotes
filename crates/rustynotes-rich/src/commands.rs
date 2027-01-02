//! Typing, Enter, formatting and tables.

use std::ops::Range;
use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Format, Inline, Link, Marks, BREAK};
use crate::node::{Kind, Node};

impl Rich {
    // ---- Typing ----

    /// Put `text` in place of the selection.
    pub fn insert_text(&mut self, text: &str) -> bool {
        let goes_under_mark = self.is_after_mark() && !text.trim().is_empty();
        let selection = self.selection;
        let (from, to) = (selection.from(), selection.to());
        let marks = self.stored.clone().unwrap_or_else(|| {
            let end = if from.leaf == to.leaf { to.at } else { self.leaf(from.leaf).text.len() };
            self.marks_over(from.leaf, from.at, end)
        });
        let kind = if selection.is_empty() { EditKind::Typing } else { EditKind::Other };
        let done = self.edit(kind, |rich| {
            let mut at = rich.delete_between(from, to);
            if goes_under_mark {
                let old = &rich.leaf(at.leaf).text;
                let next = old.text()[at.at..].chars().next();
                if next.is_none() {
                    let new = old.replace(at.at..at.at, &Inline::plain("\n"));
                    rich.set_text(at.leaf, new);
                }
                at.at += next.map_or(1, char::len_utf8);
            }
            Some(rich.put(at, text, marks))
        });
        done && self.after_typing(text)
    }

    /// The system typed into the page: `range` of a leaf was replaced by
    /// `text`, and the cursor is now at `cursor`.
    pub fn typed(&mut self, leaf: usize, range: Range<usize>, text: &str, cursor: usize) -> bool {
        let stored = self.stored.clone().filter(|_| range.is_empty());
        let marks = stored.unwrap_or_else(|| self.marks_over(leaf, range.start, range.end));
        let done = self.edit(EditKind::Typing, |rich| {
            let at = rich.delete_between(Pos::new(leaf, range.start), Pos::new(leaf, range.end));
            rich.put(at, text, marks);
            Some(Selection::cursor(Pos::new(leaf, cursor)))
        });
        done && if range.is_empty() && cursor == range.start + text.len() { self.after_typing(text) } else { true }
    }

    /// Insert into one leaf. Returns the cursor after it.
    pub(crate) fn put(&mut self, at: Pos, text: &str, marks: Marks) -> Selection {
        let path = self.leaf_path(at.leaf);
        let node = self.root.change(&path);
        if node.kind == Kind::Rule {
            // There is no text in a line. Write under it.
            let (index, parent) = path.split_last().expect("a leaf is in something");
            self.root.change(parent).children.insert(index + 1, Rc::new(Node::paragraph(Inline::styled(text, marks))));
            return Selection::cursor(Pos::new(at.leaf + 1, text.len()));
        }
        let text = if node.kind.is_verbatim() { text.to_owned() } else { text.replace('\n', " ") };
        node.text = node.text.replace(at.at..at.at, &Inline::styled(&text, marks));
        Selection::cursor(Pos::new(at.leaf, at.at + text.len()))
    }

    fn after_typing(&mut self, text: &str) -> bool {
        let mut chars = text.chars();
        if let (Some(c), None, false) = (chars.next(), chars.next(), self.composing) {
            self.run_shortcuts(c);
        }
        true
    }

    /// Start a new line that is not a new paragraph.
    pub fn insert_break(&mut self) -> bool {
        let at = self.selection.from();
        let node = self.leaf(at.leaf);
        if node.kind == Kind::Cell || node.kind == Kind::Rule {
            return false;
        }
        if matches!(node.kind, Kind::Heading(_)) {
            return self.split(); // Headings are one line.
        }
        let verbatim = node.kind.is_verbatim();
        let mut marks = self.stored.clone().unwrap_or_else(|| self.marks_over(at.leaf, at.at, at.at));
        self.edit(EditKind::Other, |rich| {
            let at = rich.delete_between(at, rich.selection.to());
            marks.code = false;
            marks.raw = None;
            let text = if verbatim { "\n".to_owned() } else { BREAK.to_string() };
            Some(rich.put(at, &text, marks))
        })
    }

    // ---- Enter ----

    pub fn split(&mut self) -> bool {
        if self.selection.is_empty() {
            self.date_shortcut();
        }
        let at = self.selection.from();
        let node = self.leaf(at.leaf).clone();
        if self.selection.is_empty() && (self.code_shortcut() || self.table_shortcut()) {
            return true;
        }
        match node.kind {
            Kind::Cell => return self.next_row(at.leaf),
            Kind::Rule => {
                return self.make(Pos::new(at.leaf + 1, 0), |rich| rich.insert_after(at.leaf, Node::paragraph(Inline::default())));
            }
            Kind::Code { .. } | Kind::Raw(_) => {
                let text = node.text.text();
                // The third Enter in a row leaves the block.
                if self.selection.is_empty() && at.at == text.len() && text.ends_with("\n\n") {
                    return self.make(Pos::new(at.leaf + 1, 0), |rich| {
                        rich.set_text(at.leaf, Inline::plain(&text[..text.len() - 2]));
                        rich.insert_after(at.leaf, Node::paragraph(Inline::default()));
                    });
                }
                return self.edit(EditKind::Other, |rich| {
                    let at = rich.delete_between(at, rich.selection.to());
                    Some(rich.put(at, "\n", Marks::default()))
                });
            }
            _ => {}
        }
        // Bold and such go on in the next paragraph.
        let mut marks = self.stored.clone().unwrap_or_else(|| self.marks_over(at.leaf, at.at, at.at));
        marks.link = None;
        marks.raw = None;
        let to = self.selection.to();
        let done = self.edit(EditKind::Other, |rich| {
            let at = rich.delete_between(at, to);
            Some(Selection::cursor(rich.split_at(at)))
        });
        if done && self.leaf(self.selection.head.leaf).text.is_empty() && marks != Marks::default() {
            self.stored = Some(marks);
        }
        done
    }

    fn insert_after(&mut self, leaf: usize, node: Node) {
        let path = self.leaf_path(leaf);
        let (index, parent) = path.split_last().expect("a leaf is in something");
        self.root.change(parent).children.insert(index + 1, Rc::new(node));
    }

    pub(crate) fn split_at(&mut self, at: Pos) -> Pos {
        let path = self.leaf_path(at.leaf);
        let node = self.root.at(&path).clone();
        let (index, parent) = path.split_last().expect("a leaf is in something");
        let parent_node = self.root.at(parent).clone();
        let next = Pos::new(at.leaf + 1, 0);
        let here = Pos::new(at.leaf, 0);

        if let Kind::Item { task, space } = parent_node.kind {
            if node.text.is_empty() && parent_node.children.len() == 1 {
                self.lift_item(parent);
                return here;
            }
            let (item, list) = parent.split_last().expect("an item is in a list");
            let kind = Kind::Item { task: task.map(|_| false), space };
            let mut children = parent_node.children[index + 1..].to_vec();
            let cursor;
            if node.text.is_empty() && *index > 0 {
                // An empty paragraph in an item becomes the next item.
                children.insert(0, Rc::new(Node::paragraph(Inline::default())));
                self.root.change(parent).children.truncate(*index);
                cursor = here;
            } else {
                let (head, tail) = (node.text.slice(0..at.at), node.text.slice(at.at..node.text.len()));
                children.insert(0, Rc::new(Node::paragraph(tail)));
                self.root.change(parent).children.truncate(index + 1);
                if at.at < node.text.len() {
                    self.root.change(&path).text = head;
                }
                cursor = next;
            }
            self.root.change(list).children.insert(item + 1, Rc::new(Node::parent(kind, children)));
            return cursor;
        }
        if parent_node.kind == Kind::Quote && node.is_blank() {
            self.lift_blocks(parent, *index..=*index);
            return here;
        }
        if at.at == 0 && !node.text.is_empty() {
            let siblings = self.root.change(parent);
            let old = Rc::make_mut(&mut siblings.children[*index]);
            let blank = Node { lead: old.lead.take(), ..Node::paragraph(Inline::default()) };
            siblings.children.insert(*index, Rc::new(blank));
            return next;
        }
        let tail = node.text.slice(at.at..node.text.len());
        let kind = if tail.is_empty() { Kind::Paragraph } else { node.kind.clone() };
        if !tail.is_empty() {
            self.root.change(&path).text = node.text.slice(0..at.at);
        }
        self.insert_after(at.leaf, Node::leaf(kind, tail));
        next
    }

    // ---- Formatting ----

    /// Whether the selection, or what is typed next, has this formatting.
    pub fn has_format(&self, format: Format) -> bool {
        if self.selection.is_empty() {
            let at = self.selection.head;
            return self.stored.clone().unwrap_or_else(|| self.marks_over(at.leaf, at.at, at.at)).has(format);
        }
        let mut any = false;
        let all = self.parts().into_iter().all(|(leaf, range)| {
            let node = self.leaf(leaf);
            any |= node.kind.has_format() && !range.is_empty();
            !node.kind.has_format() || node.text.all_have(range, format)
        });
        any && all
    }

    pub fn toggle_format(&mut self, format: Format) -> bool {
        let on = !self.has_format(format);
        if self.selection.is_empty() {
            let at = self.selection.head;
            if !self.leaf(at.leaf).kind.has_format() {
                return false;
            }
            let mut marks = self.stored.clone().unwrap_or_else(|| self.marks_over(at.leaf, at.at, at.at));
            marks.set(format, on);
            self.stored = Some(marks);
            return true;
        }
        self.edit(EditKind::Other, |rich| {
            let mut any = false;
            for (leaf, range) in rich.parts() {
                let node = rich.leaf(leaf);
                if range.is_empty() || !node.kind.has_format() {
                    continue;
                }
                let text = node.text.restyle(range, |marks| marks.set(format, on));
                rich.set_text(leaf, text);
                any = true;
            }
            rich.keep().filter(|_| any)
        })
    }

    /// Make the selected text a link.
    pub fn link(&mut self, url: &str) -> bool {
        self.edit(EditKind::Other, |rich| {
            let mut any = false;
            for (leaf, range) in rich.parts() {
                let node = rich.leaf(leaf);
                if !range.is_empty() && node.kind.has_format() {
                    let link = Link::to(url);
                    let text = node.text.restyle(range, |marks| marks.link = Some(link.clone()));
                    rich.set_text(leaf, text);
                    any = true;
                }
            }
            rich.keep().filter(|_| any)
        })
    }

    /// Whether the block can become a heading, code or a paragraph.
    pub(crate) fn can_change_kind(&self, leaf: usize) -> bool {
        let path = self.leaf_path(leaf);
        let (index, parent) = path.split_last().expect("a leaf is in something");
        // Items start with a paragraph.
        let fixed = *index == 0 && matches!(self.root.at(parent).kind, Kind::Item { .. });
        !fixed && !matches!(self.root.at(&path).kind, Kind::Cell | Kind::Rule | Kind::Raw(_))
    }

    /// Make the selected blocks headings, code or paragraphs. If they all are
    /// that already, make them paragraphs.
    pub fn set_kind(&mut self, kind: Kind) -> bool {
        let leaves: Vec<usize> = (self.selection.from().leaf..=self.selection.to().leaf)
            .filter(|leaf| self.can_change_kind(*leaf))
            .collect();
        let same = |node: &Node| match (&node.kind, &kind) {
            (Kind::Code { .. }, Kind::Code { .. }) => true,
            (a, b) => a == b,
        };
        let undo = !leaves.is_empty() && leaves.iter().all(|leaf| same(self.leaf(*leaf)));
        let kind = if undo { Kind::Paragraph } else { kind.clone() };
        self.edit(EditKind::Other, |rich| {
            for leaf in &leaves {
                let path = rich.leaf_path(*leaf);
                let node = rich.root.change(&path);
                if kind.is_verbatim() {
                    node.text = Inline::plain(&node.text.text().replace(BREAK, "\n"));
                } else if matches!(kind, Kind::Heading(_)) {
                    node.text = node.text.one_line();
                }
                node.kind = kind.clone();
            }
            rich.keep().filter(|_| !leaves.is_empty())
        })
    }

    // ---- Tables ----

    /// Tab in a table: to the next or previous cell, adding a row at the end.
    pub fn move_cell(&mut self, forward: bool) -> bool {
        let leaf = self.selection.head.leaf;
        let path = self.leaf_path(leaf);
        let Some(table) = self.table_of(&path) else { return false };
        let first = self.root.leaves_before(&table);
        let count = self.root.at(&table).leaf_count();
        let target = if forward { leaf + 1 } else { leaf.wrapping_sub(1) };
        if target < first || target == usize::MAX {
            return true;
        }
        if target == first + count {
            return self.make(Pos::new(target, 0), |rich| {
                let table = rich.root.change(&table);
                let columns = table.children[0].children.len();
                let cells = (0..columns).map(|_| Rc::new(Node::leaf(Kind::Cell, Inline::default()))).collect();
                table.children.push(Rc::new(Node::parent(Kind::Row, cells)));
            });
        }
        let end = self.leaf(target).text.len();
        self.select(Selection { anchor: Pos::new(target, 0), head: Pos::new(target, end) });
        true
    }

    /// Enter in a table goes down, and out of it after the last row.
    fn next_row(&mut self, leaf: usize) -> bool {
        let path = self.leaf_path(leaf);
        let Some(table) = self.table_of(&path) else { return false };
        let node = self.root.at(&table);
        let (row, column) = (path[path.len() - 2], path[path.len() - 1]);
        if let Some(next) = node.children.get(row + 1) {
            let column = column.min(next.children.len() - 1);
            let target = self.root.leaves_before(&[table.as_slice(), &[row + 1, column]].concat());
            let end = self.leaf(target).text.len();
            self.select(Selection::cursor(Pos::new(target, end)));
            return true;
        }
        let after = self.root.leaves_before(&table) + node.leaf_count();
        let (index, parent) = table.split_last().expect("a table is in something");
        let next = self.root.at(parent).children.get(index + 1);
        if next.is_some_and(|next| next.kind == Kind::Paragraph) {
            self.select(Selection::cursor(Pos::new(after, 0)));
            return true;
        }
        self.make(Pos::new(after, 0), |rich| {
            rich.root.change(parent).children.insert(index + 1, Rc::new(Node::paragraph(Inline::default())));
        })
    }
}
