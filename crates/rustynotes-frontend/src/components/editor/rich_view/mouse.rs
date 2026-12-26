//! Links, checkboxes, lines, and dragging text.

use std::rc::Rc;

use rustynotes_rich::{Pos, Selection};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{DragEvent, MouseEvent, Node};

use super::super::dom::{closest, document, Listener};
use super::{places, View};

/// The place in the page at a point on the screen.
fn place_at(x: i32, y: i32) -> Option<(Node, u32)> {
    let document = document();
    // Safari's name for it, which others have too.
    let function = js_sys::Reflect::get(&document, &JsValue::from_str("caretRangeFromPoint")).ok()?;
    if let Some(function) = function.dyn_ref::<js_sys::Function>() {
        let range = function.call2(&document, &JsValue::from(x), &JsValue::from(y)).ok()?;
        let range: web_sys::Range = range.dyn_into().ok()?;
        return Some((range.start_container().ok()?, range.start_offset().ok()?));
    }
    let position = document.caret_position_from_point(x as f32, y as f32)?;
    Some((position.offset_node()?, position.offset()))
}

impl View {
    pub(super) fn listen_mouse(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        macro_rules! on {
            ($event:literal, $type:ty, $handler:expr) => {{
                let weak = Rc::downgrade(self);
                let handler: fn(&Rc<View>, $type) = $handler;
                listeners.push(Listener::new(&self.root, $event, move |event: $type| {
                    if let Some(view) = weak.upgrade() {
                        handler(&view, event);
                    }
                }));
            }};
        }
        on!("mousedown", MouseEvent, |view, event| {
            if closest(&event, "li.task > input").is_some() {
                // Keep the cursor where it is.
                event.prevent_default();
            } else if let Some(rule) = closest(&event, "hr") {
                event.prevent_default();
                view.select_rule(&rule);
            }
        });
        on!("click", MouseEvent, |view, event| view.click(&event));
        on!("dragstart", DragEvent, |view, event| {
            view.follow_selection();
            if let Some(data) = event.data_transfer() {
                let started = view.give(&data);
                data.set_effect_allowed("copyMove");
                view.state.borrow_mut().dragging = started;
            }
        });
        on!("dragend", DragEvent, |view, _| view.state.borrow_mut().dragging = false);
        on!("drop", DragEvent, |view, event| view.dropped(&event));
    }

    fn click(self: &Rc<Self>, event: &MouseEvent) {
        if let Some(checkbox) = closest(event, "li.task > input") {
            let leaf = checkbox.parent_element().and_then(|item| item.query_selector("[data-leaf]").ok()?);
            let leaf = leaf.and_then(|leaf| places::leaf_index(&self.state.borrow().leaves, &leaf));
            if let Some(leaf) = leaf {
                self.edit(|rich| rich.toggle_task(leaf));
            }
            return;
        }
        let Some(link) = closest(event, "a[href]") else { return };
        event.prevent_default();
        if if self.mac { event.meta_key() } else { event.ctrl_key() } {
            let Some(url) = link.get_attribute("href") else { return };
            leptos::task::spawn_local(async move {
                if let Err(error) = crate::tauri_ipc::open_url(&url).await {
                    web_sys::console::error_1(&error.into());
                }
            });
        }
    }

    fn select_rule(&self, rule: &Node) {
        let _ = self.root.focus();
        let mut state = self.state.borrow_mut();
        if let Some(leaf) = places::leaf_index(&state.leaves, rule) {
            state.rich.select(Selection::cursor(Pos::new(leaf, 0)));
            self.show_selection(&mut state);
        }
    }

    fn dropped(self: &Rc<Self>, event: &DragEvent) {
        event.prevent_default();
        let Some(data) = event.data_transfer() else { return };
        let (to, dragging) = {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            let to = place_at(event.client_x(), event.client_y())
                .and_then(|(node, offset)| places::position(&self.root, &state.leaves, &state.rich, &node, offset));
            (to, std::mem::take(&mut state.dragging))
        };
        let Some(to) = to else { return };
        let _ = self.root.focus();
        if dragging {
            let copy = if self.mac { event.alt_key() } else { event.ctrl_key() };
            self.edit(|rich| rich.drop_at(to, copy));
        } else {
            self.state.borrow_mut().rich.select(Selection::cursor(to));
            self.paste(&data);
        }
    }
}
