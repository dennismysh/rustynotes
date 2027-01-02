//! Lists and quotes: making them, and moving things in and out.

use std::ops::RangeInclusive;
use std::rc::Rc;

use crate::alerts::Alert;
use crate::editor::{EditKind, Rich, Selection};
use crate::inline::Inline;
use crate::node::{Kind, Node, Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullets,
    Numbers,
    Tasks,
}

impl ListKind {
    fn list(self, start: u64) -> Kind {
        if self == ListKind::Numbers { Kind::numbers(start) } else { Kind::bullets() }
    }

    fn item(self) -> Kind {
        Kind::item((self == ListKind::Tasks).then_some(false))
    }

    fn of(list: &Node) -> Option<Self> {
        let Kind::List { start, .. } = list.kind else { return None };
        let tasks = list.children.iter().all(|item| matches!(item.kind, Kind::Item { task: Some(_), .. }));
        Some(if tasks {
            ListKind::Tasks
        } else if start.is_some() {
            ListKind::Numbers
        } else {
            ListKind::Bullets
        })
    }
}

fn number_on(list: &Kind, by: usize) -> Kind {
    match list {
        Kind::List { start: Some(start), marker, same_number, tight } => Kind::List {
            start: Some(if *same_number { *start } else { start + by as u64 }),
            marker: *marker,
            same_number: *same_number,
            tight: *tight,
        },
        other => other.clone(),
    }
}

impl Rich {
    /// The innermost block around `path` for which `test` holds.
    pub(crate) fn around(&self, path: &[usize], test: impl Fn(&Kind) -> bool) -> Option<Path> {
        (0..path.len()).rev().map(|len| &path[..len]).find(|path| test(&self.root.at(path).kind)).map(<[usize]>::to_vec)
    }

    /// Move an item out of its list: to the list around it, or to plain
    /// blocks.
    pub(crate) fn lift_item(&mut self, item: &[usize]) {
        let (index, list_path) = item.split_last().expect("an item is in a list");
        let (list_index, outer_path) = list_path.split_last().expect("a list is in something");
        let list = self.root.at(list_path).clone();
        let node = list.children[*index].clone();
        let after: Vec<Rc<Node>> = list.children[index + 1..].to_vec();

        let is_nested = matches!(self.root.at(outer_path).kind, Kind::Item { .. });
        if is_nested {
            let outer = self.root.change(outer_path);
            // What comes after it in the item it leaves goes with it.
            let rest = outer.children.split_off(list_index + 1);
            if *index == 0 {
                outer.children.pop();
            } else {
                let list = Rc::make_mut(&mut outer.children[*list_index]);
                list.src = None;
                list.children.truncate(*index);
            }
            let (outer_index, outer_list) = outer_path.split_last().expect("an item is in a list");
            let outer_list = self.root.change(outer_list);
            let mut node = Node::clone(&node);
            node.lead = None;
            if let (Kind::Item { task, .. }, Kind::Item { task: around, .. }) = (&mut node.kind, &outer_list.children[*outer_index].kind) {
                *task = around.map(|_| task.unwrap_or(false));
            }
            if !after.is_empty() {
                match node.children.last_mut().filter(|last| matches!(last.kind, Kind::List { .. })) {
                    Some(last) => {
                        let last = Rc::make_mut(last);
                        last.src = None;
                        last.children.extend(after);
                    }
                    None => node.children.push(Rc::new(Node::parent(number_on(&list.kind, 0), after))),
                }
            }
            node.children.extend(rest);
            outer_list.children.insert(outer_index + 1, Rc::new(node));
            return;
        }

        let mut new: Vec<Rc<Node>> = Vec::new();
        if *index > 0 {
            new.push(Rc::new(Node { src: None, children: list.children[..*index].to_vec(), ..list.clone() }));
        }
        for (i, child) in node.children.iter().enumerate() {
            let lead = if i > 0 { child.lead.clone() } else { list.lead.clone().filter(|_| new.is_empty()) };
            new.push(Rc::new(Node { lead, nth: 0, ..Node::clone(child) }));
        }
        if !after.is_empty() {
            new.push(Rc::new(Node::parent(number_on(&list.kind, *index), after)));
        }
        self.root.change(outer_path).children.splice(list_index..=list_index, new);
    }

    /// Move blocks out of the quote at `quote`.
    pub(crate) fn lift_blocks(&mut self, quote: &[usize], range: RangeInclusive<usize>) {
        let node = self.root.at(quote).clone();
        let (index, parent) = quote.split_last().expect("a quote is in something");
        let mut new: Vec<Rc<Node>> = Vec::new();
        if *range.start() > 0 {
            new.push(Rc::new(Node { src: None, children: node.children[..*range.start()].to_vec(), ..node.clone() }));
        }
        for child in &node.children[range.clone()] {
            let lead = if new.is_empty() { node.lead.clone() } else { None };
            new.push(Rc::new(Node { lead, nth: 0, ..Node::clone(child) }));
        }
        if range.end() + 1 < node.children.len() {
            new.push(Rc::new(Node::parent(Kind::Quote, node.children[range.end() + 1..].to_vec())));
        }
        self.root.change(parent).children.splice(index..=index, new);
    }

    /// The deepest block around all of the selection, and which of its
    /// children are selected.
    pub(crate) fn selected_blocks(&self) -> (Path, RangeInclusive<usize>) {
        let from = self.leaf_path(self.selection.from().leaf);
        let to = self.leaf_path(self.selection.to().leaf);
        let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count().min(from.len() - 1).min(to.len() - 1);
        (from[..same].to_vec(), from[same]..=to[same])
    }

    /// Whether the selection is in a list.
    pub fn in_list(&self) -> bool {
        self.selected_items().is_some()
    }

    /// What kind of list the selection is in.
    pub(crate) fn list_here(&self) -> Option<ListKind> {
        self.selected_items().and_then(|(list, _)| ListKind::of(self.root.at(&list)))
    }

    /// The selected items of the innermost list around all of the selection.
    fn selected_items(&self) -> Option<(Path, RangeInclusive<usize>)> {
        let (mut path, mut range) = self.selected_blocks();
        while !matches!(self.root.at(&path).kind, Kind::List { .. }) {
            let index = path.pop()?;
            range = index..=index;
        }
        Some((path, range))
    }

    /// Tab in a list: make the selected items part of the one before them.
    pub fn indent(&mut self) -> bool {
        let Some((list, range)) = self.selected_items() else { return false };
        if *range.start() == 0 {
            return false;
        }
        let selection = self.selection;
        self.edit(EditKind::Other, |rich| {
            let node = rich.root.change(&list);
            let kind = number_on(&node.kind, 0);
            let kind = match kind {
                Kind::List { start: Some(_), marker, same_number, tight } => Kind::List { start: Some(1), marker, same_number, tight },
                other => other,
            };
            let mut items: Vec<Rc<Node>> = node.children.drain(range.clone()).collect();
            let before = Rc::make_mut(&mut node.children[range.start() - 1]);
            match before.children.last_mut().filter(|last| matches!(last.kind, Kind::List { .. })) {
                Some(last) => {
                    let last = Rc::make_mut(last);
                    last.src = None;
                    last.children.append(&mut items);
                }
                None => {
                    Rc::make_mut(&mut items[0]).lead = None;
                    before.children.push(Rc::new(Node::parent(kind, items)));
                }
            }
            Some(selection)
        })
    }

    /// Shift+Tab in a list.
    pub fn outdent(&mut self) -> bool {
        let Some((list, range)) = self.selected_items() else { return false };
        let selection = self.selection;
        self.edit(EditKind::Other, |rich| {
            for index in range.rev() {
                rich.lift_item(&[list.as_slice(), &[index]].concat());
            }
            Some(selection)
        })
    }

    /// Make the selected blocks a list, change what kind of list they are, or
    /// make them plain blocks again.
    pub fn toggle_list(&mut self, kind: ListKind) -> bool {
        let selection = self.selection;
        if let Some((path, range)) = self.selected_items() {
            if ListKind::of(self.root.at(&path)) == Some(kind) {
                return self.edit(EditKind::Other, |rich| {
                    for index in range.rev() {
                        rich.lift_item(&[path.as_slice(), &[index]].concat());
                    }
                    Some(selection)
                });
            }
            return self.edit(EditKind::Other, |rich| {
                let list = rich.root.change(&path);
                let tight = matches!(list.kind, Kind::List { tight: true, .. });
                list.kind = kind.list(1);
                if let Kind::List { tight: new, .. } = &mut list.kind {
                    *new = tight;
                }
                for item in &mut list.children {
                    if let Kind::Item { task, .. } = &mut Rc::make_mut(item).kind {
                        *task = (kind == ListKind::Tasks).then(|| task.unwrap_or(false));
                    }
                }
                Some(selection)
            });
        }
        let (parent, range) = self.selected_blocks();
        if matches!(self.root.at(&parent).kind, Kind::Table { .. } | Kind::Row) {
            return false;
        }
        self.edit(EditKind::Other, |rich| {
            rich.wrap_in_list(&parent, range, kind, 1);
            Some(selection)
        })
    }

    /// Each block becomes an item. The number of leaves stays the same.
    pub(crate) fn wrap_in_list(&mut self, parent: &[usize], range: RangeInclusive<usize>, kind: ListKind, start: u64) {
        let node = self.root.change(parent);
        let first = *range.start();
        let mut items: Vec<Rc<Node>> = Vec::new();
        let mut lead = None;
        for (i, block) in node.children.drain(range).enumerate() {
            if i == 0 {
                lead = block.lead.clone();
            }
            let mut block = Node { lead: None, nth: 0, ..Node::clone(&block) };
            match block.kind {
                Kind::List { .. } => {
                    items.append(&mut block.children);
                    continue;
                }
                Kind::Heading(_) => {
                    block.kind = Kind::Paragraph;
                    block.src = None;
                }
                Kind::Paragraph => {}
                // Items start with text, so this goes under the one before.
                _ => match items.last_mut() {
                    Some(last) => {
                        Rc::make_mut(last).children.push(Rc::new(block));
                        continue;
                    }
                    None => {
                        block = Node::paragraph(Inline::plain(&block.plain_text()));
                    }
                },
            }
            items.push(Rc::new(Node::parent(kind.item(), vec![Rc::new(block)])));
        }
        let same = |node: &Node| ListKind::of(node) == Some(kind);
        if first > 0 && same(&node.children[first - 1]) {
            let before = Rc::make_mut(&mut node.children[first - 1]);
            before.src = None;
            before.children.append(&mut items);
            return;
        }
        node.children.insert(first, Rc::new(Node { lead, ..Node::parent(kind.list(start), items) }));
    }

    /// Quote the selected blocks, or take them out of their quote.
    pub fn toggle_quote(&mut self) -> bool {
        let (mut parent, mut range) = self.selected_blocks();
        let quote = self.around(&[parent.as_slice(), &[0]].concat(), |kind| *kind == Kind::Quote);
        self.edit(EditKind::Other, |rich| {
            if let Some(quote) = quote {
                if Alert::of(rich.root.at(&quote)).is_some() {
                    // Without its first line, the rest would be a plain quote.
                    rich.take_mark(&quote);
                    let all = rich.root.at(&quote).children.len() - 1;
                    rich.lift_blocks(&quote, 0..=all);
                    return rich.keep();
                }
                if quote.len() < parent.len() {
                    range = parent[quote.len()]..=parent[quote.len()];
                }
                rich.lift_blocks(&quote, range);
                return rich.keep();
            }
            // Around a whole list or table rather than in it.
            while matches!(rich.root.at(&parent).kind, Kind::List { .. } | Kind::Item { .. } | Kind::Table { .. } | Kind::Row) {
                let index = parent.pop()?;
                range = index..=index;
            }
            rich.wrap_in_quote(&parent, range);
            rich.keep()
        })
    }

    pub(crate) fn wrap_in_quote(&mut self, parent: &[usize], range: RangeInclusive<usize>) {
        let node = self.root.change(parent);
        let first = *range.start();
        let mut blocks: Vec<Rc<Node>> = node.children.drain(range).collect();
        let lead = Rc::make_mut(&mut blocks[0]).lead.take();
        node.children.insert(first, Rc::new(Node { lead, ..Node::parent(Kind::Quote, blocks) }));
    }

    /// Tick or untick the task whose text is in `leaf`.
    pub fn toggle_task(&mut self, leaf: usize) -> bool {
        let is_item = |kind: &Kind| matches!(kind, Kind::Item { .. });
        let Some(item) = self.around(&self.leaf_path(leaf), is_item) else { return false };
        let selection = self.selection;
        self.edit(EditKind::Other, |rich| match &mut rich.root.change(&item).kind {
            Kind::Item { task: Some(done), .. } => {
                *done = !*done;
                Some(selection)
            }
            _ => None,
        })
    }

    /// The selection as it is.
    pub(crate) fn keep(&self) -> Option<Selection> {
        Some(self.selection)
    }
}
