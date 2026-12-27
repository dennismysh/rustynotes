//! Accent choice: the built-in accents, and a colour of the user's own.
//!
//! A colour of one's own is picked by hue and strength only. How light it is
//! depends on the theme, and `accent::shade` sees to that.

use leptos::prelude::*;
use rustynotes_common::ThemeConfig;

use crate::accent::{choice, Choice, PRESETS};
use crate::color::{Oklch, Rgb};
use crate::theme::{colors, SystemDark};

/// The strongest colour on the slider. Few hues go further on a screen.
const MAX_CHROMA: f64 = 0.2;
/// Lightness of a picked colour, between the light and the dark shades.
const PICKED_LIGHTNESS: f64 = 0.62;

/// `on_preview` gets each choice as it is made, with every step of a drag, and
/// `on_save` is called when it stands.
#[component]
pub fn AccentPicker(
    #[prop(into)] theme: Signal<ThemeConfig>,
    on_preview: impl Fn(String) + Copy + Send + Sync + 'static,
    on_save: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let system = expect_context::<SystemDark>();
    let dark = Memo::new(move |_| theme.with(|t| system.is_dark(&t.active)));
    // `None` for a preset.
    let custom = Memo::new(move |_| theme.with(|t| match choice(t) {
        Choice::Preset(_) => None,
        Choice::Custom(color) => Some(color.to_string()),
    }));
    let preset = move || theme.with(|t| match choice(t) {
        Choice::Preset(preset) => Some(preset),
        Choice::Custom(_) => None,
    });
    let shade = move |dark: bool| theme.with(|t| colors(t, dark)["accent"].clone());

    // To come back to after trying a preset.
    let last_custom = RwSignal::new(Option::<String>::None);
    Effect::new(move |_| {
        if let Some(color) = custom.get() {
            last_custom.set(Some(color));
        }
    });

    let choose = move |accent: String| {
        on_preview(accent);
        on_save();
    };

    view! {
        <div class="accent-picker">
            <div class="accent-swatches" role="radiogroup" aria-label="Accent color">
                {PRESETS.iter().map(|p| view! {
                    <input
                        type="radio"
                        name="accent"
                        class="accent-swatch"
                        title=p.name
                        aria-label=p.name
                        style=move || format!("--swatch: {}", if dark.get() { p.dark } else { p.light })
                        prop:checked=move || preset().is_some_and(|chosen| chosen.id == p.id)
                        on:change=move |_| choose(p.id.into())
                    />
                }).collect_view()}
                <input
                    type="radio"
                    name="accent"
                    class="accent-swatch custom"
                    title="Custom"
                    aria-label="Custom"
                    style=move || custom.get().map(|_| format!("--swatch: {}", shade(dark.get())))
                    prop:checked=move || custom.get().is_some()
                    on:change=move |_| choose(
                        last_custom.get_untracked().unwrap_or_else(|| untrack(|| shade(dark.get())))
                    )
                />
            </div>
            <div class="accent-shades">
                <span class="accent-name">{move || preset().map_or("Custom", |p| p.name)}</span>
                <span>{move || format!("{} in light, {} in dark", shade(false), shade(true))}</span>
            </div>
            <Show when=move || custom.get().is_some()>
                <CustomColor color=custom on_preview=on_preview on_save=on_save />
            </Show>
        </div>
    }
}

#[component]
fn CustomColor(
    color: Memo<Option<String>>,
    on_preview: impl Fn(String) + Copy + Send + Sync + 'static,
    on_save: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    // Kept apart from the colour: a grey has no hue to read back, and rounding to
    // hex would make the sliders creep.
    let hue = RwSignal::new(0.0);
    let chroma = RwSignal::new(0.0);
    let picked = move || Oklch { l: PICKED_LIGHTNESS, c: chroma.get(), h: hue.get() }.to_rgb().hex();

    Effect::new(move |_| {
        let Some(text) = color.get() else { return };
        if text == untrack(picked) {
            return;
        }
        if let Some(lch) = Rgb::parse(&text).map(Rgb::to_oklch) {
            if lch.c > 0.005 {
                hue.set(lch.h);
            }
            chroma.set(lch.c.min(MAX_CHROMA));
        }
    });

    let track = move |at: &dyn Fn(f64) -> (f64, f64)| {
        let stops: Vec<String> = (0..=12)
            .map(|i| {
                let (c, h) = at(f64::from(i) / 12.0);
                Oklch { l: PICKED_LIGHTNESS, c, h }.to_rgb().hex()
            })
            .collect();
        format!("--track: linear-gradient(to right, {})", stops.join(", "))
    };

    view! {
        <div class="accent-custom">
            <label>
                <span>"Hue"</span>
                <input
                    type="range"
                    min="0"
                    max="360"
                    style=move || track(&|at| (chroma.get().max(0.08), at * 360.0))
                    prop:value=move || hue.get().round().to_string()
                    on:input=move |ev| {
                        hue.set(event_target_value(&ev).parse().unwrap_or(0.0));
                        on_preview(untrack(picked));
                    }
                    on:change=move |_| on_save()
                />
            </label>
            <label>
                <span>"Strength"</span>
                <input
                    type="range"
                    min="0"
                    max="100"
                    style=move || track(&|at| (at * MAX_CHROMA, hue.get()))
                    prop:value=move || (chroma.get() / MAX_CHROMA * 100.0).round().to_string()
                    on:input=move |ev| {
                        let percent: f64 = event_target_value(&ev).parse().unwrap_or(0.0);
                        chroma.set(percent / 100.0 * MAX_CHROMA);
                        on_preview(untrack(picked));
                    }
                    on:change=move |_| on_save()
                />
            </label>
            <label>
                <span>"Hex"</span>
                <input
                    type="text"
                    class="setting-text-input"
                    spellcheck="false"
                    autocomplete="off"
                    prop:value=move || color.get().unwrap_or_default()
                    on:change=move |ev| match Rgb::parse(&event_target_value(&ev)) {
                        Some(typed) => {
                            on_preview(typed.hex());
                            on_save();
                        }
                        // Not a colour: put back the one in use.
                        None => event_target::<web_sys::HtmlInputElement>(&ev)
                            .set_value(&color.get_untracked().unwrap_or_default()),
                    }
                />
            </label>
        </div>
    }
}
