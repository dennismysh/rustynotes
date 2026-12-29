//! Scrolling to a line of the markdown in a note shown with its formatting,
//! which has no lines. The one that reads most like it is looked up in the page.

use std::collections::HashSet;

use gloo_timers::callback::Timeout;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, Node, Text};

use super::editor::dom::{document, element};
use super::navigation::marks;
use crate::state::Place;

/// How long the match stays marked, as in the stylesheet.
const MARK_MS: u32 = 2_000;

/// How far from the top a heading ends up.
const HEADING_MARGIN: f64 = 24.0;

/// A heading this close to the top is the one being read.
pub const HEADING_AREA: f64 = 64.0;

/// One line of text in the page.
#[derive(Default)]
struct Line {
    text: String,
    pieces: Vec<Piece>,
}

/// Part of a text node.
struct Piece {
    node: Text,
    /// Where it starts in the line, in bytes.
    at: usize,
    /// Where it starts in the node, in UTF-16 units.
    from: u32,
}

impl Line {
    /// The text node and the place in it for a place in the line.
    fn find(&self, at: usize) -> Option<(&Text, u32)> {
        let piece = self.pieces.iter().rev().find(|piece| piece.at <= at)?;
        let before = self.text[piece.at..at].encode_utf16().count() as u32;
        Some((&piece.node, (piece.from + before).min(piece.node.length())))
    }

    fn rects(&self, from: usize, to: usize) -> Option<web_sys::DomRectList> {
        let range = document().create_range().ok()?;
        let (start, end) = (self.find(from)?, self.find(to)?);
        range.set_start(start.0, start.1).ok()?;
        range.set_end(end.0, end.1).ok()?;
        range.get_client_rects()
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "P" | "LI" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "TR" | "PRE" | "BLOCKQUOTE" | "DIV" | "DT" | "DD" | "BR"
    )
}

/// Add the text in `node` to `lines`.
fn read(node: &Node, lines: &mut Vec<Line>) {
    if let Some(text) = node.dyn_ref::<Text>() {
        let mut from = 0;
        for (index, part) in text.data().split('\n').enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            let Some(line) = lines.last_mut() else { return };
            line.pieces.push(Piece { node: text.clone(), at: line.text.len(), from });
            line.text.push_str(part);
            from += part.encode_utf16().count() as u32 + 1;
        }
        return;
    }
    // Rich keeps the markdown of what it draws, out of sight.
    if node.dyn_ref::<Element>().is_some_and(|element| element.class_name() == "source") {
        return;
    }
    let tag = node.node_name();
    if is_block(&tag) {
        lines.push(Line::default());
    }
    let mut child = node.first_child();
    while let Some(node) = child {
        read(&node, lines);
        child = node.next_sibling();
    }
    if is_block(&tag) {
        lines.push(Line::default());
    } else if let ("TD" | "TH", Some(line)) = (tag.as_str(), lines.last_mut()) {
        line.text.push(' ');
    }
}

fn words(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

/// `text` without the addresses of its links, which the page doesn't show.
fn without_addresses(text: &str) -> String {
    let mut parts = text.split("](");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push(' ');
        out.push_str(part.split_once(')').map_or("", |(_, after)| after));
    }
    out
}

/// Which of `lines` shows the line that `place` is in. `repeat` is how many
/// lines before it say the same.
fn best<'a>(lines: impl Iterator<Item = &'a str>, place: &Place, repeat: usize) -> Option<usize> {
    let wanted = words(&without_addresses(&place.text));
    let score = |text: &str| {
        let has_match = !marks(text, &place.query).is_empty();
        let words = words(text);
        let common = words.intersection(&wanted).count();
        // The match can be in something that isn't shown, such as an address.
        let is_like_it = has_match || common > 0 && common * 2 >= wanted.len();
        is_like_it.then(|| (has_match, common as i64 * 2 - words.len() as i64))
    };
    let scores: Vec<_> = lines.map(score).collect();
    let top = scores.iter().flatten().max()?;
    let mut same = (0..scores.len()).filter(|index| scores[*index].as_ref() == Some(top));
    let first = same.next()?;
    Some(same.take(repeat).last().unwrap_or(first))
}

fn heading_elements(content: &Element) -> Vec<Element> {
    let Ok(found) = content.query_selector_all("h1, h2, h3, h4, h5, h6") else { return Vec::new() };
    (0..found.length()).filter_map(|i| found.item(i)?.dyn_into().ok()).collect()
}

/// The heading that says `text`, or if there are more, the one closest to
/// being number `index`. HTML in the note can add some that aren't counted.
fn find_heading(content: &Element, index: usize, text: &str) -> Option<Element> {
    let wanted = words(text);
    let all = heading_elements(content);
    let same = all.iter().enumerate().filter(|(_, element)| words(&element.text_content().unwrap_or_default()) == wanted);
    let found = same.min_by_key(|(at, _)| at.abs_diff(index)).map(|(_, element)| element);
    // Math in it reads differently in the page.
    found.or(all.get(index)).cloned()
}

/// How many of the headings in `content` are above the top of `scroller`.
pub fn headings_passed(scroller: &HtmlElement, content: &Element) -> usize {
    let top = scroller.get_bounding_client_rect().top() + HEADING_AREA;
    heading_elements(content).iter().take_while(|heading| heading.get_bounding_client_rect().top() <= top).count()
}

/// Scroll `scroller` to `place`, and mark what was looked for a moment.
/// `content` holds the text of `note`.
pub fn show(scroller: &HtmlElement, content: &Element, note: &str, place: &Place) {
    let mut lines = vec![Line::default()];
    read(content, &mut lines);
    lines.retain(|line| !line.text.trim().is_empty());
    if let Some((index, text)) = &place.heading {
        if let Some(heading) = find_heading(content, *index, text) {
            lines = vec![Line::default()];
            read(&heading, &mut lines);
            lines.retain(|line| !line.text.trim().is_empty());
        }
    }
    let repeat = note.lines().take(place.line).filter(|line| *line == place.text).count();
    let Some(index) = best(lines.iter().map(|line| line.text.as_str()), place, repeat) else { return };
    let line = &lines[index];
    let mut found = marks(&line.text, &place.query);
    if found.is_empty() {
        found.push((0, line.text.len()));
    }
    let rects = found.into_iter().map(|(from, to)| line.rects(from, to));
    let (layer, tops) = draw_marks(scroller, "found-marks", rects);
    let first = tops.into_iter().flatten().next();
    let Some(first) = first else { return };
    show_marks(scroller, &layer);
    scroller.set_scroll_top(scroll_to(first, scroller, place));
    Timeout::new(MARK_MS, move || layer.remove()).forget();
}

/// Boxes over pieces of text in what `scroller` scrolls, and how far down each
/// piece starts.
fn draw_marks(
    scroller: &HtmlElement,
    class: &str,
    pieces: impl Iterator<Item = Option<web_sys::DomRectList>>,
) -> (HtmlElement, Vec<Option<f64>>) {
    let area = scroller.get_bounding_client_rect();
    // From the page to the sheet that scrolls.
    let left = scroller.scroll_left() as f64 - area.left() - scroller.client_left() as f64;
    let top = scroller.scroll_top() as f64 - area.top() - scroller.client_top() as f64;
    let layer: HtmlElement = element("div", class);
    let _ = layer.set_attribute("aria-hidden", "true");
    let mut tops = Vec::new();
    for rects in pieces {
        let mut first = None;
        let rects = rects.iter().flat_map(|rects| (0..rects.length()).filter_map(|i| rects.item(i)));
        // The edge of formatted text has an empty one.
        for rect in rects.filter(|rect| rect.width() > 0.0) {
            let mark: HtmlElement = element("div", "found-mark");
            let style = mark.style();
            for (name, value) in [
                ("left", rect.left() + left),
                ("top", rect.top() + top),
                ("width", rect.width()),
                ("height", rect.height()),
            ] {
                let _ = style.set_property(name, &format!("{value:.1}px"));
            }
            // For the one to go on from.
            let _ = mark.set_attribute("data-piece", &tops.len().to_string());
            let _ = layer.append_child(&mark);
            first.get_or_insert(rect.top() + top);
        }
        tops.push(first);
    }
    (layer, tops)
}

/// Put marks on the page, in place of the ones of the same kind.
fn show_marks(scroller: &HtmlElement, layer: &HtmlElement) {
    remove_marks(scroller, &layer.class_name());
    let _ = scroller.append_child(layer);
}

fn remove_marks(scroller: &HtmlElement, class: &str) {
    if let Ok(Some(old)) = scroller.query_selector(&format!(".{class}")) {
        old.remove();
    }
}

/// The places in the page that the find bar found.
pub struct Found {
    lines: Vec<Line>,
    /// The line, and from where to where in it.
    matches: Vec<(usize, usize, usize)>,
    tops: Vec<Option<f64>>,
    scroller: HtmlElement,
}

/// Marking more than this takes long, and there is no room to see them.
const MAX_MARKS: usize = 2_000;
const FIND_MARKS: &str = "find-marks";

impl Found {
    /// Look for `query` in `content`, and mark it.
    pub fn new(scroller: &HtmlElement, content: &Element, query: &str, case: bool, word: bool) -> Self {
        let mut lines = vec![Line::default()];
        if !query.is_empty() {
            read(content, &mut lines);
        }
        let find = |(index, line): (usize, &Line)| {
            let found = rustynotes_editor::search::find(&line.text, query, case, word);
            found.into_iter().map(move |(from, to)| (index, from, to)).collect::<Vec<_>>()
        };
        let matches: Vec<_> = lines.iter().enumerate().flat_map(find).collect();
        let rects = matches.iter().take(MAX_MARKS).map(|(line, from, to)| lines[*line].rects(*from, *to));
        let (layer, tops) = draw_marks(scroller, FIND_MARKS, rects);
        show_marks(scroller, &layer);
        Self { lines, matches, tops, scroller: scroller.clone() }
    }

    pub fn len(&self) -> usize {
        self.matches.len()
    }

    /// How far down a match starts.
    fn top(&self, index: usize) -> Option<f64> {
        if let Some(top) = self.tops.get(index) {
            return *top;
        }
        let (line, from, to) = self.matches.get(index)?;
        let rects = self.lines[*line].rects(*from, *to);
        draw_marks(&self.scroller, FIND_MARKS, std::iter::once(rects)).1.pop()?
    }

    /// The first match in or below what is in view.
    pub fn in_view(&self) -> usize {
        let top = self.scroller.scroll_top() as f64;
        (0..self.len()).find(|index| self.top(*index).is_some_and(|at| at >= top)).unwrap_or(0)
    }

    /// Mark one match as the one to go on from, and scroll to it if asked.
    pub fn show(&self, index: usize, scroll: bool) {
        let get = |selector: &str| self.scroller.query_selector_all(selector).ok();
        let marks = |found: Option<web_sys::NodeList>| {
            found.into_iter().flat_map(|found| (0..found.length()).filter_map(move |i| found.item(i)?.dyn_into::<Element>().ok()))
        };
        for mark in marks(get(&format!(".{FIND_MARKS} .current"))) {
            mark.set_class_name("found-mark");
        }
        for mark in marks(get(&format!(".{FIND_MARKS} [data-piece=\"{index}\"]"))) {
            mark.set_class_name("found-mark current");
        }
        let Some(top) = self.top(index).filter(|_| scroll) else { return };
        let (view, height) = (self.scroller.scroll_top() as f64, self.scroller.client_height() as f64);
        if top < view + HEADING_MARGIN || top > view + height - HEADING_AREA {
            self.scroller.set_scroll_top((top - height / 3.0).max(0.0) as i32);
        }
    }

    /// Select a match, as if with the mouse.
    pub fn select(&self, index: usize) -> Option<()> {
        let (line, from, to) = *self.matches.get(index)?;
        let (start, end) = (self.lines[line].find(from)?, self.lines[line].find(to)?);
        let selection = web_sys::window()?.get_selection().ok()??;
        selection.set_base_and_extent(start.0, start.1, end.0, end.1).ok()
    }
}

/// The find bar was closed.
pub fn clear_found(scroller: &HtmlElement) {
    remove_marks(scroller, FIND_MARKS);
}

/// Where to scroll to have `place`, which is at `top`, a third of the way down.
/// A heading goes to the top, because the text under it is what it's for.
pub fn scroll_to(top: f64, scroller: &HtmlElement, place: &Place) -> i32 {
    let above = if place.heading.is_some() { HEADING_MARGIN } else { scroller.client_height() as f64 / 3.0 };
    (top - above).max(0.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(lines: &[&str], text: &str, query: &str, repeat: usize) -> Option<usize> {
        let place = Place { path: String::new(), line: 0, text: text.into(), query: query.into(), heading: None };
        best(lines.iter().copied(), &place, repeat)
    }

    #[test]
    fn finds_the_line_in_the_page() {
        let page = ["The swing", "A swing takes long", "swing", "Call Ann", "Read more", "Call Ann"];
        assert_eq!(find(&page, "- A **swing** takes long", "swing", 0), Some(1));
        assert_eq!(find(&page, "## The swing", "swing", 0), Some(0));
        assert_eq!(find(&page, "- [ ] Call Ann", "ann", 0), Some(3));
        assert_eq!(find(&page, "- [ ] Call Ann", "ann", 1), Some(5));
        assert_eq!(find(&page, "- [ ] Call Ann", "ann", 9), Some(5));
        // In an address, which the page doesn't show.
        assert_eq!(find(&page, "[Read more](https://x.org/a/long/one)", "x.org", 0), Some(4));
        assert_eq!(find(&page, "date: 2026", "2026", 0), None);
    }
}
