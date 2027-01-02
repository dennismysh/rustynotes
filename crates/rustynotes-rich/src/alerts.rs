//! Alerts: quotes whose first line says what kind they are, as in `> [!NOTE]`.
//! That line stays part of the text, so that the note is written as it was.

use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Escape, Inline, Run, BREAK};
use crate::node::{Kind, Node, Path};

/// The five that GitHub has, which other apps know too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    pub const ALL: [Alert; 5] = [Alert::Note, Alert::Tip, Alert::Important, Alert::Warning, Alert::Caution];

    pub fn name(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }

    fn mark(self) -> String {
        format!("[!{}]", self.name().to_uppercase())
    }

    /// The kind of alert that a quote is.
    pub(crate) fn of(quote: &Node) -> Option<Self> {
        let first = quote.children.first().filter(|first| quote.kind == Kind::Quote && first.kind == Kind::Paragraph)?;
        Self::starting(&first.text).map(|(alert, _)| alert)
    }

    /// The alert that `text` starts, if it is at the start of a quote, and how
    /// long the mark for it is.
    pub(crate) fn starting(text: &Inline) -> Option<(Self, usize)> {
        let Run { text, marks } = text.runs().first()?;
        if !text.starts_with("[!") || marks.code || marks.raw.is_some() || marks.link.is_some() || marks.escape != Escape::None {
            return None;
        }
        let len = text.find(']')? + 1;
        let alert = Self::ALL.into_iter().find(|alert| alert.mark().eq_ignore_ascii_case(&text[..len]))?;
        text[len..].chars().next().is_none_or(char::is_whitespace).then_some((alert, len))
    }
}

impl Rich {
    /// The innermost quote around the cursor.
    pub(crate) fn quote_here(&self) -> Option<Path> {
        self.around(&self.leaf_path(self.selection.head.leaf), |kind| *kind == Kind::Quote)
    }

    /// The kind of alert that the cursor is in.
    pub fn alert_here(&self) -> Option<Alert> {
        self.quote_here().and_then(|quote| Alert::of(self.root.at(&quote)))
    }

    /// Whether the cursor is right after the mark of an alert. What is typed
    /// there goes on a line of its own, or it would no longer be an alert.
    pub fn is_after_mark(&self) -> bool {
        let at = self.selection.head;
        let path = self.leaf_path(at.leaf);
        let Some((0, quote)) = path.split_last() else { return false };
        self.selection.is_empty()
            && Alert::of(self.root.at(quote)).is_some()
            && Alert::starting(&self.leaf(at.leaf).text).is_some_and(|(_, len)| len == at.at)
    }

    /// Make the selected blocks an alert, or change which kind it is. The same
    /// kind again makes them plain blocks.
    pub fn toggle_alert(&mut self, alert: Alert) -> bool {
        if self.alert_here() == Some(alert) {
            return self.toggle_quote();
        }
        let quote = self.quote_here();
        self.edit(EditKind::Other, |rich| {
            let quote = match quote {
                Some(quote) => quote,
                None => {
                    let (mut parent, mut range) = rich.selected_blocks();
                    while !matches!(rich.root.at(&parent).kind, Kind::Root | Kind::Quote) {
                        let index = parent.pop()?;
                        range = index..=index;
                    }
                    let start = *range.start();
                    rich.wrap_in_quote(&parent, range);
                    [parent, vec![start]].concat()
                }
            };
            rich.take_mark(&quote);
            let first = rich.root.leaves_before(&quote);
            let mark = alert.mark();
            let children = &mut rich.root.change(&quote).children;
            if children[0].kind == Kind::Paragraph {
                let child = Rc::make_mut(&mut children[0]);
                child.src = None;
                child.text = Inline::plain(&format!("{mark}\n")).join(&child.text);
                rich.shift(first, mark.len() as isize + 1);
            } else {
                children.insert(0, Rc::new(Node::paragraph(Inline::plain(&mark))));
                rich.shift_leaves(first, 1);
            }
            rich.keep()
        })
    }

    /// Make an alert a plain quote. The selection stays in the same text.
    pub(crate) fn take_mark(&mut self, quote: &[usize]) {
        let node = self.root.at(quote);
        if Alert::of(node).is_none() {
            return;
        }
        let first = self.root.leaves_before(quote);
        let text = &node.children[0].text;
        let Some((_, mut len)) = Alert::starting(text) else { return };
        let rest = &text.text()[len..];
        len += rest.chars().next().filter(|c| ['\n', BREAK].contains(c)).map_or(0, char::len_utf8);
        let text = text.slice(len..text.len());
        if text.is_empty() && node.children.len() > 1 {
            self.root.change(quote).children.remove(0);
            self.shift_leaves(first, -1);
        } else {
            self.set_text(first, text);
            self.shift(first, -(len as isize));
        }
    }

    /// `by` bytes came or went at the start of a leaf.
    fn shift(&mut self, leaf: usize, by: isize) {
        let moved = |pos: Pos| if pos.leaf == leaf { Pos::new(leaf, pos.at.saturating_add_signed(by)) } else { pos };
        self.selection = Selection { anchor: moved(self.selection.anchor), head: moved(self.selection.head) };
    }

    /// `by` leaves came or went at `leaf`.
    fn shift_leaves(&mut self, leaf: usize, by: isize) {
        let moved = |pos: Pos| match pos.leaf.checked_add_signed(by).filter(|new| *new >= leaf) {
            Some(new) if pos.leaf >= leaf => Pos::new(new, pos.at),
            _ if pos.leaf >= leaf => Pos::new(leaf, 0),
            _ => pos,
        };
        self.selection = Selection { anchor: moved(self.selection.anchor), head: moved(self.selection.head) };
    }
}
