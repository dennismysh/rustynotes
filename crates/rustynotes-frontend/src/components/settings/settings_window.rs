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
        SettingsCategory { id: "notes",      label: "Capture and daily", icon: IconName::Inbox },
        SettingsCategory { id: "claude",     label: "Claude",     icon: IconName::MessageCircle },
        SettingsCategory { id: "shortcuts",  label: "Shortcuts",  icon: IconName::Keyboard },
        // "Preview" (math, front matter, line numbers, wikilinks)
        // is hidden until the preview actually reads those toggles.
        SettingsCategory { id: "about",      label: "Updates and tips", icon: IconName::Refresh },
    ];
    if is_phone() {
        // It has no keyboard to speak of.
        all.retain(|category| !matches!(category.id, "claude" | "shortcuts"));
        for category in &mut all {
            // Without quick capture, and its updates come as a new app.
            match category.id {
                "notes" => (category.label, category.icon) = ("Daily notes", IconName::Calendar),
                "about" => (category.label, category.icon) = ("Tips", IconName::Sliders),
                _ => {}
            }
        }
    }
    all
}

#[component]
pub fn SettingsWindow() -> impl IntoView {
    // Other windows and the Help menu open this window at a category, or turn
    // to it when the window is already open.
    let search = window().location().search().unwrap_or_default();
    let first = match search.strip_prefix("?page=") {
        Some("capture") => "notes",
        Some(page) => page,
        None => "appearance",
    };
    let active_category = RwSignal::new(first.to_string());
    for (event, category) in [("settings:shortcuts", "shortcuts"), ("settings:capture", "notes"), ("settings:claude", "claude")] {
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
                    "editor"   => view! { <EditorSettings /><SavingSettings /> }.into_any(),
                    "notes"    => view! { {(!is_phone()).then(|| view! { <CaptureSettings /> })}<DailySettings /> }.into_any(),
                    "claude"   => view! { <ClaudeSettings /> }.into_any(),
                    "shortcuts" => view! { <ShortcutList /> }.into_any(),
                    "preview"  => view! { <PreviewSettings /> }.into_any(),
                    "about"    => view! { {(!is_phone()).then(|| view! { <UpdateSettings /> })}<AdvancedSettings /> }.into_any(),
                    _          => view! { <AppearanceSettings /> }.into_any(),
                }}
            </main>
            </div>
        </div>
    }
}
