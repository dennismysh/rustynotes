//! SettingsWindow — container that renders the sidebar + the active category
//! panel. Loaded at the `/settings` route in a separate Tauri webview.

use leptos::prelude::*;

use crate::components::icon::IconName;
use crate::components::resizer::{Pane, Resizer};
use crate::components::settings::categories::{
    AdvancedSettings, AppearanceSettings, EditorSettings, PreviewSettings, SavingSettings,
    ShortcutList, UpdateSettings,
};
use crate::components::settings::settings_sidebar::{SettingsCategory, SettingsSidebar};
use crate::components::titlebar::TitleBar;
use crate::tauri_ipc;
use crate::theme::apply_config;

fn categories() -> Vec<SettingsCategory> {
    vec![
        SettingsCategory { id: "appearance", label: "Appearance", icon: IconName::Palette },
        SettingsCategory { id: "editor",     label: "Editor",     icon: IconName::Pencil },
        SettingsCategory { id: "saving",     label: "Saving",     icon: IconName::Save },
        SettingsCategory { id: "shortcuts",  label: "Shortcuts",  icon: IconName::Keyboard },
        // "Preview" (math, front matter, line numbers, wikilinks)
        // is hidden until the preview actually reads those toggles.
        SettingsCategory { id: "advanced",   label: "Advanced",   icon: IconName::Sliders },
        SettingsCategory { id: "updates",    label: "Updates",    icon: IconName::Refresh },
    ]
}

#[component]
pub fn SettingsWindow() -> impl IntoView {
    // The Help menu opens this window at the shortcuts, or turns to them when
    // the window is already open.
    let search = window().location().search().unwrap_or_default();
    let first = if search == "?page=shortcuts" { "shortcuts" } else { "appearance" };
    let active_category = RwSignal::new(first.to_string());
    tauri_ipc::listen_window_event("settings:shortcuts", move || {
        active_category.set("shortcuts".to_string());
    });

    // Draw the panel again when the main window switched views: it holds a copy
    // of the config, which would switch them back.
    tauri_ipc::listen_window_event("view-changed", move || active_category.update(|_| {}));

    // Load config on mount so the settings window matches the main window theme.
    Effect::new(move |_| {
        leptos::task::spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(config) => {
                    apply_config(&config);
                }
                Err(e) => {
                    web_sys::console::error_1(&format!("get_config: {e}").into());
                }
            }
        });
    });

    let active_id_signal = Signal::derive(move || active_category.get());

    view! {
        <div class="settings-window">
            <TitleBar />
            <div class="settings-body">
            <SettingsSidebar
                categories=categories()
                active_id=active_id_signal
                on_select=move |id: String| active_category.set(id)
            />
            <Resizer pane=Pane::Categories />
            <main class="settings-detail">
                {move || match active_category.get().as_str() {
                    "editor"   => view! { <EditorSettings /> }.into_any(),
                    "saving"   => view! { <SavingSettings /> }.into_any(),
                    "shortcuts" => view! { <ShortcutList /> }.into_any(),
                    "preview"  => view! { <PreviewSettings /> }.into_any(),
                    "advanced" => view! { <AdvancedSettings /> }.into_any(),
                    "updates"  => view! { <UpdateSettings /> }.into_any(),
                    _          => view! { <AppearanceSettings /> }.into_any(),
                }}
            </main>
            </div>
        </div>
    }
}
