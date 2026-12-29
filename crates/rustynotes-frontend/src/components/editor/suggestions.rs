//! The list of suggestions under the cursor, in both editors.

use web_sys::{Element, HtmlElement};

use super::dom::{element, escape_into, now};

/// Accepting right as the list appears is most likely an accident.
const SETTLE_MS: f64 = 75.0;
const MAX_ITEMS: usize = 100;
/// The id of the list, by which the text refers to it.
const LIST: &str = "rn-suggestions";

/// Goes away when dropped.
pub struct Suggestions {
    items: Vec<String>,
    chosen: usize,
    opened: f64,
    pub element: HtmlElement,
    input: Element,
}

/// What a key does in the list.
pub enum Pressed {
    Choose(usize),
    Accept,
    Close,
}

impl Suggestions {
    /// `input` is where the user types. `old` is the list that is there now.
    pub fn new(mut items: Vec<String>, input: &Element, old: Option<Self>) -> Self {
        items.truncate(MAX_ITEMS);
        if let Some(mut old) = old {
            (old.items, old.chosen) = (items, 0);
            return old;
        }
        Self { items, chosen: 0, opened: now(), element: element("div", "rn-popup"), input: input.clone() }
    }

    pub fn choose(&mut self, index: usize) {
        self.chosen = index;
    }

    pub fn chosen(&self) -> Option<&str> {
        self.items.get(self.chosen).map(String::as_str)
    }

    pub fn pressed(&self, key: &str) -> Option<Pressed> {
        let (count, chosen) = (self.items.len(), self.chosen);
        Some(match key {
            "ArrowDown" => Pressed::Choose((chosen + 1) % count),
            "ArrowUp" => Pressed::Choose((chosen + count - 1) % count),
            "PageDown" => Pressed::Choose((chosen + 8).min(count - 1)),
            "PageUp" => Pressed::Choose(chosen.saturating_sub(8)),
            "Enter" if now() - self.opened > SETTLE_MS => Pressed::Accept,
            "Escape" => Pressed::Close,
            _ => return None,
        })
    }

    /// Show the list in `parent`. Returns what to say if it is new there.
    pub fn draw(&self, parent: &Element) -> Option<String> {
        let mut html = format!("<ul role=\"listbox\" id=\"{LIST}\" aria-label=\"Suggestions\">");
        for (i, item) in self.items.iter().enumerate() {
            let chosen = i == self.chosen;
            html.push_str(&format!("<li role=\"option\" id=\"{LIST}-{i}\" data-index=\"{i}\" aria-selected=\"{chosen}\">"));
            escape_into(&mut html, item);
            html.push_str("</li>");
        }
        html.push_str("</ul>");
        self.element.set_inner_html(&html);
        let _ = self.input.set_attribute("aria-controls", LIST);
        let _ = self.input.set_attribute("aria-activedescendant", &format!("{LIST}-{}", self.chosen));
        if self.element.is_connected() {
            return None;
        }
        let _ = parent.append_child(&self.element);
        Some(match self.items.len() {
            1 => "1 suggestion".into(),
            n => format!("{n} suggestions"),
        })
    }

    /// Put it at `x`, under a line from `top` to `bottom`, or above it if there
    /// is no room in `width` and `height`.
    pub fn place(&self, x: f64, (top, bottom): (f64, f64), (width, height): (f64, f64)) {
        let size = self.element.get_bounding_client_rect();
        let fits = bottom + size.height() <= height || top < size.height();
        let y = if fits { bottom } else { top - size.height() };
        let x = x.min(width - size.width()).max(0.0);
        let _ = self.element.style().set_property("top", &format!("{y:.1}px"));
        let _ = self.element.style().set_property("left", &format!("{x:.1}px"));

        // Scroll the list, but not the page, to the chosen one.
        let list = self.element.first_element_child();
        if let Some((list, item)) = list.and_then(|l| Some((l.clone(), l.children().item(self.chosen as u32)?))) {
            let (outer, inner) = (list.get_bounding_client_rect(), item.get_bounding_client_rect());
            if inner.bottom() > outer.bottom() {
                list.set_scroll_top((inner.bottom() - outer.bottom()).ceil() as i32);
            }
        }
    }
}

impl Drop for Suggestions {
    fn drop(&mut self) {
        self.element.remove();
        for name in ["aria-controls", "aria-activedescendant"] {
            let _ = self.input.remove_attribute(name);
        }
    }
}
