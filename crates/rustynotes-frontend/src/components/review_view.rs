//! The note with what another program changed in it: old lines in red, new ones
//! in green, and a choice for each change. It takes the place of the editor.

use leptos::html;
use leptos::prelude::*;
use web_sys::{KeyboardEvent, MouseEvent};

use super::editor::dom::closest;
use super::icon::{Icon, IconName};
use crate::changes::{lines, marked, Part, Review};
use crate::review::{self, Session};
use crate::state::use_app_state;
use crate::tauri_ipc;

/// Unchanged lines that show before and after a change.
const AROUND: usize = 4;

/// Fewer hidden lines than this may as well show.
const MIN_HIDDEN: usize = 4;

/// What the page shows, from top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Same(Vec<String>),
    /// This many unchanged lines aren't shown.
    Hidden(usize),
    Change { index: usize, old: Vec<Vec<Part>>, new: Vec<Vec<Part>> },
}

pub fn blocks(review: &Review, show_all: bool) -> Vec<Block> {
    let (old, new) = (lines(&review.old), lines(&review.new));
    let mut blocks = Vec::new();
    let mut done = 0;
    for (index, hunk) in review.hunks().iter().enumerate() {
        add_same(&mut blocks, &new[done..hunk.new.start], if done == 0 { 0 } else { AROUND }, AROUND, show_all);
        done = hunk.new.end;
        let (old, new) = marked(&old[hunk.old.clone()], &new[hunk.new.clone()]);
        // The empty line that a new or deleted paragraph brings along.
        let (old, new) = if new.is_empty() { (trimmed(old), new) } else if old.is_empty() { (old, trimmed(new)) } else { (old, new) };
        blocks.push(Block::Change { index, old, new });
    }
    let before = if blocks.is_empty() { usize::MAX } else { AROUND };
    add_same(&mut blocks, &new[done..], before, 0, show_all);
    blocks
}

/// Without empty lines at the start and end, unless there is nothing else.
fn trimmed(mut lines: Vec<Vec<Part>>) -> Vec<Vec<Part>> {
    let is_empty = |line: &Vec<Part>| line.iter().all(|(text, _)| text.trim().is_empty());
    let Some(first) = lines.iter().position(|line| !is_empty(line)) else { return lines };
    let last = lines.iter().rposition(|line| !is_empty(line)).unwrap_or(first);
    lines.truncate(last + 1);
    lines.split_off(first)
}

/// Add unchanged lines: all of them, or the first `before` and last `after`.
fn add_same(blocks: &mut Vec<Block>, lines: &[&str], before: usize, after: usize, show_all: bool) {
    let mut add = |lines: &[&str]| {
        if !lines.is_empty() {
            blocks.push(Block::Same(lines.iter().map(|line| (*line).to_owned()).collect()));
        }
    };
    let shown = before.saturating_add(after);
    if show_all || lines.len() < shown.saturating_add(MIN_HIDDEN) {
        add(lines);
        return;
    }
    add(&lines[..before]);
    let (hidden, rest) = lines[before..].split_at(lines.len() - shown);
    blocks.push(Block::Hidden(hidden.len()));
    if !rest.is_empty() {
        blocks.push(Block::Same(rest.iter().map(|line| (*line).to_owned()).collect()));
    }
}

fn line(parts: Vec<Part>, sign: &'static str) -> impl IntoView {
    let parts = parts.into_iter().map(|(text, changed)| {
        if changed { view! { <mark>{text}</mark> }.into_any() } else { text.into_any() }
    });
    view! { <div class="review-line" data-sign=sign>{parts.collect_view()}</div> }
}

pub fn same_lines(lines: Vec<String>) -> impl IntoView {
    lines.into_iter().map(|text| line(vec![(text, false)], "")).collect_view()
}

/// The old lines in red, and the new ones in green.
pub fn changed_lines(old: Vec<Vec<Part>>, new: Vec<Vec<Part>>) -> impl IntoView {
    let old = (!old.is_empty()).then(|| view! {
        <del class="review-old">{old.into_iter().map(|parts| line(parts, "\u{2212}")).collect_view()}</del>
    });
    let new = (!new.is_empty()).then(|| view! {
        <ins class="review-new">{new.into_iter().map(|parts| line(parts, "+")).collect_view()}</ins>
    });
    (old, new)
}

fn title(count: usize, at: usize) -> String {
    match count {
        0 => "All changes reviewed".into(),
        count => format!("Change {} of {count}", at + 1),
    }
}

#[component]
pub fn ReviewView() -> impl IntoView {
    let state = use_app_state();
    let mac = tauri_ipc::is_mac();
    let scroller = NodeRef::<html::Div>::new();
    let show_all = RwSignal::new(false);
    let session = move |f: fn(&Session) -> usize| state.review.with(|session| session.as_ref().map_or(0, f));
    let count = Memo::new(move |_| session(|session| session.review.hunks().len()));
    let at = Memo::new(move |_| session(|session| session.at));
    let can_undo = Memo::new(move |_| session(|session| session.review.can_undo().into()) > 0);
    let is_held = Memo::new(move |_| session(|session| session.has_unsaved_edits().into()) > 0);
    let page = Memo::new(move |_| {
        let show_all = show_all.get();
        state.review.with(|session| session.as_ref().map(|session| blocks(&session.review, show_all)).unwrap_or_default())
    });

    // Picking an editor mode, or a place in the note, goes back to the editor.
    Effect::new(move |before: Option<()>| {
        state.editor_mode.track();
        if before.is_some() {
            state.review.set(None);
        }
    });
    Effect::new(move |_| {
        if state.place.with(Option::is_some) {
            state.review.set(None);
        }
    });

    // Keep the change that is next in view, and the keys working.
    Effect::new(move |_| {
        (page.track(), at.track());
        let Some(scroller) = scroller.get() else { return };
        request_animation_frame(move || {
            let _ = scroller.focus();
            let Some(change) = scroller.query_selector(".review-change.current").ok().flatten() else { return };
            let (area, change) = (scroller.get_bounding_client_rect(), change.get_bounding_client_rect());
            if change.top() < area.top() || change.bottom() > area.bottom() {
                let margin = ((area.height() - change.height()) / 3.0).max(24.0);
                scroller.set_scroll_top(scroller.scroll_top() + (change.top() - area.top() - margin) as i32);
            }
        });
    });

    let step = move |forward: bool| {
        let (at, count) = (at.get_untracked(), count.get_untracked());
        review::go_to(&state, if forward { (at + 1).min(count.saturating_sub(1)) } else { at.saturating_sub(1) });
    };
    let on_key = move |event: KeyboardEvent| {
        let command = if mac { event.meta_key() } else { event.ctrl_key() };
        let has_modifier = event.meta_key() || event.ctrl_key() || event.alt_key() || event.shift_key();
        match event.key().as_str() {
            "z" if command && !event.shift_key() && !event.alt_key() => review::undo(&state),
            _ if has_modifier => return,
            "ArrowDown" => step(true),
            "ArrowUp" => step(false),
            "Escape" => review::close(&state),
            // On a button it presses that button.
            "Enter" if closest(&event, "button").is_some() => return,
            "Enter" if count.get_untracked() == 0 => review::close(&state),
            // Held down, it would go through all of them unseen.
            "Enter" | "Backspace" | "Delete" if event.repeat() => {}
            "Enter" => review::decide(&state, at.get_untracked(), true),
            "Backspace" | "Delete" => review::decide(&state, at.get_untracked(), false),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };
    // Clicking a button would take the keyboard away from the page.
    let keep_focus = |event: MouseEvent| event.prevent_default();

    let block = move |block: Block| match block {
        Block::Same(lines) => same_lines(lines).into_any(),
        Block::Hidden(count) => view! {
            <button class="review-hidden" on:mousedown=keep_focus on:click=move |_| show_all.set(true)>
                {format!("Show {count} unchanged lines")}
            </button>
        }
        .into_any(),
        Block::Change { index, old, new } => {
            view! {
                <div
                    class="review-change"
                    class:current=move || at.get() == index
                    role="group"
                    aria-label=move || title(count.get(), index)
                    on:click=move |_| review::go_to(&state, index)
                >
                    {changed_lines(old, new)}
                    <div class="review-choice">
                        <button
                            class="review-button"
                            title="Reject this change (\u{232b})"
                            on:mousedown=keep_focus
                            on:click=move |event| {
                                event.stop_propagation();
                                review::decide(&state, index, false);
                            }
                        >
                            <Icon name=IconName::Close />
                            "Reject"
                        </button>
                        <button
                            class="review-button"
                            title="Accept this change (\u{21a9})"
                            on:mousedown=keep_focus
                            on:click=move |event| {
                                event.stop_propagation();
                                review::decide(&state, index, true);
                            }
                        >
                            <Icon name=IconName::Check />
                            "Accept"
                        </button>
                    </div>
                </div>
            }
            .into_any()
        }
    };

    let is_done = move || count.get() == 0;
    let is_last = move || at.get() + 1 >= count.get();
    view! {
        <section class="review" aria-label="Review changes" on:keydown=on_key>
            <div class="review-bar">
                <span class="review-bar-text" role="status">
                    {move || title(count.get(), at.get())}
                    <Show when=move || is_held.get()>
                        <span class="review-hint">"Red is your text, green is the other app\u{2019}s"</span>
                    </Show>
                </span>
                <button class="review-button" title="Previous change (\u{2191})" aria-label="Previous change"
                    disabled=move || at.get() == 0 on:mousedown=keep_focus on:click=move |_| step(false)>
                    <Icon name=IconName::ChevronUp />
                </button>
                <button class="review-button" title="Next change (\u{2193})" aria-label="Next change"
                    disabled=is_last on:mousedown=keep_focus on:click=move |_| step(true)>
                    <Icon name=IconName::ChevronDown />
                </button>
                <button class="review-button" title=if mac { "Undo (\u{2318}Z)" } else { "Undo (Ctrl+Z)" }
                    disabled=move || !can_undo.get() on:mousedown=keep_focus on:click=move |_| review::undo(&state)>
                    "Undo"
                </button>
                <button class="review-button" disabled=is_done on:mousedown=keep_focus
                    on:click=move |_| review::decide_all(&state, false)>
                    "Reject all"
                </button>
                <button class="review-button" disabled=is_done on:mousedown=keep_focus
                    on:click=move |_| review::decide_all(&state, true)>
                    "Accept all"
                </button>
                <button class="review-button" class:primary=is_done title="Back to the note (Esc)"
                    on:mousedown=keep_focus on:click=move |_| review::close(&state)>
                    "Done"
                </button>
            </div>
            <div class="review-scroller" node_ref=scroller tabindex="0">
                {move || page.get().into_iter().map(block).collect_view()}
            </div>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_what_is_far_from_a_change() {
        let old: String = (0..40).map(|line| format!("line {line}\n")).collect();
        let new = old.replace("line 20\n", "other\n");
        let review = Review::new(old, new).unwrap();
        let sizes = |show_all| {
            let size = |block: &Block| match block {
                Block::Same(lines) => lines.len() as i32,
                Block::Hidden(count) => -(*count as i32),
                Block::Change { old, new, .. } => (old.len() * 100 + new.len()) as i32,
            };
            blocks(&review, show_all).iter().map(size).collect::<Vec<_>>()
        };
        assert_eq!(sizes(false), [-16, 4, 101, 4, -15]);
        assert_eq!(sizes(true), [20, 101, 19]);
    }

    #[test]
    fn shows_the_whole_note_in_the_end() {
        let mut review = Review::new("a\n".repeat(30), "b\n".repeat(30)).unwrap();
        review.decide_all(true);
        assert_eq!(blocks(&review, false), [Block::Same(vec!["b".into(); 30])]);
        assert_eq!((title(3, 0), title(0, 0)), ("Change 1 of 3".into(), "All changes reviewed".into()));
    }
}
