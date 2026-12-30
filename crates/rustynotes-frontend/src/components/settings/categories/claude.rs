//! Claude settings panel: the folders it may read, and connecting its apps.

use leptos::prelude::*;
use rustynotes_common::{ClaudeApp, ClaudeInfo};

use crate::capture::short_path;
use crate::components::settings::shared::{SettingRow, SettingToggle};
use crate::tauri_ipc;

#[component]
pub fn ClaudeSettings() -> impl IntoView {
    let info = RwSignal::new(Option::<ClaudeInfo>::None);
    let error = RwSignal::new(String::new());
    // It was connected or disconnected just now.
    let changed = RwSignal::new(false);
    let copied = RwSignal::new(false);

    let load = move || {
        leptos::task::spawn_local(async move {
            match tauri_ipc::claude_info().await {
                Ok(now) => info.set(Some(now)),
                Err(e) => error.set(e),
            }
        });
    };
    Effect::new(move |_| load());
    // The Claude app keeps its own settings, and may have changed them.
    let back = window_event_listener(leptos::ev::focus, move |_| load());
    on_cleanup(move || back.remove());

    let allow = move |folder: String, on: bool| {
        leptos::task::spawn_local(async move {
            error.set(tauri_ipc::allow_claude(&folder, on).await.err().unwrap_or_default());
            load();
        });
    };
    let add = move |_| {
        leptos::task::spawn_local(async move {
            match tauri_ipc::open_folder_dialog(false).await {
                Ok(paths) => paths.into_iter().for_each(|path| allow(path, true)),
                Err(e) => error.set(e),
            }
        });
    };
    let connect = move |on: bool| {
        leptos::task::spawn_local(async move {
            let result = tauri_ipc::connect_claude(on).await;
            changed.set(result.is_ok());
            error.set(result.err().unwrap_or_default());
            load();
        });
    };
    let copy = move |_| {
        let Some(command) = info.with_untracked(|info| info.as_ref().map(|info| info.command.clone())) else { return };
        leptos::task::spawn_local(async move {
            let result = tauri_ipc::copy_text(&command).await;
            copied.set(result.is_ok());
            error.set(result.err().unwrap_or_default());
        });
    };

    let folders = Memo::new(move |_| info.with(|info| info.as_ref().map(|info| info.folders.clone()).unwrap_or_default()));
    let app = Memo::new(move |_| info.with(|info| info.as_ref().map(|info| info.app).unwrap_or_default()));
    let inbox = move || info.with(|info| info.as_ref().and_then(|info| info.inbox.clone()));
    let problem = move || {
        let error = error.get();
        if error.is_empty() { info.with(|info| info.as_ref().and_then(|info| info.problem.clone())).unwrap_or_default() } else { error }
    };
    let app_hint = move || match (app.get(), changed.get()) {
        (ClaudeApp::Missing, _) => "Install the Claude app for Mac to use your notes in it",
        (ClaudeApp::Elsewhere, _) => "It is connected to another copy of RustyNotes. Connect it to this one",
        (_, true) => "Quit the Claude app and open it again to finish",
        (ClaudeApp::Off, _) => "Works in Chat, Cowork and Code on this computer",
        (ClaudeApp::On, _) => "Connected. Ask Claude to search your notes, or to add something to your inbox",
    };

    view! {
        <div class="settings-category">
            <h2 class="settings-category-title">"Claude"</h2>
            <p class="settings-category-subtitle">
                "Let Claude search the folders you choose and add to your inbox. It can't change or delete your notes. What it reads becomes part of your chat with it"
            </p>

            <h3 class="settings-heading">"Folders Claude can read"</h3>
            <For each=move || folders.get() key=|folder| folder.clone() let:folder>
                <div class="setting-row">
                    <div class="setting-info">
                        <div class="setting-label">{short_path(&folder.0)}</div>
                        <div class="setting-description claude-folder">{folder.0.clone()}</div>
                    </div>
                    <div class="setting-control">
                        <SettingToggle
                            checked=Signal::stored(folder.1)
                            on_change={
                                let path = folder.0.clone();
                                move |on| allow(path.clone(), on)
                            }
                        />
                    </div>
                </div>
            </For>
            <SettingRow label="Another folder" description="Such as one inside your notes, to share only that">
                <button class="setting-btn" on:click=add>"Add\u{2026}"</button>
            </SettingRow>

            <h3 class="settings-heading">"Connect"</h3>
            <div class="setting-row">
                <div class="setting-info">
                    <div class="setting-label">"Claude app"</div>
                    <div class="setting-description" role="status">{app_hint}</div>
                </div>
                <div class="setting-control">
                    <Show when=move || matches!(app.get(), ClaudeApp::Off | ClaudeApp::Elsewhere)>
                        <button class="setting-btn" on:click=move |_| connect(true)>"Connect"</button>
                    </Show>
                    <Show when=move || matches!(app.get(), ClaudeApp::On | ClaudeApp::Elsewhere)>
                        <button class="setting-btn" on:click=move |_| connect(false)>"Disconnect"</button>
                    </Show>
                </div>
            </div>
            <SettingRow label="Claude Code in a terminal" description="Copy a command that connects it, and run it once">
                <button class="setting-btn" on:click=copy>{move || if copied.get() { "Copied" } else { "Copy command" }}</button>
            </SettingRow>
            <SettingRow label="Inbox" description="What Claude adds goes here, marked as from Claude, until you file it">
                <span class="setting-value capture-note" title=inbox>
                    {move || inbox().as_deref().map(short_path).unwrap_or_else(|| "No folder opened yet".into())}
                </span>
            </SettingRow>

            <div class="setting-check-result" role="alert">{problem}</div>
        </div>
    }
}
