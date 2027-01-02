//! Modals that protect unsaved work. Rendered by every window that edits a
//! document (main window and single-file windows).

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use crate::save;
use crate::state::{use_app_state, SaveStatus};

/// A modal that takes the keyboard: focus moves to its text box or primary button, Tab
/// stays inside, Escape runs `on_escape`, and closing it gives focus back.
#[component]
pub fn ModalDialog(
    label: &'static str,
    on_escape: impl Fn() + 'static,
    children: Children,
) -> impl IntoView {
    let dialog = NodeRef::<leptos::html::Div>::new();
    let document = || web_sys::window().and_then(|w| w.document());
    let active = move || {
        document()
            .and_then(|d| d.active_element())
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    };

    let previous = StoredValue::new_local(active());
    Effect::new(move |_| {
        let Some(el) = dialog.get() else { return };
        if let Ok(Some(button)) = el.query_selector("input, .modal-btn.primary") {
            if let Some(input) = button.dyn_ref::<web_sys::HtmlInputElement>() {
                input.select();
            }
            let _ = button.unchecked_into::<HtmlElement>().focus();
        }
    });
    on_cleanup(move || {
        previous.with_value(|el| {
            if let Some(el) = el {
                let _ = el.focus();
            }
        });
    });

    let handle_keydown = move |ev: KeyboardEvent| {
        // Nothing typed here may reach the shortcuts of the window behind.
        ev.stop_propagation();
        match ev.key().as_str() {
            "Escape" => {
                ev.prevent_default();
                on_escape();
            }
            "Tab" => {
                let Some(el) = dialog.get_untracked() else { return };
                let Ok(buttons) = el.query_selector_all("input, button") else { return };
                let count = buttons.length();
                if count == 0 {
                    return;
                }
                ev.prevent_default();
                let current = active();
                let index = (0..count)
                    .find(|i| buttons.item(*i).as_ref() == current.as_ref().map(|c| c.as_ref()))
                    .unwrap_or(0);
                let next = if ev.shift_key() { index + count - 1 } else { index + 1 } % count;
                if let Some(button) = buttons.item(next) {
                    let _ = button.unchecked_into::<HtmlElement>().focus();
                }
            }
            _ => {}
        }
    };

    view! {
        <div class="modal-overlay" on:keydown=handle_keydown>
            <div
                class="modal-dialog"
                role="alertdialog"
                aria-modal="true"
                aria-label=label
                tabindex="-1"
                node_ref=dialog
            >
                {children()}
            </div>
        </div>
    }
}

#[component]
pub fn UnsavedPrompt() -> impl IntoView {
    let state = use_app_state();

    let save_first = move |_| {
        if let Some(action) = state.pending_action.get_untracked() {
            state.pending_action.set(None);
            leptos::task::spawn_local(async move {
                save::save_then_run(&state, action).await;
            });
        }
    };
    let discard = move |_| {
        if let Some(action) = state.pending_action.get_untracked() {
            state.pending_action.set(None);
            save::run_action(&state, action);
        }
    };
    let cancel = move || {
        state.pending_action.set(None);
        save::cancel_exit();
    };

    let overwrite = move |_| {
        leptos::task::spawn_local(async move {
            save::overwrite_disk_version(&state).await;
        });
    };
    let review = move |_| {
        state.show_conflict_prompt.set(false);
        crate::review::open(&state);
    };
    let reload = move |_| save::reload_disk_version(&state);
    let keep_editing = move || state.show_conflict_prompt.set(false);

    let save_error = move || match state.save_status.get() {
        SaveStatus::Error(message) => message,
        _ => String::new(),
    };

    view! {
        <Show when=move || state.pending_action.get().is_some()>
            <ModalDialog label="Unsaved changes" on_escape=cancel>
                <p>"You have unsaved changes"</p>
                <Show when=move || matches!(state.save_status.get(), SaveStatus::Error(_))>
                    <p>{save_error}</p>
                </Show>
                <div class="modal-actions">
                    <button class="modal-btn primary" on:click=save_first>"Save"</button>
                    <button class="modal-btn" on:click=discard>"Discard"</button>
                    <button class="modal-btn" on:click=move |_| cancel()>"Cancel"</button>
                </div>
            </ModalDialog>
        </Show>
        <Show when=move || state.show_conflict_prompt.get()>
            <ModalDialog label="File changed on disk" on_escape=keep_editing>
                <p>"This file was changed by another program. Your edits are not saved yet."</p>
                <div class="modal-actions">
                    <button class="modal-btn primary" on:click=review>"Review Changes"</button>
                    <button class="modal-btn" on:click=move |_| keep_editing()>"Keep Editing"</button>
                    <button class="modal-btn" on:click=overwrite>"Overwrite"</button>
                    <button class="modal-btn" on:click=reload>"Discard Edits"</button>
                </div>
            </ModalDialog>
        </Show>
    }
}
