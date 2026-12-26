//! One row on screen for each line of the note that is not folded away.

use std::rc::Rc;

use rustynotes_editor::{style, Editor, Spans};
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

use super::super::dom::escape_into;

#[derive(Clone, Copy, PartialEq)]
pub enum Folding {
    No,
    Open,
    Closed,
}

pub struct Row {
    /// Counting from 0.
    pub line: usize,
    /// Holds the text. Only that, to keep long notes fast.
    pub element: HtmlElement,
    text: String,
    spans: Spans,
    pub folding: Folding,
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

/// Change `rows`, which are the children of `parent`, to show `editor`. Rows
/// that stay the same are not touched.
pub fn update(parent: &HtmlElement, rows: &mut Vec<Row>, editor: &Editor) {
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
    let same_start = rows.iter().zip(&wanted).take_while(|(row, wanted)| wanted.is(row)).count();
    let most = rows.len().min(wanted.len()) - same_start;
    let same_end =
        rows.iter().rev().zip(wanted.iter().rev()).take(most).take_while(|(row, wanted)| wanted.is(row)).count();

    let old_end = rows.len() - same_end;
    let new = &wanted[same_start..wanted.len() - same_end];
    let after = rows.get(old_end).map(|row| row.element.clone());
    for row in rows.drain(same_start..old_end) {
        row.element.remove();
    }
    if !new.is_empty() {
        let mut html = String::new();
        new.iter().for_each(|wanted| wanted.html(&mut html));
        let _ = match &after {
            Some(after) => after.insert_adjacent_html("beforebegin", &html),
            None => parent.insert_adjacent_html("beforeend", &html),
        };
        let mut next = match same_start.checked_sub(1) {
            Some(before) => rows[before].element.next_element_sibling(),
            None => parent.first_element_child(),
        };
        let mut added = Vec::with_capacity(new.len());
        for wanted in new {
            let Some(element) = next else { break };
            next = element.next_element_sibling();
            added.push(Row {
                line: wanted.line,
                element: element.unchecked_into(),
                text: wanted.text.to_owned(),
                spans: wanted.spans.clone(),
                folding: wanted.folding,
            });
        }
        rows.splice(same_start..same_start, added);
    }
    for (row, line) in rows.iter_mut().zip(lines) {
        row.line = line;
    }
}
