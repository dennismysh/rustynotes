//! Suggestions of notes to link to.

use std::rc::Rc;

use web_sys::MouseEvent;

use super::super::dom::{closest, document, Listener};
use super::super::suggestions::{Pressed, Suggestions};
use super::{State, View};
use crate::note_links;

pub struct Popup {
    /// Where the `[[` starts.
    from: usize,
    list: Suggestions,
}

impl View {
    /// Suggest notes, if a link to one is being typed.
    pub(super) fn suggest(&self, state: &mut State) {
        let selection = state.rich.selection();
        let leaf = state.rich.leaf(selection.head.leaf);
        let text = leaf.text.text();
        let before = &text[..selection.head.at];
        let can_link = selection.is_empty() && self.is_focused() && leaf.kind.has_format() && !leaf.text.marks_at(selection.head.at).code;
        let from = note_links::typed_from(before).filter(|_| can_link);
        let items = from.map(|from| (from - 2, note_links::suggestions(&self.app, &before[from..])));
        let Some((from, items)) = items.filter(|(_, items)| !items.is_empty()) else {
            state.popup = None;
            return;
        };
        let old = state.popup.take().map(|popup| popup.list);
        state.popup = Some(Popup { from, list: Suggestions::new(items, &self.root, old) });
        self.place_popup(state);
    }

    fn place_popup(&self, state: &State) {
        let Some(popup) = &state.popup else { return };
        let Some(body) = document().body() else { return };
        popup.list.element.class_list().add_1("fixed").ok();
        popup.list.draw(&body);
        if let Some(caret) = self.caret() {
            let page = document().document_element().map(|page| (page.client_width().into(), page.client_height().into()));
            popup.list.place(caret.left(), (caret.top(), caret.bottom()), page.unwrap_or_default());
        }
    }

    pub(super) fn popup_key(self: &Rc<Self>, name: &str) -> bool {
        let pressed = self.state.borrow().popup.as_ref().and_then(|popup| popup.list.pressed(name));
        let mut state = self.state.borrow_mut();
        match pressed {
            Some(Pressed::Choose(index)) => {
                if let Some(popup) = &mut state.popup {
                    popup.list.choose(index);
                }
                self.place_popup(&state);
            }
            Some(Pressed::Close) => state.popup = None,
            Some(Pressed::Accept) => {
                drop(state);
                self.accept();
            }
            None => return false,
        }
        true
    }

    fn accept(self: &Rc<Self>) {
        let popup = self.state.borrow_mut().popup.take();
        if let Some((from, name)) = popup.as_ref().and_then(|popup| Some((popup.from, popup.list.chosen()?))) {
            self.edit(|rich| rich.link_note(from, name));
        }
    }

    pub(super) fn listen_popup(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        let weak = Rc::downgrade(self);
        listeners.push(Listener::capture(&document(), "mousedown", move |event: MouseEvent| {
            let Some(view) = weak.upgrade() else { return };
            let is_open = view.state.borrow().popup.is_some();
            let Some(item) = closest(&event, ".rn-popup [data-index]").filter(|_| is_open) else { return };
            event.prevent_default();
            if let Some(index) = item.get_attribute("data-index").and_then(|index| index.parse().ok()) {
                if let Some(popup) = &mut view.state.borrow_mut().popup {
                    popup.list.choose(index);
                }
                view.accept();
            }
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&self.parent, "scroll", move |_: web_sys::Event| {
            let Some(view) = weak.upgrade() else { return };
            if let Ok(state) = view.state.try_borrow() {
                view.place_popup(&state);
            };
        }));
    }
}
