//! Keyboard shortcuts. `shortcuts.rs` lists them for the user.

use std::rc::Rc;

use rustynotes_rich::{Action, Format, Kind, ListKind, Pos, Selection, TableEdit};
use web_sys::KeyboardEvent;

use super::View;

/// The key that is pressed with Cmd.
fn command_key(event: &KeyboardEvent) -> String {
    // Alt and Shift change what a key types, so go by its place then.
    let code = event.code();
    match code.strip_prefix("Digit").filter(|_| event.alt_key() || event.shift_key()) {
        Some(digit) => digit.to_owned(),
        None if event.alt_key() => code.strip_prefix("Key").unwrap_or(&code).to_lowercase(),
        None => event.key().to_lowercase(),
    }
}

impl View {
    pub(super) fn key(self: &Rc<Self>, event: &KeyboardEvent) {
        // 229 is a key that an input method is handling.
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        self.follow_selection();
        let (command, other) =
            if self.mac { (event.meta_key(), event.ctrl_key()) } else { (event.ctrl_key(), event.meta_key()) };
        if other {
            return;
        }
        let handled = if !command && !event.alt_key() && !event.shift_key() && self.popup_key(&event.key()) {
            true
        } else if command {
            self.command(&command_key(event), event.alt_key(), event.shift_key())
        } else if event.alt_key() {
            self.option_key(&event.key(), event.shift_key())
        } else {
            self.plain_key(event)
        };
        if handled {
            event.prevent_default();
            // The app has shortcuts with some of the same keys.
            event.stop_propagation();
        }
    }

    /// `key` is in lowercase.
    pub(super) fn command(self: &Rc<Self>, key: &str, alt: bool, shift: bool) -> bool {
        let in_table = self.state.borrow().rich.in_table();
        match (key, alt, shift) {
            ("l", false, false) => {
                self.act(Action::Link);
                true
            }
            ("/", false, false) => self.open_menu(),
            ("z", false, false) => self.edit(|rich| rich.undo()),
            ("z", false, true) => self.edit(|rich| rich.redo()),
            ("y", false, false) if !self.mac => self.edit(|rich| rich.redo()),
            ("b", false, false) => self.format(Format::Strong),
            ("i", false, false) => self.format(Format::Emphasis),
            ("e", false, false) => self.format(Format::Code),
            ("s", false, true) => self.format(Format::Strike),
            // There is no markdown for it, and the browser would do it.
            ("u", false, false) => true,
            ("b", false, true) => self.edit(|rich| rich.toggle_quote()),
            ("7", false, true) => self.edit(|rich| rich.toggle_list(ListKind::Numbers)),
            ("8", false, true) => self.edit(|rich| rich.toggle_list(ListKind::Bullets)),
            ("9", false, true) => self.edit(|rich| rich.toggle_list(ListKind::Tasks)),
            ("0", true, false) => self.edit(|rich| rich.set_kind(Kind::Paragraph)),
            ("1" | "2" | "3" | "4" | "5" | "6", true, false) => {
                let level = key.as_bytes()[0] - b'0';
                self.edit(|rich| rich.set_kind(Kind::Heading(level)))
            }
            ("c", true, false) => self.edit(|rich| rich.set_kind(Kind::code(""))),
            ("arrowup", true, false) if in_table => self.edit(|rich| rich.edit_table(TableEdit::RowAbove)),
            ("arrowdown", true, false) if in_table => self.edit(|rich| rich.edit_table(TableEdit::RowBelow)),
            ("arrowleft", true, false) if in_table => self.edit(|rich| rich.edit_table(TableEdit::ColumnBefore)),
            ("arrowright", true, false) if in_table => self.edit(|rich| rich.edit_table(TableEdit::ColumnAfter)),
            ("backspace", true, false) if in_table => self.edit(|rich| rich.edit_table(TableEdit::DeleteColumn)),
            ("backspace", false, true) if in_table => self.edit(|rich| rich.edit_table(TableEdit::DeleteRow)),
            ("enter", false, _) => self.edit(|rich| rich.insert_break()),
            _ => return false,
        };
        true
    }

    fn plain_key(self: &Rc<Self>, event: &KeyboardEvent) -> bool {
        let shift = event.shift_key();
        let (kind, selection, just_ran) = {
            let state = self.state.borrow();
            let selection = state.rich.selection();
            (state.rich.leaf(selection.head.leaf).kind.clone(), selection, state.rich.just_ran_shortcut())
        };
        match event.key().as_str() {
            // What a typing shortcut did may not be what was wanted.
            "Backspace" if just_ran => self.edit(|rich| rich.undo()),
            "Tab" => self.tab(&kind, shift),
            // Safari does not always say that it is about to insert a line,
            // such as at the second Enter after some typing.
            "Enter" => {
                self.edit(|rich| if shift { rich.insert_break() } else { rich.split() });
                true
            }
            "ArrowUp" | "ArrowLeft" if kind == Kind::Rule && !shift && selection.head.leaf > 0 => {
                let leaf = selection.head.leaf - 1;
                self.go_to(|view| Pos::new(leaf, view.rich.leaf(leaf).text.len()))
            }
            "ArrowDown" | "ArrowRight" if kind == Kind::Rule && !shift => {
                self.go_to(|_| Pos::new(selection.head.leaf + 1, 0))
            }
            key @ ("ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight") if !shift && selection.is_empty() => {
                self.enter_block(key, selection.head)
            }
            _ => false,
        }
    }

    /// Go into a block that is drawn, which the browser would pass over.
    fn enter_block(self: &Rc<Self>, key: &str, at: Pos) -> bool {
        let down = matches!(key, "ArrowDown" | "ArrowRight");
        let enters = {
            let state = self.state.borrow();
            let is_at_end = match key {
                "ArrowLeft" => at.at == 0,
                "ArrowRight" => at.at == state.rich.leaf(at.leaf).text.len(),
                _ => self.is_at_edge(&state, down),
            };
            let next = if down { Some(at.leaf + 1) } else { at.leaf.checked_sub(1) };
            next.filter(|next| is_at_end && self.is_closed(&state, *next))
        };
        enters.is_some_and(|leaf| self.go_to(|view| Pos::new(leaf, if down { 0 } else { view.rich.leaf(leaf).text.len() })))
    }

    fn go_to(self: &Rc<Self>, pos: impl FnOnce(&super::State) -> Pos) -> bool {
        {
            let mut state = self.state.borrow_mut();
            let pos = pos(&state);
            state.rich.select(Selection::cursor(pos));
            self.open_piece(&mut state);
            self.show_selection(&mut state);
        }
        self.scroll_to_cursor();
        true
    }

    fn tab(self: &Rc<Self>, kind: &Kind, shift: bool) -> bool {
        match kind {
            Kind::Cell => {
                self.edit(|rich| rich.move_cell(!shift));
                true
            }
            Kind::Code { .. } | Kind::Raw(_) => shift || self.edit(|rich| rich.insert_text("  ")),
            // Elsewhere Tab goes on to the next control, as in any page.
            _ => {
                let in_list = self.state.borrow().rich.in_list();
                if in_list {
                    self.edit(|rich| if shift { rich.outdent() } else { rich.indent() });
                }
                in_list
            }
        }
    }

    pub(super) fn format(self: &Rc<Self>, format: Format) -> bool {
        self.edit(|rich| rich.toggle_format(format))
    }
}
