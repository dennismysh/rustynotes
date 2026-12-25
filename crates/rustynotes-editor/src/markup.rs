//! Enter and Backspace in lists and quotes.

use crate::blocks::BlockKind;
use crate::change::Change;
use crate::editor::{EditKind, Editor};
use crate::selection::Range;
use crate::text::columns;

/// A quote or list item around the cursor. Positions are byte offsets in a
/// line, taken from the first line of the block.
struct Around {
    /// Index into the blocks.
    block: usize,
    quote: bool,
    from: usize,
    to: usize,
    indent: usize,
    /// With an empty task box, if the item has one.
    symbol: String,
    space_after: String,
    number: Option<u64>,
    list: usize,
}

impl Around {
    /// The marker for another item, `add` further on.
    fn marker(&self, add: u64) -> String {
        let number = self.number.map_or(String::new(), |n| (n + add).to_string());
        format!("{}{number}{}{}", " ".repeat(self.indent), self.symbol, self.space_after)
    }

    /// As wide as the marker, but blank for items.
    fn blank(&self, width: Option<usize>, trailing: bool) -> String {
        let mark = if self.quote { ">" } else { "" };
        match width {
            Some(width) => format!("{mark:width$}"),
            None => {
                let width = (self.to - self.from).saturating_sub(self.space_after.len());
                format!("{mark:width$}{}", if trailing { &self.space_after } else { "" })
            }
        }
    }
}

/// Columns before byte `to` of `line`, which may be shorter than that.
fn column(line: &str, to: usize) -> usize {
    line.get(..to.min(line.len())).map_or(to, columns)
}

/// Start a line like the ones around it: everything but the innermost marker.
fn blank_line(around: &[Around], line: &str) -> String {
    let mut out = String::new();
    let outer = &around[..around.len() - 1];
    for (i, block) in outer.iter().enumerate() {
        let width = (i + 1 < outer.len()).then(|| column(line, around[i + 1].from).saturating_sub(out.len()));
        out.push_str(&block.blank(width, i + 1 < outer.len()));
    }
    out
}

impl Editor {
    /// `include_after` counts lists that ended on an earlier line, whose
    /// indent the cursor may still be in.
    fn around(&self, pos: usize, include_after: bool) -> Vec<Around> {
        let (text, blocks) = (self.text(), &self.syntax().blocks);
        let number = text.line_at(pos);
        let column = pos - text.line_start(number);
        let line = &blocks.lines[number];
        if line.block.is_some_and(|i| blocks.blocks[i].kind == BlockKind::Fence) {
            return Vec::new();
        }
        let mut around: Vec<Around> = line
            .inside
            .iter()
            .filter(|i| include_after || blocks.blocks[**i].last >= number)
            .filter_map(|index| {
                let block = &blocks.blocks[*index];
                let marker = block.marker.as_ref()?;
                let source = text.line(block.first);
                let quote = block.kind == BlockKind::Quote;
                let indent = source[marker.from..].len() - source[marker.from..].trim_start().len();
                let rest = &source[marker.from + indent..];
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                let mut len = digits + 1;
                let mut symbol = marker.symbol.to_string();
                if !quote && digits == 0 {
                    let after = rest[len..].trim_start_matches(' ');
                    let spaces = rest.len() - len - after.len();
                    let is_box = ["[ ]", "[x]", "[X]"].iter().any(|b| after.starts_with(b));
                    if is_box && (1..=4).contains(&spaces) && after[3..].starts_with(' ') {
                        symbol = format!("{symbol}{}[ ]", " ".repeat(spaces));
                        len += spaces + 3;
                    }
                }
                let mut spaces = rest[len..].bytes().take_while(|b| *b == b' ').count();
                if !quote && digits == 0 && spaces == 0 {
                    return None;
                }
                if quote {
                    spaces = spaces.min(1);
                } else if spaces > 4 {
                    spaces -= 4;
                }
                Some(Around {
                    block: *index,
                    quote,
                    from: marker.from,
                    to: marker.from + indent + len + spaces,
                    indent,
                    symbol,
                    space_after: " ".repeat(spaces),
                    number: marker.number,
                    list: marker.list,
                })
            })
            .collect();
        // Not ones that only start here.
        let starts = |block: &Around| block.from >= column && blocks.blocks[block.block].first == number;
        while around.last().is_some_and(|block| block.from > column || starts(block)) {
            around.pop();
        }
        around
    }

    /// The items of a list, as block indexes.
    fn items(&self, list: usize) -> impl Iterator<Item = usize> + '_ {
        let blocks = &self.syntax().blocks.blocks;
        blocks.iter().enumerate().filter_map(move |(i, block)| {
            let marker = block.marker.as_ref()?;
            (block.kind == BlockKind::Item && marker.list == list).then_some(i)
        })
    }

    /// The items after `item` count on from its number plus `offset`.
    fn renumber(&self, item: &Around, offset: i64, changes: &mut Vec<Change>) {
        let mut previous: Option<u64> = None;
        for index in self.items(item.list).filter(|index| *index >= item.block) {
            let block = &self.syntax().blocks.blocks[index];
            let Some((number, from)) = block.marker.as_ref().and_then(|m| Some((m.number?, m.from))) else { return };
            let source = self.text().line(block.first);
            let from = from + source[from..].len() - source[from..].trim_start().len();
            if let Some(previous) = previous {
                if number != previous + 1 {
                    return;
                }
                let start = self.text().line_start(block.first) + from;
                let digits = self.text().as_str()[start..].bytes().take_while(u8::is_ascii_digit).count();
                let new = (previous as i64 + 2 + offset).max(0);
                changes.push(Change::new(start, start + digits, new.to_string()));
            }
            previous = Some(number);
        }
    }

    /// Whether the items of the list have blank lines between them.
    fn is_loose(&self, list: usize) -> bool {
        let blocks = &self.syntax().blocks.blocks;
        let mut items = self.items(list);
        let (Some(first), Some(second)) = (items.next(), items.next()) else { return false };
        let last = blocks[first].last;
        let is_empty = self.text().line(last).trim_matches([' ', '\t', '>']).is_empty();
        last + usize::from(!is_empty) < blocks[second].first
    }

    /// Enter in a list or quote starts the next item or line of it. In an
    /// empty item, it ends the item instead.
    pub(crate) fn continue_markup(&mut self) -> bool {
        self.edit_each(EditKind::Other, |editor, range| {
            if !range.is_empty() {
                return None;
            }
            let text = editor.text();
            let blocks = &editor.syntax().blocks.blocks;
            let pos = range.head;
            let number = text.line_at(pos);
            let (start, line) = (text.line_start(number), text.line(number));
            let around = editor.around(pos, false);
            let inner = around.last()?;
            let marker_end = inner.to - inner.space_after.len();
            if marker_end > pos - start {
                return None;
            }
            let empty = line.get(inner.to.min(line.len())..).is_none_or(|rest| rest.trim().is_empty());

            if !inner.quote && empty {
                let mut items = editor.items(inner.list);
                let first = items.next()?;
                let second = items.next();
                let first_holds = text.line_end(blocks[first].last) >= pos;
                let past_second = second.is_some_and(|i| text.line_end(blocks[i].last) < pos);
                let after_blank = number > 0 && text.line(number - 1).trim_matches([' ', '\t', '>']).is_empty();
                if !first_holds && !past_second && !after_blank {
                    // Put space between the items, making the list loose.
                    let insert = blank_line(&around, line) + "\n";
                    let head = pos + insert.len();
                    return Some((vec![Change::insert(start, insert)], Range::cursor(head)));
                }
                // Go out one level.
                let outer = around.len().checked_sub(2).map(|i| &around[i]);
                let (from, insert) = match outer {
                    Some(outer) if !outer.quote => (start + outer.from, outer.marker(1)),
                    Some(outer) => (start + outer.to, String::new()),
                    None => (start, String::new()),
                };
                let head = from + insert.len();
                let mut changes = vec![Change::new(from, pos, insert)];
                if inner.number.is_some() {
                    editor.renumber(inner, -2, &mut changes);
                }
                if let Some(outer) = outer.filter(|outer| outer.number.is_some()) {
                    editor.renumber(outer, 0, &mut changes);
                }
                return Some((changes, Range::cursor(head)));
            }
            if inner.quote && empty && number > 0 {
                let previous = text.line(number - 1);
                // The second empty line of a quote ends it.
                if previous.trim_end().ends_with('>') && previous.rfind('>') == Some(inner.from) {
                    let from = text.line_start(number - 1) + inner.from;
                    let changes = vec![
                        Change::delete(from, text.line_end(number - 1)),
                        Change::delete(start + inner.from, start + line.len()),
                    ];
                    let removed = text.line_end(number - 1) - from;
                    return Some((changes, Range::cursor(start + inner.from - removed)));
                }
            }

            let mut changes = Vec::new();
            if inner.number.is_some() {
                editor.renumber(inner, 0, &mut changes);
            }
            let continued = !inner.quote && blocks[inner.block].first < number;
            let mut insert = String::new();
            let markup = line.len() - line.trim_start_matches(|c: char| c.is_whitespace() || c.is_ascii_digit() || ".)-+*>".contains(c)).len();
            // Not if the text is further left than the item.
            if !continued || markup >= inner.to {
                for (i, block) in around.iter().enumerate() {
                    if i + 1 == around.len() && !continued {
                        insert.push_str(&if block.quote { block.blank(None, true) } else { block.marker(1) });
                    } else {
                        let next = around.get(i + 1).map(|next| column(line, next.from).saturating_sub(insert.len()));
                        insert.push_str(&block.blank(next, true));
                    }
                }
            }
            if !inner.quote && editor.is_loose(inner.list) {
                insert = format!("{}\n{insert}", blank_line(&around, line));
            }
            let from = start + line[..pos - start].trim_end().len();
            let head = from + 1 + insert.len();
            changes.push(Change::new(from, pos, format!("\n{insert}")));
            Some((changes, Range::cursor(head)))
        })
    }

    /// Backspace right after a marker takes away the marker, first leaving
    /// the space it took.
    pub(crate) fn delete_markup(&mut self) -> bool {
        self.edit_each(EditKind::Other, |editor, range| {
            if !range.is_empty() {
                return None;
            }
            let text = editor.text();
            let number = text.line_at(range.head);
            let (start, line) = (text.line_start(number), text.line(number));
            let at = range.head - start;
            let around = editor.around(range.head, true);
            let inner = around.last()?;
            let marker_end = inner.to - inner.space_after.len() + usize::from(!inner.space_after.is_empty());
            if at > marker_end && line.get(marker_end..at)?.trim().is_empty() {
                let change = Change::delete(start + marker_end, range.head);
                return Some((vec![change], Range::cursor(start + marker_end)));
            }
            let first = editor.syntax().blocks.blocks[inner.block].first;
            let on_marker = inner.quote || number == first;
            if at != marker_end || !(on_marker || line.get(..inner.to.min(line.len()))?.trim().is_empty()) {
                return None;
            }
            let from = start + inner.from;
            let is_first = inner.quote || editor.items(inner.list).next() == Some(inner.block);
            let end = inner.to.min(line.len());
            if !is_first && !line.get(inner.from..end)?.trim().is_empty() {
                let width = column(line, inner.to) - column(line, inner.from);
                let insert = inner.blank(Some(width), true);
                let head = from + insert.len();
                return Some((vec![Change::new(from, start + end, insert)], Range::cursor(head)));
            }
            (from < range.head).then(|| (vec![Change::delete(from, range.head)], Range::cursor(from)))
        })
    }
}
