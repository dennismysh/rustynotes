//! Shortcuts panel — every keyboard shortcut, with a box to search them.

use leptos::html;
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use crate::shortcuts::{matches, GROUPS};

#[component]
pub fn ShortcutList() -> impl IntoView {
    let query = RwSignal::new(String::new());
    let field = NodeRef::<html::Input>::new();

    Effect::new(move |_| {
        if let Some(field) = field.get() {
            let _ = field.focus();
        }
    });

    let on_key = move |ev: KeyboardEvent| {
        if ev.key() == "Escape" && !ev.is_composing() {
            ev.prevent_default();
            query.set(String::new());
        }
    };

    let groups = move || {
        let query = query.get();
        GROUPS
            .iter()
            .filter_map(|group| {
                let rows: Vec<_> = group
                    .shortcuts
                    .iter()
                    .filter(|shortcut| matches(group, shortcut, &query))
                    .map(|shortcut| {
                        let keys = shortcut.keys.iter().map(|keys| view! { <kbd>{*keys}</kbd> }).collect_view();
                        view! { <div class="shortcut"><dt>{shortcut.action}</dt><dd>{keys}</dd></div> }
                    })
                    .collect();
                (!rows.is_empty()).then(|| {
                    let note = (!group.note.is_empty()).then(|| view! { <p>{group.note}</p> });
                    view! { <section class="shortcut-group"><h3>{group.title}</h3>{note}<dl>{rows}</dl></section> }
                })
            })
            .collect::<Vec<_>>()
    };

    view! {
        <div class="settings-category">
            <h2 class="settings-category-title">"Shortcuts"</h2>
            <p class="settings-category-subtitle">"Every shortcut in the app"</p>
            <div class="shortcut-search">
                <input
                    node_ref=field
                    class="setting-text-input"
                    type="text"
                    placeholder="Search by action or keys"
                    aria-label="Search shortcuts"
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=query
                    on:input=move |ev| query.set(event_target_value(&ev))
                    on:keydown=on_key
                />
            </div>
            {move || {
                let groups = groups();
                if groups.is_empty() {
                    view! { <p class="shortcut-none" role="status">"No shortcuts match your search"</p> }.into_any()
                } else {
                    groups.into_any()
                }
            }}
        </div>
    }
}
