//! Modals that protect unsaved work. Rendered by every window that edits a
//! document (main window and single-file windows).

use leptos::prelude::*;

use crate::save;
use crate::state::{use_app_state, SaveStatus};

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
    let cancel = move |_| {
        state.pending_action.set(None);
        save::cancel_exit();
    };

    let overwrite = move |_| {
        leptos::task::spawn_local(async move {
            save::overwrite_disk_version(&state).await;
        });
    };
    let reload = move |_| save::reload_disk_version(&state);
    let keep_editing = move |_| state.show_conflict_prompt.set(false);

    let save_error = move || match state.save_status.get() {
        SaveStatus::Error(message) => message,
        _ => String::new(),
    };

    view! {
        <Show when=move || state.pending_action.get().is_some()>
            <div class="modal-overlay">
                <div class="modal-dialog">
                    <p>"You have unsaved changes"</p>
                    <Show when=move || matches!(state.save_status.get(), SaveStatus::Error(_))>
                        <p>{save_error}</p>
                    </Show>
                    <div class="modal-actions">
                        <button class="modal-btn primary" on:click=save_first>"Save"</button>
                        <button class="modal-btn" on:click=discard>"Discard"</button>
                        <button class="modal-btn" on:click=cancel>"Cancel"</button>
                    </div>
                </div>
            </div>
        </Show>
        <Show when=move || state.show_conflict_prompt.get()>
            <div class="modal-overlay">
                <div class="modal-dialog">
                    <p>"This file was changed by another program. Your edits are not saved yet."</p>
                    <div class="modal-actions">
                        <button class="modal-btn primary" on:click=keep_editing>"Keep Editing"</button>
                        <button class="modal-btn" on:click=overwrite>"Overwrite"</button>
                        <button class="modal-btn" on:click=reload>"Discard Edits"</button>
                    </div>
                </div>
            </div>
        </Show>
    }
}
