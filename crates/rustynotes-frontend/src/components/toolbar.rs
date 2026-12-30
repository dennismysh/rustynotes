use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::KeyboardEvent;

use rustynotes_common::EditorMode;

use crate::components::context_tray::ContextToggle;
use crate::components::export_menu::ExportButton;
use crate::components::folder_menu::FolderButton;
use crate::components::history_view::HistoryToggle;
use crate::components::icon::{Icon, IconName};
use crate::components::inbox_view::InboxToggle;
use crate::components::navigation::panel::PanelToggle;
use crate::components::note_panel::NotePanelToggle;
use crate::components::task_list::TasksToggle;
use crate::state::{use_app_state, SaveStatus};
use crate::tauri_ipc;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Sleep for `ms` milliseconds (WASM-compatible).
async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = JsFuture::from(promise).await;
}

/// Reset "Saved" status back to Idle after 1.5s
pub fn forget_saved(save_status: RwSignal<SaveStatus>) {
    Effect::new(move |_| {
        if save_status.get() == SaveStatus::Saved {
            leptos::task::spawn_local(async move {
                sleep_ms(1500).await;
                // Only reset if still in Saved state
                if save_status.get_untracked() == SaveStatus::Saved {
                    save_status.set(SaveStatus::Idle);
                }
            });
        }
    });
}

// ---------------------------------------------------------------------------
// Toolbar component
// ---------------------------------------------------------------------------

#[component]
pub fn Toolbar() -> impl IntoView {
    let state = use_app_state();

    // Update banner state
    let update_version = RwSignal::new(Option::<String>::None);
    let update_status = RwSignal::new(String::from("idle"));
    let update_error_msg = RwSignal::new(Option::<String>::None);

    // Listen for update status events
    tauri_ipc::listen_update_status(move |json| {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json) {
            if let Some(status) = parsed.get("status") {
                if let Some(s) = status.as_str() {
                    update_status.set(s.to_lowercase());
                    if s != "Error" {
                        update_error_msg.set(None);
                    }
                } else if let Some(obj) = status.as_object() {
                    if let Some(v) = obj.get("Available").and_then(|v| v.get("version")).and_then(|v| v.as_str()) {
                        update_version.set(Some(v.to_string()));
                        update_status.set("available".to_string());
                        update_error_msg.set(None);
                    } else if let Some(msg) = obj.get("Error").and_then(|v| v.as_str()) {
                        update_error_msg.set(Some(msg.to_string()));
                        update_status.set("error".to_string());
                    }
                }
            }
        }
    });

    let handle_update_click = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        leptos::task::spawn_local(async move {
            let _ = tauri_ipc::apply_update_cmd().await;
        });
    };

    let handle_restart_click = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        leptos::task::spawn_local(async move {
            let _ = tauri_ipc::restart_after_update_cmd().await;
        });
    };

    let handle_dismiss_update = move |ev: web_sys::MouseEvent| {
        ev.stop_propagation();
        update_version.set(None);
        update_status.set("idle".to_string());
        leptos::task::spawn_local(async move {
            let _ = tauri_ipc::dismiss_update_cmd().await;
        });
    };

    // Pull out the signals we need — RwSignal is Copy so these are cheap.
    let show_search = state.show_search;
    let save_status = state.save_status;
    let editor_mode = state.editor_mode;

    // ---- handlers ----

    let handle_search_toggle = move |_| {
        if show_search.get_untracked() {
            show_search.set(false);
        } else {
            crate::save::open_file_filter(&state);
        }
    };

    let handle_settings = move |_| {
        leptos::task::spawn_local(async move {
            if let Err(e) = tauri_ipc::open_settings().await {
                web_sys::console::error_1(&format!("open_settings failed: {e}").into());
            }
        });
    };

    // ---- Cmd+, keyboard shortcut (app-lifetime) ----

    let is_mac = tauri_ipc::is_mac();

    // Register the global keydown listener once on mount.
    Effect::new(move |_| {
        let handler = Closure::<dyn Fn(web_sys::Event)>::new(move |ev: web_sys::Event| {
            if let Ok(ke) = ev.dyn_into::<KeyboardEvent>() {
                let modifier = if is_mac { ke.meta_key() } else { ke.ctrl_key() };
                if modifier && ke.key() == "," {
                    ke.prevent_default();
                    leptos::task::spawn_local(async move {
                        if let Err(e) = tauri_ipc::open_settings().await {
                            web_sys::console::error_1(
                                &format!("open_settings failed: {e}").into(),
                            );
                        }
                    });
                }
            }
        });

        if let Some(window) = web_sys::window() {
            let _ = window.add_event_listener_with_callback(
                "keydown",
                handler.as_ref().unchecked_ref(),
            );
        }

        // Leak intentionally — this is an app-lifetime listener.
        handler.forget();
    });

    forget_saved(save_status);

    // ---- search shortcut label ----

    let search_shortcut = if is_mac {
        "\u{2318}K"
    } else {
        "Ctrl+K"
    };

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
        <div class="toolbar" on:mousedown=handle_drag on:dblclick=handle_dblclick>
            <div class="toolbar-group">
                <PanelToggle shortcut=if is_mac { "\u{2318}\\" } else { "Ctrl+\\" } />
                <FolderButton />
                // Update banner
                <Show when=move || {
                    let s = update_status.get();
                    s != "idle" && s != "checking"
                }>
                    <div class="update-banner" class:error=move || update_status.get() == "error">
                        {move || {
                            let s = update_status.get();
                            match s.as_str() {
                                "available" => {
                                    let v = update_version.get().unwrap_or_default();
                                    view! {
                                        <span class="update-text">{format!("v{v} available")}</span>
                                        <button class="update-btn" on:click=handle_update_click>"Update"</button>
                                        <button class="update-dismiss" on:click=handle_dismiss_update aria-label="Dismiss update"><Icon name=IconName::Close /></button>
                                    }.into_any()
                                }
                                "downloading" => {
                                    view! { <span class="update-text">"Downloading..."</span> }.into_any()
                                }
                                "installing" => {
                                    view! { <span class="update-text">"Installing..."</span> }.into_any()
                                }
                                "ready" => {
                                    view! {
                                        <span class="update-text">"Update ready"</span>
                                        <button class="update-btn" on:click=handle_restart_click>"Restart"</button>
                                    }.into_any()
                                }
                                "error" => {
                                    let msg = update_error_msg.get().unwrap_or_else(|| "Update failed".to_string());
                                    view! { <span class="update-text">{msg}</span> }.into_any()
                                }
                                _ => view! { <span /> }.into_any()
                            }
                        }}
                    </div>
                </Show>
            </div>
            <crate::components::save_indicator::SaveIndicator />
            <div class="toolbar-group end">
                <div class="mode-switcher">
                    <button
                        class:active=move || editor_mode.get() == EditorMode::Source
                        on:click=move |_| editor_mode.set(EditorMode::Source)
                        title="Source (\u{2318}1)"
                    >
                        "Source"
                    </button>
                    <button
                        class:active=move || editor_mode.get() == EditorMode::Wysiwyg
                        on:click=move |_| editor_mode.set(EditorMode::Wysiwyg)
                        title="Rich Text (\u{2318}2)"
                    >
                        "Rich"
                    </button>
                    <button
                        class:active=move || editor_mode.get() == EditorMode::Split
                        on:click=move |_| editor_mode.set(EditorMode::Split)
                        title="Split View (\u{2318}3)"
                    >
                        "Split"
                    </button>
                    <button
                        class:active=move || editor_mode.get() == EditorMode::Preview
                        on:click=move |_| editor_mode.set(EditorMode::Preview)
                        title="Preview (\u{2318}4)"
                    >
                        "Preview"
                    </button>
                </div>
                <button
                    class="toolbar-icon-btn"
                    class:active=move || show_search.get()
                    on:click=handle_search_toggle
                    title=format!("Search notes and commands ({search_shortcut})")
                    aria-label="Search notes and commands"
                >
                    <Icon name=IconName::Search />
                </button>
                <button
                    class="toolbar-icon-btn daily-button"
                    prop:disabled=move || !state.has_folder()
                    on:click=move |_| crate::daily::open(&state)
                    title=format!("Today's note ({})", crate::daily::shortcut())
                    aria-label="Today's note"
                >
                    <Icon name=IconName::Calendar />
                </button>
                <HistoryToggle />
                <NotePanelToggle />
                <TasksToggle />
                <InboxToggle />
                <ContextToggle />
                <ExportButton />
                <button
                    class="toolbar-icon-btn"
                    on:click=handle_settings
                    title="Settings"
                    aria-label="Settings"
                >
                    <Icon name=IconName::Settings />
                </button>
            </div>
        </div>
    }
}
