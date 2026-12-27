//! Theme choice, as small pictures of the app in each theme.

use leptos::prelude::*;
use rustynotes_common::ThemeConfig;

use crate::theme::colors;

#[component]
pub fn ThemePicker(
    #[prop(into)] theme: Signal<ThemeConfig>,
    on_change: impl Fn(String) + Copy + 'static,
) -> impl IntoView {
    let options = [("auto", "Auto"), ("light", "Light"), ("dark", "Dark")];
    view! {
        <div class="theme-picker" role="radiogroup" aria-label="Theme">
            {options.map(|(id, name)| view! {
                <label class="theme-option">
                    <input
                        type="radio"
                        name="theme"
                        value=id
                        prop:checked=move || theme.with(|t| t.active == id)
                        on:change=move |_| on_change(id.into())
                    />
                    <span class="theme-picture" aria-hidden="true">
                        {(id != "dark").then(|| view! { <Miniature theme=theme dark=false /> })}
                        {(id != "light").then(|| view! { <Miniature theme=theme dark=true /> })}
                    </span>
                    {name}
                </label>
            })}
        </div>
    }
}

/// The sidebar and a note, in the colours of one theme and the current accent.
#[component]
fn Miniature(theme: Signal<ThemeConfig>, dark: bool) -> impl IntoView {
    let style = move || {
        let colors = theme.with(|t| colors(t, dark));
        ["bg-primary", "bg-secondary", "border", "text-primary", "text-muted", "accent"]
            .map(|key| format!("--{key}: {};", colors[key]))
            .concat()
    };
    view! {
        <span class="miniature" class:dark=dark style=style>
            <span class="miniature-sidebar"><i /><i class="active" /><i /></span>
            <span class="miniature-note">
                <i class="heading" /><i /><i /><i class="link" /><i class="button" />
            </span>
        </span>
    }
}
