//! What another app shared, to look over and save. See `share.rs`.

use leptos::prelude::*;
use rustynotes_common::CaptureInfo;

use super::capture_picker::CapturePicker;
use super::capture_window::ClipCard;
use crate::state::use_app_state;
use crate::{daily, share, tauri_ipc};

#[component]
pub fn ShareView() -> impl IntoView {
    let state = use_app_state();
    let own = state.share;
    let info = RwSignal::new(CaptureInfo::default());
    leptos::task::spawn_local(async move {
        // Only the picker needs it.
        if let Ok(now) = tauri_ipc::capture_info(&daily::now()).await {
            info.try_set(now);
        }
    });
    view! {
        <section class="capture share-view" aria-label="Shared with RustyNotes">
            <Show
                when=move || own.is_picking.get()
                fallback=move || view! {
                    <div class="share-page">
                        <textarea
                            class="capture-text"
                            aria-label="Note to save"
                            placeholder="Add a note, or just save it"
                            readonly=own.saving
                            prop:value=own.text
                            on:input=move |event| own.write(event_target_value(&event))
                        />
                        <ul class="capture-clips" aria-label="What comes along">
                            <For each=move || own.clips.get() key=|clip| format!("{clip:?}") let:clip>
                                <ClipCard clip=clip leave_out=Callback::new(move |clip| own.leave_out(&clip)) />
                            </For>
                        </ul>
                    </div>
                }
            >
                <CapturePicker
                    info=info
                    error=own.error
                    choose=Callback::new(move |to| share::save(&state, Some(to)))
                    cancel=Callback::new(move |()| own.is_picking.set(false))
                />
            </Show>
            <p class="capture-error" role="alert">{own.error}</p>
            <Show when=move || !own.is_picking.get()>
                <div class="modal-actions">
                    <button class="modal-btn" disabled=move || own.is_blank() || own.saving.get() on:click=move |_| {
                        own.error.set(String::new());
                        own.is_picking.set(true);
                    }>"Save to\u{2026}"</button>
                    <button class="modal-btn primary" disabled=move || own.is_blank() || own.saving.get() on:click=move |_| share::save(&state, None)>
                        "Save to inbox"
                    </button>
                </div>
            </Show>
        </section>
    }
}
