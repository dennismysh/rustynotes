//! Small helpers around web_sys.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, EventTarget, HtmlElement};

pub fn document() -> Document {
    web_sys::window().and_then(|w| w.document()).expect("runs in a page")
}

pub fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now())
}

pub fn element<T: JsCast>(tag: &str, class: &str) -> T {
    let element = document().create_element(tag).expect("a valid tag name");
    element.set_class_name(class);
    element.unchecked_into()
}

/// Add `text` to `html` so that it shows as itself.
pub fn escape_into(html: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\u{a0}' => html.push_str("&nbsp;"),
            _ => html.push(c),
        }
    }
}

/// The element with `selector` that `event` happened in.
pub fn closest(event: &Event, selector: &str) -> Option<HtmlElement> {
    event.target()?.dyn_into::<Element>().ok()?.closest(selector).ok()??.dyn_into().ok()
}

/// An event listener that is removed when dropped.
pub struct Listener {
    target: EventTarget,
    event: &'static str,
    capture: bool,
    handler: Closure<dyn FnMut(Event)>,
}

impl Listener {
    pub fn new<E: JsCast>(target: &EventTarget, event: &'static str, handler: impl FnMut(E) + 'static) -> Self {
        Self::add(target, event, false, handler)
    }

    /// Hears the event on its way down to where it happens, so also events
    /// that don't bubble.
    pub fn capture<E: JsCast>(target: &EventTarget, event: &'static str, handler: impl FnMut(E) + 'static) -> Self {
        Self::add(target, event, true, handler)
    }

    fn add<E: JsCast>(
        target: &EventTarget,
        event: &'static str,
        capture: bool,
        mut handler: impl FnMut(E) + 'static,
    ) -> Self {
        let handler = Closure::<dyn FnMut(Event)>::new(move |event: Event| handler(event.unchecked_into()));
        let function = handler.as_ref().unchecked_ref();
        let _ = target.add_event_listener_with_callback_and_bool(event, function, capture);
        Self { target: target.clone(), event, capture, handler }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let function = self.handler.as_ref().unchecked_ref();
        let _ = self.target.remove_event_listener_with_callback_and_bool(self.event, function, self.capture);
    }
}
