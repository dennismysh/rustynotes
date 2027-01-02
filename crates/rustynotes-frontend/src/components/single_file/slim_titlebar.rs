use leptos::prelude::*;

use crate::components::format_menu::FormatMenu;
use crate::components::save_indicator::SaveIndicator;
use crate::tauri_ipc;
use super::overflow_menu::OverflowMenu;

#[component]
pub fn SlimTitleBar() -> impl IntoView {
    let handle_drag = move |ev: web_sys::MouseEvent| {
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
        <div class="slim-titlebar" on:mousedown=handle_drag on:dblclick=handle_dblclick>
            <SaveIndicator />
            <div class="spacer" />
            <FormatMenu />
            <OverflowMenu />
        </div>
    }
}
