//! Typing, the clipboard, and the text box behind both.

use std::rc::Rc;

use rustynotes_editor::{Change, Changes, EditKind, Range, Selection};
use web_sys::{ClipboardEvent, CompositionEvent, Event, FocusEvent, InputEvent, KeyboardEvent};

use super::super::dom::Listener;
use super::{Scroll, State, View};

/// More selected text than this is not put in the text box.
const MAX_MIRROR: usize = 10_000;

/// What the text box holds: the lines of the main selection. Comparing it to
/// what the box holds after some input tells what was typed.
#[derive(Default)]
pub struct Mirror {
    text: String,
    /// The selection, as byte offsets in `text`.
    from: usize,
    to: usize,
    /// The first line in it.
    line: usize,
}

/// Replace this many characters before and after the cursor.
#[derive(Debug, PartialEq)]
enum Typed<'a> {
    Here { before: usize, after: usize, text: &'a str },
    /// Something else in the box changed: byte offsets in the old text.
    Elsewhere { from: usize, to: usize, text: &'a str },
}

impl Mirror {
    /// The selection as the text box counts.
    fn selected(&self) -> (u32, u32) {
        (units(&self.text[..self.from]), units(&self.text[..self.to]))
    }

    /// `caret` is where the cursor is in `new`.
    fn compare<'a>(&self, new: &'a str, caret: usize) -> Option<Typed<'a>> {
        let old = self.text.as_str();
        if old == new {
            return None;
        }
        // Text after the cursor is the best guess for what was there before.
        let most = old.len().min(new.len() - caret);
        let mut same_end = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(old.len() - same_end) || !new.is_char_boundary(new.len() - same_end) {
            same_end -= 1;
        }
        // Nor can more of the end be the same than follows a selection.
        if self.from < self.to {
            same_end = same_end.min(old.len() - self.to);
        }
        let most = old.len().min(new.len()) - same_end;
        let mut same_start = old.bytes().zip(new.bytes()).take(most).take_while(|(a, b)| a == b).count();
        if self.from < self.to {
            same_start = same_start.min(self.from);
        }
        while !old.is_char_boundary(same_start) || !new.is_char_boundary(same_start) {
            same_start -= 1;
        }
        let (from, to) = (same_start, old.len() - same_end);
        let text = &new[same_start..new.len() - same_end];
        if self.from < self.to && (from, to) == (self.from, self.to) {
            return Some(Typed::Here { before: 0, after: 0, text });
        }
        if self.from == self.to && from <= self.from && self.from <= to {
            // An earlier word was corrected if there is a space, unchanged,
            // between the change and the cursor.
            if to == self.from {
                let end: usize = old[from..to].chars().rev().zip(text.chars().rev())
                    .take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
                if old[to - end..to].contains(char::is_whitespace) {
                    return Some(Typed::Elsewhere { from, to: to - end, text: &text[..text.len() - end] });
                }
            }
            let before = old[from..self.from].chars().count();
            let after = old[self.from..to].chars().count();
            return Some(Typed::Here { before, after, text });
        }
        Some(Typed::Elsewhere { from, to, text })
    }
}

fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

fn bytes(text: &str, units: u32) -> usize {
    let mut left = units as usize;
    text.char_indices()
        .find(|(_, c)| {
            if left == 0 {
                return true;
            }
            left = left.saturating_sub(c.len_utf16());
            false
        })
        .map_or(text.len(), |(i, _)| i)
}

impl View {
    pub(super) fn listen_input(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        let input = &self.dom.input;
        macro_rules! on {
            ($event:literal, $type:ty, $handler:expr) => {{
                let weak = Rc::downgrade(self);
                let handler: fn(&Rc<View>, $type) = $handler;
                listeners.push(Listener::new(input, $event, move |event: $type| {
                    if let Some(view) = weak.upgrade() {
                        handler(&view, event);
                    }
                }));
            }};
        }
        on!("keydown", KeyboardEvent, |view, event| view.key(&event));
        on!("beforeinput", InputEvent, |view, event| view.before_input(&event));
        on!("input", InputEvent, |view, _| view.typed());
        on!("compositionstart", CompositionEvent, |view, _| {
            view.act(Scroll::Stay, |state| {
                state.close_popup();
                state.composing = Some(0);
            });
        });
        on!("compositionupdate", CompositionEvent, |view, event| {
            let len = event.data().map_or(0, |data| data.chars().count());
            view.state.borrow_mut().composing = Some(len);
        });
        on!("compositionend", CompositionEvent, |view, _| {
            view.state.borrow_mut().composing = None;
            view.typed();
            view.act(Scroll::Stay, |_| {});
        });
        on!("focus", FocusEvent, |view, _| {
            view.act(Scroll::Stay, |state| state.focused = true);
            // WebKit says here that the cursor is at 0, and then moves it to
            // where it last was, unless it is set.
            view.select_in_input(&view.state.borrow());
        });
        on!("blur", FocusEvent, |view, _| {
            view.act(Scroll::Stay, |state| {
                state.focused = false;
                state.composing = None;
                state.close_popup();
            });
        });
        on!("select", Event, |view, _| view.selected_all());
        on!("copy", ClipboardEvent, |view, event| view.copy(&event, false));
        on!("cut", ClipboardEvent, |view, event| view.copy(&event, true));
        on!("paste", ClipboardEvent, |view, event| {
            event.prevent_default();
            let Some(text) = event.clipboard_data().and_then(|data| data.get_data("text/plain").ok()) else { return };
            if !text.is_empty() {
                let lines = view.state.borrow().copied_lines.as_ref() == Some(&text);
                view.edit(|editor| editor.paste(&text, lines));
            }
        });
    }

    /// Edits that come from a menu or the system rather than from a key.
    fn before_input(&self, event: &InputEvent) {
        match event.input_type().as_str() {
            "historyUndo" => self.edit(|editor| { editor.undo(); }),
            "historyRedo" => self.edit(|editor| { editor.redo(); }),
            "insertParagraph" | "insertLineBreak" if !event.is_composing() => self.edit(|editor| editor.newline()),
            _ => return,
        }
        event.prevent_default();
    }

    /// The text box changed: make the same change to the note.
    fn typed(&self) {
        let value = self.dom.input.value();
        let caret = self.dom.input.selection_start().ok().flatten().unwrap_or(units(&value));
        let caret = bytes(&value, caret);
        let state = self.state.borrow();
        let change = match state.mirror.compare(&value, caret) {
            None => return,
            Some(Typed::Here { before, after, text }) => (Some((before, after)), 0, 0, text.to_owned()),
            Some(Typed::Elsewhere { from, to, text }) => (None, from, to, text.to_owned()),
        };
        drop(state);
        self.act(Scroll::ToCursor, |state| {
            let main = state.editor.selection().main();
            let (typed, from, to, text) = change;
            match typed {
                Some((0, 0)) if state.composing.is_some() => {
                    state.editor.replace_selection(&text, EditKind::Typing);
                }
                Some((before, after)) => state.editor.type_text(&text, before, after),
                None => {
                    let start = main.from() - state.mirror.from;
                    let change = Change::new(start + from, start + to, text.as_str());
                    let cursor = Selection::single(Range::cursor(start + caret));
                    state.editor.edit(Changes::new(vec![change]), Some(cursor), EditKind::Other);
                }
            }
            // So that only what is typed next is new.
            state.mirror.text = value;
            state.mirror.from = caret;
            state.mirror.to = caret;
            if state.composing.is_none() {
                state.suggest();
            }
        });
    }

    /// Give the text box the lines of the main selection. While composing, it
    /// has to be left alone.
    pub(super) fn sync_input(&self, state: &mut State) {
        if state.composing.is_none() {
            let text = state.editor.text();
            let main = state.editor.selection().main();
            let (mut first, mut last) = (text.line_at(main.from()), text.line_at(main.to()));
            if first == last && text.line(first).is_empty() {
                // With nothing in the box, Select All in the menu would do
                // nothing.
                last = (last + 1).min(text.line_count() - 1);
                first = if last == first { first.saturating_sub(1) } else { first };
            }
            let (start, end) = (text.line_start(first), text.line_end(last));
            let (from, to) = (main.from() - start, main.to() - start);
            let new = if to - from > MAX_MIRROR {
                let cut = text.clamp(main.from() + MAX_MIRROR);
                let kept = format!("{}{}", text.slice(start, cut), text.slice(main.to(), end));
                Mirror { text: kept, from, to: cut - start, line: first }
            } else {
                Mirror { text: text.slice(start, end).to_owned(), from, to, line: first }
            };
            let input = &self.dom.input;
            if input.value() != new.text {
                input.set_value(&new.text);
            }
            // Selecting in a text box can take the keyboard to it.
            if state.focused {
                let has = (input.selection_start().ok().flatten(), input.selection_end().ok().flatten());
                let (from, to) = new.selected();
                if has != (Some(from), Some(to)) {
                    let _ = input.set_selection_range(from, to);
                }
            }
            state.mirror = new;
        }
        self.place_input(state);
    }

    fn select_in_input(&self, state: &State) {
        let (from, to) = state.mirror.selected();
        let _ = self.dom.input.set_selection_range(from, to);
    }

    /// Lay the text box over the lines it holds, so that what the system shows
    /// at its cursor is in the right place.
    pub(super) fn place_input(&self, state: &State) {
        let style = self.dom.input.style();
        if style.get_property_value("pointer-events").is_ok_and(|value| value == "auto") {
            return; // It is under the mouse, for the context menu.
        }
        let screen = self.screen(state);
        let row = state.rows.partition_point(|row| row.line <= state.mirror.line).saturating_sub(1);
        let main = state.editor.selection().main().to();
        let last = screen.row_rect(screen.row_of(main));
        let area = screen.row_rect(row);
        for (name, value) in [
            ("left", area.left() - screen.sheet.left()),
            ("top", area.top() - screen.sheet.top()),
            ("width", area.width()),
            ("height", (last.bottom() - area.top()).max(area.height())),
        ] {
            let _ = style.set_property(name, &format!("{value:.2}px"));
        }
    }

    /// Select All in the Edit menu selects what is in the text box. Nothing
    /// else does so, since keys and the mouse do not get that far.
    fn selected_all(&self) {
        let input = &self.dom.input;
        let len = units(&input.value());
        let selected = (input.selection_start().ok().flatten(), input.selection_end().ok().flatten());
        let expected = {
            let state = self.state.borrow();
            state.composing.is_some() || (state.mirror.from == 0 && state.mirror.to == state.mirror.text.len())
        };
        if len > 0 && selected == (Some(0), Some(len)) && !expected {
            self.act(Scroll::Stay, |state| state.editor.select_all());
        }
    }

    fn copy(&self, event: &ClipboardEvent, cut: bool) {
        event.prevent_default();
        let (text, lines) = self.state.borrow().editor.copied();
        let Some(data) = event.clipboard_data() else { return };
        if data.set_data("text/plain", &text).is_err() {
            return;
        }
        self.state.borrow_mut().copied_lines = lines.then_some(text);
        if cut {
            self.edit(|editor| editor.cut());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirror(text: &str, from: usize, to: usize) -> Mirror {
        Mirror { text: text.into(), from, to, line: 0 }
    }

    #[test]
    fn plain_typing() {
        let typed = mirror("aa", 1, 1).compare("aaa", 2);
        assert_eq!(typed, Some(Typed::Here { before: 0, after: 0, text: "a" }));
        assert_eq!(mirror("ab", 1, 1).compare("ab", 1), None);
    }

    #[test]
    fn an_accent_replaces_a_letter() {
        let typed = mirror("cafe x", 4, 4).compare("café x", 5);
        assert_eq!(typed, Some(Typed::Here { before: 1, after: 0, text: "é" }));
        // è and é share their first byte.
        let typed = mirror("è", 2, 2).compare("é", 2);
        assert_eq!(typed, Some(Typed::Here { before: 1, after: 0, text: "é" }));
    }

    #[test]
    fn typing_over_a_selection() {
        let typed = mirror("abab", 0, 2).compare("aab", 1);
        assert_eq!(typed, Some(Typed::Here { before: 0, after: 0, text: "a" }));
        let typed = mirror("abc", 0, 3).compare("", 0);
        assert_eq!(typed, Some(Typed::Here { before: 0, after: 0, text: "" }));
    }

    #[test]
    fn a_correction_away_from_the_cursor() {
        let typed = mirror("teh end", 7, 7).compare("the end", 7);
        assert_eq!(typed, Some(Typed::Elsewhere { from: 1, to: 3, text: "he" }));
    }
}
