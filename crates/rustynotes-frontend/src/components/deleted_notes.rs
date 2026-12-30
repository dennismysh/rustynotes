//! The notes that were deleted lately, to put back.

use js_sys::Date;
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::DeletedNote;

use super::history_view::{clock, day};
use crate::export::notice;
use crate::state::use_app_state;
use crate::{folders, inbox, tauri_ipc};

#[component]
pub fn DeletedNotes() -> impl IntoView {
    let state = use_app_state();
    let notes: RwSignal<Option<Vec<DeletedNote>>> = RwSignal::new(None);
    let look = move || {
        spawn_local(async move {
            match tauri_ipc::deleted_notes().await {
                Ok(found) => {
                    notes.try_set(Some(found));
                }
                Err(e) => state.notice.set(Some(notice(&e, ""))),
            }
        });
    };
    look();
    let put_back = move |time: u64| {
        spawn_local(async move {
            let folders = untrack(|| state.folder_paths());
            let text = match tauri_ipc::put_back_note(time, &folders).await {
                Ok(path) => {
                    folders::load(&state).await;
                    notice(&format!("{} is back", inbox::note_name(&path)), "")
                }
                Err(e) => notice(&e, ""),
            };
            state.notice.set(Some(text));
            look();
        });
    };
    let row = move |note: DeletedNote| {
        let date = Date::new(&(note.time as f64).into());
        view! {
            <li class="deleted-note">
                <div>
                    <div class="deleted-note-name">{note.name}</div>
                    <div class="deleted-note-time">{format!("{}, {}", day(&date), clock(&date))}</div>
                </div>
                <button class="review-button" on:click=move |_| put_back(note.time)>"Put back"</button>
            </li>
        }
    };
    view! {
        <section class="deleted-notes" aria-label="Recently deleted">
            <p class="review-hint">
                {move || match notes.with(|notes| notes.as_ref().map(Vec::len)) {
                    None => "",
                    Some(0) => "Nothing was deleted in the last 30 days.",
                    Some(_) => "Notes stay here for 30 days, and are then gone for good.",
                }}
            </p>
            <ul>{move || notes.get().unwrap_or_default().into_iter().map(row).collect_view()}</ul>
        </section>
    }
}
