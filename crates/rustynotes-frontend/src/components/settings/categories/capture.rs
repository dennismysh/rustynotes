//! Quick capture settings panel: its shortcut, and the note it saves to.

use leptos::prelude::*;
use rustynotes_common::{default_capture_shortcut, AppConfig, CaptureInfo};
use web_sys::KeyboardEvent;

use crate::capture::{short_path, shortcut, symbols, Modifiers};
use crate::components::settings::shared::{SettingRow, SettingToggle};
use crate::tauri_ipc;

#[component]
pub fn CaptureSettings() -> impl IntoView {
    let config = RwSignal::new(Option::<AppConfig>::None);
    let info = RwSignal::new(CaptureInfo::default());
    let recording = RwSignal::new(false);
    let error = RwSignal::new(String::new());

    let load = move || {
        leptos::task::spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(c) => config.set(Some(c)),
                Err(e) => error.set(e),
            }
            if let Ok(now) = tauri_ipc::capture_info().await {
                info.set(now);
            }
        });
    };
    Effect::new(move |_| load());

    let use_shortcut = move |keys: String| {
        leptos::task::spawn_local(async move {
            let result = tauri_ipc::set_capture_shortcut(&keys).await;
            error.set(result.err().unwrap_or_default());
            load();
        });
    };

    let use_note = move |note: String| {
        let Some(mut c) = config.get_untracked() else { return };
        c.capture_note = note;
        leptos::task::spawn_local(async move {
            error.set(tauri_ipc::save_config_cmd(c).await.err().unwrap_or_default());
            load();
        });
    };

    let choose_note = move |_| {
        leptos::task::spawn_local(async move {
            let now = info.get_untracked().note.unwrap_or_else(|| "Inbox.md".into());
            match tauri_ipc::open_note_dialog(&now).await {
                Ok(Some(note)) => use_note(note),
                Ok(None) => {}
                Err(e) => error.set(e),
            }
        });
    };

    let keys = Memo::new(move |_| config.with(|c| c.as_ref().map(|c| c.capture_shortcut.clone()).unwrap_or_default()));
    let is_on = Signal::derive(move || !keys.with(String::is_empty));
    let is_chosen = move || config.with(|c| c.as_ref().is_some_and(|c| !c.capture_note.is_empty()));

    let on_key = move |ev: KeyboardEvent| {
        if !recording.get_untracked() {
            return;
        }
        let held = Modifiers { ctrl: ev.ctrl_key(), alt: ev.alt_key(), shift: ev.shift_key(), cmd: ev.meta_key() };
        let is_alone = !(held.ctrl || held.alt || held.shift || held.cmd);
        // To the next control, as always.
        if ev.key() == "Tab" && !(held.ctrl || held.alt || held.cmd) {
            return;
        }
        ev.prevent_default();
        ev.stop_propagation();
        if ev.key() == "Escape" && is_alone {
            recording.set(false);
            error.set(String::new());
            return;
        }
        if matches!(ev.key().as_str(), "Control" | "Alt" | "Shift" | "Meta") {
            return;
        }
        match shortcut(held, &ev.code()) {
            Ok(keys) => {
                recording.set(false);
                use_shortcut(keys);
            }
            Err(e) => error.set(e.into()),
        }
    };

    let problem = move || {
        let problem = error.get();
        if problem.is_empty() { info.with(|info| info.problem.clone()).unwrap_or_default() } else { problem }
    };

    view! {
        <div class="settings-category">
            <h2 class="settings-category-title">"Quick capture"</h2>
            <p class="settings-category-subtitle">"Save a thought to your notes from any app"</p>

            <SettingRow label="Quick capture" description="RustyNotes keeps running when you close its windows, so that the shortcut works">
                <SettingToggle
                    checked=is_on
                    on_change=move |on| use_shortcut(if on { default_capture_shortcut() } else { String::new() })
                />
            </SettingRow>

            <Show when=move || is_on.get()>
                <SettingRow label="Shortcut" description="Works in every app. Click it, then press other keys">
                    <button
                        class="setting-btn capture-shortcut"
                        class:recording=recording
                        on:click=move |_| recording.set(true)
                        on:blur=move |_| recording.set(false)
                        on:keydown=on_key
                    >
                        {move || if recording.get() { "Press keys…".into() } else { keys.with(|keys| symbols(keys)) }}
                    </button>
                </SettingRow>
            </Show>

            <SettingRow label="Save to" description="New text goes at the end of this note">
                <span class="setting-value capture-note" title=move || info.with(|info| info.note.clone())>
                    {move || info.with(|info| info.note.as_deref().map(short_path)).unwrap_or_else(|| "No folder opened yet".into())}
                </span>
                <button class="setting-btn" on:click=choose_note>"Choose…"</button>
                <Show when=is_chosen>
                    <button
                        class="setting-btn"
                        title="Save to Inbox.md in the folder you opened last"
                        on:click=move |_| use_note(String::new())
                    >
                        "Reset"
                    </button>
                </Show>
            </SettingRow>

            <div class="setting-check-result" role="alert">{problem}</div>
        </div>
    }
}
