//! The button that copies a code block, in Rich and in Preview.
//!
//! There is one, over the block that the pointer is on. A button in each block
//! would become part of the note in Rich, and would scroll away with a long
//! line in both.

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::{Element, Event, KeyboardEvent, MouseEvent};

use super::editor::dom::{closest, document, Listener};
use super::icon::{Icon, IconName};
use crate::state::{use_app_state, Notice};
use crate::tauri_ipc;

/// Code blocks, and in Rich also what is shown as source, such as front matter.
const BLOCKS: &str = ".rich-text pre, .preview-container pre";
/// What the blocks scroll in.
const SCROLLERS: &str = ".wysiwyg-editor, .preview-container";

/// The height of the button, and its distance from the edges of the block.
const SIZE: f64 = 24.0;
const GAP: f64 = 6.0;

/// Where the button goes: at the top of the block, or of what is in view of
/// it. Nowhere if too little of the block is.
fn top_in(block: (f64, f64), view: (f64, f64)) -> Option<f64> {
    let top = block.0.max(view.0) + GAP;
    (top + SIZE <= block.1.min(view.1)).then_some(top)
}

/// The top and right of the button for `block`, in the window.
fn place(block: &Element) -> Option<(f64, f64)> {
    let view = block.closest(SCROLLERS).ok()??.get_bounding_client_rect();
    let block = block.get_bounding_client_rect();
    let top = top_in((block.top(), block.bottom()), (view.top(), view.bottom()))?;
    Some((top, block.right().min(view.right()) - GAP - SIZE))
}

/// The code without its last line break, which would run it in a terminal.
fn code_of(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

#[component]
pub fn CopyCode() -> impl IntoView {
    let state = use_app_state();
    let block = StoredValue::new_local(None::<Element>);
    let position = RwSignal::new(None::<(f64, f64)>);
    let copied = RwSignal::new(false);
    let timer = StoredValue::new(None::<TimeoutHandle>);

    let show = move |new: Option<Element>| {
        let to = new.as_ref().and_then(place);
        if position.get_untracked() != to {
            position.set(to);
        }
        if block.with_value(|old| *old != new) {
            block.set_value(new);
            copied.set(false);
        }
    };
    let follow = move || show(block.get_value());

    let target = document();
    let mut listeners = vec![
        Listener::new(&target, "mousemove", move |event: MouseEvent| {
            if closest(&event, ".copy-code").is_some() {
                return;
            }
            // Out of the way while text is being selected.
            let over = closest(&event, BLOCKS).filter(|_| event.buttons() == 0);
            show(over.map(Into::into));
        }),
        // Typing in the block could go under the button.
        Listener::new(&target, "keydown", move |_: KeyboardEvent| show(None)),
        // Scrolling doesn't bubble.
        Listener::capture(&target, "scroll", move |_: Event| follow()),
    ];
    if let Some(page) = target.document_element() {
        listeners.push(Listener::new(&page, "mouseleave", move |_: MouseEvent| show(None)));
    }
    if let Some(window) = web_sys::window() {
        listeners.push(Listener::new(&window, "resize", move |_: Event| follow()));
    }
    let listeners = StoredValue::new_local(listeners);
    on_cleanup(move || listeners.set_value(Vec::new()));

    let copy = move |_| {
        let Some(text) = block.with_value(|block| block.as_ref()?.text_content()) else { return };
        spawn_local(async move {
            if let Err(error) = tauri_ipc::copy_text(code_of(&text)).await {
                state.notice.set(Some(Notice { text: "Could not copy".into(), detail: error }));
                return;
            }
            copied.set(true);
            if let Some(timer) = timer.get_value() {
                timer.clear();
            }
            timer.set_value(set_timeout_with_handle(move || copied.set(false), Duration::from_millis(1_500)).ok());
        });
    };

    view! {
        {move || position.get().map(|(top, left)| view! {
            <button
                class="copy-code"
                class:copied=copied
                style:top=format!("{top}px")
                style:left=format!("{left}px")
                title=move || if copied.get() { "Copied" } else { "Copy" }
                aria-label="Copy this block"
                // The cursor stays where it is in the note.
                on:mousedown=|event| event.prevent_default()
                on:click=copy
            >
                {move || view! { <Icon name=if copied.get() { IconName::Check } else { IconName::Copy } /> }}
            </button>
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_view_of_its_block() {
        let view = (100.0, 600.0);
        assert_eq!(top_in((200.0, 300.0), view), Some(206.0));
        assert_eq!(top_in((-500.0, 300.0), view), Some(106.0), "scrolled past the top");
        assert_eq!(top_in((-500.0, 110.0), view), None, "almost gone");
        assert_eq!(top_in((590.0, 700.0), view), None, "only just there");
    }

    #[test]
    fn leaves_out_the_last_line_break() {
        assert_eq!(code_of("a\n  b\n"), "a\n  b");
        assert_eq!(code_of("a\n\n"), "a\n");
        assert_eq!(code_of("a"), "a");
    }
}
