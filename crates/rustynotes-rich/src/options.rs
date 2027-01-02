//! Everything that can be picked to format a note: the list that the menus, the
//! bar on a phone and the command list are made of, and doing what is picked.

use crate::alerts::Alert;
use crate::editor::{EditKind, Rich};
use crate::inline::{Format, Marks};
use crate::lists::ListKind;
use crate::node::{Align, Kind};
use crate::tables::TableEdit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Format(Format),
    Clear,
    Paragraph,
    Heading(u8),
    List(ListKind),
    Indent,
    Outdent,
    Quote,
    Alert(Alert),
    Code,
    Table,
    Equation,
    Diagram,
    Footnote,
    Rule,
    MoveUp,
    MoveDown,
    Duplicate,
    Delete,
    EditTable(TableEdit),
    // The rest ask for something first, so the editor on screen does them.
    Link,
    NoteLink,
    Picture,
    Language,
}

pub struct Choice {
    pub action: Action,
    pub name: &'static str,
    /// Other words to find it by, in lowercase.
    pub also: &'static str,
    /// As on a Mac.
    pub keys: &'static str,
}

pub struct Group {
    pub title: &'static str,
    pub choices: &'static [Choice],
}

const fn c(action: Action, name: &'static str, also: &'static str, keys: &'static str) -> Choice {
    Choice { action, name, also, keys }
}

/// The name of the group that is only of use in a table.
pub const TABLE_GROUP: &str = "Table";

pub const GROUPS: &[Group] = &[
    Group {
        title: "Text",
        choices: &[
            c(Action::Format(Format::Strong), "Bold", "format strong", "⌘B"),
            c(Action::Format(Format::Emphasis), "Italic", "format emphasis", "⌘I"),
            c(Action::Format(Format::Strike), "Strikethrough", "format", "⇧⌘S"),
            c(Action::Format(Format::Code), "Code", "format inline", "⌘E"),
            c(Action::Clear, "Clear Formatting", "remove plain bold italic link", ""),
        ],
    },
    Group {
        title: "Paragraph",
        choices: &[
            c(Action::Paragraph, "Plain Paragraph", "format text", "⌥⌘0"),
            c(Action::Heading(1), "Heading 1", "format title h1", "⌥⌘1"),
            c(Action::Heading(2), "Heading 2", "format title h2", "⌥⌘2"),
            c(Action::Heading(3), "Heading 3", "format title h3", "⌥⌘3"),
            c(Action::Heading(4), "Heading 4", "format title h4", "⌥⌘4"),
            c(Action::Heading(5), "Heading 5", "format title h5", "⌥⌘5"),
            c(Action::Heading(6), "Heading 6", "format title h6", "⌥⌘6"),
        ],
    },
    Group {
        title: "Lists and quotes",
        choices: &[
            c(Action::List(ListKind::Bullets), "Bulleted List", "format unordered", "⇧⌘8"),
            c(Action::List(ListKind::Numbers), "Numbered List", "format ordered", "⇧⌘7"),
            c(Action::List(ListKind::Tasks), "Task List", "format todo checkbox", "⇧⌘9"),
            c(Action::Indent, "Indent List Item", "nest right", ""),
            c(Action::Outdent, "Outdent List Item", "unindent left", ""),
            c(Action::Quote, "Quote", "format blockquote", "⇧⌘B"),
        ],
    },
    Group {
        title: "Alerts",
        choices: &[
            c(Action::Alert(Alert::Note), "Note Alert", "callout admonition box info", ""),
            c(Action::Alert(Alert::Tip), "Tip Alert", "callout admonition box", ""),
            c(Action::Alert(Alert::Important), "Important Alert", "callout admonition box", ""),
            c(Action::Alert(Alert::Warning), "Warning Alert", "callout admonition box", ""),
            c(Action::Alert(Alert::Caution), "Caution Alert", "callout admonition box danger", ""),
        ],
    },
    Group {
        title: "Insert",
        choices: &[
            c(Action::Link, "Link…", "insert edit change remove address url web", "⌘L"),
            c(Action::NoteLink, "Link to a Note", "insert wikilink", ""),
            c(Action::Picture, "Picture…", "insert image photo file", ""),
            c(Action::Table, "Table", "insert new", ""),
            c(Action::Code, "Code Block", "insert format", "⌥⌘C"),
            c(Action::Language, "Code Language…", "set block syntax highlighting", ""),
            c(Action::Equation, "Equation", "insert math latex formula", ""),
            c(Action::Diagram, "Diagram", "insert mermaid flowchart", ""),
            c(Action::Footnote, "Footnote", "insert note reference", ""),
            c(Action::Rule, "Horizontal Line", "insert rule divider", ""),
        ],
    },
    Group {
        title: "Block",
        choices: &[
            c(Action::MoveUp, "Move Up", "block paragraph item row", "⌥↑"),
            c(Action::MoveDown, "Move Down", "block paragraph item row", "⌥↓"),
            c(Action::Duplicate, "Duplicate Block", "copy paragraph item row", "⌥⇧↓"),
            c(Action::Delete, "Delete Block", "remove paragraph item row", ""),
        ],
    },
    Group {
        title: TABLE_GROUP,
        choices: &[
            c(Action::EditTable(TableEdit::RowAbove), "Add Table Row Above", "insert", "⌥⌘↑"),
            c(Action::EditTable(TableEdit::RowBelow), "Add Table Row Below", "insert", "⌥⌘↓"),
            c(Action::EditTable(TableEdit::ColumnBefore), "Add Table Column Before", "insert left", "⌥⌘←"),
            c(Action::EditTable(TableEdit::ColumnAfter), "Add Table Column After", "insert right", "⌥⌘→"),
            c(Action::EditTable(TableEdit::Align(Align::Left)), "Align Column Left", "table", ""),
            c(Action::EditTable(TableEdit::Align(Align::Center)), "Align Column Center", "table centre middle", ""),
            c(Action::EditTable(TableEdit::Align(Align::Right)), "Align Column Right", "table", ""),
            c(Action::EditTable(TableEdit::DeleteRow), "Delete Table Row", "remove", "⇧⌘⌫"),
            c(Action::EditTable(TableEdit::DeleteColumn), "Delete Table Column", "remove", "⌥⌘⌫"),
            c(Action::EditTable(TableEdit::DeleteTable), "Delete Table", "remove", ""),
        ],
    },
];

pub fn choices() -> impl Iterator<Item = &'static Choice> {
    GROUPS.iter().flat_map(|group| group.choices)
}

/// The action with this name in the list.
pub fn named(name: &str) -> Option<Action> {
    choices().find(|choice| choice.name == name).map(|choice| choice.action)
}

impl Rich {
    /// Do what was picked. Returns whether that changed anything.
    pub fn act(&mut self, action: Action) -> bool {
        match action {
            Action::Format(format) => self.toggle_format(format),
            Action::Clear => self.clear_format(),
            Action::Paragraph => self.set_kind(Kind::Paragraph),
            Action::Heading(level) => self.set_kind(Kind::Heading(level)),
            Action::List(kind) => self.toggle_list(kind),
            Action::Indent => self.indent(),
            Action::Outdent => self.outdent(),
            Action::Quote => self.toggle_quote(),
            Action::Alert(alert) => self.toggle_alert(alert),
            Action::Code => self.set_kind(Kind::code("")),
            Action::Table => self.insert_table(),
            Action::Equation => self.insert_equation(),
            Action::Diagram => self.insert_diagram(),
            Action::Footnote => self.insert_footnote(),
            Action::Rule => self.insert_rule(),
            Action::MoveUp => self.move_block(true),
            Action::MoveDown => self.move_block(false),
            Action::Duplicate => self.duplicate_block(),
            Action::Delete => self.delete_block(),
            Action::EditTable(edit) => self.edit_table(edit),
            Action::Link | Action::NoteLink | Action::Picture | Action::Language => false,
        }
    }

    /// Whether it could do something where the cursor is.
    pub fn can(&self, action: Action) -> bool {
        let kind = &self.leaf(self.selection.head.leaf).kind;
        match action {
            Action::Format(_) | Action::Clear | Action::Link => self.parts().iter().any(|(leaf, _)| self.leaf(*leaf).kind.has_format()),
            Action::NoteLink | Action::Footnote => self.leaf(self.selection.to().leaf).kind.has_format(),
            Action::Paragraph | Action::Heading(_) | Action::Code => self.parts().iter().any(|(leaf, _)| self.can_change_kind(*leaf)),
            Action::List(_) => self.in_list() || !matches!(self.root.at(&self.selected_blocks().0).kind, Kind::Table { .. } | Kind::Row),
            Action::Indent | Action::Outdent => self.in_list(),
            Action::MoveUp | Action::MoveDown => self.can_move_block(action == Action::MoveUp),
            Action::Language => matches!(kind, Kind::Code { .. }),
            Action::EditTable(_) => *kind == Kind::Cell,
            _ => true,
        }
    }

    /// Whether what is at the cursor is already so.
    pub fn is_on(&self, action: Action) -> bool {
        let kind = &self.leaf(self.selection.head.leaf).kind;
        match action {
            Action::Format(format) => kind.has_format() && self.has_format(format),
            Action::Paragraph => *kind == Kind::Paragraph,
            Action::Heading(level) => *kind == Kind::Heading(level),
            Action::Code => matches!(kind, Kind::Code { .. }),
            Action::List(list) => self.list_here() == Some(list),
            Action::Quote => self.quote_here().is_some() && self.alert_here().is_none(),
            Action::Alert(alert) => self.alert_here() == Some(alert),
            Action::Link => self.link_here().is_some(),
            Action::EditTable(TableEdit::Align(align)) => *kind == Kind::Cell && self.column_align() == align,
            _ => false,
        }
    }

    /// Whether it is something that can be on or off.
    pub fn has_state(action: Action) -> bool {
        matches!(
            action,
            Action::Format(_)
                | Action::Paragraph
                | Action::Heading(_)
                | Action::Code
                | Action::List(_)
                | Action::Quote
                | Action::Alert(_)
                | Action::EditTable(TableEdit::Align(_))
        )
    }

    /// Take all formatting and links off what is selected, or off the whole
    /// block if nothing is.
    fn clear_format(&mut self) -> bool {
        let mut parts = self.parts();
        if self.selection.is_empty() {
            let leaf = self.selection.head.leaf;
            parts = vec![(leaf, 0..self.leaf(leaf).text.len())];
        }
        self.edit(EditKind::Other, |rich| {
            let mut any = false;
            for (leaf, range) in parts {
                let node = rich.leaf(leaf);
                let has_any = |marks: &Marks| {
                    marks.strong.is_some() || marks.emphasis.is_some() || marks.strike.is_some() || marks.code || marks.link.is_some()
                };
                if !node.kind.has_format() || !node.text.slice(range.clone()).runs().iter().any(|run| has_any(&run.marks)) {
                    continue;
                }
                let text = node.text.restyle(range, |marks| {
                    (marks.strong, marks.emphasis, marks.strike, marks.link, marks.code) = (None, None, None, None, false);
                });
                rich.set_text(leaf, text);
                any = true;
            }
            rich.keep().filter(|_| any)
        })
    }
}
