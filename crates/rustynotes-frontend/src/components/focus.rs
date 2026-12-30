//! Focus mode: nothing on screen but the note, and all of it dimmed but the
//! paragraph being written.

use leptos::html;
use leptos::prelude::*;
use web_sys::Event;

use super::editor::dom::{document, Listener};
use crate::state::{use_app_state, AppState, Notice};
use crate::tauri_ipc;

/// The keys for it, as this system writes them.
pub fn shortcut() -> &'static str {
    if tauri_ipc::is_mac() { "\u{21e7}\u{2318}F" } else { "Ctrl+Shift+F" }
}

pub fn toggle(state: &AppState) {
    let on = !state.focus_mode.get_untracked();
    state.focus_mode.set(on);
    if on {
        crate::history::close(state);
        crate::inbox::close(state);
        state.notice.set(Some(Notice { text: "Focus mode".into(), detail: format!("Press {} to leave", shortcut()) }));
    }
}

/// Dims what is above and below the paragraph with the cursor.
#[component]
pub fn FocusShades() -> impl IntoView {
    let state = use_app_state();
    view! {
        <Show when=move || state.focus_mode.get()>
            <Shades />
        </Show>
    }
}

#[component]
fn Shades() -> impl IntoView {
    let state = use_app_state();
    let (above, below) = (NodeRef::<html::Div>::new(), NodeRef::<html::Div>::new());

    // Once in a frame is enough.
    let waiting = StoredValue::new(false);
    let look = move || {
        if waiting.get_value() {
            return;
        }
        waiting.set_value(true);
        request_animation_frame(move || {
            if waiting.try_set_value(false).is_some() {
                return;
            }
            let (Some(above), Some(below)) = (above.get_untracked(), below.get_untracked()) else { return };
            let Some(area) = above.parent_element().map(|area| area.get_bounding_client_rect()) else { return };
            let writing = state.editor.get_value().and_then(|editor| (editor.paragraph)());
            // Scrolled away from it is reading, not writing.
            let writing = writing.filter(|(top, bottom)| *bottom > area.top() && *top < area.bottom());
            let (top, bottom) = writing.map_or((0.0, 0.0), |(top, bottom)| (top - area.top(), area.bottom() - bottom));
            let set = |element: &web_sys::HtmlElement, height: f64| {
                let _ = element.style().set_property("height", &format!("{:.0}px", height.max(0.0)));
            };
            set(&above, top);
            set(&below, bottom);
        });
    };
    let window: web_sys::EventTarget = web_sys::window().map(Into::into).unwrap_or_else(|| document().into());
    let listeners = [
        Listener::capture(&document(), "scroll", move |_: Event| look()),
        Listener::capture(&document(), "selectionchange", move |_: Event| look()),
        Listener::capture(&document(), "keyup", move |_: Event| look()),
        Listener::capture(&document(), "mouseup", move |_: Event| look()),
        Listener::capture(&window, "resize", move |_: Event| look()),
    ];
    let listeners = StoredValue::new_local(Some(listeners));
    on_cleanup(move || {
        listeners.try_update_value(|listeners| *listeners = None);
    });
    Effect::new(move |_| {
        state.active_file_content.track();
        state.editor_mode.track();
        above.track();
        look();
    });

    view! {
        <div class="focus-shade above" node_ref=above aria-hidden="true" />
        <div class="focus-shade below" node_ref=below aria-hidden="true" />
    }
}
