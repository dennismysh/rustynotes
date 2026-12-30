//! The find bar of Rich and Preview. Source has its own, which can also replace.

use std::rc::Rc;

use gloo_timers::callback::Timeout;
use leptos::html;
use leptos::prelude::*;
use rustynotes_common::EditorMode;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, KeyboardEvent};

use super::editor::dom::{closest, document, Listener};
use super::place::{clear_found, Found};
use crate::state::{use_app_state, AppState};
use crate::tauri_ipc;

/// A selection longer than this is not what someone wants to look for.
const MAX_QUERY: usize = 100;

/// How long to wait for more typing in the note before looking again.
const PAUSE_MS: u32 = 120;

fn has_bar(mode: EditorMode) -> bool {
    matches!(mode, EditorMode::Wysiwyg | EditorMode::Preview)
}

/// Open the bar, or go back to it. Returns whether this mode has one.
pub fn open(state: &AppState) -> bool {
    let can = has_bar(state.editor_mode.get_untracked()) && !crate::review::is_open(state) && !crate::history::is_open(state) && !crate::inbox::is_open(state);
    if can {
        state.find_bar.update(|times| *times += 1);
    }
    can
}

/// What scrolls, and what is in there to look through.
fn page() -> Option<(HtmlElement, Element)> {
    let get = |selector: &str| document().query_selector(selector).ok()?;
    if let Some(root) = get(".rich-text") {
        return Some((root.parent_element()?.unchecked_into(), root));
    }
    let preview = get(".preview-container")?;
    Some((preview.clone().unchecked_into(), preview))
}

fn selected_text() -> Option<String> {
    let text = String::from(web_sys::window()?.get_selection().ok()??.to_string());
    let text = text.trim();
    (!text.is_empty() && text.len() <= MAX_QUERY && !text.contains('\n')).then(|| text.to_owned())
}

#[component]
pub fn FindBar() -> impl IntoView {
    let state = use_app_state();
    let is_open = Memo::new(move |_| {
        let is_covered = state.review.with(Option::is_some) || state.history.with(Option::is_some);
        state.find_bar.get() > 0 && has_bar(state.editor_mode.get()) && !is_covered
    });
    // Going to Source and back does not bring it back.
    Effect::new(move |_| {
        if !has_bar(state.editor_mode.get()) && state.find_bar.get_untracked() > 0 {
            state.find_bar.set(0);
        }
    });
    view! {
        <Show when=move || is_open.get()>
            <Bar />
        </Show>
    }
}

fn count(found: usize, at: usize, query: &str) -> String {
    match found {
        _ if query.is_empty() => String::new(),
        0 => "No matches".into(),
        found => format!("{} of {found}", at + 1),
    }
}

#[component]
fn Bar() -> impl IntoView {
    let state = use_app_state();
    let mac = tauri_ipc::is_mac();
    let query = RwSignal::new(String::new());
    let (case, word) = (RwSignal::new(false), RwSignal::new(false));
    let (total, at) = (RwSignal::new(0), RwSignal::new(0));
    let found: StoredValue<Option<Found>, LocalStorage> = StoredValue::new_local(None);
    let input = NodeRef::<html::Input>::new();

    // `is_new` when it is something else to look for.
    let look = move |is_new: bool| {
        let Some((scroller, content)) = page() else { return };
        let new = query.with_untracked(|query| {
            Found::new(&scroller, &content, query, case.get_untracked(), word.get_untracked())
        });
        let index = if is_new { new.in_view() } else { at.get_untracked().min(new.len().saturating_sub(1)) };
        new.show(index, is_new);
        total.set(new.len());
        at.set(index);
        found.set_value(Some(new));
    };
    let step = move |forward: bool| {
        let total = total.get_untracked();
        if total > 0 {
            let next = (at.get_untracked() + if forward { 1 } else { total - 1 }) % total;
            at.set(next);
            found.with_value(|found| found.iter().for_each(|found| found.show(next, true)));
        }
    };
    let close = move || {
        if let Some((scroller, content)) = page() {
            clear_found(&scroller);
            if let Ok(root) = content.dyn_into::<HtmlElement>() {
                let _ = root.focus();
            }
        }
        // Go on writing where the match is.
        found.with_value(|found| found.as_ref().and_then(|found| found.select(at.get_untracked())));
        state.find_bar.set(0);
    };

    // Each press of the shortcut comes back to the field.
    Effect::new(move |_| {
        state.find_bar.track();
        let Some(input) = input.get() else { return };
        let is_there = document().active_element().is_some_and(|active| closest_bar(&active));
        if let Some(text) = selected_text().filter(|_| !is_there) {
            query.set(text);
        }
        request_animation_frame(move || {
            let _ = input.focus();
            input.select();
        });
    });
    Effect::new(move |_| {
        query.track();
        case.track();
        word.track();
        look(true);
    });

    // The marks lie over the text, so they have to follow it.
    let timer: StoredValue<Option<Timeout>, LocalStorage> = StoredValue::new_local(None);
    let later = Rc::new(move || timer.set_value(Some(Timeout::new(PAUSE_MS, move || look(false)))));
    {
        let later = later.clone();
        Effect::new(move |before: Option<()>| {
            state.active_file_content.track();
            state.active_file_path.track();
            state.rendered_html.track();
            state.note_panel.track();
            state.sidebar_hidden.track();
            state.app_config.track();
            if before.is_some() {
                later();
            }
        });
    }
    let window: web_sys::EventTarget = web_sys::window().map(Into::into).unwrap_or_else(|| document().into());
    let mut listeners: Vec<Listener> = Vec::new();
    for (target, name) in [(window, "resize"), (document().into(), "selectionchange"), (document().into(), "load")] {
        let later = later.clone();
        listeners.push(Listener::capture(&target, name, move |event: Event| {
            let in_bar = document().active_element().is_some_and(|active| closest_bar(&active));
            if event.type_() != "selectionchange" || !in_bar {
                later();
            }
        }));
    }
    listeners.push(Listener::capture(&document(), "keydown", move |event: KeyboardEvent| {
        let command = if mac { event.meta_key() } else { event.ctrl_key() };
        let in_bar = closest(&event, ".find-bar").is_some();
        match event.key().to_lowercase().as_str() {
            "g" if command && !event.alt_key() => step(!event.shift_key()),
            "f3" => step(!event.shift_key()),
            "escape" if in_bar || state.editor_mode.get_untracked() == EditorMode::Preview => close(),
            "enter" if in_bar && !event.is_composing() && closest(&event, "button").is_none() => step(!event.shift_key()),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    }));
    let listeners = StoredValue::new_local(Some(listeners));
    on_cleanup(move || {
        listeners.try_update_value(|listeners| *listeners = None);
        timer.try_update_value(|timer| *timer = None);
        if let Some((scroller, _)) = page() {
            clear_found(&scroller);
        }
    });

    view! {
        <div class="rn-panel find-bar" role="search">
            <div class="rn-panel-row">
                <input
                    node_ref=input
                    class="rn-field"
                    placeholder="Find"
                    aria-label="Find in this note"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    prop:value=query
                    on:input=move |event| query.set(event_target_value(&event))
                />
                <button type="button" on:click=move |_| step(true)>"Next"</button>
                <button type="button" on:click=move |_| step(false)>"Previous"</button>
                <label>
                    <input type="checkbox" on:change=move |event| case.set(event_target_checked(&event)) />
                    " Match case"
                </label>
                <label>
                    <input type="checkbox" on:change=move |event| word.set(event_target_checked(&event)) />
                    " Whole word"
                </label>
                <span class="rn-count" role="status">
                    {move || query.with(|query| count(total.get(), at.get(), query))}
                </span>
            </div>
            <button type="button" class="rn-close" aria-label="Close" on:click=move |_| close()>"\u{d7}"</button>
        </div>
    }
}

fn closest_bar(element: &Element) -> bool {
    element.closest(".find-bar").ok().flatten().is_some()
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn says_which_match() {
        assert_eq!(count(12, 2, "a"), "3 of 12");
        assert_eq!(count(0, 0, "a"), "No matches");
        assert_eq!(count(0, 0, ""), "");
    }
}
