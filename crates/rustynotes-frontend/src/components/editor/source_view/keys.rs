//! Keyboard shortcuts. The ones for the find bar are in `panel.rs`.
//! `shortcuts.rs` lists them for the user.

use std::rc::Rc;

use rustynotes_editor::{Editor, Selection};
use web_sys::KeyboardEvent;

use super::panel::Kind;
use crate::shortcuts::Press;

use super::{Scroll, State, View};

/// `Mod` is Cmd on a Mac and Ctrl elsewhere. Shift is left out, because it
/// mostly means "and select".
fn name(event: &KeyboardEvent, key: &str, mac: bool) -> String {
    let mut name = String::new();
    if if mac { event.meta_key() } else { event.ctrl_key() } {
        name.push_str("Mod+");
    }
    if mac && event.ctrl_key() {
        name.push_str("Ctrl+");
    }
    if event.alt_key() {
        name.push_str("Alt+");
    }
    name + key
}

/// The key by its place on a US keyboard, for when Alt or Shift changed what
/// it types.
fn key_from_code(code: &str) -> Option<String> {
    match code {
        "BracketLeft" => Some("[".into()),
        "BracketRight" => Some("]".into()),
        "Backslash" => Some("\\".into()),
        "Slash" => Some("/".into()),
        _ => code.strip_prefix("Key").map(str::to_ascii_lowercase),
    }
}

impl View {
    pub(super) fn key(self: &Rc<Self>, event: &KeyboardEvent) {
        // 229 is a key that an input method is handling.
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        let key = event.key();
        let key = if key.chars().count() == 1 { key.to_lowercase() } else { key };
        let name = name(event, &key, self.mac);
        let cursors = self.state.borrow().editor.selection().ranges().len();
        let handled = self.popup_key(&name)
            || self.run(&name, event.shift_key())
            || (event.alt_key() || event.ctrl_key() || event.meta_key())
                && key_from_code(&event.code())
                    .filter(|other| *other != key)
                    .is_some_and(|key| self.run(&self::name(event, &key, self.mac), event.shift_key()));
        if handled {
            event.prevent_default();
            let now = self.state.borrow().editor.selection().ranges().len();
            if now > cursors {
                self.announce(&format!("{now} cursors"));
            }
        }
    }

    pub(super) fn press(self: &Rc<Self>, keys: &Press) {
        let mut name = String::new();
        for (is_held, modifier) in [(keys.command, "Mod+"), (keys.control, "Ctrl+"), (keys.option, "Alt+")] {
            if is_held {
                name.push_str(modifier);
            }
        }
        self.run(&(name + &keys.key), keys.shift);
    }

    fn run(self: &Rc<Self>, name: &str, shift: bool) -> bool {
        let mac = self.mac;
        // Motions, which select with Shift.
        let moved = |f: &dyn Fn(&mut State)| {
            self.act(Scroll::ToCursor, |state| {
                state.close_popup();
                f(state);
            });
            true
        };
        let edit = |f: &dyn Fn(&mut Editor)| {
            self.edit(f);
            true
        };
        let page = || {
            let height = f64::from(self.dom.scroller.client_height());
            ((height / self.screen(&self.state.borrow()).strip_height) as usize).saturating_sub(1).max(1)
        };
        match name {
            "ArrowLeft" => moved(&|s| s.editor.move_char(false, shift)),
            "ArrowRight" => moved(&|s| s.editor.move_char(true, shift)),
            "ArrowUp" => moved(&|s| s.move_vertically(self, false, shift, 1)),
            "ArrowDown" => moved(&|s| s.move_vertically(self, true, shift, 1)),
            "Alt+ArrowLeft" if mac => moved(&|s| s.editor.move_group(false, shift)),
            "Alt+ArrowRight" if mac => moved(&|s| s.editor.move_group(true, shift)),
            "Mod+ArrowLeft" if !mac => moved(&|s| s.editor.move_group(false, shift)),
            "Mod+ArrowRight" if !mac => moved(&|s| s.editor.move_group(true, shift)),
            "Mod+ArrowLeft" | "Home" => moved(&|s| s.move_to_strip_edge(self, false, shift)),
            "Mod+ArrowRight" | "End" => moved(&|s| s.move_to_strip_edge(self, true, shift)),
            "Mod+ArrowUp" if mac => moved(&|s| s.editor.move_to_note_edge(false, shift)),
            "Mod+ArrowDown" if mac => moved(&|s| s.editor.move_to_note_edge(true, shift)),
            "Mod+Home" => moved(&|s| s.editor.move_to_note_edge(false, shift)),
            "Mod+End" => moved(&|s| s.editor.move_to_note_edge(true, shift)),
            "PageUp" | "Ctrl+ArrowUp" => {
                let strips = page();
                moved(&|s| s.move_vertically(self, false, shift, strips))
            }
            "PageDown" | "Ctrl+ArrowDown" | "Ctrl+v" => {
                let strips = page();
                moved(&|s| s.move_vertically(self, true, shift, strips))
            }

            // As in every Mac text field.
            "Ctrl+b" => moved(&|s| s.editor.move_char(false, shift)),
            "Ctrl+f" => moved(&|s| s.editor.move_char(true, shift)),
            "Ctrl+p" => moved(&|s| s.move_vertically(self, false, shift, 1)),
            "Ctrl+n" => moved(&|s| s.move_vertically(self, true, shift, 1)),
            "Ctrl+a" => moved(&|s| s.move_to_line_edge(false, shift)),
            "Ctrl+e" => moved(&|s| s.move_to_line_edge(true, shift)),
            "Ctrl+d" => edit(&Editor::delete_forward),
            "Ctrl+h" => edit(&Editor::delete_backward),
            "Ctrl+k" => edit(&Editor::delete_to_line_end),
            "Ctrl+Alt+h" => edit(&|e| e.delete_group(false)),
            "Ctrl+o" => edit(&Editor::split_line),
            "Ctrl+t" => edit(&Editor::transpose),

            "Enter" => {
                self.new_line();
                true
            }
            "Mod+Enter" => edit(&Editor::insert_line_below),
            "Backspace" => {
                self.act(Scroll::ToCursor, |state| {
                    state.editor.delete_backward();
                    // Fewer letters can fit more suggestions.
                    if state.popup.is_some() {
                        self.suggest(state);
                    }
                });
                true
            }
            // Elsewhere, Shift+Delete is Cut.
            "Delete" if mac || !shift => edit(&Editor::delete_forward),
            "Alt+Backspace" if mac => edit(&|e| e.delete_group(false)),
            "Alt+Delete" if mac => edit(&|e| e.delete_group(true)),
            "Mod+Backspace" if !mac => edit(&|e| e.delete_group(false)),
            "Mod+Delete" if !mac => edit(&|e| e.delete_group(true)),
            "Mod+Backspace" => moved(&|s| s.delete_to_strip_edge(self, false)),
            "Mod+Delete" => moved(&|s| s.delete_to_strip_edge(self, true)),
            "Mod+k" if shift => edit(&Editor::delete_lines),

            "Mod+z" if shift => edit(&|e| { e.redo(); }),
            "Mod+z" => edit(&|e| { e.undo(); }),
            "Mod+y" => edit(&|e| { e.redo(); }),
            "Mod+u" if shift => edit(&|e| { e.redo_move(); }),
            "Mod+u" => edit(&|e| { e.undo_move(); }),

            "Alt+ArrowUp" if shift => edit(&|e| e.copy_lines(false)),
            "Alt+ArrowDown" if shift => edit(&|e| e.copy_lines(true)),
            "Alt+ArrowUp" => edit(&|e| e.move_lines(false)),
            "Alt+ArrowDown" => edit(&|e| e.move_lines(true)),
            "Mod+[" => edit(&|e| e.indent(false)),
            "Mod+]" => edit(&|e| e.indent(true)),
            "Mod+/" => edit(&Editor::toggle_line_comment),
            "Alt+a" if shift => edit(&Editor::toggle_selection_comment),

            "Mod+a" => {
                self.act(Scroll::Stay, |state| state.editor.select_all());
                true
            }
            "Ctrl+l" => edit(&Editor::select_lines),
            "Alt+l" if !mac => edit(&Editor::select_lines),
            "Mod+i" => edit(&Editor::select_parent),
            "Mod+\\" if shift => edit(&Editor::move_to_bracket),
            "Mod+d" if !shift => edit(&Editor::select_next_occurrence),
            "Mod+l" if shift => edit(&Editor::select_all_occurrences),
            "Mod+Alt+ArrowUp" => moved(&|s| s.add_cursor(self, false)),
            "Mod+Alt+ArrowDown" => moved(&|s| s.add_cursor(self, true)),
            "Escape" => {
                if self.state.borrow().panel.is_some() {
                    self.close_panel();
                    return true;
                }
                self.act(Scroll::Stay, |state| state.editor.simplify_selection())
            }

            "Mod+Alt+[" => self.fold(|e, line| { e.fold(line); }),
            "Mod+Alt+]" => self.fold(|e, line| { e.unfold(line); }),
            "Ctrl+Alt+[" => self.fold(|e, _| { e.fold_all(); }),
            "Ctrl+Alt+]" => self.fold(|e, _| { e.unfold_all(); }),

            "Mod+f" => {
                self.open_panel(Kind::Find);
                true
            }
            "Mod+Alt+g" => {
                self.open_panel(Kind::GoToLine);
                true
            }
            "Mod+g" | "F3" => {
                self.next_match(!shift);
                true
            }
            "Ctrl+ " => self.suggest_now(),
            "Mod+ " if !mac => self.suggest_now(),
            _ => false,
        }
    }

    /// Fold or unfold the line of each cursor.
    fn fold(&self, f: impl Fn(&mut Editor, usize)) -> bool {
        self.announcing_folds(Scroll::ToCursor, |state| {
            state.close_popup();
            let editor = &mut state.editor;
            let lines: Vec<usize> =
                editor.selection().ranges().iter().rev().map(|r| editor.text().line_at(r.head)).collect();
            for line in lines {
                f(editor, line);
            }
        });
        true
    }

    /// Run `f`, which can fold and unfold, and say what it did.
    pub(super) fn announcing_folds(&self, scroll: Scroll, f: impl FnOnce(&mut State)) {
        let hidden = |state: &State| state.editor.text().line_count() - state.editor.visible_lines().len();
        let (before, after) = self.act(scroll, |state| {
            let before = hidden(state);
            f(state);
            (before, hidden(state))
        });
        let lines = |n: usize| if n == 1 { "1 line".to_owned() } else { format!("{n} lines") };
        if after > before {
            self.announce(&format!("{} folded", lines(after - before)));
        } else if after < before {
            self.announce(&format!("{} unfolded", lines(before - after)));
        }
    }

    fn suggest_now(&self) -> bool {
        self.act(Scroll::Stay, |state| self.suggest(state));
        true
    }
}

impl State {
    fn move_to_line_edge(&mut self, end: bool, extend: bool) {
        let text = self.editor.text();
        let moved: Selection = self.editor.selection().each(|range| {
            let line = text.line_at(range.head);
            range.moved(if end { text.line_end(line) } else { text.line_start(line) }, extend)
        });
        self.editor.move_to(moved);
    }
}
