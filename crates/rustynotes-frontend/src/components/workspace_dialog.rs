//! Asks for the name of a workspace, or whether to remove one.

use leptos::html;
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::unsaved_prompt::ModalDialog;
use crate::state::use_app_state;
use crate::workspaces::{self, Ask};

#[component]
pub fn WorkspaceDialog() -> impl IntoView {
    let state = use_app_state();
    let dialog = state.workspaces.dialog;
    move || {
        dialog.get().map(|what| match what {
            Ask::New => view! { <NameDialog id=None /> }.into_any(),
            Ask::Rename(id) => view! { <NameDialog id=Some(id) /> }.into_any(),
            Ask::Remove(id) => view! { <RemoveDialog id /> }.into_any(),
        })
    }
}

/// The name of the workspace with this id, or of a new one.
#[component]
fn NameDialog(id: Option<u32>) -> impl IntoView {
    let state = use_app_state();
    let close = move || state.workspaces.dialog.set(None);
    let input = NodeRef::<html::Input>::new();
    let old = untrack(|| id.map(|id| state.workspaces.name(id)).unwrap_or_default());
    let typed = move || input.get_untracked().map(|input| input.value()).unwrap_or_default();
    let done = move || {
        let name = typed();
        close();
        match id {
            Some(id) => workspaces::rename(&state, id, &name),
            None => workspaces::make_here(&state, &name),
        }
    };
    let on_key = move |event: KeyboardEvent| {
        if event.key() == "Enter" && !event.is_composing() && event.key_code() != 229 {
            event.prevent_default();
            done();
        }
    };
    let (title, hint, action) = match id {
        Some(_) => ("Rename workspace", "Leave it blank to go by the folders in it.", "Rename"),
        None => ("New workspace", "It has its own folders and tabs. Start with the folders that are open now, or choose others.", "Create"),
    };
    // By its folders, if it has no name.
    let placeholder = untrack(|| id.map(|id| workspaces::label(&state, id))).unwrap_or_else(|| "Name".to_owned());
    view! {
        <ModalDialog label=title on_escape=close>
            <div class="workspace-dialog">
                <h2>{title}</h2>
                <input
                    node_ref=input
                    type="text"
                    value=old
                    placeholder=placeholder
                    aria-label="Name of the workspace"
                    autocomplete="off"
                    spellcheck="false"
                    on:keydown=on_key
                />
                <p>{hint}</p>
                <div class="modal-actions">
                    <button class="modal-btn primary" on:click=move |_| done()>{action}</button>
                    {id.is_none().then(|| view! {
                        <button class="modal-btn" on:click=move |_| workspaces::make_elsewhere(&state, typed())>"Choose Folders\u{2026}"</button>
                    })}
                    <button class="modal-btn" on:click=move |_| close()>"Cancel"</button>
                </div>
            </div>
        </ModalDialog>
    }
}

#[component]
fn RemoveDialog(id: u32) -> impl IntoView {
    let state = use_app_state();
    let close = move || state.workspaces.dialog.set(None);
    let name = untrack(|| workspaces::label(&state, id));
    view! {
        <ModalDialog label="Remove workspace" on_escape=close>
            <div class="workspace-dialog">
                <h2>{format!("Remove \u{201c}{name}\u{201d}?")}</h2>
                <p>"Its folders and notes stay where they are. Only its set of tabs is forgotten."</p>
                <div class="modal-actions">
                    <button class="modal-btn primary" on:click=move |_| { close(); workspaces::remove(&state, id); }>"Remove"</button>
                    <button class="modal-btn" on:click=move |_| close()>"Cancel"</button>
                </div>
            </div>
        </ModalDialog>
    }
}
