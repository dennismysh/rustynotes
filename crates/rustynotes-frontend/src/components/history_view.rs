//! The earlier copies of the note: what is different in one of them, in place
//! of the editor, and the list to pick one from, in place of the outline.

use js_sys::{Date, Function, Object, Reflect};
use leptos::html;
use leptos::prelude::*;
use rustynotes_common::{ChangedBy, Version};
use wasm_bindgen::JsValue;
use web_sys::{KeyboardEvent, MouseEvent};

use super::editor::dom::closest;
use super::icon::{Icon, IconName};
use super::resizer::{Pane, Resizer};
use super::review_bar::count_text;
use super::review_view::{blocks, changed_lines, same_lines, Block};
use crate::changes::{lines, Review};
use crate::history;
use crate::state::{use_app_state, AppState};
use crate::tauri_ipc;

#[component]
pub fn HistoryToggle() -> impl IntoView {
    let state = use_app_state();
    let is_open = move || state.history.with(Option::is_some);
    view! {
        <button
            class="toolbar-icon-btn"
            class:active=is_open
            prop:disabled=move || state.active_file_path.with(Option::is_none)
            on:click=move |_| history::toggle(&state)
            title=format!("Version History ({})", history::shortcut())
            aria-label="Version History"
            aria-expanded=move || is_open().to_string()
        >
            <Icon name=IconName::History />
        </button>
    }
}

// ---- When a copy is from ----

fn format(date: &Date, options: &[(&str, &str)]) -> String {
    let object = Object::new();
    for (key, value) in options {
        let _ = Reflect::set(&object, &JsValue::from_str(key), &JsValue::from_str(value));
    }
    // In the system's language. Naming one fails on systems with an odd name for it.
    let format = Reflect::get(date, &JsValue::from_str("toLocaleString")).map(Function::from);
    let text = format.and_then(|format| format.call2(date, &JsValue::UNDEFINED, &object));
    text.ok().and_then(|text| text.as_string()).unwrap_or_else(|| date.to_iso_string().into())
}

fn date(version: Version) -> Date {
    Date::new(&JsValue::from_f64(version.time as f64))
}

fn clock(version: Version) -> String {
    format(&date(version), &[("hour", "numeric"), ("minute", "2-digit")])
}

fn day(version: Version) -> String {
    let date = date(version);
    let is = |other: &Date| date.to_date_string() == other.to_date_string();
    let today = Date::new_0();
    let yesterday = Date::new_0();
    yesterday.set_date(yesterday.get_date().wrapping_sub(1));
    if is(&today) {
        "Today".into()
    } else if is(&yesterday) {
        "Yesterday".into()
    } else if date.get_full_year() == today.get_full_year() {
        format(&date, &[("weekday", "short"), ("month", "long"), ("day", "numeric")])
    } else {
        format(&date, &[("year", "numeric"), ("month", "long"), ("day", "numeric")])
    }
}

fn who(version: Version, is_first: bool) -> &'static str {
    match version.by {
        ChangedBy::Here => "You",
        ChangedBy::Restored => "Restored",
        // Nobody knows who wrote what was there from the start.
        ChangedBy::Elsewhere if is_first => "First copy",
        ChangedBy::Elsewhere => "Another app",
    }
}

fn on_key(state: &AppState, event: &KeyboardEvent) {
    let command = if tauri_ipc::is_mac() { event.meta_key() } else { event.ctrl_key() };
    let has_modifier = event.meta_key() || event.ctrl_key() || event.alt_key() || event.shift_key();
    match event.key().as_str() {
        "z" if command && !event.shift_key() && !event.alt_key() => history::undo(state),
        _ if has_modifier => return,
        // They resize the panel there.
        "ArrowDown" | "ArrowUp" if closest(event, ".resizer").is_some() => return,
        "ArrowDown" => history::step(state, true),
        "ArrowUp" => history::step(state, false),
        "Escape" => history::close(state),
        _ => return,
    }
    event.prevent_default();
    event.stop_propagation();
}

/// What the picked copy says, and how the note is different.
#[component]
pub fn HistoryView() -> impl IntoView {
    let state = use_app_state();
    let scroller = NodeRef::<html::Div>::new();
    let show_all = RwSignal::new(false);
    let picked = Memo::new(move |_| state.history.with(|session| session.as_ref()?.picked));
    let has_copy = Memo::new(move |_| state.history.with(|session| session.as_ref().is_some_and(|s| s.copy.is_some())));
    let is_empty = Memo::new(move |_| {
        state.history.with(|session| session.as_ref().is_some_and(|s| s.loaded && s.picked.is_none()))
    });
    let can_undo = Memo::new(move |_| {
        state.history.with(|session| session.as_ref().is_some_and(|s| state.active_file_content.with(|note| s.can_undo(note))))
    });
    // What the note says comes first, so green is what restoring brings back.
    let page = Memo::new(move |_| {
        let show_all = show_all.get();
        let copy = state.history.with(|session| session.as_ref()?.copy.clone());
        let Some(copy) = copy else { return Vec::new() };
        match Review::new(state.active_file_content.get(), copy.clone()) {
            Some(review) => blocks(&review, show_all),
            None => vec![Block::Same(lines(&copy).into_iter().map(str::to_owned).collect())],
        }
    });
    let count = Memo::new(move |_| page.with(|page| page.iter().filter(|block| matches!(block, Block::Change { .. })).count()));

    // Picking an editor mode, or a place in the note, goes back to the editor.
    Effect::new(move |before: Option<()>| {
        state.editor_mode.track();
        if before.is_some() {
            history::close(&state);
        }
    });
    Effect::new(move |_| {
        if state.place.with(Option::is_some) {
            history::close(&state);
        }
    });
    // Another copy starts at the top.
    Effect::new(move |_| {
        picked.track();
        show_all.set(false);
        if let Some(scroller) = scroller.get() {
            scroller.set_scroll_top(0);
        }
    });

    // Clicking a button would take the keyboard away from the list.
    let keep_focus = |event: MouseEvent| event.prevent_default();
    let block = move |block: Block| match block {
        Block::Same(lines) => same_lines(lines).into_any(),
        Block::Hidden(count) => view! {
            <button class="review-hidden" on:mousedown=keep_focus on:click=move |_| show_all.set(true)>
                {format!("Show {count} unchanged lines")}
            </button>
        }
        .into_any(),
        Block::Change { index, old, new } => view! {
            <div class="review-change">
                {changed_lines(old, new)}
                <div class="review-choice">
                    <button
                        class="review-button"
                        title="Bring back only this part"
                        on:mousedown=keep_focus
                        on:click=move |_| history::restore(&state, Some(index))
                    >
                        "Restore this part"
                    </button>
                </div>
            </div>
        }
        .into_any(),
    };
    let title = move || match picked.get() {
        Some(version) => format!("{}, {}", day(version), clock(version)),
        None => "Version history".into(),
    };
    let hint = move || match count.get() {
        _ if !has_copy.get() => String::new(),
        0 => "The same as your note now".into(),
        count => format!("{}. Red is your note now, green is this copy", count_text(count)),
    };

    view! {
        <section class="review" aria-label="Earlier copy" on:keydown=move |event| on_key(&state, &event)>
            <div class="review-bar">
                <span class="review-bar-text" role="status">
                    {title}
                    <span class="review-hint">{hint}</span>
                </span>
                <Show when=move || can_undo.get()>
                    <button class="review-button" on:mousedown=keep_focus on:click=move |_| history::undo(&state)
                        title=if tauri_ipc::is_mac() { "Undo (\u{2318}Z)" } else { "Undo (Ctrl+Z)" }>
                        "Undo"
                    </button>
                </Show>
                <button class="review-button primary" disabled=move || count.get() == 0
                    on:mousedown=keep_focus on:click=move |_| history::restore(&state, None)>
                    "Restore this copy"
                </button>
                <button class="review-button" title="Back to the note (Esc)"
                    on:mousedown=keep_focus on:click=move |_| history::close(&state)>
                    "Done"
                </button>
            </div>
            <div class="review-scroller" node_ref=scroller>
                <Show when=move || is_empty.get()>
                    <p class="history-empty">
                        "There are no earlier copies of this note yet. RustyNotes keeps one each time the note changes."
                    </p>
                </Show>
                {move || page.get().into_iter().map(block).collect_view()}
            </div>
        </section>
    }
}

/// The copies of the note, by day.
#[component]
pub fn VersionList() -> impl IntoView {
    let state = use_app_state();
    let list = NodeRef::<html::Aside>::new();
    let versions = Memo::new(move |_| {
        state.history.with(|session| session.as_ref().map(|session| session.versions.clone()).unwrap_or_default())
    });
    let picked = Memo::new(move |_| state.history.with(|session| session.as_ref()?.picked));

    // A save makes a new one.
    Effect::new(move |_| {
        (state.disk_content.track(), state.active_file_path.track());
        history::load(&state);
    });
    // Keep the keys working, and the picked one in view.
    Effect::new(move |_| {
        (versions.track(), picked.track());
        let Some(list) = list.get() else { return };
        request_animation_frame(move || {
            let _ = list.focus();
            let Some(row) = list.query_selector(".version.picked").ok().flatten() else { return };
            let (area, row) = (list.get_bounding_client_rect(), row.get_bounding_client_rect());
            if row.top() < area.top() {
                list.set_scroll_top(list.scroll_top() + (row.top() - area.top() - 40.0) as i32);
            } else if row.bottom() > area.bottom() {
                list.set_scroll_top(list.scroll_top() + (row.bottom() - area.bottom() + 12.0) as i32);
            }
        });
    });

    let rows = move || {
        let versions = versions.get();
        let count = versions.len();
        let mut last_day = String::new();
        let row = |(index, version): (usize, Version)| {
            let day = day(version);
            let heading = (day != last_day).then(|| view! { <div class="note-panel-heading">{day.clone()}</div> });
            last_day = day;
            let who = move || {
                if index == 0 && !state.is_dirty.get() { "Now" } else { who(version, index + 1 == count) }
            };
            view! {
                {heading}
                <button
                    class="version"
                    class:picked=move || picked.get() == Some(version)
                    aria-current=move || (picked.get() == Some(version)).to_string()
                    tabindex="-1"
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| history::pick(&state, version)
                >
                    <span>{clock(version)}</span>
                    <span class="version-by">{who}</span>
                </button>
            }
        };
        versions.into_iter().enumerate().map(row).collect_view()
    };
    view! {
        <Resizer pane=Pane::NotePanel />
        <aside class="note-panel versions" aria-label="Version history" tabindex="0" node_ref=list
            on:keydown=move |event| on_key(&state, &event)>
            {rows}
        </aside>
    }
}
