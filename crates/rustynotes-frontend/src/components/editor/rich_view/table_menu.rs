//! The button beside the row of a table that has the cursor, and its menu.

use std::rc::Rc;

use rustynotes_rich::{Align, TableEdit};
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, KeyboardEvent, MouseEvent};

use super::super::dom::{closest, document, element, Listener};
use super::{State, View};

/// `None` is a line between groups. The keys are for a Mac and for others, as
/// `keys.rs` has them.
const ITEMS: &[Option<(&str, TableEdit, [&str; 2])>] = &[
    Some(("Add row above", TableEdit::RowAbove, ["\u{2325}\u{2318}\u{2191}", "Ctrl+Alt+Up"])),
    Some(("Add row below", TableEdit::RowBelow, ["\u{2325}\u{2318}\u{2193}", "Ctrl+Alt+Down"])),
    Some(("Add column before", TableEdit::ColumnBefore, ["\u{2325}\u{2318}\u{2190}", "Ctrl+Alt+Left"])),
    Some(("Add column after", TableEdit::ColumnAfter, ["\u{2325}\u{2318}\u{2192}", "Ctrl+Alt+Right"])),
    None,
    Some(("Align left", TableEdit::Align(Align::Left), ["", ""])),
    Some(("Align center", TableEdit::Align(Align::Center), ["", ""])),
    Some(("Align right", TableEdit::Align(Align::Right), ["", ""])),
    None,
    Some(("Delete row", TableEdit::DeleteRow, ["\u{21e7}\u{2318}\u{232b}", "Ctrl+Shift+Backspace"])),
    Some(("Delete column", TableEdit::DeleteColumn, ["\u{2325}\u{2318}\u{232b}", "Ctrl+Alt+Backspace"])),
    Some(("Delete table", TableEdit::DeleteTable, ["", ""])),
];

const DOTS: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></svg>"#;

/// Both go away when dropped.
#[derive(Default)]
pub struct TableMenu {
    button: Option<HtmlElement>,
    menu: Option<HtmlElement>,
}

impl TableMenu {
    pub fn close(&mut self) -> bool {
        if let Some(button) = &self.button {
            let _ = button.set_attribute("aria-expanded", "false");
        }
        self.menu.take().map(|menu| menu.remove()).is_some()
    }

    fn hide(&mut self) {
        self.close();
        if let Some(button) = self.button.take() {
            button.remove();
        }
    }
}

impl Drop for TableMenu {
    fn drop(&mut self) {
        self.hide();
    }
}

impl View {
    /// Put the button next to the row with the cursor, if it is in a table.
    pub(super) fn place_table_button(&self, state: &mut State) {
        let row = state.leaves.get(state.rich.selection().head.leaf).and_then(|leaf| leaf.closest("tr").ok()?);
        let Some(row) = row.filter(|_| self.is_focused()) else { return state.table_menu.hide() };
        let button = state.table_menu.button.get_or_insert_with(|| {
            let button: HtmlElement = element("button", "table-button");
            for (name, value) in [
                ("type", "button"),
                ("tabindex", "-1"),
                ("title", "Rows and columns"),
                ("aria-label", "Rows and columns"),
                ("aria-haspopup", "menu"),
                ("aria-expanded", "false"),
            ] {
                let _ = button.set_attribute(name, value);
            }
            button.set_inner_html(DOTS);
            let _ = self.parent.append_child(&button);
            button
        });
        let (area, row) = (self.parent.get_bounding_client_rect(), row.get_bounding_client_rect());
        let top = row.top() - area.top() + self.parent.scroll_top() as f64 + (row.height() - 24.0) / 2.0;
        let left = (row.right() - area.left() + 6.0).min(area.width() - 28.0);
        let _ = button.style().set_property("top", &format!("{top:.0}px"));
        let _ = button.style().set_property("left", &format!("{left:.0}px"));
    }

    fn open_table_menu(&self, state: &mut State) {
        if state.table_menu.close() {
            return;
        }
        let Some(button) = &state.table_menu.button else { return };
        let align = state.rich.column_align();
        let menu: HtmlElement = element("div", "overflow-menu table-menu");
        let _ = menu.set_attribute("role", "menu");
        let mut html = String::new();
        for (index, item) in ITEMS.iter().enumerate() {
            let Some((name, edit, keys)) = item else {
                html.push_str("<div class=\"overflow-sep\"></div>");
                continue;
            };
            let checked = if *edit == TableEdit::Align(align) { "\u{2713}" } else { "" };
            let keys = if checked.is_empty() { keys[usize::from(!self.mac)] } else { checked };
            html.push_str(&format!(
                "<button type=\"button\" role=\"menuitem\" tabindex=\"-1\" class=\"overflow-item\" data-edit=\"{index}\">{name}<span class=\"overflow-keys\">{keys}</span></button>"
            ));
        }
        menu.set_inner_html(&html);
        let Some(body) = document().body() else { return };
        let _ = body.append_child(&menu);
        let (at, size) = (button.get_bounding_client_rect(), menu.get_bounding_client_rect());
        let (width, height) = (f64::from(body.client_width()), f64::from(body.client_height()));
        let left = (at.right() - size.width()).clamp(0.0, (width - size.width()).max(0.0));
        let top = if at.bottom() + 4.0 + size.height() <= height { at.bottom() + 4.0 } else { (at.top() - 4.0 - size.height()).max(4.0) };
        let _ = menu.style().set_property("left", &format!("{left:.0}px"));
        let _ = menu.style().set_property("top", &format!("{top:.0}px"));
        let _ = button.set_attribute("aria-expanded", "true");
        state.table_menu.menu = Some(menu);
    }

    pub(super) fn listen_table(self: &Rc<Self>, listeners: &mut Vec<Listener>) {
        let weak = Rc::downgrade(self);
        listeners.push(Listener::capture(&document(), "mousedown", move |event: MouseEvent| {
            let Some(view) = weak.upgrade() else { return };
            let (button, menu) = {
                let state = view.state.borrow();
                (state.table_menu.button.clone(), state.table_menu.menu.clone())
            };
            let is_in = |element: &Option<HtmlElement>| {
                let target = event.target().and_then(|target| target.dyn_into::<Element>().ok());
                element.as_ref().is_some_and(|element| element.contains(target.as_deref()))
            };
            if is_in(&button) {
                // The cursor stays in the table.
                event.prevent_default();
                event.stop_propagation();
                view.open_table_menu(&mut view.state.borrow_mut());
            } else if is_in(&menu) {
                event.prevent_default();
                let item = closest(&event, "[data-edit]").and_then(|item| item.get_attribute("data-edit")?.parse::<usize>().ok());
                if let Some((_, edit, _)) = item.and_then(|item| ITEMS.get(item)?.as_ref()) {
                    view.state.borrow_mut().table_menu.close();
                    view.edit(|rich| rich.edit_table(*edit));
                }
            } else if menu.is_some() {
                view.state.borrow_mut().table_menu.close();
            }
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::capture(&document(), "keydown", move |event: KeyboardEvent| {
            let Some(view) = weak.upgrade() else { return };
            if view.state.borrow_mut().table_menu.close() && event.key() == "Escape" {
                event.prevent_default();
                event.stop_propagation();
            }
        }));
        let weak = Rc::downgrade(self);
        listeners.push(Listener::new(&self.parent, "scroll", move |_: Event| {
            let Some(view) = weak.upgrade() else { return };
            if let Ok(mut state) = view.state.try_borrow_mut() {
                state.table_menu.close();
            };
        }));
    }
}
