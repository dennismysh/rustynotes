//! What is picked in the Format menu, and what it asks for.

use std::rc::Rc;

use leptos::prelude::{GetUntracked, Set};
use rustynotes_rich::Action;

use super::super::pictures;
use super::View;
use crate::format::{Answer, Ask};

impl View {
    pub(super) fn act(self: &Rc<Self>, action: Action) {
        // A word that is still being typed is done with this, unless it is
        // about the letters to come.
        let goes_on = matches!(action, Action::Format(_)) && self.state.borrow().rich.selection().is_empty();
        if self.state.borrow().composing.is_some() && !goes_on {
            self.stop_composing();
        }
        self.follow_selection();
        self.take_keyboard();
        if !self.state.borrow().rich.can(action) {
            return;
        }
        match action {
            Action::Link => self.ask_for_link(),
            Action::Language => {
                let language = self.state.borrow().rich.code_language().unwrap_or_default().to_owned();
                self.ask(Ask::Language(language));
            }
            Action::Picture => pictures::pick(&self.app),
            Action::NoteLink => {
                self.edit(|rich| rich.insert_text("[["));
                self.suggest(&mut self.state.borrow_mut());
            }
            _ => {
                self.edit(|rich| rich.act(action));
            }
        }
    }

    fn ask_for_link(&self) {
        let ask = {
            let state = self.state.borrow();
            match state.rich.link_here() {
                Some((text, address)) => Ask::Link { text: Some(text), address, is_new: false },
                None => Ask::Link { text: state.rich.selection().is_empty().then(String::new), address: String::new(), is_new: true },
            }
        };
        self.ask(ask);
    }

    fn ask(&self, ask: Ask) {
        let at = self.caret().map(|caret| (caret.left(), caret.top(), caret.bottom())).unwrap_or_default();
        self.app.format.menu.set(None);
        self.app.format.ask.set(Some((ask, at)));
    }

    pub(super) fn answer(self: &Rc<Self>, answer: Answer) {
        self.take_keyboard();
        self.edit(|rich| match answer {
            Answer::Link { text, address } => rich.set_link(&text, &address),
            Answer::Unlink => rich.remove_link(),
            Answer::Language(language) => rich.set_code_language(&language),
        });
    }

    /// The keys of what is in the menu, without Cmd.
    pub(super) fn option_key(self: &Rc<Self>, key: &str, shift: bool) -> bool {
        let action = match (key, shift) {
            ("ArrowUp", false) => Action::MoveUp,
            ("ArrowDown", false) => Action::MoveDown,
            ("ArrowDown", true) => Action::Duplicate,
            _ => return false,
        };
        self.edit(|rich| rich.act(action));
        true
    }

    pub(super) fn open_menu(&self) -> bool {
        if self.app.format.menu.get_untracked().is_none() {
            crate::format::toggle_menu(&self.app, true);
        }
        true
    }
}
