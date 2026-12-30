//! SettingsWindow — container that renders the sidebar + the active category
//! panel. Loaded at the `/settings` route in a separate Tauri webview.

use leptos::prelude::*;

use crate::components::icon::IconName;
use crate::components::resizer::{Pane, Resizer};
use crate::components::settings::categories::{
    AdvancedSettings, AppearanceSettings, CaptureSettings, ClaudeSettings, DailySettings, EditorSettings, PreviewSettings, SavingSettings,
    ShortcutList, UpdateSettings,
};
use crate::components::settings::settings_sidebar::{SettingsCategory, SettingsSidebar};
use crate::components::titlebar::TitleBar;
use crate::phone::is_phone;
use crate::tauri_ipc;
use crate::theme::apply_config;

fn categories() -> Vec<SettingsCategory> {
    let mut all = vec![
        SettingsCategory { id: "appearance", label: "Appearance", icon: IconName::Palette },
        SettingsCategory { id: "editor",     label: "Editor",     icon: IconName::Pencil },
        SettingsCategory { id: "saving",     label: "Saving",     icon: IconName::Save },
        SettingsCategory { id: "capture",    label: "Quick capture", icon: IconName::Inbox },
        SettingsCategory { id: "daily",      label: "Daily notes", icon: IconName::Calendar },
        SettingsCategory { id: "claude",     label: "Claude",     icon: IconName::MessageCircle },
        SettingsCategory { id: "shortcuts",  label: "Shortcuts",  icon: IconName::Keyboard },
        // "Preview" (math, front matter, line numbers, wikilinks)
        // is hidden until the preview actually reads those toggles.
        SettingsCategory { id: "advanced",   label: "Advanced",   icon: IconName::Sliders },
        SettingsCategory { id: "updates",    label: "Updates",    icon: IconName::Refresh },
    ];
    if is_phone() {
        // It has no keyboard to speak of, and its updates come as a new app.
        all.retain(|category| !matches!(category.id, "claude" | "capture" | "shortcuts" | "updates"));
    }
    all
}

#[component]
pub fn SettingsWindow() -> impl IntoView {
    // Other windows and the Help menu open this window at a category, or turn
    // to it when the window is already open.
    let search = window().location().search().unwrap_or_default();
    let first = search.strip_prefix("?page=").unwrap_or("appearance");
    let active_category = RwSignal::new(first.to_string());
    for (event, category) in [("settings:shortcuts", "shortcuts"), ("settings:capture", "capture"), ("settings:claude", "claude")] {
        tauri_ipc::listen_window_event(event, move || active_category.set(category.to_string()));
    }

    // Load config on mount so the settings window matches the main window theme.
    let match_theme = || {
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
    };
    Effect::new(move |_| match_theme());

    // Draw the panel again when the main window switched views or the theme: it
    // holds a copy of the config, which would switch them back.
    tauri_ipc::listen_window_event("view-changed", move || {
        active_category.update(|_| {});
        match_theme();
    });

    let active_id_signal = Signal::derive(move || active_category.get());

    view! {
        <div class="settings-window">
            {(!is_phone()).then(|| view! { <TitleBar /> })}
            <div class="settings-body">
            <SettingsSidebar
                categories=categories()
                active_id=active_id_signal
                on_select=move |id: String| active_category.set(id)
            />
            {(!is_phone()).then(|| view! { <Resizer pane=Pane::Categories /> })}
            <main class="settings-detail">
                {move || match active_category.get().as_str() {
                    "editor"   => view! { <EditorSettings /> }.into_any(),
                    "saving"   => view! { <SavingSettings /> }.into_any(),
                    "capture"  => view! { <CaptureSettings /> }.into_any(),
                    "daily"    => view! { <DailySettings /> }.into_any(),
                    "claude"   => view! { <ClaudeSettings /> }.into_any(),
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
