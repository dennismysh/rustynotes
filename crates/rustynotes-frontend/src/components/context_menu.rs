//! The menu that a right click opens where the mouse is.

use std::rc::Rc;

use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent, MouseEvent};

use crate::export::count;
use crate::phone::is_phone;
use crate::save;
use crate::state::{use_app_state, AppState};
use crate::tabs::folder_name;
use crate::tauri_ipc::is_mac;

#[derive(Clone)]
pub struct Item {
    label: String,
    keys: &'static str,
    run: Rc<dyn Fn(&AppState)>,
}

pub fn item(label: impl Into<String>, keys: &'static str, run: impl Fn(&AppState) + 'static) -> Item {
    Item { label: label.into(), keys, run: Rc::new(run) }
}

#[derive(Clone)]
pub struct ContextMenu {
    x: i32,
    y: i32,
    items: Vec<Item>,
}

/// As in base.css, in pixels.
const ITEM_HEIGHT: usize = 30;

pub fn show(state: &AppState, event: &MouseEvent, items: Vec<Item>) {
    event.prevent_default();
    event.stop_propagation();
    state.context_menu.set(Some(ContextMenu { x: event.client_x(), y: event.client_y(), items }));
}

/// The menu of a note or folder in a file list.
pub fn note_menu(state: &AppState, event: &MouseEvent, path: &str, is_dir: bool) {
    // There a long press does this, and there are no tabs.
    if is_phone() {
        return;
    }
    let keys = if is_mac() { "\u{2318} click" } else { "Ctrl+click" };
    let own = path.to_owned();
    let items = if is_dir {
        let notes = untrack(|| state.notes_in(path).len());
        if notes == 0 {
            event.prevent_default();
            return;
        }
        let label = if notes == 1 { "Open Its Note in a New Tab".to_owned() } else { format!("Open All {} in Tabs", count(notes, "Note")) };
        vec![item(label, keys, move |state| save::open_folder(state, own.clone()))]
    } else {
        vec![item("Open in New Tab", keys, move |state| save::open_in_new_tab(state, own.clone()))]
    };
    show(state, event, items);
}

/// The item that opens the other notes beside this one.
pub fn folder_item(folder: String) -> Item {
    item(format!("Open All Notes in {}", folder_name(&folder)), "", move |state| save::open_folder(state, folder.clone()))
}

#[component]
pub fn ContextMenuView() -> impl IntoView {
    let state = use_app_state();
    let menu = state.context_menu;
    let list: NodeRef<Div> = NodeRef::new();
    let focused_before: StoredValue<Option<HtmlElement>, LocalStorage> = StoredValue::new_local(None);

    let close = move || {
        if menu.with_untracked(Option::is_none) {
            return;
        }
        menu.set(None);
        if let Some(element) = focused_before.try_update_value(Option::take).flatten() {
            let _ = element.focus();
        }
    };
    Effect::new(move |_| {
        if let (true, Some(list)) = (menu.with(Option::is_some), list.get()) {
            let active = document().active_element().and_then(|element| element.dyn_into::<HtmlElement>().ok());
            if active.as_ref().is_some_and(|active| !list.contains(Some(active))) {
                focused_before.set_value(active);
            }
            let _ = list.focus();
        }
    });
    let on_blur = window_event_listener(leptos::ev::blur, move |_| close());
    let on_resize = window_event_listener(leptos::ev::resize, move |_| close());
    on_cleanup(move || {
        on_blur.remove();
        on_resize.remove();
    });

    let on_key = move |event: KeyboardEvent| {
        event.stop_propagation();
        let Some(list) = list.get_untracked() else { return };
        let active = document().active_element();
        let at = active.filter(|active| list.contains(Some(active)) && !active.is_same_node(Some(&list)));
        let to = match event.key().as_str() {
            "Escape" | "Tab" => {
                event.prevent_default();
                close();
                return;
            }
            "ArrowDown" => at.and_then(|at| at.next_element_sibling()).or_else(|| list.first_element_child()),
            "ArrowUp" => at.and_then(|at| at.previous_element_sibling()).or_else(|| list.last_element_child()),
            // Return presses the button.
            _ => return,
        };
        event.prevent_default();
        if let Some(to) = to.and_then(|to| to.dyn_into::<HtmlElement>().ok()) {
            let _ = to.focus();
        }
    };

    view! {
        {move || menu.get().map(|ContextMenu { x, y, items }| {
            let height = items.len() * ITEM_HEIGHT + 20;
            let draw = |Item { label, keys, run }: Item| view! {
                <button
                    class="overflow-item"
                    role="menuitem"
                    on:click=move |_| {
                        close();
                        run(&state);
                    }
                >
                    {label}
                    <span class="overflow-keys" aria-hidden="true">{keys}</span>
                </button>
            };
            view! {
                <div
                    class="context-menu-overlay"
                    on:mousedown=move |event| { event.prevent_default(); close() }
                    on:contextmenu=move |event| { event.prevent_default(); close() }
                />
                <div
                    class="overflow-menu context-menu"
                    role="menu"
                    tabindex="-1"
                    node_ref=list
                    style:left=format!("min({x}px, calc(100vw - 280px))")
                    style:top=format!("min({y}px, calc(100vh - {height}px))")
                    on:contextmenu=|event| event.prevent_default()
                    on:keydown=on_key
                >
                    {items.into_iter().map(draw).collect_view()}
                </div>
            }
        })}
    }
}
