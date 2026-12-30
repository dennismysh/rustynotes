//! What quick capture saved, one at a time and with a key for each place it can
//! go, in place of the editor.

use js_sys::Date;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::inbox::{Capture, Target};
use web_sys::{KeyboardEvent, MouseEvent};

use super::editor::dom::closest;
use super::history_view::{clock, day};
use super::icon::{Icon, IconName};
use super::inbox_picker::InboxPicker;
use super::preview::preview::follow_link;
use crate::capture::symbols;
use crate::inbox::{self, Picking};
use crate::phone::is_phone;
use crate::state::use_app_state;
use crate::{daily, tauri_ipc, theme};

#[component]
pub fn InboxToggle() -> impl IntoView {
    let state = use_app_state();
    let is_open = state.inbox.is_open;
    let count = Memo::new(move |_| state.inbox.count());
    let label = move || match count.get() {
        0 => "Inbox".to_owned(),
        count => format!("Inbox, {count} to file"),
    };
    view! {
        <button
            class="toolbar-icon-btn inbox-toggle"
            class:active=is_open
            prop:disabled=move || !state.has_folder()
            on:click=move |_| inbox::toggle(&state)
            title=move || format!("{} ({})", label(), inbox::shortcut())
            aria-label=label
            aria-expanded=move || is_open.get().to_string()
        >
            <Icon name=IconName::Inbox />
            <Show when=move || { count.get() > 0 }>
                <InboxCount />
            </Show>
        </button>
    }
}

/// How many there are to file, on the button.
#[component]
pub fn InboxCount() -> impl IntoView {
    let state = use_app_state();
    let count = Memo::new(move |_| state.inbox.count());
    view! { <span class="inbox-count" aria-hidden="true">{move || if count.get() > 99 { "99+".to_owned() } else { count.get().to_string() }}</span> }
}

/// When a capture was made, for people. `time` is as in `2026-12-29 15:06`.
fn when(time: &str) -> String {
    let numbers: Vec<u32> = time.split(['-', ' ', ':']).filter_map(|part| part.parse().ok()).collect();
    let [year, month, date, hours, minutes] = numbers[..] else { return time.to_owned() };
    let date = Date::new_with_year_month_day_hr_min(year, month as i32 - 1, date as i32, hours as i32, minutes as i32);
    format!("{}, {}", day(&date), clock(&date))
}

/// A capture that is on screen, and its text as HTML.
#[derive(Clone, PartialEq)]
struct Shown {
    capture: Capture,
    html: String,
}

#[component]
pub fn InboxView() -> impl IntoView {
    let state = use_app_state();
    let own = state.inbox;
    let mac = tauri_ipc::is_mac();
    let page = NodeRef::<html::Section>::new();
    let scroller = NodeRef::<html::Div>::new();
    let count = Memo::new(move |_| own.count());
    let capture = Memo::new(move |_| own.capture());
    let shown: RwSignal<Option<Shown>> = RwSignal::new(None);

    // Picking an editor mode, a note or a place in one goes back to the editor.
    let note = Memo::new(move |_| (state.active_file_path.get(), state.tabs.with(|tabs| tabs.current())));
    Effect::new(move |before: Option<()>| {
        (state.editor_mode.track(), note.track());
        if before.is_some() {
            inbox::close(&state);
        }
    });
    Effect::new(move |_| {
        if state.place.with(Option::is_some) {
            inbox::close(&state);
        }
    });

    let colors = theme::current_colors(&state);
    Effect::new(move |_| {
        let (capture, colors) = (capture.get(), colors.get());
        let Some(capture) = capture else {
            shown.set(None);
            return;
        };
        let path = own.found.with_untracked(|inbox| inbox.path.clone());
        spawn_local(async move {
            let html = tauri_ipc::parse_markdown(&capture.text, path.as_deref(), Some(&colors)).await;
            // Another one can be next by now.
            if own.is_open.get_untracked() && untrack(|| own.capture()).as_ref() == Some(&capture) {
                match html {
                    Ok(html) => {
                        shown.try_set(Some(Shown { capture, html }));
                    }
                    Err(e) => own.error.set(format!("Could not show it: {e}")),
                }
            }
        });
    });
    // Another one starts at the top.
    let place = Memo::new(move |_| shown.with(|shown| shown.as_ref().map(|shown| shown.capture.line)));
    Effect::new(move |_| {
        (place.track(), own.count());
        if let Some(scroller) = scroller.get() {
            scroller.set_scroll_top(0);
        }
    });

    // Keep the keys working.
    Effect::new(move |_| {
        if own.picking.get().is_none() {
            let page = page.get();
            request_animation_frame(move || {
                if let Some(page) = page {
                    let _ = page.focus();
                }
            });
        }
    });

    // Only what the person has seen is filed.
    let seen = move || {
        let shown = shown.get_untracked().map(|shown| shown.capture);
        shown.filter(|shown| capture.get_untracked().as_ref() == Some(shown))
    };
    let file = move |to: Target| {
        if let Some(capture) = seen() {
            inbox::file(&state, capture, to);
        }
    };
    let pick = move |picking: Picking| {
        if seen().is_some() {
            own.error.set(String::new());
            own.picking.set(Some(picking));
        }
    };

    let on_key = move |event: KeyboardEvent| {
        // The picker has its own keys.
        if event.is_composing() || own.picking.get_untracked().is_some() {
            return;
        }
        let command = if mac { event.meta_key() } else { event.ctrl_key() };
        let has_modifier = event.meta_key() || event.ctrl_key() || event.alt_key() || event.shift_key();
        match event.key().to_lowercase().as_str() {
            "z" if command && !event.shift_key() && !event.alt_key() => inbox::undo(&state),
            _ if has_modifier => return,
            "arrowdown" => inbox::step(&state, true),
            "arrowup" => inbox::step(&state, false),
            "escape" => inbox::toggle(&state),
            // On a button or a link it presses that.
            "enter" if closest(&event, "button, a").is_some() => return,
            // Held down, they would go through all of them unseen.
            "a" | "n" | "t" | "d" | "backspace" | "delete" | "enter" if event.repeat() => {}
            "a" => pick(Picking::Note),
            "n" => pick(Picking::New),
            "t" => file(Target::Tasks),
            "d" => file(Target::Daily(daily::now())),
            "backspace" | "delete" => file(Target::Nowhere),
            "enter" => inbox::edit(&state),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };
    // Clicking a button would take the keyboard away from the page.
    let keep_focus = |event: MouseEvent| event.prevent_default();

    let title = move || match count.get() {
        0 => "Inbox".to_owned(),
        count => format!("Inbox, {} of {count}", own.at.get() + 1),
    };
    let is_last = move || own.at.get() + 1 >= count.get();
    let last = Memo::new(move |_| own.last());
    let empty_hint = move || {
        if is_phone() {
            return "Share text, links or pictures from another app to RustyNotes, and they wait here.".to_owned();
        }
        let capture = state.app_config.with(|config| config.as_ref().map(|config| (config.capture_shortcut.clone(), config.capture_to_daily)));
        let (keys, is_daily) = capture.unwrap_or_default();
        match keys.as_str() {
            _ if is_daily => "Quick capture saves to today's note. Pick the inbox in Settings to go through your thoughts here.".to_owned(),
            "" => "Quick capture is off. Turn it on in Settings to save a thought here from any app.".to_owned(),
            keys => format!("Press {} in any app to save a thought here.", symbols(keys)),
        }
    };
    let choice = move |key: &'static str, label: &'static str, title: &'static str, run: Callback<()>| {
        view! {
            <button class="review-button" title=title on:mousedown=keep_focus on:click=move |_| run.run(())>
                {label}
                <kbd>{key}</kbd>
            </button>
        }
    };

    view! {
        <section class="review inbox" aria-label="Inbox" tabindex="-1" node_ref=page on:keydown=on_key>
            <div class="review-bar">
                <span class="review-bar-text" role="status">
                    {title}
                    <span class="review-hint">{move || last.get()}</span>
                </span>
                <Show when=move || last.with(Option::is_some)>
                    <button class="review-button" title=if mac { "Undo (\u{2318}Z)" } else { "Undo (Ctrl+Z)" }
                        on:mousedown=keep_focus on:click=move |_| inbox::undo(&state)>
                        "Undo"
                    </button>
                </Show>
                <button class="review-button" title="Previous (\u{2191})" aria-label="Previous"
                    disabled=move || own.at.get() == 0 on:mousedown=keep_focus on:click=move |_| inbox::step(&state, false)>
                    <Icon name=IconName::ChevronUp />
                </button>
                <button class="review-button" title="Next (\u{2193})" aria-label="Next"
                    disabled=is_last on:mousedown=keep_focus on:click=move |_| inbox::step(&state, true)>
                    <Icon name=IconName::ChevronDown />
                </button>
                <button class="review-button" title="Back to the note (Esc)"
                    on:mousedown=keep_focus on:click=move |_| inbox::toggle(&state)>
                    "Done"
                </button>
            </div>
            <div class="inbox-page" node_ref=scroller>
                {move || shown.get().map(|Shown { capture, html }| view! {
                    <div class="inbox-time">{when(&capture.time)}{capture.from_claude.then_some(", from Claude")}</div>
                    <div class="markdown-content" inner_html=html on:click=move |event| follow_link(&state, &event) />
                })}
                <Show when=move || count.get() == 0>
                    <div class="inbox-empty">
                        <p>"Nothing to file"</p>
                        <p class="review-hint">{empty_hint}</p>
                    </div>
                </Show>
            </div>
            <Show when=move || { count.get() > 0 }>
                <div class="inbox-foot">
                    <p class="capture-error" role="alert">{own.error}</p>
                    {move || match (own.picking.get(), capture.get()) {
                        (Some(picking), Some(capture)) => view! { <InboxPicker picking=picking capture=capture /> }.into_any(),
                        _ => view! {
                            <div class="inbox-choices">
                                {choice("A", "Add to a note", "Add it to the end of a note", Callback::new(move |()| pick(Picking::Note)))}
                                {choice("N", "New note", "Make it a note of its own", Callback::new(move |()| pick(Picking::New)))}
                                {choice("T", "Task", "Add it to Tasks as a task", Callback::new(move |()| file(Target::Tasks)))}
                                {choice("D", "Today's note", "Add it to the end of today's note", Callback::new(move |()| file(Target::Daily(daily::now()))))}
                                {choice("\u{232b}", "Delete", "Delete it", Callback::new(move |()| file(Target::Nowhere)))}
                                {choice("\u{21a9}", "Edit", "Open the inbox note here", Callback::new(move |()| inbox::edit(&state)))}
                            </div>
                        }
                        .into_any(),
                    }}
                </div>
            </Show>
        </section>
    }
}
