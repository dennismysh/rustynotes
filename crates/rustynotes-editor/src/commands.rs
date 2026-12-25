//! What keys do, apart from the ones that depend on where lines wrap.

use crate::blocks::BlockKind;
use crate::change::{Change, Changes, Side};
use crate::editor::{normalize, EditKind, Editor};
use crate::selection::{Range, Selection};
use crate::text::{columns, is_word};

/// Spaces that indenting adds.
const INDENT: usize = 2;
const PAIRS: [(char, char); 5] = [('(', ')'), ('[', ']'), ('{', '}'), ('\'', '\''), ('"', '"')];
/// How far to look for the other bracket.
const BRACKET_REACH: usize = 10_000;

/// A block of whole lines with cursors in it.
struct LineBlock {
    first: usize,
    last: usize,
}

impl Editor {
    // ---- Typing ----

    /// The user typed `text`: `before` and `after` are how many characters
    /// around the cursor it replaces, which is none except when the system
    /// swaps in an accent or a correction.
    pub fn type_text(&mut self, text: &str, before: usize, after: usize) {
        let mut chars = text.chars();
        if let (Some(c), None, 0, 0) = (chars.next(), chars.next(), before, after) {
            if self.type_over(c) || self.type_pair(c) || self.type_tag(c) {
                return;
            }
        }
        let text = normalize(text);
        self.edit_each(EditKind::Typing, |editor, range| {
            let (mut from, mut to) = (range.from(), range.to());
            if range.is_empty() {
                for _ in 0..before {
                    from -= editor.text().char_before(from).map_or(0, char::len_utf8);
                }
                for _ in 0..after {
                    to += editor.text().char_after(to).map_or(0, char::len_utf8);
                }
            }
            Some((vec![Change::new(from, to, text.as_str())], Range::cursor(from + text.len())))
        });
    }

    /// Typing a closing bracket the editor added moves past it.
    fn type_over(&mut self, c: char) -> bool {
        if !PAIRS.iter().any(|(_, close)| *close == c) {
            return false;
        }
        let fits = self.selection().ranges().iter().all(|range| {
            range.is_empty() && self.text().char_after(range.head) == Some(c) && self.closers.contains(&range.head)
        });
        if fits {
            let moved = self.selection().each(|range| range.moved(range.head + c.len_utf8(), false));
            self.closers.retain(|pos| !moved.ranges().iter().any(|range| range.head == pos + c.len_utf8()));
            self.select(moved);
        }
        fits
    }

    fn type_pair(&mut self, c: char) -> bool {
        let Some((open, close)) = PAIRS.iter().copied().find(|(open, _)| *open == c) else { return false };
        let quote = open == close;
        let typed = self.edit_each(EditKind::Typing, |editor, range| {
            if !range.is_empty() {
                let changes = vec![Change::insert(range.from(), open), Change::insert(range.to(), close)];
                return Some((changes, Range::new(range.anchor + 1, range.head + 1)));
            }
            let text = editor.text();
            let next = text.char_after(range.head);
            let fits = if quote {
                next.is_none_or(|n| !is_word(n) && n != c)
                    && text.char_before(range.head).is_none_or(|p| !is_word(p) && p != c)
            } else {
                next.is_none_or(|n| n.is_whitespace() || ")]}:;>".contains(n))
            };
            fits.then(|| (vec![Change::insert(range.head, format!("{open}{close}"))], Range::cursor(range.head + 1)))
        });
        if typed {
            let added: Vec<usize> = self.selection().ranges().iter().map(|range| range.to()).collect();
            self.closers.extend(added);
        }
        typed
    }

    /// `>` at the end of an opening HTML tag adds the closing one, and `</`
    /// is filled in with the tag that is open.
    fn type_tag(&mut self, c: char) -> bool {
        match c {
            '>' => self.edit_each(EditKind::Typing, |editor, range| {
                let name = range.is_empty().then(|| editor.tag_opened_at(range.head)).flatten()?;
                Some((vec![Change::insert(range.head, format!("></{name}>"))], Range::cursor(range.head + 1)))
            }),
            '/' => self.edit_each(EditKind::Typing, |editor, range| {
                if !range.is_empty() || editor.text().char_before(range.head) != Some('<') || editor.is_code(range.head)
                {
                    return None;
                }
                let name = editor.open_tags(range.head - 1).pop()?;
                let insert = format!("/{name}>");
                let end = range.head + insert.len();
                Some((vec![Change::insert(range.head, insert)], Range::cursor(end)))
            }),
            _ => false,
        }
    }

    pub fn newline(&mut self) {
        if self.continue_markup() {
            return;
        }
        self.edit_each(EditKind::Other, |editor, range| {
            let text = editor.text();
            let (mut from, mut to) = (range.from(), range.to());
            let start = text.line_start(text.line_at(from));
            let indent = " ".repeat(columns(leading_space(text.line(text.line_at(from)))));
            let end = text.line_end(text.line_at(to));
            to += leading_space(text.slice(to, end)).len();
            if text.slice(start, from).trim().is_empty() {
                from = start;
            }
            let head = from + 1 + indent.len();
            Some((vec![Change::new(from, to, format!("\n{indent}"))], Range::cursor(head)))
        });
    }

    /// Break the line but stay before the break.
    pub fn split_line(&mut self) {
        self.edit_each(EditKind::Other, |_, range| {
            Some((vec![Change::new(range.from(), range.to(), "\n")], Range::cursor(range.from())))
        });
    }

    /// Start a new line below, wherever in the line the cursor is.
    pub fn insert_line_below(&mut self) {
        self.edit_each(EditKind::Other, |editor, range| {
            let text = editor.text();
            let line = text.line_at(range.head);
            let insert = format!("\n{}", leading_space(text.line(line)));
            let head = text.line_end(line) + insert.len();
            Some((vec![Change::insert(text.line_end(line), insert)], Range::cursor(head)))
        });
    }

    // ---- Deleting ----

    /// Delete each selection, or from each cursor to where `target` says.
    pub fn delete_to(&mut self, mut target: impl FnMut(&Self, &Range) -> usize) {
        let targets: Vec<usize> = self.selection().ranges().iter().map(|range| target(self, range)).collect();
        let ranges = self.selection().ranges().to_vec();
        self.edit_each(EditKind::Typing, |_, range| {
            let mut span = *range;
            if range.is_empty() {
                let index = ranges.iter().position(|r| r == range)?;
                span = Range::new(range.head, targets[index]);
            }
            Some((vec![Change::delete(span.from(), span.to())], Range::cursor(span.from())))
        });
    }

    pub fn delete_backward(&mut self) {
        if self.delete_markup() || self.delete_pair() {
            return;
        }
        self.delete_to(|editor, range| {
            let text = editor.text();
            let line = text.line_at(range.head);
            let before = text.slice(text.line_start(line), range.head);
            if !before.is_empty() && before.bytes().all(|b| b == b' ') {
                let drop = match before.len() % INDENT {
                    0 => INDENT,
                    odd => odd,
                };
                return range.head - drop;
            }
            text.prev_grapheme(range.head)
        });
    }

    pub fn delete_forward(&mut self) {
        self.delete_to(|editor, range| editor.text().next_grapheme(range.head));
    }

    pub fn delete_group(&mut self, forward: bool) {
        self.delete_to(|editor, range| editor.text().group_edge(range.head, forward));
    }

    pub fn delete_to_line_end(&mut self) {
        self.delete_to(|editor, range| {
            let text = editor.text();
            let end = text.line_end(text.line_at(range.head));
            if range.head < end { end } else { text.next_grapheme(range.head) }
        });
    }

    fn delete_pair(&mut self) -> bool {
        self.edit_each(EditKind::Typing, |editor, range| {
            let pair = (editor.text().char_before(range.head)?, editor.text().char_after(range.head)?);
            let head = range.head;
            (range.is_empty() && PAIRS.contains(&pair))
                .then(|| (vec![Change::delete(head - 1, head + 1)], Range::cursor(head - 1)))
        })
    }

    pub fn delete_lines(&mut self) {
        let text = self.text();
        let changes = self
            .line_blocks()
            .iter()
            .map(|block| {
                let (mut from, mut to) = (text.line_start(block.first), text.line_end(block.last));
                if from > 0 {
                    from -= 1;
                } else if to < text.len() {
                    to += 1;
                }
                Change::delete(from, to)
            })
            .collect();
        let changes = Changes::new(changes);
        // Stay in the same column, on the line that takes its place.
        let ranges = self.selection().ranges().iter().map(|range| {
            let line = text.line_at(range.head);
            let column = range.head - text.line_start(line);
            let next = self.line_blocks().iter().find(|b| b.first <= line && line <= b.last).map_or(line, |b| b.last + 1);
            if next < text.line_count() {
                let at = text.line_start(next) + column.min(text.line(next).len());
                changes.map(at, Side::Before)
            } else {
                changes.map(range.head, Side::Before)
            }
        });
        let ranges: Vec<Range> = ranges.map(Range::cursor).collect();
        let selection = Selection::new(ranges, self.selection().main_index());
        self.edit(changes, Some(selection), EditKind::Other);
    }

    // ---- Lines ----

    fn line_blocks(&self) -> Vec<LineBlock> {
        let text = self.text();
        let mut blocks: Vec<LineBlock> = Vec::new();
        for range in self.selection().ranges() {
            let first = text.line_at(range.from());
            let mut last = text.line_at(range.to());
            // Selecting up to the start of a line does not include it.
            if !range.is_empty() && range.to() == text.line_start(last) {
                last = text.line_at(range.to() - 1);
            }
            match blocks.last_mut() {
                Some(block) if first <= block.last + 1 => block.last = block.last.max(last),
                _ => blocks.push(LineBlock { first, last }),
            }
        }
        blocks
    }

    pub fn move_lines(&mut self, down: bool) {
        let text = self.text();
        let blocks = self.line_blocks();
        let mut changes = Vec::new();
        let mut shifts = Vec::new();
        for block in &blocks {
            let (from, to) = (text.line_start(block.first), text.line_end(block.last));
            if if down { to == text.len() } else { from == 0 } {
                continue;
            }
            let other = if down { block.last + 1 } else { block.first - 1 };
            let line = text.line(other);
            if down {
                changes.push(Change::insert(from, format!("{line}\n")));
                changes.push(Change::delete(to, text.line_end(other)));
            } else {
                changes.push(Change::delete(text.line_start(other), from));
                changes.push(Change::insert(to, format!("\n{line}")));
            }
            shifts.push((from, to, line.len() + 1));
        }
        if changes.is_empty() {
            return;
        }
        let selection = self.selection().each(|range| {
            let Some((_, _, by)) = shifts.iter().find(|(from, to, _)| *from <= range.from() && range.from() <= *to)
            else {
                return *range;
            };
            let shift = |pos: usize| if down { (pos + by).min(text.len()) } else { pos - by };
            Range::new(shift(range.anchor), shift(range.head))
        });
        self.edit(Changes::new(changes), Some(selection), EditKind::Other);
    }

    pub fn copy_lines(&mut self, down: bool) {
        let text = self.text();
        let changes = self.line_blocks().into_iter().map(|block| {
            let (from, to) = (text.line_start(block.first), text.line_end(block.last));
            let lines = text.slice(from, to);
            if down {
                Change::insert(from, format!("{lines}\n"))
            } else {
                Change::insert(to, format!("\n{lines}"))
            }
        });
        let changes = Changes::new(changes.collect());
        let side = if down { Side::After } else { Side::Before };
        // A range must not take in the copy at its edge.
        let selection = self.selection().each(|range| {
            let map = |pos| changes.map(pos, side);
            Range::new(map(range.anchor), map(range.head))
        });
        self.edit(changes, Some(selection), EditKind::Other);
    }

    pub fn indent(&mut self, more: bool) {
        let text = self.text();
        let mut changes = Vec::new();
        for block in self.line_blocks() {
            for line in block.first..=block.last {
                let start = text.line_start(line);
                if more {
                    changes.push(Change::insert(start, " ".repeat(INDENT)));
                } else {
                    let space = leading_space(text.line(line));
                    let left = " ".repeat(columns(space).saturating_sub(INDENT));
                    let keep = space.bytes().zip(left.bytes()).take_while(|(a, b)| a == b).count();
                    changes.push(Change::new(start + keep, start + space.len(), &left[keep..]));
                }
            }
        }
        self.edit(Changes::new(changes), None, EditKind::Other);
    }

    pub fn select_lines(&mut self) {
        let text = self.text();
        let ranges = self.line_blocks().into_iter().map(|block| {
            let end = (text.line_end(block.last) + 1).min(text.len());
            Range::new(text.line_start(block.first), end)
        });
        let selection = Selection::new(ranges.collect(), 0);
        self.select(selection);
    }

    /// Swap the characters on either side of the cursor.
    pub fn transpose(&mut self) {
        self.edit_each(EditKind::Other, |editor, range| {
            let text = editor.text();
            let pos = range.head;
            if !range.is_empty() || pos == 0 || pos == text.len() {
                return Some((Vec::new(), *range));
            }
            let (from, to) = (text.prev_grapheme(pos), text.next_grapheme(pos));
            let swapped = format!("{}{}", text.slice(pos, to), text.slice(from, pos));
            Some((vec![Change::new(from, to, swapped)], Range::cursor(to)))
        });
    }

    /// Put the selected lines in an HTML comment, or take them out of one.
    pub fn toggle_line_comment(&mut self) {
        let text = self.text();
        let spans = self.line_blocks().into_iter().map(|block| {
            let start = text.line_start(block.first) + leading_space(text.line(block.first)).len();
            (start, text.line_end(block.last))
        });
        let spans = spans.collect();
        self.toggle_comment(spans);
    }

    pub fn toggle_selection_comment(&mut self) {
        let spans = self.selection().ranges().iter().map(|range| (range.from(), range.to())).collect();
        self.toggle_comment(spans);
    }

    fn toggle_comment(&mut self, spans: Vec<(usize, usize)>) {
        let text = self.text();
        let uncomment: Option<Vec<[Change; 2]>> = spans
            .iter()
            .map(|(from, to)| {
                let inside = text.slice(*from, *to);
                let start = from + leading_space(inside).len();
                let end = from + inside.trim_end().len();
                let body = text.slice(start, end.max(start)).strip_prefix("<!--")?.strip_suffix("-->")?;
                let left = 4 + usize::from(body.starts_with(' '));
                let right = 3 + usize::from(body.len() > 1 && body.ends_with(' '));
                Some([Change::delete(start, start + left), Change::delete(end - right, end)])
            })
            .collect();
        let changes = match uncomment {
            Some(changes) => changes.into_iter().flatten().collect(),
            None => spans
                .iter()
                .flat_map(|(from, to)| [Change::insert(*from, "<!-- "), Change::insert(*to, " -->")])
                .collect(),
        };
        let changes = Changes::new(changes);
        let selection = self.selection().each(|range| {
            if range.is_empty() && spans.contains(&(range.head, range.head)) {
                return Range::cursor(changes.map(range.head, Side::Before) + 5);
            }
            range.map(&changes, Side::Before)
        });
        self.edit(changes, Some(selection), EditKind::Other);
    }

    // ---- Moving and selecting ----

    pub fn move_char(&mut self, forward: bool, extend: bool) {
        let selection = self.selection().each(|range| {
            if !range.is_empty() && !extend {
                return Range::cursor(if forward { range.to() } else { range.from() });
            }
            let text = self.text();
            let head = if forward { text.next_grapheme(range.head) } else { text.prev_grapheme(range.head) };
            range.moved(head, extend)
        });
        self.move_to(selection);
    }

    pub fn move_group(&mut self, forward: bool, extend: bool) {
        let selection = self.selection().each(|range| range.moved(self.text().next_word_edge(range.head, forward), extend));
        self.move_to(selection);
    }

    pub fn move_to_note_edge(&mut self, end: bool, extend: bool) {
        let head = if end { self.text().len() } else { 0 };
        let selection = Selection::single(self.selection().main().moved(head, extend));
        self.move_to(selection);
    }

    pub fn select_all(&mut self) {
        self.move_to(Selection::single(Range::new(0, self.text().len())));
    }

    /// Back to one cursor, then to no selection.
    pub fn simplify_selection(&mut self) -> bool {
        let main = self.selection().main();
        if self.selection().ranges().len() > 1 {
            self.select(Selection::single(main));
        } else if !main.is_empty() {
            self.select(Selection::cursor(main.head));
        } else {
            return false;
        }
        true
    }

    pub fn select_parent(&mut self) {
        let selection = self.selection().each(|range| {
            let (from, to) = self.syntax().parent_range(self.text(), range.from(), range.to());
            Range::new(from, to)
        });
        self.select(selection);
    }

    /// Select the word at each cursor. Once words are selected, also select
    /// the next place the same text occurs.
    pub fn select_next_occurrence(&mut self) {
        let text = self.text();
        let selection = self.selection();
        if selection.ranges().iter().any(Range::is_empty) {
            let words = selection.each(|range| {
                if !range.is_empty() {
                    return *range;
                }
                let (from, to) = text.word_at(range.head);
                Range::new(from, to)
            });
            return self.select(words);
        }
        let first = selection.ranges()[0];
        let wanted = text.slice(first.from(), first.to());
        if selection.ranges().iter().any(|range| text.slice(range.from(), range.to()) != wanted) {
            return;
        }
        let main = selection.main();
        let whole = text.word_at(main.from()) == (main.from(), main.to());
        let last = selection.ranges().last().map_or(0, Range::to);
        let after = text.as_str()[last..].match_indices(wanted).map(|(i, _)| last + i);
        let before = text.as_str()[..first.from()].match_indices(wanted).map(|(i, _)| i);
        let found = after.chain(before).find(|at| {
            let taken = selection.ranges().iter().any(|range| range.from() < at + wanted.len() && *at < range.to());
            !taken && (!whole || text.word_at(*at) == (*at, at + wanted.len()))
        });
        if let Some(at) = found {
            let added = selection.with(Range::new(at, at + wanted.len()));
            self.select(added);
        }
    }

    pub fn select_all_occurrences(&mut self) {
        let main = self.selection().main();
        if main.is_empty() || self.selection().ranges().len() > 1 {
            return;
        }
        let wanted = self.text().slice(main.from(), main.to());
        let found: Vec<Range> = self
            .text()
            .as_str()
            .match_indices(wanted)
            .map(|(i, _)| Range::new(i, i + wanted.len()))
            .collect();
        // The current one may straddle two matches, as in "aa|aa|aa".
        let index = found.iter().position(|range| range.from() == main.from()).unwrap_or(0);
        if found.len() <= 1000 {
            self.select(Selection::new(found, index));
        }
    }

    /// The bracket next to `pos`, and its other half if there is one.
    pub fn matching_bracket(&self, pos: usize) -> Option<(usize, Option<usize>)> {
        let text = self.text();
        let at = |pos: usize| match text.char_after(pos)? {
            c @ ('(' | '[' | '{') => Some((pos, c, true)),
            c @ (')' | ']' | '}') => Some((pos, c, false)),
            _ => None,
        };
        let before = pos.checked_sub(1).filter(|p| text.as_str().is_char_boundary(*p)).and_then(at);
        let (start, bracket, forward) = before.or_else(|| at(pos))?;
        let bytes = text.as_str().as_bytes();
        let mut depth = 0;
        let mut open = Vec::new();
        let mut step = |i: usize| -> Option<bool> {
            let c = bytes[i] as char;
            let (opens, closes) = ("([{".contains(c), ")]}".contains(c));
            if !opens && !closes {
                return None;
            }
            if opens == forward {
                depth += 1;
                open.push(c);
                return None;
            }
            depth -= 1;
            let other = open.pop()?;
            let pair = if forward { (other, c) } else { (c, other) };
            (depth == 0 || !PAIRS.contains(&pair)).then(|| PAIRS.contains(&pair))
        };
        let found = if forward {
            (start..bytes.len().min(start + BRACKET_REACH)).find_map(|i| step(i).map(|ok| (i, ok)))
        } else {
            (start.saturating_sub(BRACKET_REACH)..=start).rev().find_map(|i| step(i).map(|ok| (i, ok)))
        };
        debug_assert!(bracket.is_ascii());
        Some((start, found.and_then(|(i, ok)| ok.then_some(i))))
    }

    pub fn move_to_bracket(&mut self) {
        let selection = self.selection().each(|range| match self.matching_bracket(range.head) {
            Some((start, Some(other))) => Range::cursor(if start == range.head { other + 1 } else { other }),
            _ => *range,
        });
        self.select(selection);
    }

    // ---- Clipboard ----

    /// What copying takes: the selections, or the whole lines of the cursors
    /// if nothing is selected. The second value says which.
    pub fn copied(&self) -> (String, bool) {
        let text = self.text();
        let selected: Vec<&str> = self
            .selection()
            .ranges()
            .iter()
            .filter(|range| !range.is_empty())
            .map(|range| text.slice(range.from(), range.to()))
            .collect();
        if !selected.is_empty() {
            return (selected.join("\n"), false);
        }
        let lines: Vec<&str> = self
            .line_blocks()
            .iter()
            .map(|block| text.slice(text.line_start(block.first), text.line_end(block.last)))
            .collect();
        (lines.join("\n"), true)
    }

    pub fn cut(&mut self) {
        if self.selection().ranges().iter().all(Range::is_empty) {
            let text = self.text();
            let changes = self.line_blocks().into_iter().map(|block| {
                Change::delete(text.line_start(block.first), (text.line_end(block.last) + 1).min(text.len()))
            });
            let changes = Changes::new(changes.collect());
            self.edit(changes, None, EditKind::Other);
        } else {
            self.replace_selection("", EditKind::Other);
        }
    }

    /// `whole_lines` if the text was copied as whole lines.
    pub fn paste(&mut self, pasted: &str, whole_lines: bool) {
        let pasted = normalize(pasted);
        if self.paste_link(&pasted) {
            return;
        }
        let lines: Vec<&str> = pasted.split('\n').collect();
        let ranges = self.selection().ranges();
        if whole_lines && ranges.iter().all(Range::is_empty) {
            // Above the line, once for each line that has a cursor.
            let text = self.text();
            let one_each = lines.len() == ranges.len();
            let mut last_line = None;
            let mut changes = Vec::new();
            for (i, range) in ranges.iter().enumerate() {
                let line = text.line_at(range.head);
                if last_line != Some(line) {
                    let insert = if one_each { lines[i] } else { pasted.as_str() };
                    changes.push(Change::insert(text.line_start(line), format!("{insert}\n")));
                }
                last_line = Some(line);
            }
            self.edit(Changes::new(changes), None, EditKind::Other);
        } else if ranges.len() > 1 && lines.len() == ranges.len() {
            let ranges = ranges.to_vec();
            self.edit_each(EditKind::Other, |_, range| {
                let line = lines[ranges.iter().position(|r| r == range)?];
                let change = Change::new(range.from(), range.to(), line);
                Some((vec![change], Range::cursor(range.from() + line.len())))
            });
        } else {
            self.replace_selection(&pasted, EditKind::Other);
        }
    }

    /// A web address pasted over plain selected text makes it a link.
    fn paste_link(&mut self, pasted: &str) -> bool {
        let range = self.selection().main();
        let is_address = ["http://", "https://", "mailto:", "xmpp:", "www."].iter().any(|s| pasted.starts_with(s));
        if range.is_empty() || self.selection().ranges().len() > 1 || !is_address || pasted.trim_end().contains('\n') {
            return false;
        }
        let text = self.text();
        let line = text.line_at(range.from());
        let start = text.line_start(line);
        let info = &self.syntax().blocks.lines[line];
        let kind = info.block.map(|i| self.syntax().blocks.blocks[i].kind);
        let plain = matches!(kind, Some(BlockKind::Paragraph | BlockKind::Heading(_) | BlockKind::Table))
            && range.to() <= text.line_end(line)
            && range.from() >= start + info.text
            && {
                let (from, to) = (range.from() - start, range.to() - start);
                // One run of the same style, and not markdown's own.
                self.syntax().spans[line].iter().any(|span| {
                    use crate::style::{EMPHASIS, HEADING, QUOTE, STRIKE, STRONG};
                    span.from <= from
                        && to <= span.to
                        && span.style & !(EMPHASIS | HEADING | QUOTE | STRIKE | STRONG) == 0
                })
            };
        if !plain {
            return false;
        }
        let address = pasted.trim_end();
        let address = if address.starts_with("www.") { format!("https://{address}") } else { address.to_owned() };
        let changes =
            Changes::new(vec![Change::insert(range.from(), "["), Change::insert(range.to(), format!("]({address})"))]);
        let selection = Selection::single(range.map(&changes, Side::Before));
        self.edit(changes, Some(selection), EditKind::Other);
        true
    }

    /// Move the selected text to `to`, or copy it there.
    pub fn drop_selection(&mut self, to: usize, copy: bool) {
        let range = self.selection().main();
        if range.from() <= to && to <= range.to() {
            return self.select(Selection::cursor(to));
        }
        let text = self.text().slice(range.from(), range.to()).to_owned();
        let mut changes = vec![Change::insert(to, text.as_str())];
        if !copy {
            changes.push(Change::delete(range.from(), range.to()));
        }
        let changes = Changes::new(changes);
        let at = changes.map(to, Side::Before);
        self.edit(changes, Some(Selection::single(Range::new(at, at + text.len()))), EditKind::Other);
    }
}

fn leading_space(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

