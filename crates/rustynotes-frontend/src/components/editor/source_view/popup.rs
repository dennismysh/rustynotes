//! What could be typed at the cursor: HTML, and the names of notes.

use super::super::suggestions::{Pressed, Suggestions};
use super::{Scroll, State, View};
use crate::note_links;

pub struct Popup {
    /// Where the typed part starts.
    from: usize,
    is_link: bool,
    list: Suggestions,
}

impl State {
    pub(super) fn close_popup(&mut self) {
        self.popup = None;
    }

    fn accept(&mut self) {
        let Some(popup) = self.popup.take() else { return };
        let Some(item) = popup.list.chosen() else { return };
        if popup.is_link {
            self.editor.accept_link(popup.from, item);
        } else {
            self.editor.accept_completion(popup.from, item);
        }
    }
}

impl View {
    /// Show what could be typed at the cursor, if anything.
    pub(super) fn suggest(&self, state: &mut State) {
        let html = state.editor.completions().map(|found| {
            (found.from, false, found.items.into_iter().map(|item| item.label).collect::<Vec<_>>())
        });
        let found = html.or_else(|| {
            let (start, before) = state.editor.before_cursor()?;
            let from = note_links::typed_from(&before)?;
            Some((start + from, true, note_links::suggestions(&self.app, &before[from..])))
        });
        let Some((from, is_link, items)) = found.filter(|(_, _, items)| !items.is_empty()) else {
            return state.close_popup();
        };
        let old = state.popup.take().map(|popup| popup.list);
        state.popup = Some(Popup { from, is_link, list: Suggestions::new(items, &self.dom.input, old) });
    }

    pub(super) fn popup_key(&self, name: &str) -> bool {
        let pressed = self.state.borrow().popup.as_ref().and_then(|popup| popup.list.pressed(name));
        match pressed {
            Some(Pressed::Choose(index)) => self.act(Scroll::Stay, |state| {
                if let Some(popup) = &mut state.popup {
                    popup.list.choose(index);
                }
            }),
            Some(Pressed::Accept) => self.act(Scroll::ToCursor, State::accept),
            Some(Pressed::Close) => self.act(Scroll::Stay, State::close_popup),
            None => return false,
        }
        true
    }

    /// The mouse was pressed on a suggestion.
    pub(super) fn popup_click(&self, index: usize) {
        self.act(Scroll::ToCursor, |state| {
            if let Some(popup) = &mut state.popup {
                popup.list.choose(index);
            }
            state.accept();
        });
    }

    pub(super) fn place_popup(&self, state: &State) {
        let Some(popup) = &state.popup else { return };
        if let Some(news) = popup.list.draw(&self.dom.root) {
            self.announce(&news);
        }
        let screen = self.screen(state);
        let caret = screen.caret(popup.from, false);
        let root = self.dom.root.get_bounding_client_rect();
        let top = screen.strip_top(&caret) + screen.top() - root.top();
        let x = caret.x + screen.left() - root.left();
        popup.list.place(x, (top, top + screen.strip_height), (root.width(), root.height()));
    }
}
