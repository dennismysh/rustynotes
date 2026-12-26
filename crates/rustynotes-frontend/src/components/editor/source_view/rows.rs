//! One row on screen for each line of the note that is not folded away.
//!
//! The rows are in chunks, and only the chunks near the screen have them in
//! the page. The others are empty boxes, as high as their rows would be. Both
//! are for the browser's sake: what it does after a key grows with the size of
//! the page.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustynotes_editor::{style, Editor, Spans};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

use super::super::dom::{element, escape_into};

/// Rows in a new chunk. One that grows to over twice this is split.
const CHUNK: usize = 64;

#[derive(Clone, Copy, PartialEq)]
pub enum Folding {
    No,
    Open,
    Closed,
}

pub struct Row {
    /// Counting from 0.
    pub line: usize,
    text: String,
    spans: Spans,
    pub folding: Folding,
    /// Holds the text. Only while its chunk is shown.
    element: RefCell<Option<HtmlElement>>,
}

struct Chunk {
    element: HtmlElement,
    /// Its rows are `start..start + len`.
    start: usize,
    len: usize,
    shown: Cell<bool>,
    /// The height is right for a chunk that is not shown.
    sized: Cell<bool>,
}

/// What the height of text depends on.
#[derive(Clone, Copy, PartialEq)]
pub struct Metrics {
    pub width: f64,
    pub char_width: f64,
    pub strip_height: f64,
}

pub struct Rows {
    parent: HtmlElement,
    scroller: HtmlElement,
    list: Vec<Row>,
    chunks: Vec<Chunk>,
    metrics: Cell<Option<Metrics>>,
}

/// What a row should look like.
struct Wanted<'a> {
    line: usize,
    text: &'a str,
    spans: &'a Spans,
    folding: Folding,
}

impl Wanted<'_> {
    fn is(&self, row: &Row) -> bool {
        self.folding == row.folding
            && self.text == row.text
            && (Rc::ptr_eq(self.spans, &row.spans) || *self.spans == row.spans)
    }
}

impl Row {
    fn html(&self, out: &mut String) {
        out.push_str("<div class=\"rn-line\">");
        self.content(out);
        out.push_str("</div>");
    }

    /// Each child is text, or an element with only text in it. Geometry
    /// relies on that.
    fn content(&self, out: &mut String) {
        for span in self.spans.iter() {
            let mut rest = &self.text[span.from..span.to];
            while let Some(at) = rest.find(is_invisible) {
                styled(out, span.style, &rest[..at]);
                out.push_str("<span class=\"rn-invisible\" title=\"Invisible character\">•</span>");
                rest = &rest[at + rest[at..].chars().next().map_or(1, char::len_utf8)..];
            }
            styled(out, span.style, rest);
        }
        if self.folding == Folding::Closed {
            out.push_str("<span class=\"rn-folded\" title=\"Unfold\">…</span>");
        } else if self.text.is_empty() {
            out.push_str("<br>");
        }
    }
}

const CLASSES: [(u16, &str); 11] = [
    (style::HEADING, "rn-heading"),
    (style::STRONG, "rn-strong"),
    (style::EMPHASIS, "rn-emphasis"),
    (style::STRIKE, "rn-strike"),
    (style::LINK, "rn-link"),
    (style::CODE, "rn-code"),
    (style::QUOTE, "rn-quote"),
    (style::MARK, "rn-mark"),
    (style::LABEL, "rn-label"),
    (style::COMMENT, "rn-comment"),
    (style::STRING, "rn-string"),
];

fn styled(out: &mut String, style: u16, text: &str) {
    if text.is_empty() {
        return;
    }
    if style == 0 {
        return escape_into(out, text);
    }
    out.push_str("<span class=\"");
    for (bit, class) in CLASSES {
        if style & bit != 0 {
            out.push_str(class);
            out.push(' ');
        }
    }
    out.push_str("\">");
    escape_into(out, text);
    out.push_str("</span>");
}

/// Characters that would otherwise be there without showing. All of them are
/// one UTF-16 unit, like the dot that stands in for them.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{61c}' | '\u{200b}' | '\u{200e}'
        | '\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202d}' | '\u{202e}' | '\u{2066}' | '\u{2067}' | '\u{2069}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffc}')
}

impl std::ops::Deref for Rows {
    type Target = [Row];

    fn deref(&self) -> &[Row] {
        &self.list
    }
}

impl Rows {
    pub fn new(parent: HtmlElement, scroller: HtmlElement) -> Self {
        Self { parent, scroller, list: Vec::new(), chunks: Vec::new(), metrics: Cell::new(None) }
    }

    /// Show `editor`. Rows that stay the same are not touched.
    pub fn update(&mut self, editor: &Editor) {
        let lines = editor.visible_lines();
        let wanted: Vec<Wanted> = lines
            .iter()
            .map(|&line| Wanted {
                line,
                text: editor.text().line(line),
                spans: &editor.syntax().spans[line],
                folding: if editor.fold_on(line).is_some() {
                    Folding::Closed
                } else if editor.syntax().fold_end(line).is_some() {
                    Folding::Open
                } else {
                    Folding::No
                },
            })
            .collect();
        let old = &self.list;
        let same_start = old.iter().zip(&wanted).take_while(|(row, wanted)| wanted.is(row)).count();
        let most = old.len().min(wanted.len()) - same_start;
        let same_end =
            old.iter().rev().zip(wanted.iter().rev()).take(most).take_while(|(row, wanted)| wanted.is(row)).count();
        let old_end = old.len() - same_end;
        let new = wanted[same_start..wanted.len() - same_end]
            .iter()
            .map(|wanted| Row {
                line: wanted.line,
                text: wanted.text.to_owned(),
                spans: wanted.spans.clone(),
                folding: wanted.folding,
                element: RefCell::new(None),
            })
            .collect();
        self.replace(same_start, old_end, new);
        for (row, line) in self.list.iter_mut().zip(lines) {
            row.line = line;
        }
    }

    fn replace(&mut self, from: usize, to: usize, new: Vec<Row>) {
        if from == to && new.is_empty() {
            return;
        }
        if self.chunks.is_empty() {
            self.chunks.push(self.new_chunk(None));
        }
        // New rows go after the one before them.
        let into = self.chunk_of(from.saturating_sub(1));
        for (i, chunk) in self.chunks.iter_mut().enumerate() {
            let own = from.max(chunk.start)..to.min(chunk.start + chunk.len);
            if !own.is_empty() {
                chunk.len -= own.len();
                chunk.sized.set(false);
                self.list[own].iter().filter_map(|row| row.element.take()).for_each(|element| element.remove());
            }
            if i == into {
                chunk.len += new.len();
                chunk.sized.set(false);
            }
        }
        let count = new.len();
        self.list.splice(from..to, new);
        let chunk = &self.chunks[into];
        if chunk.len > 2 * CHUNK {
            self.hide(into);
            chunk.sized.set(false);
            let mut left = self.chunks[into].len - CHUNK;
            self.chunks[into].len = CHUNK;
            let mut added = Vec::new();
            while left > 0 {
                let after = added.last().unwrap_or(&self.chunks[into]);
                let chunk = Chunk { len: left.min(CHUNK), ..self.new_chunk(Some(after)) };
                left -= chunk.len;
                added.push(chunk);
            }
            self.chunks.splice(into + 1..into + 1, added);
        } else if chunk.shown.get() && count > 0 {
            let mut html = String::new();
            self.list[from..from + count].iter().for_each(|row| row.html(&mut html));
            let before = (from > chunk.start).then(|| self.list[from - 1].element.borrow().clone()).flatten();
            let first = match before {
                Some(before) => {
                    let _ = before.insert_adjacent_html("afterend", &html);
                    before.next_element_sibling()
                }
                None => {
                    let _ = chunk.element.insert_adjacent_html("afterbegin", &html);
                    chunk.element.first_element_child()
                }
            };
            attach(&self.list[from..from + count], first);
        }
        self.chunks.retain(|chunk| {
            if chunk.len == 0 {
                chunk.element.remove();
            }
            chunk.len > 0
        });
        let mut start = 0;
        for chunk in &mut self.chunks {
            chunk.start = start;
            start += chunk.len;
        }
    }

    fn new_chunk(&self, after: Option<&Chunk>) -> Chunk {
        let element: HtmlElement = element("div", "rn-chunk");
        let _ = match after {
            Some(after) => after.element.after_with_node_1(&element),
            None => self.parent.append_with_node_1(&element),
        };
        Chunk { element, start: 0, len: 0, shown: Cell::new(false), sized: Cell::new(false) }
    }

    fn chunk_of(&self, row: usize) -> usize {
        self.chunks.partition_point(|chunk| chunk.start <= row).saturating_sub(1)
    }

    /// The width that lines wrap at.
    pub fn width(&self) -> f64 {
        self.chunks.first().map_or(0.0, |chunk| chunk.element.get_bounding_client_rect().width())
    }

    /// Size the chunks that are not shown. Returns whether these are other
    /// metrics than before.
    pub fn set_metrics(&self, metrics: Metrics) -> bool {
        let old = self.metrics.replace(Some(metrics));
        let same = old == Some(metrics);
        for chunk in self.chunks.iter().filter(|chunk| !chunk.shown.get() && !(same && chunk.sized.get())) {
            let rows = &self.list[chunk.start..chunk.start + chunk.len];
            let strips: usize = rows.iter().map(|row| strips(&row.text, &metrics)).sum();
            set_height(chunk, strips as f64 * metrics.strip_height);
        }
        old.is_some() && !same
    }

    /// The element of a row, which puts it in the page if it is not there. That
    /// can move what is below, if the height was not guessed right.
    pub fn element(&self, row: usize) -> HtmlElement {
        if let Some(element) = &*self.list[row].element.borrow() {
            return element.clone();
        }
        self.show(self.chunk_of(row));
        self.list[row].element.borrow().clone().expect("its chunk is shown")
    }

    fn show(&self, index: usize) {
        let chunk = &self.chunks[index];
        let rows = &self.list[chunk.start..chunk.start + chunk.len];
        let guess = chunk.element.get_bounding_client_rect();
        let mut html = String::new();
        rows.iter().for_each(|row| row.html(&mut html));
        chunk.element.set_inner_html(&html);
        let _ = chunk.element.style().remove_property("height");
        chunk.shown.set(true);
        attach(rows, chunk.element.first_element_child());
        // What is on the screen stays where it is.
        if guess.bottom() <= self.scroller.get_bounding_client_rect().top() {
            let off = chunk.element.get_bounding_client_rect().height() - guess.height();
            if off.abs() >= 1.0 {
                self.scroller.set_scroll_top(self.scroller.scroll_top() + off.round() as i32);
            }
        }
    }

    fn hide(&self, index: usize) {
        let chunk = &self.chunks[index];
        if !chunk.shown.get() {
            return;
        }
        set_height(chunk, chunk.element.get_bounding_client_rect().height());
        chunk.element.set_inner_html("");
        chunk.shown.set(false);
        for row in &self.list[chunk.start..chunk.start + chunk.len] {
            row.element.take();
        }
    }

    /// The chunk at a height in the window.
    fn chunk_at(&self, y: f64) -> usize {
        self.chunks
            .partition_point(|chunk| chunk.element.get_bounding_client_rect().top() <= y)
            .saturating_sub(1)
    }

    /// The row at a height in the window.
    pub fn row_at(&self, y: f64) -> usize {
        let chunk = &self.chunks[self.chunk_at(y)];
        self.element(chunk.start);
        let rows = &self.list[chunk.start..chunk.start + chunk.len];
        let above = rows.partition_point(|row| {
            row.element.borrow().as_ref().is_some_and(|element| element.get_bounding_client_rect().top() <= y)
        });
        chunk.start + above.saturating_sub(1)
    }

    /// Put the rows within a screen of the visible part in the page, and take
    /// out those that are far from it, other than the first and last of `keep`.
    pub fn show_near(&self, keep: std::ops::RangeInclusive<usize>) {
        // Showing one can move others into view.
        for _ in 0..8 {
            let view = self.scroller.get_bounding_client_rect();
            let near = self.chunk_at(view.top() - view.height())..=self.chunk_at(view.bottom() + view.height());
            let missing: Vec<usize> = near.clone().filter(|i| !self.chunks[*i].shown.get()).collect();
            if missing.is_empty() {
                let keep = [self.chunk_of(*keep.start()), self.chunk_of(*keep.end())];
                // One more, to not add and remove the same one all the time.
                let wide = near.start().saturating_sub(1)..=near.end() + 1;
                (0..self.chunks.len()).filter(|i| !wide.contains(i) && !keep.contains(i)).for_each(|i| self.hide(i));
                return;
            }
            missing.into_iter().for_each(|i| self.show(i));
        }
    }
}

fn set_height(chunk: &Chunk, height: f64) {
    let _ = chunk.element.style().set_property("height", &format!("{height:.2}px"));
    chunk.sized.set(true);
}

fn attach(rows: &[Row], first: Option<Element>) {
    let mut next = first;
    for row in rows {
        let Some(element) = next else { return };
        next = element.next_element_sibling();
        row.element.replace(Some(element.unchecked_into()));
    }
}

/// About how many screen lines `text` wraps to. Right for most text in a
/// monospace font.
fn strips(text: &str, metrics: &Metrics) -> usize {
    let room = (metrics.width / metrics.char_width).floor();
    if !room.is_finite() || room < 1.0 || text.len() as f64 <= room {
        return 1;
    }
    let room = room as usize;
    let (mut strips, mut column) = (1, 0);
    for word in text.split_inclusive([' ', '\t']) {
        let len: usize = word.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum();
        // The space after a word can hang over the edge.
        if column > 0 && column + len > room + 1 {
            strips += 1;
            column = 0;
        }
        column += len;
        while column > room + 1 {
            strips += 1;
            column -= room;
        }
    }
    strips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_lines_are_counted() {
        let metrics = Metrics { width: 100.0, char_width: 10.0, strip_height: 20.0 };
        assert_eq!(strips("", &metrics), 1);
        assert_eq!(strips("ten chars.", &metrics), 1);
        assert_eq!(strips("some words that wrap", &metrics), 2);
        assert_eq!(strips("four words here wrapping", &metrics), 3);
        assert_eq!(strips(&"x".repeat(35), &metrics), 4);
        assert_eq!(strips("no width", &Metrics { width: 0.0, ..metrics }), 1);
    }
}
