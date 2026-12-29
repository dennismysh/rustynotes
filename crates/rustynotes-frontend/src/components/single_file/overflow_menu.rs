use leptos::prelude::*;
use wasm_bindgen::JsCast;
use rustynotes_common::EditorMode;

use crate::components::export_menu::ExportItems;
use crate::components::icon::{Icon, IconName};
use crate::components::note_panel;
use crate::history;
use crate::state::use_app_state;
use crate::tauri_ipc;

// ---------------------------------------------------------------------------
// OverflowMenu component
// ---------------------------------------------------------------------------

#[component]
pub fn OverflowMenu() -> impl IntoView {
    let open = RwSignal::new(false);

    let state = use_app_state();
    let editor_mode = state.editor_mode;
    let active_file_path = state.active_file_path;

    let toggle_menu = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.update(|v| *v = !*v);
    };

    // Close menu when clicking outside.
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        let handler = wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(move |_: web_sys::Event| {
            open.set(false);
        });
        if let Some(window) = web_sys::window() {
            let _ = window.add_event_listener_with_callback_and_bool(
                "click",
                handler.as_ref().unchecked_ref(),
                false,
            );
        }
        handler.forget();
    });

    // ---- item handlers ----

    let handle_source_mode = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.set(false);
        editor_mode.update(|m| {
            *m = if *m == EditorMode::Source {
                EditorMode::Wysiwyg
            } else {
                EditorMode::Source
            };
        });
    };

    let handle_outline = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.set(false);
        note_panel::toggle(&state);
    };

    let handle_history = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.set(false);
        history::toggle(&state);
    };

    let handle_open_in_folder = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.set(false);
        let path = active_file_path.get_untracked();
        if let Some(p) = path {
            leptos::task::spawn_local(async move {
                let _ = tauri_ipc::open_folder_in_window(&p).await;
            });
        }
    };

    let handle_settings = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        open.set(false);
        leptos::task::spawn_local(async move {
            if let Err(e) = tauri_ipc::open_settings().await {
                web_sys::console::error_1(&format!("open_settings failed: {e}").into());
            }
        });
    };

    view! {
        <div class="overflow-menu-wrapper">
            <button
                class="slim-titlebar-overflow"
                aria-label="More"
                title="More"
                on:click=toggle_menu
            >
                <Icon name=IconName::Ellipsis />
            </button>
            <Show when=move || open.get()>
                <div class="overflow-menu" on:click=|ev: web_sys::MouseEvent| ev.stop_propagation()>
                    <button class="overflow-item" on:click=handle_source_mode>
                        {move || if editor_mode.get() == EditorMode::Source {
                            "Switch to Rich mode"
                        } else {
                            "Switch to Source mode"
                        }}
                    </button>
                    <button class="overflow-item" on:click=handle_outline>
                        {move || if state.note_panel.get() { "Hide outline" } else { "Show outline" }}
                        <span class="overflow-keys">{note_panel::shortcut()}</span>
                    </button>
                    <button class="overflow-item" on:click=handle_history>
                        "Version history"
                        <span class="overflow-keys">{history::shortcut()}</span>
                    </button>
                    <button class="overflow-item" on:click=handle_open_in_folder>
                        "Open in folder window"
                    </button>
                    <div class="overflow-sep" />
                    <button class="overflow-item" on:click=handle_settings>
                        "Settings\u{2026}"
                    </button>
                    <div class="overflow-sep" />
                    <ExportItems open=open />
                </div>
            </Show>
        </div>
    }
}
