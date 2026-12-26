//! Where text is on the screen, and what text is at a place on it.
//!
//! Lines wrap, so a row can be several screen lines ("strips") high. Vertical
//! positions here are from the top of the sheet that the rows are on.

use rustynotes_editor::{Editor, Range};
use unicode_segmentation::UnicodeSegmentation;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{DomRect, HtmlElement, Node};

use super::super::dom::document;
use super::rows::Rows;

pub struct Screen<'a> {
    pub editor: &'a Editor,
    pub rows: &'a Rows,
    /// As high as the note. The rows are on it.
    pub sheet: &'a HtmlElement,
    pub strip_height: f64,
}

/// A place for a cursor.
#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub x: f64,
    pub top: f64,
    pub height: f64,
    pub row: usize,
    /// Which screen line of the row it is on.
    pub strip: usize,
}

/// A position, and whether it is meant as the end of a wrapped line.
pub type Place = (usize, bool);

impl Screen<'_> {
    /// The sheet's place in the window. Not kept, since looking at rows that
    /// are not in the page yet can move it.
    pub fn left(&self) -> f64 {
        self.sheet.get_bounding_client_rect().left()
    }

    pub fn top(&self) -> f64 {
        self.sheet.get_bounding_client_rect().top()
    }

    pub fn row_of(&self, pos: usize) -> usize {
        let line = self.editor.text().line_at(pos);
        self.rows.partition_point(|row| row.line <= line).saturating_sub(1)
    }

    pub fn row_rect(&self, row: usize) -> DomRect {
        self.rows.element(row).get_bounding_client_rect()
    }

    fn strips(&self, row: usize) -> usize {
        ((self.row_rect(row).height() / self.strip_height).round() as usize).max(1)
    }

    /// The box of the characters between two offsets in the row's text. `last`
    /// picks the last one, if a line break splits them.
    fn text_box(&self, row: usize, from: usize, to: usize, last: bool) -> Option<DomRect> {
        let text = self.editor.text().line(self.rows[row].line);
        let units = |to: usize| text[..to].encode_utf16().count() as u32;
        let range = document().create_range().ok()?;
        let content = &self.rows.element(row);
        let (start, start_offset) = text_node(content, units(from), false)?;
        let (end, end_offset) = text_node(content, units(to), true)?;
        range.set_start(&start, start_offset).ok()?;
        range.set_end(&end, end_offset).ok()?;
        let rects = range.get_client_rects()?;
        // At the start of a wrapped line, WebKit adds an empty box at the end
        // of the line above.
        let mut boxes: Vec<DomRect> = (0..rects.length()).filter_map(|i| rects.item(i)).collect();
        if boxes.iter().any(|r| r.width() > 0.0) {
            boxes.retain(|r| r.width() > 0.0);
        }
        if last { boxes.pop() } else { boxes.into_iter().next() }
    }

    fn folded_box(&self, row: usize) -> Option<DomRect> {
        let mark = self.rows.element(row).query_selector(".rn-folded").ok()??;
        Some(mark.get_bounding_client_rect())
    }

    pub fn caret(&self, pos: usize, at_row_end: bool) -> Caret {
        let text = self.editor.text();
        let row = self.row_of(pos);
        let line = self.rows[row].line;
        let source = text.line(line);
        let area = self.row_rect(row);
        let offset = pos.saturating_sub(text.line_start(line));
        // `true`: at the right edge of the box.
        let found = if offset > source.len() {
            self.folded_box(row).map(|r| (r, true))
        } else if offset < source.len() && !at_row_end {
            self.text_box(row, offset, text.next_grapheme(pos) - text.line_start(line), false).map(|r| (r, false))
        } else if offset > 0 {
            self.text_box(row, text.prev_grapheme(pos) - text.line_start(line), offset, true).map(|r| (r, true))
        } else {
            None
        };
        let Some((rect, right)) = found else {
            return Caret {
                x: area.left() - self.left(),
                top: area.top() - self.top() + self.strip_height * 0.1,
                height: self.strip_height * 0.8,
                row,
                strip: 0,
            };
        };
        let middle = (rect.top() + rect.bottom()) / 2.0 - area.top();
        let strip = ((middle / self.strip_height).max(0.0) as usize).min(self.strips(row) - 1);
        let x = if right { rect.right() } else { rect.left() };
        Caret {
            // A space that hangs over the edge stays inside.
            x: x.clamp(area.left(), area.right()) - self.left(),
            top: rect.top() - self.top(),
            height: rect.height(),
            row,
            strip,
        }
    }

    /// Top of the screen line a cursor is on.
    pub fn strip_top(&self, caret: &Caret) -> f64 {
        self.row_rect(caret.row).top() - self.top() + caret.strip as f64 * self.strip_height
    }

    /// The position nearest to a point in the window.
    pub fn place_at(&self, x: f64, y: f64) -> Place {
        let row = self.rows.row_at(y);
        let area = self.row_rect(row);
        let strip = ((y - area.top()) / self.strip_height).max(0.0) as usize;
        self.place_in(row, strip.min(self.strips(row) - 1), x)
    }

    /// The position nearest to `x` on one screen line of a row.
    fn place_in(&self, row: usize, strip: usize, x: f64) -> Place {
        let line = self.rows[row].line;
        let source = self.editor.text().line(line);
        let start = self.editor.text().line_start(line);
        if let Some(fold) = self.folded_box(row) {
            let strip_top = self.row_rect(row).top() + strip as f64 * self.strip_height;
            if fold.bottom() > strip_top && fold.top() < strip_top + self.strip_height && x > fold.left() {
                let to = self.editor.fold_on(line).map_or(start + source.len(), |fold| fold.to);
                let past = x > (fold.left() + fold.right()) / 2.0;
                return (if past { to } else { start + source.len() }, false);
            }
        }
        if source.chars().any(is_right_to_left) {
            if let Some(offset) = self.browser_place(row, strip, x) {
                return (start + offset, false);
            }
        }
        let edges: Vec<usize> = source.grapheme_indices(true).map(|(i, _)| i).chain([source.len()]).collect();
        let count = edges.len() - 1;
        let top = self.row_rect(row).top();
        let char_box = |i: usize| self.text_box(row, edges[i], edges[i + 1], false);
        let strip_of = |i: usize| {
            char_box(i).map_or(0, |r| (((r.top() + r.bottom()) / 2.0 - top) / self.strip_height).max(0.0) as usize)
        };
        let first = first_where(0, count, |i| strip_of(i) >= strip);
        let end = first_where(first, count, |i| strip_of(i) > strip);
        let at = first_where(first, end, |i| char_box(i).is_none_or(|r| (r.left() + r.right()) / 2.0 > x));
        if at == end && end < count && end > first {
            // Past the end of a line that wraps: stay on it.
            let last = &source[edges[end - 1]..edges[end]];
            if last.trim().is_empty() {
                return (start + edges[end - 1], false);
            }
            return (start + edges[end], true);
        }
        (start + edges[at], false)
    }

    /// Ask the browser, which knows about text that runs right to left. Only
    /// works for what is on the screen.
    fn browser_place(&self, row: usize, strip: usize, x: f64) -> Option<usize> {
        let area = self.row_rect(row);
        let y = area.top() + (strip as f64 + 0.5) * self.strip_height;
        let x = x.clamp(area.left() + 1.0, area.right() - 1.0);
        let document: JsValue = document().into();
        let find: js_sys::Function =
            js_sys::Reflect::get(&document, &"caretRangeFromPoint".into()).ok()?.dyn_into().ok()?;
        let range: web_sys::Range = find.call2(&document, &x.into(), &y.into()).ok()?.dyn_into().ok()?;
        let node = range.start_container().ok()?;
        let mut units = range.start_offset().ok()?;
        let content = &self.rows.element(row);
        if !content.contains(Some(&node)) || node.node_type() != Node::TEXT_NODE {
            return None;
        }
        let mut child = if node.parent_node().as_ref() == Some(content.as_ref()) { node } else { node.parent_node()? };
        while let Some(previous) = child.previous_sibling() {
            units += length(&previous);
            child = previous;
        }
        let source = self.editor.text().line(self.rows[row].line);
        let mut left = units as usize;
        for (i, c) in source.char_indices() {
            if left == 0 {
                return Some(i);
            }
            left = left.saturating_sub(c.len_utf16());
        }
        Some(source.len())
    }

    /// One screen line up or down, aiming for `goal` from the sheet's left.
    pub fn vertical(&self, range: &Range, down: bool, goal: f64) -> Place {
        let caret = self.caret(range.head, range.at_row_end);
        let x = goal + self.left();
        if down {
            if caret.strip + 1 < self.strips(caret.row) {
                self.place_in(caret.row, caret.strip + 1, x)
            } else if caret.row + 1 < self.rows.len() {
                self.place_in(caret.row + 1, 0, x)
            } else {
                (self.editor.text().len(), false)
            }
        } else if caret.strip > 0 {
            self.place_in(caret.row, caret.strip - 1, x)
        } else if caret.row > 0 {
            self.place_in(caret.row - 1, self.strips(caret.row - 1) - 1, x)
        } else {
            (0, false)
        }
    }

    /// The start or end of the screen line. At the start of a line, the
    /// first press goes to the text and the next one before its indent.
    pub fn strip_edge(&self, range: &Range, end: bool) -> Place {
        let caret = self.caret(range.head, range.at_row_end);
        let text = self.editor.text();
        let line = self.rows[caret.row].line;
        let (start, line_end) = (text.line_start(line), text.line_end(line));
        if end {
            if caret.strip + 1 == self.strips(caret.row) {
                // After what is folded, if anything.
                return (self.editor.fold_on(line).map_or(line_end, |fold| fold.to), false);
            }
            return self.place_in(caret.row, caret.strip, f64::INFINITY);
        }
        let (edge, _) = self.place_in(caret.row, caret.strip, f64::NEG_INFINITY);
        let indent = text.line(line).len() - text.line(line).trim_start().len();
        if edge == start && indent > 0 && indent < text.line(line).len() && range.head != start + indent {
            return (start + indent, false);
        }
        (edge, false)
    }
}

/// The first `i` from `from` on for which `test` holds, or `to`. Once it
/// holds, it has to hold for all after.
fn first_where(from: usize, to: usize, test: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (from, to);
    while low < high {
        let middle = (low + high) / 2;
        if test(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn length(node: &Node) -> u32 {
    node.text_content().map_or(0, |text| text.encode_utf16().count() as u32)
}

/// The text node `units` into the row, and the offset in it. Between two
/// nodes, `before` picks the first.
fn text_node(content: &HtmlElement, units: u32, before: bool) -> Option<(Node, u32)> {
    let mut left = units;
    let mut child = content.first_child();
    while let Some(node) = child {
        let len = length(&node);
        if left < len || (before && left == len && len > 0) {
            let text = if node.node_type() == Node::TEXT_NODE { node } else { node.first_child()? };
            return Some((text, left));
        }
        left -= len;
        child = node.next_sibling();
    }
    None
}

fn is_right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}
