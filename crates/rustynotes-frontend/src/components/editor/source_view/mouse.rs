//! Clicking, dragging and dropping.

use std::rc::Rc;

use gloo_timers::callback::{Interval, Timeout};
use rustynotes_editor::{EditKind, Editor, Range, Selection};
use web_sys::{DragEvent, KeyboardEvent, MouseEvent};

use super::super::dom::{closest, Listener};
use super::{Scroll, State, View};

/// How far the mouse moves before a press becomes a drag.
const SLACK: f64 = 4.0;
const AUTOSCROLL_MS: u32 = 30;

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Character,
    Word,
    Line,
}

enum Kind {
    /// Selecting, by `unit`, from the piece of text that was pressed on.
    /// `others` are selections to keep.
    Select { unit: Unit, start: (usize, usize), others: Vec<Range> },
    /// Selecting a rectangle, from this point on the sheet.
    Columns { x: f64, y: f64 },
    /// Moving the selected text. No place yet until the mouse has moved.
    Move { place: Option<usize> },
}

pub struct Drag {
    kind: Kind,
    /// Where the mouse went down and where it is now, in the window.
    from: (f64, f64),
    at: (f64, f64),
    copy: bool,
    /// Runs while the mouse is outside, to keep scrolling.
    autoscroll: Option<Interval>,
}

impl Drag {
    pub(super) fn drop_place(&self) -> Option<usize> {
        match self.kind {
            Kind::Move { place } => place,
            _ => None,
        }
    }
}

fn piece(editor: &Editor, unit: Unit, pos: usize) -> (usize, usize) {
    let text = editor.text();
    match unit {
        Unit::Character => (pos, pos),
        Unit::Word => text.word_at(pos),
        Unit::Line => {
            let line = text.line_at(pos);
            (text.line_start(line), (text.line_end(line) + 1).min(text.len()))
        }
    }
}

impl View {
    pub(super) fn listen_mouse(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        let window = web_sys::window().expect("runs in a page");
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&self.dom.root, "mousedown", move |event: MouseEvent| {
            if let Some(view) = weak.upgrade() {
                view.mouse_down(&event);
            }
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&window, "mousemove", move |event: MouseEvent| {
            let Some(view) = weak.upgrade() else { return };
            if view.state.borrow().drag.is_none() {
                return;
            }
            if event.buttons() & 1 == 0 {
                view.state.borrow_mut().drag = None; // Let go outside the window.
                return;
            }
            view.mouse_move((event.client_x().into(), event.client_y().into()));
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&window, "mouseup", move |event: MouseEvent| {
            if let Some(view) = weak.upgrade() {
                view.mouse_up(&event);
            }
        }));
        // Alt selects a rectangle; show it.
        for name in ["keydown", "keyup"] {
            let weak = Rc::downgrade(self);
            listeners.push(Listener::new(&window, name, move |event: KeyboardEvent| {
                if let Some(view) = weak.upgrade() {
                    let _ = view.dom.root.class_list().toggle_with_force("rn-crosshair", event.alt_key());
                }
            }));
        }
        for name in ["dragover", "dragleave", "drop"] {
            let weak = Rc::downgrade(self);
            listeners.push(Listener::new(&self.dom.scroller, name, move |event: DragEvent| {
                if let Some(view) = weak.upgrade() {
                    view.dragged_in(&event);
                }
            }));
        }
    }

    fn mouse_down(self: &Rc<Self>, event: &MouseEvent) {
        if let Some(item) = closest(event, ".rn-popup [data-index]") {
            event.prevent_default();
            if let Some(index) = item.get_attribute("data-index").and_then(|i| i.parse().ok()) {
                self.popup_click(index);
            }
            return;
        }
        let Some(scroller) = closest(event, ".rn-scroller") else { return };
        let bar = scroller.get_bounding_client_rect().left() + f64::from(scroller.client_width());
        let (x, y) = (f64::from(event.client_x()), f64::from(event.client_y()));
        if x >= bar {
            return;
        }
        let menu = event.button() == 2 || (self.mac && event.ctrl_key());
        if menu {
            return self.context_menu(x, y);
        }
        event.prevent_default();
        if event.button() != 0 {
            return;
        }
        self.focus();
        if closest(event, ".rn-fold, .rn-folded").is_some() {
            self.act(Scroll::Stay, |state| {
                let row = self.screen(state).row_at(y);
                let line = state.rows[row].line;
                state.close_popup();
                state.editor.toggle_fold(line);
            });
            return;
        }
        let (clicks, shift, alt) = (event.detail(), event.shift_key(), event.alt_key());
        let add = if self.mac { event.meta_key() } else { event.ctrl_key() };
        self.act(Scroll::Stay, |state| {
            state.close_popup();
            let screen = self.screen(state);
            let (pos, at_row_end) = screen.place_at(x, y);
            let sheet = (screen.sheet.left(), screen.sheet.top());
            let unit = match clicks {
                0 | 1 => Unit::Character,
                2 => Unit::Word,
                _ => Unit::Line,
            };
            let selection = state.editor.selection().clone();
            let main = selection.main();
            let on_selection = selection.ranges().len() == 1 && main.from() < pos && pos < main.to();
            let kind = if alt && !shift {
                Kind::Columns { x: x - sheet.0, y: y - sheet.1 }
            } else if on_selection && unit == Unit::Character && !shift && !add {
                Kind::Move { place: None }
            } else {
                let mut others = if add || shift { selection.ranges().to_vec() } else { Vec::new() };
                let mut start = piece(&state.editor, unit, pos);
                if shift {
                    others.remove(selection.main_index());
                    if !add {
                        others.clear();
                    }
                    start = (main.anchor, main.anchor);
                } else if add && others.len() > 1 && unit == Unit::Character {
                    // Pressing on a cursor that is there takes it away.
                    if let Some(at) = others.iter().position(|r| r.from() <= pos && pos <= r.to()) {
                        others.remove(at);
                        state.editor.select(Selection::new(others.clone(), others.len() - 1));
                        return;
                    }
                }
                Kind::Select { unit, start, others }
            };
            let moving = matches!(kind, Kind::Move { .. });
            state.drag = Some(Drag { kind, from: (x, y), at: (x, y), copy: alt, autoscroll: None });
            if !moving {
                self.follow(state);
                // A plain click at the end of a wrapped line stays there.
                let main = state.editor.selection().main();
                if at_row_end && main == Range::cursor(pos) {
                    let place = Range { at_row_end, ..main };
                    let shown = state.editor.selection().each(|range| if *range == main { place } else { *range });
                    state.editor.select(shown);
                }
            }
        });
    }

    /// The browser's own menu offers cut, copy and paste only over something
    /// editable, so put the text box under the mouse for a moment.
    fn context_menu(self: &Rc<Self>, x: f64, y: f64) {
        self.focus();
        self.act(Scroll::Stay, |state| {
            state.close_popup();
            let (pos, _) = self.screen(state).place_at(x, y);
            let ranges = state.editor.selection().ranges();
            if !ranges.iter().any(|range| range.from() <= pos && pos <= range.to()) {
                state.editor.select(Selection::cursor(pos));
            }
        });
        let sheet = self.dom.sheet.get_bounding_client_rect();
        let style = self.dom.input.style();
        for (name, value) in [
            ("left", format!("{}px", x - sheet.left() - 10.0)),
            ("top", format!("{}px", y - sheet.top() - 10.0)),
            ("width", "20px".into()),
            ("height", "20px".into()),
            ("pointer-events", "auto".into()),
        ] {
            let _ = style.set_property(name, &value);
        }
        let weak = Rc::downgrade(self);
        Timeout::new(200, move || {
            if let Some(view) = weak.upgrade() {
                let _ = view.dom.input.style().remove_property("pointer-events");
                view.redecorate();
            }
        })
        .forget();
    }

    fn mouse_move(self: &Rc<Self>, at: (f64, f64)) {
        let area = self.dom.scroller.get_bounding_client_rect();
        let outside = at.1 < area.top() || at.1 > area.bottom();
        self.act(Scroll::Stay, |state| {
            let Some(drag) = &mut state.drag else { return };
            drag.at = at;
            if !outside {
                drag.autoscroll = None;
            } else if drag.autoscroll.is_none() {
                let weak = Rc::downgrade(self);
                drag.autoscroll = Some(Interval::new(AUTOSCROLL_MS, move || {
                    if let Some(view) = weak.upgrade() {
                        view.autoscroll();
                    }
                }));
            }
            self.follow(state);
        });
    }

    fn autoscroll(&self) {
        let area = self.dom.scroller.get_bounding_client_rect();
        let Some(y) = self.state.borrow().drag.as_ref().map(|drag| drag.at.1) else { return };
        // Faster the further out the mouse is.
        let by = if y < area.top() { y - area.top() } else { y - area.bottom() } / 2.0;
        self.dom.scroller.set_scroll_top(self.dom.scroller.scroll_top() + by.clamp(-60.0, 60.0) as i32);
        self.act(Scroll::Stay, |state| self.follow(state));
    }

    /// Select from where the drag started to where the mouse is.
    fn follow(&self, state: &mut State) {
        let Some(drag) = &state.drag else { return };
        let screen = self.screen(state);
        let area = self.dom.scroller.get_bounding_client_rect();
        // Past an edge, select up to it; the scrolling brings the rest.
        let (x, y) = (drag.at.0, drag.at.1.clamp(area.top(), area.bottom() - 1.0));
        let moved = (drag.at.0 - drag.from.0).hypot(drag.at.1 - drag.from.1) > SLACK;
        match &drag.kind {
            Kind::Select { unit, start, others } => {
                let (pos, at_row_end) = screen.place_at(x, y);
                let end = piece(&state.editor, *unit, pos);
                let (range, at_row_end) = if end.0 < start.0 {
                    (Range::new(start.1, end.0), false)
                } else {
                    (Range::new(start.0, end.1.max(start.1)), at_row_end && end.1 == pos)
                };
                let mut ranges = others.clone();
                ranges.push(Range { at_row_end: at_row_end && !range.is_empty(), ..range });
                let selection = Selection::new(ranges, others.len());
                state.editor.move_to(selection);
            }
            Kind::Columns { x: from_x, y: from_y } => {
                let to = (x - screen.sheet.left(), y - screen.sheet.top());
                let (top, bottom) = (from_y.min(to.1), from_y.max(to.1));
                let mut ranges = Vec::new();
                let mut y = top;
                loop {
                    let (a, _) = screen.place_at(from_x + screen.sheet.left(), y + screen.sheet.top());
                    let (b, at_row_end) = screen.place_at(to.0 + screen.sheet.left(), y + screen.sheet.top());
                    let range = Range { at_row_end, ..Range::new(a, b) };
                    if ranges.last() != Some(&range) {
                        ranges.push(range);
                    }
                    if y >= bottom {
                        break;
                    }
                    y = (y + screen.strip_height).min(bottom);
                }
                // Lines too short to reach the rectangle are left out.
                if ranges.iter().any(|range| !range.is_empty()) {
                    ranges.retain(|range| !range.is_empty());
                }
                let main = if to.1 < *from_y { 0 } else { ranges.len() - 1 };
                state.editor.select(Selection::new(ranges, main));
            }
            Kind::Move { .. } if moved => {
                let (pos, _) = screen.place_at(x, y);
                if let Some(drag) = &mut state.drag {
                    drag.kind = Kind::Move { place: Some(pos) };
                }
            }
            Kind::Move { .. } => {}
        }
    }

    fn mouse_up(&self, event: &MouseEvent) {
        let Some(drag) = self.state.borrow_mut().drag.take() else { return };
        let Kind::Move { place } = drag.kind else { return };
        self.act(Scroll::Stay, |state| match place {
            Some(to) => {
                let copy = if self.mac { event.alt_key() } else { event.ctrl_key() };
                state.editor.drop_selection(to, copy || drag.copy);
            }
            // Only a click after all.
            None => {
                let (pos, _) = self.screen(state).place_at(drag.at.0, drag.at.1);
                state.editor.select(Selection::cursor(pos));
            }
        });
    }

    /// Text dragged here from another app.
    fn dragged_in(&self, event: &DragEvent) {
        let Some(data) = event.data_transfer() else { return };
        if !data.types().iter().any(|kind| kind == "text/plain") {
            return;
        }
        event.prevent_default();
        let at = (f64::from(event.client_x()), f64::from(event.client_y()));
        let name = event.type_();
        if name == "drop" {
            self.focus();
        }
        self.act(Scroll::Stay, |state| {
            let (pos, _) = self.screen(state).place_at(at.0, at.1);
            state.drag = (name == "dragover").then_some(Drag {
                kind: Kind::Move { place: Some(pos) },
                from: at,
                at,
                copy: true,
                autoscroll: None,
            });
            if name == "drop" {
                if let Ok(text) = data.get_data("text/plain") {
                    state.editor.select(Selection::cursor(pos));
                    state.editor.replace_selection(&text.replace("\r\n", "\n"), EditKind::Other);
                    state.editor.select(Selection::single(Range::new(pos, state.editor.selection().main().head)));
                }
            }
        });
    }
}
