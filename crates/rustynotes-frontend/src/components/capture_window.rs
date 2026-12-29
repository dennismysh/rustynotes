//! The small window that quick capture opens over any app. What is typed goes
//! at the end of a note.

use gloo_storage::{LocalStorage as Stored, Storage};
use leptos::html;
use leptos::prelude::*;
use rustynotes_common::CaptureInfo;
use web_sys::KeyboardEvent;

use crate::capture::short_path;
use crate::tauri_ipc;

/// Holds what wasn't saved yet, also when the app quits.
const DRAFT: &str = "rustynotes:capture";

/// The date and time here, as in `2026-12-29 15:06`.
fn now() -> String {
    let now = js_sys::Date::new_0();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date(),
        now.get_hours(),
        now.get_minutes(),
    )
}

#[component]
pub fn CaptureWindow() -> impl IntoView {
    let text = RwSignal::new(Stored::get::<String>(DRAFT).unwrap_or_default());
    let info = RwSignal::new(CaptureInfo::default());
    let error = RwSignal::new(String::new());
    let saving = RwSignal::new(false);
    let field = NodeRef::<html::Textarea>::new();

    let look = move || {
        leptos::task::spawn_local(async move {
            match tauri_ipc::capture_info().await {
                Ok(now) => info.set(now),
                Err(e) => error.set(e),
            }
        });
    };

    let write = move |now: String| {
        let _ = Stored::set(DRAFT, &now);
        text.set(now);
    };

    let save = move || {
        let note = text.get_untracked();
        if saving.get_untracked() {
            return;
        }
        if note.trim().is_empty() {
            tauri_ipc::hide_capture();
            return;
        }
        saving.set(true);
        leptos::task::spawn_local(async move {
            match tauri_ipc::save_capture(&note, &now()).await {
                Ok(()) => {
                    write(String::new());
                    error.set(String::new());
                    tauri_ipc::hide_capture();
                }
                Err(e) => {
                    error.set(e);
                    look();
                }
            }
            saving.set(false);
        });
    };

    tauri_ipc::listen_window_event("capture-shown", move || {
        error.set(String::new());
        look();
        if let Some(field) = field.get_untracked() {
            let _ = field.focus();
        }
    });
    tauri_ipc::listen_config_changed(move |config| {
        crate::theme::apply_config(&config);
        look();
    });

    // Show the window once it has its theme.
    Effect::new(move |_| {
        leptos::task::spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(config) => crate::theme::apply_config(&config),
                Err(e) => web_sys::console::error_1(&format!("get_config: {e}").into()),
            }
            tauri_ipc::capture_ready();
        });
    });

    let on_key = move |ev: KeyboardEvent| {
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        match ev.key().as_str() {
            "Escape" => {
                ev.prevent_default();
                tauri_ipc::hide_capture();
            }
            "Enter" if !ev.shift_key() && !ev.alt_key() => {
                ev.prevent_default();
                if !ev.repeat() {
                    save();
                }
            }
            _ => {}
        }
    };

    let place = move || info.with(|info| info.note.as_deref().map(short_path));

    view! {
        <div class="capture" on:keydown=on_key>
            // On a Mac, the window can be dragged here.
            <div class="capture-head">
                <span>"Quick capture"</span>
                <span class="capture-place" title=move || info.with(|info| info.note.clone())>{place}</span>
            </div>
            <textarea
                node_ref=field
                class="capture-text"
                aria-label="Note to save"
                placeholder="What's on your mind?"
                readonly=saving
                prop:value=text
                on:input=move |ev| write(event_target_value(&ev))
            />
            <div class="capture-foot">
                <Show
                    when=move || info.with(|info| info.note.is_some())
                    fallback=move || view! {
                        <button class="setting-btn" on:click=move |_| tauri_ipc::open_capture_settings()>
                            "Choose where to save"
                        </button>
                    }
                >
                    <span class="capture-error" role="alert">{error}</span>
                </Show>
                <span class="capture-keys"><kbd>"⇧↩"</kbd>" New line"</span>
                <span class="capture-keys"><kbd>"Esc"</kbd>" Close"</span>
                <button class="modal-btn primary" disabled=saving on:click=move |_| save()>"Save ↩"</button>
            </div>
        </div>
    }
}
