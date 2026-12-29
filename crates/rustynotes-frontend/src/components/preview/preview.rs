use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

use crate::components::place;
use crate::save;
use crate::state::{use_app_state, AppState};
use crate::tauri_ipc;
use crate::theme::{self, SystemDark};

#[component]
pub fn Preview() -> impl IntoView {
    let state = use_app_state();
    let container = NodeRef::<leptos::html::Div>::new();
    // The path of the note that is on screen.
    let shown: RwSignal<Option<String>> = RwSignal::new(None);

    // Diagrams are images, which can't see the page's own colours.
    let system = expect_context::<SystemDark>();
    let colors = Memo::new(move |_| {
        let config = state.app_config.with(|config| config.as_ref().map(|config| config.theme.clone())).unwrap_or_default();
        theme::colors(&config, system.is_dark(&config.active))
    });

    Effect::new(move |_| {
        let content = state.active_file_content.get();
        let path = state.active_file_path.get();
        let rendered_html = state.rendered_html;
        let colors = colors.get();
        if content.is_empty() {
            rendered_html.set(String::new());
        } else {
            spawn_local(async move {
                match tauri_ipc::parse_markdown(&content, path.as_deref(), Some(&colors)).await {
                    Ok(html) => {
                        rendered_html.set(html);
                        shown.try_set(path);
                    }
                    Err(e) => {
                        web_sys::console::error_1(&format!("parse_markdown: {e}").into());
                    }
                }
            });
        }
    });

    Effect::new(move |_| {
        let Some(place) = state.place.get() else { return };
        if shown.get().unwrap_or_default() != place.path {
            return;
        }
        // Once the page has the note.
        request_animation_frame(move || {
            if let Some(container) = container.try_get_untracked().flatten() {
                state.active_file_content.with_untracked(|note| place::show(&container, &container, note, &place));
            }
        });
    });

    view! {
        <div
            node_ref=container
            class="preview-container markdown-content"
            inner_html=move || state.rendered_html.get()
            on:click=move |ev| follow_link(&state, &ev)
        />
    }
}

/// Open a link where it belongs. Left alone, it would replace the app in this
/// window, and any unsaved edits with it.
fn follow_link(state: &AppState, event: &web_sys::MouseEvent) {
    let target = event.target().and_then(|target| target.dyn_into::<web_sys::Element>().ok());
    let Some(link) = target.and_then(|target| target.closest("a[href]").ok().flatten()) else { return };
    let href = link.get_attribute("href").unwrap_or_default();
    if href.starts_with('#') {
        return;
    }
    event.prevent_default();
    let state = *state;
    spawn_local(async move {
        if link.has_attribute("data-wikilink") {
            let Some(folder) = state.current_folder.get_untracked() else { return };
            let name = js_sys::decode_uri_component(&href).ok().and_then(|name| name.as_string()).unwrap_or(href);
            let name = name.split('#').next().unwrap_or_default();
            if let Ok(Some(path)) = tauri_ipc::resolve_wikilink(&folder, name).await {
                save::guard_file_switch(&state, path);
            }
        } else if let Err(error) = tauri_ipc::open_url(&href).await {
            web_sys::console::error_1(&error.into());
        }
    });
}
