//! Adding and taking away rows and columns.

use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::Inline;
use crate::node::{Align, Kind, Node};

/// What to do to a table, from the cell with the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEdit {
    ColumnBefore,
    ColumnAfter,
    RowAbove,
    RowBelow,
    DeleteColumn,
    DeleteRow,
    DeleteTable,
    /// Pressed again, it goes back to none.
    Align(Align),
}

impl Rich {
    /// Whether the cursor is in a table.
    pub fn in_table(&self) -> bool {
        self.leaf(self.selection().head.leaf).kind == Kind::Cell
    }

    /// How the column with the cursor is aligned.
    pub fn column_align(&self) -> Align {
        let path = self.leaf_path(self.selection.head.leaf);
        let Some(table) = self.table_of(&path) else { return Align::None };
        match &self.root.at(&table).kind {
            Kind::Table { aligns, .. } => aligns.get(path[path.len() - 1]).copied().unwrap_or_default(),
            _ => Align::None,
        }
    }

    pub fn edit_table(&mut self, edit: TableEdit) -> bool {
        let head = self.selection.head;
        let path = self.leaf_path(head.leaf);
        let Some(table) = self.table_of(&path) else { return false };
        let (row, column) = (path[path.len() - 2], path[path.len() - 1]);
        let first = self.root.leaves_before(&table);
        let node = self.root.at(&table);
        let Kind::Table { aligns, .. } = &node.kind else { return false };
        let (rows, columns) = (node.children.len(), aligns.len());
        let deletes_all = match edit {
            TableEdit::DeleteTable => true,
            TableEdit::DeleteColumn => columns == 1,
            TableEdit::DeleteRow => rows == 1,
            _ => false,
        };
        if deletes_all {
            return self.make(Pos::new(first, 0), |rich| {
                let node = rich.root.change(&table);
                *node = Node { lead: node.lead.clone(), ..Node::paragraph(Inline::default()) };
            });
        }
        // Where the cursor goes.
        let (row, column, columns) = match edit {
            TableEdit::ColumnAfter => (row, column + 1, columns + 1),
            TableEdit::ColumnBefore => (row, column, columns + 1),
            TableEdit::DeleteColumn => (row, column.min(columns - 2), columns - 1),
            TableEdit::RowBelow => (row + 1, column, columns),
            TableEdit::DeleteRow => (row.min(rows - 2), column, columns),
            _ => (row, column, columns),
        };
        let at = if matches!(edit, TableEdit::Align(_)) { head.at } else { 0 };
        let old_column = path[path.len() - 1];
        self.edit(EditKind::Other, |rich| {
            let node = rich.root.change(&table);
            let cell = || Rc::new(Node::leaf(Kind::Cell, Inline::default()));
            let Kind::Table { aligns, divider, .. } = &mut node.kind else { return None };
            match edit {
                TableEdit::RowAbove | TableEdit::RowBelow => {
                    let cells = (0..columns).map(|_| cell()).collect();
                    node.children.insert(row, Rc::new(Node::parent(Kind::Row, cells)));
                }
                TableEdit::DeleteRow => {
                    node.children.remove(path[path.len() - 2]);
                }
                TableEdit::Align(align) => {
                    *divider = None;
                    let old = &mut aligns[old_column];
                    *old = if *old == align { Align::None } else { align };
                }
                _ => {
                    *divider = None;
                    let wanted = aligns.len();
                    let deletes = edit == TableEdit::DeleteColumn;
                    if deletes {
                        aligns.remove(old_column);
                    } else {
                        aligns.insert(column, Align::None);
                    }
                    for row in &mut node.children {
                        let row = Rc::make_mut(row);
                        row.src = None;
                        // The end of a row can be left out in markdown.
                        row.children.resize_with(wanted, cell);
                        if deletes {
                            row.children.remove(old_column);
                        } else {
                            row.children.insert(column, cell());
                        }
                    }
                }
            }
            // A row can be short.
            let node = rich.root.at(&table);
            let column = column.min(node.children[row].children.len() - 1);
            let leaf = first + node.children[..row].iter().map(|row| row.children.len()).sum::<usize>() + column;
            Some(Selection::cursor(Pos::new(leaf, at)))
        })
    }
}
