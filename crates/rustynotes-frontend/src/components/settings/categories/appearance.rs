//! Appearance settings panel — theme, colors, and typography.

use leptos::prelude::*;
use rustynotes_common::AppConfig;

use crate::components::settings::accent_picker::AccentPicker;
use crate::components::settings::shared::{SettingRow, SettingSelect, SettingSlider};
use crate::components::settings::theme_picker::ThemePicker;
use crate::tauri_ipc;
use crate::theme::apply_config;

#[component]
pub fn AppearanceSettings() -> impl IntoView {
    let config = RwSignal::new(Option::<AppConfig>::None);

    // Load config on mount.
    Effect::new(move |_| {
        leptos::task::spawn_local(async move {
            match tauri_ipc::get_config().await {
                Ok(c) => config.set(Some(c)),
                Err(e) => {
                    web_sys::console::error_1(&format!("get_config: {e}").into());
                }
            }
        });
    });

    // Show a change in this window without saving it, as while dragging.
    let preview = move |updater: Box<dyn FnOnce(&mut AppConfig)>| {
        if let Some(mut c) = config.get_untracked() {
            updater(&mut c);
            apply_config(&c);
            config.set(Some(c));
        }
    };

    let save = move || {
        if let Some(c) = config.get_untracked() {
            leptos::task::spawn_local(async move {
                if let Err(e) = tauri_ipc::save_config_cmd(c).await {
                    web_sys::console::error_1(&format!("save_config: {e}").into());
                }
            });
        }
    };

    let update = move |updater: Box<dyn FnOnce(&mut AppConfig)>| {
        preview(updater);
        save();
    };

    // Derived signals for each control.
    let theme = Signal::derive(move || config.get().map(|c| c.theme).unwrap_or_default());
    let font_size = Signal::derive(move || {
        config
            .get()
            .and_then(|c| {
                c.theme
                    .overrides
                    .typography
                    .get("body-size")
                    .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
            })
            .unwrap_or(15.0)
    });
    let editor_font = Signal::derive(move || {
        config.get().map(|c| c.editor_font.clone()).unwrap_or_default()
    });
    let line_height = Signal::derive(move || {
        config.get().map(|c| c.line_height.to_string()).unwrap_or_else(|| "1.6".into())
    });

    let text_width = Signal::derive(move || {
        config.get().map(|c| c.text_width).unwrap_or_else(|| "adaptive".into())
    });

    view! {
        <div class="settings-category">
            <h2 class="settings-category-title">"Appearance"</h2>
            <p class="settings-category-subtitle">"Theme, colors, and typography"</p>

            <SettingRow label="Theme" description="Auto follows your system" stacked=true>
                <ThemePicker
                    theme=theme
                    on_change=move |v| update(Box::new(move |c| { c.theme.active = v; }))
                />
            </SettingRow>

            <SettingRow
                label="Accent Color"
                description="Each has a shade for light and a shade for dark"
                stacked=true
            >
                <AccentPicker
                    theme=theme
                    on_preview=move |v| preview(Box::new(move |c| {
                        c.theme.overrides.colors.remove("accent");
                        c.theme.accent = v;
                    }))
                    on_save=save
                />
            </SettingRow>

            <SettingRow label="Font Size" description="Base size for editor content">
                <SettingSlider
                    value=font_size
                    min=12.0
                    max=24.0
                    step=1.0
                    unit="px"
                    on_change=move |v| update(Box::new(move |c| {
                        c.theme.overrides.typography.insert(
                            "body-size".into(),
                            format!("{v}px"),
                        );
                    }))
                />
            </SettingRow>

            <SettingRow label="Editor Font" description="Font family for source editing (blank = system monospace)">
                <input
                    type="text"
                    class="setting-text-input"
                    prop:value=move || editor_font.get()
                    placeholder="System Default"
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        update(Box::new(move |c| { c.editor_font = v; }));
                    }
                />
            </SettingRow>

            <SettingRow label="Line Height" description="Spacing between lines in the editor">
                <SettingSelect
                    value=line_height
                    options=vec![
                        ("1.2".into(), "1.2 (Compact)".into()),
                        ("1.4".into(), "1.4 (Normal)".into()),
                        ("1.6".into(), "1.6 (Comfortable)".into()),
                        ("1.8".into(), "1.8 (Relaxed)".into()),
                    ]
                    on_change=move |v| {
                        let parsed: f64 = v.parse().unwrap_or(1.6);
                        update(Box::new(move |c| { c.line_height = parsed; }));
                    }
                />
            </SettingRow>

            <SettingRow label="Text Width" description="How much of the window the text fills, in every view">
                <SettingSelect
                    value=text_width
                    options=vec![
                        ("narrow".into(), "Narrow".into()),
                        ("adaptive".into(), "Adaptive".into()),
                        ("full".into(), "Full Width".into()),
                    ]
                    on_change=move |v| update(Box::new(move |c| { c.text_width = v; }))
                />
            </SettingRow>
        </div>
    }
}
