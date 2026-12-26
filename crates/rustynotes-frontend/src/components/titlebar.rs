use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::tauri_ipc;

/// The bar across the top of a window without a toolbar. macOS draws the window
/// buttons over it.
#[component]
pub fn TitleBar() -> impl IntoView {
    let handle_drag = move |ev: web_sys::MouseEvent| {
        // Only start drag on left-click, not on button clicks
        if ev.button() == 0 && !tauri_ipc::is_on_button(&ev) {
            tauri_ipc::start_dragging();
        }
    };

    let handle_dblclick = move |ev: web_sys::MouseEvent| {
        if !tauri_ipc::is_on_button(&ev) {
            tauri_ipc::toggle_maximize_current_window();
        }
    };

    view! {
        <div
            class="custom-titlebar"
            on:mousedown=handle_drag
            on:dblclick=handle_dblclick
        />
    }
}
