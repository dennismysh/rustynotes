//! The Source editor on screen.
//!
//! The text, cursors and commands are in the `rustynotes-editor` crate. This
//! draws them and passes on what the user does. Typing goes to an invisible
//! text box that lies over the line with the cursor and holds the same text,
//! so accents, dictation and input methods work as they do anywhere else.

mod dom;
mod geometry;
mod input;
mod keys;
mod mouse;
mod panel;
mod popup;
mod rows;

use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

use rustynotes_editor::editor::Fold;
use rustynotes_editor::search::Match;
use rustynotes_editor::{Editor, Range, Selection};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, HtmlTextAreaElement, ResizeObserver};

use dom::{document, element, now, Listener};
use geometry::Screen;
use input::Mirror;
use mouse::Drag;
use panel::Panel;
use popup::Popup;
use rows::{Folding, Row};

/// Space kept between the cursor and the edge when scrolling to it.
const SCROLL_MARGIN: f64 = 8.0;
/// Longer selections do not light up the other places their text occurs.
const MAX_LOOKALIKE: usize = 200;

pub struct SourceView {
    view: Rc<View>,
    _listeners: Vec<Listener>,
    observer: ResizeObserver,
    _on_resize: Closure<dyn FnMut()>,
}

struct View {
    dom: Dom,
    state: RefCell<State>,
    on_change: Box<dyn Fn(String)>,
    mac: bool,
}

struct Dom {
    root: HtmlElement,
    scroller: HtmlElement,
    /// As high as the whole note. Everything below is placed on it.
    sheet: HtmlElement,
    /// Selections and highlights, under the text.
    under: HtmlElement,
    rows: HtmlElement,
    /// The line numbers and fold arrows near the screen. Not part of the rows:
    /// a new line changes all numbers after it, which is slow to lay out in a
    /// long note.
    margin: HtmlElement,
    /// Cursors, over the text.
    over: HtmlElement,
    input: HtmlTextAreaElement,
}

struct State {
    editor: Editor,
    rows: Vec<Row>,
    /// What the rows were last drawn from.
    drawn: Option<(u64, Vec<Fold>)>,
    mirror: Mirror,
    /// While an input method is composing: the characters it has so far.
    composing: Option<usize>,
    /// Where up and down aim, as long as the selection is still this one.
    goals: Option<(Selection, Vec<f64>)>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    panel: Option<Panel>,
    matches: Vec<Match>,
    /// The last copied text, if it was whole lines.
    copied_lines: Option<String>,
    focused: bool,
    blink: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Scroll {
    ToCursor,
    Stay,
}

impl SourceView {
    /// Show `note` in `parent`. `on_change` gets the note after every edit.
    pub fn new(parent: &HtmlElement, note: &str, on_change: impl Fn(String) + 'static) -> Self {
        let dom = Dom {
            root: element("div", "rn-editor"),
            scroller: element("div", "rn-scroller"),
            sheet: element("div", "rn-sheet"),
            under: element("div", "rn-under"),
            rows: element("div", "rn-rows"),
            margin: element("div", "rn-margin"),
            over: element("div", "rn-over"),
            input: element("textarea", "rn-input"),
        };
        for (name, value) in [
            ("aria-label", "Markdown source"),
            ("aria-multiline", "true"),
            ("autocapitalize", "off"),
            ("autocomplete", "off"),
            ("autocorrect", "off"),
            ("spellcheck", "false"),
        ] {
            let _ = dom.input.set_attribute(name, value);
        }
        for child in [&dom.under, &dom.rows, &dom.margin, &dom.over] {
            let _ = dom.sheet.append_child(child);
        }
        let _ = dom.sheet.append_child(&dom.input);
        let _ = dom.scroller.append_child(&dom.sheet);
        let _ = dom.root.append_child(&dom.scroller);
        let _ = parent.append_child(&dom.root);

        let mac = web_sys::window()
            .and_then(|w| w.navigator().platform().ok())
            .is_some_and(|platform| platform.contains("Mac"));
        let state = State {
            editor: Editor::new(note),
            rows: Vec::new(),
            drawn: None,
            mirror: Mirror::default(),
            composing: None,
            goals: None,
            drag: None,
            popup: None,
            panel: None,
            matches: Vec::new(),
            copied_lines: None,
            focused: false,
            blink: false,
        };
        let view = Rc::new(View { dom, state: RefCell::new(state), on_change: Box::new(on_change), mac });
        view.act(Scroll::Stay, |_| {});

        let mut listeners = Vec::new();
        view.listen_input(&mut listeners);
        view.listen_mouse(&mut listeners);
        view.listen_panel(&mut listeners);
        let weak = Rc::downgrade(&view);
        listeners.push(Listener::new(&view.dom.scroller, "scroll", move |_: web_sys::Event| {
            if let Some(view) = weak.upgrade() {
                view.redecorate();
            }
        }));
        // Another font can move the text and leave every size the same.
        // `theme::apply_config` sends a resize event when settings change.
        let window = web_sys::window().expect("runs in a page");
        let fonts = document().fonts();
        let places: [(&web_sys::EventTarget, _); 2] = [(&window, "resize"), (&fonts, "loadingdone")];
        for (target, name) in places {
            let weak = Rc::downgrade(&view);
            listeners.push(Listener::new(target, name, move |_: web_sys::Event| {
                if let Some(view) = weak.upgrade() {
                    view.redecorate();
                }
            }));
        }
        // A new font size or window width moves everything.
        let weak = Rc::downgrade(&view);
        let on_resize = Closure::<dyn FnMut()>::new(move || {
            if let Some(view) = weak.upgrade() {
                view.redecorate();
            }
        });
        let observer = ResizeObserver::new(on_resize.as_ref().unchecked_ref()).expect("takes a function");
        observer.observe(&view.dom.rows);
        observer.observe(&view.dom.scroller);
        Self { view, _listeners: listeners, observer, _on_resize: on_resize }
    }

    /// Show another note, unless this one is already showing. Not reported as
    /// a change.
    pub fn set_note(&self, note: &str) {
        {
            let mut state = self.view.state.borrow_mut();
            if state.editor.note() == note {
                return;
            }
            // Undo must not bring one note's text into another.
            state.editor = Editor::new(note);
            state.drawn = None;
            state.composing = None;
            state.goals = None;
            state.drag = None;
            state.close_popup();
            state.stale_matches();
        }
        self.view.dom.scroller.set_scroll_top(0);
        self.view.act(Scroll::Stay, |_| {});
    }
}

impl Drop for SourceView {
    fn drop(&mut self) {
        self.observer.disconnect();
        self.view.dom.root.remove();
    }
}

impl View {
    /// Run `f`, then show what it changed and report a new text.
    fn act<T>(&self, scroll: Scroll, f: impl FnOnce(&mut State) -> T) -> T {
        let (result, changed) = {
            let mut state = self.state.borrow_mut();
            let before = state.editor.revision();
            state.editor.now = now();
            let result = f(&mut state);
            self.draw(&mut state, scroll);
            (result, (state.editor.revision() != before).then(|| state.editor.note()))
        };
        if let Some(note) = changed {
            (self.on_change)(note);
        }
        result
    }

    fn edit(&self, f: impl FnOnce(&mut Editor)) {
        self.act(Scroll::ToCursor, |state| {
            state.close_popup();
            f(&mut state.editor);
        });
    }

    fn screen<'a>(&self, state: &'a State) -> Screen<'a> {
        let strip_height = web_sys::window()
            .and_then(|w| w.get_computed_style(&self.dom.rows).ok()?)
            .and_then(|style| style.get_property_value("line-height").ok())
            .and_then(|height| height.trim_end_matches("px").parse().ok())
            .unwrap_or(24.0);
        Screen {
            editor: &state.editor,
            rows: &state.rows,
            sheet: self.dom.sheet.get_bounding_client_rect(),
            strip_height,
        }
    }

    fn draw(&self, state: &mut State, scroll: Scroll) {
        let folds = state.editor.folds();
        let is_drawn = state.drawn.as_ref().is_some_and(|(revision, drawn)| {
            *revision == state.editor.revision() && drawn == folds
        });
        if !is_drawn {
            let folds = folds.to_vec();
            rows::update(&self.dom.rows, &mut state.rows, &state.editor);
            state.drawn = Some((state.editor.revision(), folds));
            // Wide enough for the longest line number.
            let digits = state.editor.text().line_count().to_string().len().max(2);
            let _ = self.dom.root.style().set_property("--rn-digits", &digits.to_string());
        }
        state.find_matches();
        self.sync_input(state);
        if scroll == Scroll::ToCursor {
            self.scroll_to_cursor(state);
        }
        state.blink = !state.blink;
        self.decorate(state);
    }

    fn redecorate(&self) {
        // Scrolling while drawing ends up here again.
        if let Ok(mut state) = self.state.try_borrow_mut() {
            self.place_input(&state);
            self.decorate(&mut state);
        }
    }

    fn scroll_to_cursor(&self, state: &State) {
        let screen = self.screen(state);
        let main = state.editor.selection().main();
        let caret = screen.caret(main.head, main.at_row_end);
        let scroller = &self.dom.scroller;
        let (top, height) = (scroller.scroll_top() as f64, scroller.client_height() as f64);
        let strip = screen.strip_top(&caret);
        // The first and last lines bring the space around the text with them.
        let first = caret.row == 0 && caret.strip == 0;
        if strip - SCROLL_MARGIN < top {
            scroller.set_scroll_top(if first { 0 } else { (strip - SCROLL_MARGIN) as i32 });
        } else if strip + screen.strip_height + SCROLL_MARGIN > top + height {
            scroller.set_scroll_top((strip + screen.strip_height + SCROLL_MARGIN - height).ceil() as i32);
        }
    }

    /// Draw cursors, selections and highlights.
    fn decorate(&self, state: &mut State) {
        let screen = self.screen(state);
        let editor = &state.editor;
        let view_rect = self.dom.scroller.get_bounding_client_rect();
        let shown = (screen.row_at(view_rect.top()), screen.row_at(view_rect.bottom()));
        let shown_from = editor.text().line_start(screen.rows[shown.0].line);
        let shown_to = editor.text().line_end(screen.rows[shown.1].line);
        let mut under = String::new();
        let mut over = String::new();

        // A screen more on both sides, to have them ready for scrolling.
        let height = view_rect.height();
        let near = screen.row_at(view_rect.top() - height)..=screen.row_at(view_rect.bottom() + height);
        let mut active: Vec<usize> = editor.selection().ranges().iter().map(|r| screen.row_of(r.head)).collect();
        active.dedup();
        let mut margin = String::new();
        for (index, row) in near.clone().zip(&screen.rows[near]) {
            let rect = screen.row_rect(index);
            let top = rect.top() - screen.sheet.top();
            let is_active = active.binary_search(&index).is_ok();
            if is_active {
                let _ = write!(under, "<div class=\"rn-active\" style=\"top:{top:.2}px;height:{:.2}px\"></div>", rect.height());
            }
            let class = if is_active { "rn-number rn-current" } else { "rn-number" };
            let _ = write!(margin, "<div class=\"{class}\" style=\"top:{top:.2}px\">{}</div>", row.line + 1);
            let (title, arrow) = match row.folding {
                Folding::No => continue,
                Folding::Open => ("Fold line", '⌄'),
                Folding::Closed => ("Unfold line", '›'),
            };
            let _ = write!(margin, "<div class=\"rn-fold\" title=\"{title}\" style=\"top:{top:.2}px\">{arrow}</div>");
        }

        let visible = |from: usize, to: usize| to >= shown_from && from <= shown_to;
        for found in state.matches.iter().filter(|m| visible(m.from, m.to)) {
            let main = editor.selection().main();
            let class = if (found.from, found.to) == (main.from(), main.to()) { "rn-match rn-current" } else { "rn-match" };
            paint(&mut under, &screen, class, found.from, found.to);
        }
        if let [range] = editor.selection().ranges() {
            let text = editor.text().slice(range.from(), range.to());
            if state.matches.is_empty() && !text.trim().is_empty() && text.len() <= MAX_LOOKALIKE {
                let on_screen = editor.text().slice(shown_from, shown_to);
                for (at, _) in on_screen.match_indices(text).take(100) {
                    if shown_from + at != range.from() {
                        paint(&mut under, &screen, "rn-lookalike", shown_from + at, shown_from + at + text.len());
                    }
                }
            }
        }
        for range in editor.selection().ranges() {
            if !range.is_empty() {
                if visible(range.from(), range.to()) {
                    paint(&mut under, &screen, "rn-selection", range.from(), range.to());
                }
            } else if state.focused {
                if let Some((start, other)) = editor.matching_bracket(range.head) {
                    let class = if other.is_some() { "rn-bracket" } else { "rn-bracket rn-unmatched" };
                    for at in [Some(start), other].into_iter().flatten().filter(|at| visible(*at, *at)) {
                        // Not in a fold.
                        if !editor.folds().iter().any(|fold| fold.from <= at && at < fold.to) {
                            paint(&mut under, &screen, class, at, at + 1);
                        }
                    }
                }
            }
            if state.focused && visible(range.head, range.head) {
                cursor(&mut over, &screen, "rn-cursor", range);
            }
        }
        if let Some(len) = state.composing.filter(|len| *len > 0) {
            let head = editor.selection().main().head;
            let before = editor.text().slice(0, head).chars().rev().take(len).map(char::len_utf8).sum::<usize>();
            paint(&mut under, &screen, "rn-composing", head - before, head);
        }
        if let Some(at) = state.drag.as_ref().and_then(Drag::drop_place) {
            cursor(&mut over, &screen, "rn-drop", &Range::cursor(at));
        }
        self.dom.margin.set_inner_html(&margin);
        self.dom.under.set_inner_html(&under);
        self.dom.over.set_inner_html(&over);
        // Swapping between two identical animations starts it again, so the
        // cursor does not blink while it moves.
        self.dom.over.set_class_name(if state.blink { "rn-over rn-blink" } else { "rn-over rn-blink-again" });
        self.place_popup(state);
    }

    fn focus(&self) {
        let options = web_sys::FocusOptions::new();
        options.set_prevent_scroll(true);
        let _ = self.dom.input.focus_with_options(&options);
    }
}

impl State {
    /// Move every cursor up or down, keeping to the column it started from.
    fn move_vertically(&mut self, view: &View, down: bool, extend: bool, strips: usize) {
        let screen = view.screen(self);
        let selection = self.editor.selection();
        let goals = match &self.goals {
            Some((of, goals)) if of == selection => goals.clone(),
            _ => selection.ranges().iter().map(|r| screen.caret(r.head, r.at_row_end).x).collect(),
        };
        let mut ranges = Vec::new();
        for (range, goal) in selection.ranges().iter().zip(&goals) {
            // From the edge of a selection that is being let go.
            let mut head = *range;
            if !extend && !range.is_empty() {
                head = Range::cursor(if down { range.to() } else { range.from() });
            }
            for _ in 0..strips {
                let (pos, at_row_end) = screen.vertical(&head, down, *goal);
                head = Range { at_row_end, ..Range::cursor(pos) };
            }
            ranges.push(Range { at_row_end: head.at_row_end, ..range.moved(head.head, extend) });
        }
        let moved = Selection::new(ranges, selection.main_index());
        self.editor.move_to(moved);
        let selection = self.editor.selection().clone();
        self.goals = (selection.ranges().len() == goals.len()).then_some((selection, goals));
    }

    /// One more cursor, above the first or below the last.
    fn add_cursor(&mut self, view: &View, below: bool) {
        let screen = view.screen(self);
        let selection = self.editor.selection();
        let ranges = selection.ranges();
        let Some(edge) = (if below { ranges.last() } else { ranges.first() }) else { return };
        let goal = screen.caret(edge.head, edge.at_row_end).x;
        let (pos, at_row_end) = screen.vertical(&Range::cursor(edge.head), below, goal);
        let added = selection.with(Range { at_row_end, ..Range::cursor(pos) });
        self.editor.select(added);
    }

    fn move_to_strip_edge(&mut self, view: &View, end: bool, extend: bool) {
        let screen = view.screen(self);
        let moved = self.editor.selection().each(|range| {
            let (pos, at_row_end) = screen.strip_edge(range, end);
            Range { at_row_end, ..range.moved(pos, extend) }
        });
        self.editor.move_to(moved);
    }

    fn delete_to_strip_edge(&mut self, view: &View, end: bool) {
        let screen = view.screen(self);
        let text = self.editor.text();
        let ranges = self.editor.selection().ranges().iter();
        let targets: Vec<usize> = ranges
            .map(|range| match screen.strip_edge(range, end).0 {
                edge if edge != range.head => edge,
                _ if end => text.next_grapheme(range.head),
                _ => text.prev_grapheme(range.head),
            })
            .collect();
        let mut targets = targets.into_iter();
        self.editor.delete_to(|_, range| targets.next().unwrap_or(range.head));
    }
}

/// Fill the text from `from` to `to`, up to the right edge where it goes on.
fn paint(out: &mut String, screen: &Screen, class: &str, from: usize, to: usize) {
    let (start, end) = (screen.caret(from, false), screen.caret(to, true));
    let (top, bottom) = (screen.strip_top(&start), screen.strip_top(&end));
    let area = screen.row_rect(start.row);
    let (left, right) = (area.left() - screen.sheet.left(), area.right() - screen.sheet.left());
    let height = screen.strip_height;
    let mut fill = |x: f64, y: f64, width: f64, height: f64| {
        let _ = write!(
            out,
            "<div class=\"{class}\" style=\"left:{x:.2}px;top:{y:.2}px;width:{:.2}px;height:{height:.2}px\"></div>",
            width.max(0.0)
        );
    };
    if bottom - top < height / 2.0 {
        fill(start.x, top, end.x - start.x, height);
        return;
    }
    fill(start.x, top, right - start.x, height);
    if bottom - top > height * 1.5 {
        fill(left, top + height, right - left, bottom - top - height);
    }
    fill(left, bottom, end.x - left, height);
}

fn cursor(out: &mut String, screen: &Screen, class: &str, range: &Range) {
    let caret = screen.caret(range.head, range.at_row_end);
    let _ = write!(
        out,
        "<div class=\"{class}\" style=\"left:{:.2}px;top:{:.2}px;height:{:.2}px\"></div>",
        caret.x, caret.top, caret.height
    );
}

/// The element that has the keyboard.
fn focused_element() -> Option<web_sys::Element> {
    document().active_element()
}
