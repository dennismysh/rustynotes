//! The list of suggestions under the cursor.

use rustynotes_editor::Completions;
use web_sys::HtmlElement;

use super::super::dom::{element, escape_into, now};
use super::{Scroll, State, View};

/// Accepting right as the list appears is most likely an accident.
const SETTLE_MS: f64 = 75.0;
const MAX_ITEMS: usize = 100;
/// The id of the list, by which the text box refers to it.
const LIST: &str = "rn-suggestions";

pub struct Popup {
    completions: Completions,
    chosen: usize,
    opened: f64,
    element: HtmlElement,
}

impl State {
    /// Show what could be typed at the cursor, if anything.
    pub(super) fn suggest(&mut self) {
        let Some(mut completions) = self.editor.completions() else { return self.close_popup() };
        completions.items.truncate(MAX_ITEMS);
        let (opened, element) = match self.popup.take() {
            Some(popup) => (popup.opened, popup.element),
            None => (now(), element("div", "rn-popup")),
        };
        self.popup = Some(Popup { completions, chosen: 0, opened, element });
    }

    pub(super) fn close_popup(&mut self) {
        if let Some(popup) = self.popup.take() {
            popup.element.remove();
        }
    }

    fn accept(&mut self, index: usize) {
        if let Some(popup) = self.popup.take() {
            popup.element.remove();
            if let Some(item) = popup.completions.items.get(index) {
                self.editor.accept_completion(popup.completions.from, &item.label);
            }
        }
    }
}

impl View {
    pub(super) fn popup_key(&self, name: &str) -> bool {
        let (count, chosen, settled) = match &self.state.borrow().popup {
            Some(popup) => (popup.completions.items.len(), popup.chosen, now() - popup.opened > SETTLE_MS),
            None => return false,
        };
        let choose = |index: usize| {
            self.act(Scroll::Stay, |state| {
                if let Some(popup) = &mut state.popup {
                    popup.chosen = index;
                }
            });
            true
        };
        match name {
            "ArrowDown" => choose((chosen + 1) % count),
            "ArrowUp" => choose((chosen + count - 1) % count),
            "PageDown" => choose((chosen + 8).min(count - 1)),
            "PageUp" => choose(chosen.saturating_sub(8)),
            "Enter" if settled => {
                self.act(Scroll::ToCursor, |state| state.accept(chosen));
                true
            }
            "Escape" => {
                self.act(Scroll::Stay, State::close_popup);
                true
            }
            _ => false,
        }
    }

    /// The mouse was pressed on a suggestion.
    pub(super) fn popup_click(&self, index: usize) {
        self.act(Scroll::ToCursor, |state| state.accept(index));
    }

    pub(super) fn place_popup(&self, state: &State) {
        let input = &self.dom.input;
        let Some(popup) = &state.popup else {
            for name in ["aria-controls", "aria-activedescendant"] {
                let _ = input.remove_attribute(name);
            }
            return;
        };
        let mut html = format!("<ul role=\"listbox\" id=\"{LIST}\" aria-label=\"Suggestions\">");
        for (i, item) in popup.completions.items.iter().enumerate() {
            let chosen = i == popup.chosen;
            html.push_str(&format!("<li role=\"option\" id=\"{LIST}-{i}\" data-index=\"{i}\" aria-selected=\"{chosen}\">"));
            escape_into(&mut html, &item.label);
            html.push_str("</li>");
        }
        html.push_str("</ul>");
        popup.element.set_inner_html(&html);
        let _ = input.set_attribute("aria-controls", LIST);
        let _ = input.set_attribute("aria-activedescendant", &format!("{LIST}-{}", popup.chosen));
        if !popup.element.is_connected() {
            let _ = self.dom.root.append_child(&popup.element);
            self.announce(&match popup.completions.items.len() {
                1 => "1 suggestion".into(),
                n => format!("{n} suggestions"),
            });
        }

        let screen = self.screen(state);
        let caret = screen.caret(popup.completions.from, false);
        let root = self.dom.root.get_bounding_client_rect();
        let top = screen.strip_top(&caret) + screen.top() - root.top();
        let below = top + screen.strip_height;
        let size = popup.element.get_bounding_client_rect();
        let fits = below + size.height() <= root.height() || top < size.height();
        let y = if fits { below } else { top - size.height() };
        let x = (caret.x + screen.left() - root.left()).min(root.width() - size.width()).max(0.0);
        let _ = popup.element.style().set_property("top", &format!("{y:.1}px"));
        let _ = popup.element.style().set_property("left", &format!("{x:.1}px"));

        // Scroll the list, but not the page, to the chosen one.
        let list = popup.element.first_element_child();
        if let Some((list, item)) = list.and_then(|l| Some((l.clone(), l.children().item(popup.chosen as u32)?))) {
            let (outer, inner) = (list.get_bounding_client_rect(), item.get_bounding_client_rect());
            if inner.bottom() > outer.bottom() {
                list.set_scroll_top((inner.bottom() - outer.bottom()).ceil() as i32);
            }
        }
    }
}
