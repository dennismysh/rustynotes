//! The tree of blocks a note is made of.

use std::rc::Rc;

use crate::inline::{Inline, Run, BREAK};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// Blocks that are shown as their source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawBlock {
    FrontMatter,
    Math,
    Footnote,
    Html,
}

impl RawBlock {
    pub fn name(self) -> &'static str {
        match self {
            RawBlock::FrontMatter => "frontmatter",
            RawBlock::Math => "math",
            RawBlock::Footnote => "footnote",
            RawBlock::Html => "html",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The note itself.
    Root,
    Quote,
    List {
        /// For numbered lists, the first number.
        start: Option<u64>,
        /// `-`, `*`, `+`, `.` or `)`.
        marker: char,
        /// Every number is the same, as in `1. 1. 1.`.
        same_number: bool,
        /// No blank lines between the items.
        tight: bool,
    },
    Item {
        /// For tasks, whether it is done.
        task: Option<bool>,
        /// Spaces after the marker.
        space: usize,
    },
    Table {
        aligns: Vec<Align>,
        /// The columns line up in the source.
        even: bool,
        /// The line under the header, as written.
        divider: Option<Rc<str>>,
    },
    Row,

    // The rest have text and no children.
    Paragraph,
    Heading(u8),
    Code { info: String, fence: (char, usize) },
    Raw(RawBlock),
    Rule,
    Cell,
}

impl Kind {
    pub fn is_leaf(&self) -> bool {
        !matches!(
            self,
            Kind::Root | Kind::Quote | Kind::List { .. } | Kind::Item { .. } | Kind::Table { .. } | Kind::Row
        )
    }

    /// Holds text that can be formatted.
    pub fn has_format(&self) -> bool {
        matches!(self, Kind::Paragraph | Kind::Heading(_) | Kind::Cell)
    }

    /// Holds plain text, in which Enter is a new line.
    pub fn is_verbatim(&self) -> bool {
        matches!(self, Kind::Code { .. } | Kind::Raw(_))
    }

    pub fn bullets() -> Self {
        Kind::List { start: None, marker: '-', same_number: false, tight: true }
    }

    pub fn numbers(start: u64) -> Self {
        Kind::List { start: Some(start), marker: '.', same_number: false, tight: true }
    }

    pub fn item(task: Option<bool>) -> Self {
        Kind::Item { task, space: 1 }
    }

    pub fn code(info: &str) -> Self {
        Kind::Code { info: info.into(), fence: ('`', 3) }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub text: Inline,
    pub children: Vec<Rc<Node>>,
    /// What is between this and the block before it: blank lines, and link
    /// definitions. `None` for a new block.
    pub lead: Option<Rc<str>>,
    /// The markdown it was read from, until it changes.
    pub src: Option<Rc<str>>,
    /// Its number among its siblings in the file, from 1. 0 for a new block.
    pub nth: usize,
}

/// The way to a block: which child to take at each level.
pub type Path = Vec<usize>;

impl Node {
    pub fn leaf(kind: Kind, text: Inline) -> Self {
        Self { kind, text, children: Vec::new(), lead: None, src: None, nth: 0 }
    }

    pub fn paragraph(text: Inline) -> Self {
        Self::leaf(Kind::Paragraph, text)
    }

    pub fn parent(kind: Kind, children: Vec<Rc<Node>>) -> Self {
        Self { kind, text: Inline::default(), children, lead: None, src: None, nth: 0 }
    }

    pub fn is_blank(&self) -> bool {
        self.kind == Kind::Paragraph && self.text.is_empty()
    }

    /// Whether nothing of it would be left in markdown.
    pub fn writes_nothing(&self) -> bool {
        let is_space = |run: &Run| !run.marks.code && run.marks.raw.is_none() && run.text.trim_matches([' ', '\t', '\n', BREAK]).is_empty();
        self.kind == Kind::Paragraph && self.text.runs().iter().all(is_space)
    }

    pub fn at(&self, path: &[usize]) -> &Node {
        path.iter().fold(self, |node, index| &node.children[*index])
    }

    /// The block at `path`, to change. It and all around it lose their source.
    pub fn change(&mut self, path: &[usize]) -> &mut Node {
        self.src = None;
        match path {
            [] => self,
            [first, rest @ ..] => Rc::make_mut(&mut self.children[*first]).change(rest),
        }
    }

    /// The paths of all blocks with text, in order.
    pub fn leaves(&self) -> Vec<Path> {
        fn walk(node: &Node, path: &mut Path, out: &mut Vec<Path>) {
            if node.kind.is_leaf() {
                return out.push(path.clone());
            }
            for (i, child) in node.children.iter().enumerate() {
                path.push(i);
                walk(child, path, out);
                path.pop();
            }
        }
        let mut out = Vec::new();
        walk(self, &mut Vec::new(), &mut out);
        out
    }

    pub fn leaf_count(&self) -> usize {
        if self.kind.is_leaf() {
            1
        } else {
            self.children.iter().map(|child| child.leaf_count()).sum()
        }
    }

    /// The number of the first leaf in the block at `path`.
    pub fn leaves_before(&self, path: &[usize]) -> usize {
        match path {
            [] => 0,
            [first, rest @ ..] => {
                self.children[..*first].iter().map(|child| child.leaf_count()).sum::<usize>()
                    + self.children.get(*first).map_or(0, |child| child.leaves_before(rest))
            }
        }
    }

    /// Take out the block at `path`, and whatever is left empty by that.
    pub fn remove(&mut self, path: &[usize]) {
        let (last, parent) = path.split_last().expect("the note itself stays");
        let node = self.change(parent);
        node.children.remove(*last);
        if node.children.is_empty() && !parent.is_empty() {
            self.remove(parent);
        }
    }

    /// The same block with nothing remembered about the file.
    pub fn forget(&self) -> Node {
        Node {
            children: self.children.iter().map(|child| Rc::new(child.forget())).collect(),
            lead: None,
            src: None,
            nth: 0,
            text: Inline::new(self.text.runs().iter().cloned()),
            ..self.clone()
        }
    }

    /// Make sure list items start with a paragraph, after something was taken
    /// out. Only looks at blocks that have changed.
    pub fn repair(&mut self) {
        for child in &mut self.children {
            if child.src.is_none() && !child.kind.is_leaf() {
                Rc::make_mut(child).repair();
            }
        }
        if !matches!(self.kind, Kind::List { .. }) {
            return;
        }
        let bare = |item: &Rc<Node>| item.children.first().is_none_or(|first| first.kind != Kind::Paragraph);
        while let Some(i) = self.children.iter().position(bare) {
            let item = Rc::make_mut(&mut self.children[i]);
            let is_list = item.children.first().is_some_and(|first| matches!(first.kind, Kind::List { .. }));
            if is_list {
                // The items of a list whose own item is gone move up.
                let mut items = item.children.remove(0).children.clone();
                let rest = std::mem::take(&mut item.children);
                if let Some(last) = items.last_mut() {
                    Rc::make_mut(last).children.extend(rest);
                }
                self.children.splice(i..=i, items);
            } else {
                item.children.insert(0, Rc::new(Node::paragraph(Inline::default())));
            }
        }
    }
}
