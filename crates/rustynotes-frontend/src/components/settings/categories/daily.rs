//! Daily notes settings panel: the folders of daily notes and templates.

use leptos::prelude::*;
use rustynotes_common::template::DailyInfo;

use crate::capture::short_path;
use crate::components::settings::shared::SettingRow;
use crate::tauri_ipc;

#[derive(Clone, Copy, PartialEq)]
enum Folder {
    Daily,
    Templates,
}

#[component]
pub fn DailySettings() -> impl IntoView {
    let info = RwSignal::new(DailyInfo::default());
    // Whether each folder was chosen here.
    let chosen = RwSignal::new((false, false));
    let error = RwSignal::new(String::new());

    let load = move || {
        leptos::task::spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(config) => chosen.set((!config.daily_folder.is_empty(), !config.templates_folder.is_empty())),
                Err(e) => error.set(e),
            }
            match tauri_ipc::daily_info().await {
                Ok(now) => info.set(now),
                Err(e) => error.set(e),
            }
        });
    };
    Effect::new(move |_| load());

    let use_folder = move |which: Folder, path: String| {
        leptos::task::spawn_local(async move {
            let result = match tauri_ipc::get_config().await {
                Ok(mut config) => {
                    match which {
                        Folder::Daily => config.daily_folder = path,
                        Folder::Templates => config.templates_folder = path,
                    }
                    tauri_ipc::save_config_cmd(config).await
                }
                Err(e) => Err(e),
            };
            error.set(result.err().unwrap_or_default());
            load();
        });
    };
    let choose = move |which: Folder| {
        leptos::task::spawn_local(async move {
            match tauri_ipc::open_folder_dialog(false).await {
                Ok(paths) => {
                    if let Some(path) = paths.into_iter().next() {
                        use_folder(which, path);
                    }
                }
                Err(e) => error.set(e),
            }
        });
    };
    let edit = move |_| {
        leptos::task::spawn_local(async move {
            let result = match tauri_ipc::make_template(true).await {
                Ok(path) => tauri_ipc::open_file_in_new_window(&path).await,
                Err(e) => Err(e),
            };
            error.set(result.err().unwrap_or_default());
            load();
        });
    };

    let folder = move |which: Folder| {
        let path = move || info.with(|info| if which == Folder::Daily { info.folder.clone() } else { info.templates.clone() });
        let is_chosen = move || if which == Folder::Daily { chosen.get().0 } else { chosen.get().1 };
        view! {
            <span class="setting-value capture-note" title=path>
                {move || path().as_deref().map(short_path).unwrap_or_else(|| "No folder opened yet".into())}
            </span>
            <button class="setting-btn" on:click=move |_| choose(which)>"Choose\u{2026}"</button>
            <Show when=is_chosen>
                <button
                    class="setting-btn"
                    title="Use the one in your first folder"
                    on:click=move |_| use_folder(which, String::new())
                >
                    "Reset"
                </button>
            </Show>
        }
    };
    let has_template = move || info.with(|info| info.template.is_some());

    view! {
        <div class="settings-category">
            <h2 class="settings-category-title">"Daily notes"</h2>
            <p class="settings-category-subtitle">"A note for each day, and templates that notes start from"</p>

            <SettingRow label="Daily notes" description="\u{21e7}\u{2318}D opens today's note, and makes it in this folder if it isn't there">
                {folder(Folder::Daily)}
            </SettingRow>
            <SettingRow label="Templates" description="Every note in this folder is a template. \u{21e7}\u{2318}N starts a new note from one, or inserts it">
                {folder(Folder::Templates)}
            </SettingRow>
            <SettingRow label="Template for daily notes" description="New daily notes start with what Daily.md in your templates says">
                <button class="setting-btn" disabled=move || info.with(|info| info.templates.is_none()) on:click=edit>
                    {move || if has_template() { "Edit" } else { "Make one" }}
                </button>
            </SettingRow>
            <SettingRow
                label="In a template"
                description="These are filled in when a note starts from it. Dates can have a format, as in {{date:dddd, MMMM D}}"
                stacked=true
            >
                <span class="setting-value template-words">"{{title}}  {{date}}  {{time}}  {{yesterday}}  {{tomorrow}}"</span>
            </SettingRow>

            <div class="setting-check-result" role="alert">{error}</div>
        </div>
    }
}
