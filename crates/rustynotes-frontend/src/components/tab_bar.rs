//! The tabs above the note, with the names of the stacks that hold some of them.
//! They can be dragged along the bar, and onto each other to stack them.

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, KeyboardEvent, MouseEvent, PointerEvent};

use super::context_menu::{self, folder_item, item};
use super::icon::{Icon, IconName};
use super::navigation::without_ending;
use crate::state::{use_app_state, AppState, PendingAction};
use crate::tabs::{Piece, Spot, Tabs};
use crate::{phone, save, tauri_ipc};

/// What the bar shows, from left to right.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Shown {
    /// The name of a stack, by its id. Its tabs follow, unless it is folded.
    Stack(u32),
    Tab { id: u32, name: String, path: Option<String>, draft: bool, stacked: bool },
}

fn shown(tabs: &Tabs) -> Vec<Shown> {
    let mut shown = Vec::new();
    let mut last = None;
    for (tab, name) in tabs.list.iter().zip(tabs.names()) {
        if let Some(stack) = tab.stack.filter(|_| tab.stack != last) {
            shown.push(Shown::Stack(stack));
        }
        last = tab.stack;
        if !tabs.is_folded(tab) {
            shown.push(Shown::Tab { id: tab.id, name, path: tab.path.clone(), draft: tab.draft.is_some(), stacked: tab.stack.is_some() });
        }
    }
    shown
}

/// How far the pointer moves before it drags, in pixels. A click may shake.
const SHAKE: i32 = 5;
/// How far above or under the bar a tab can be let go.
const STRAY: f64 = 40.0;

#[derive(Clone, Copy)]
struct Drag {
    piece: Piece,
    from: i32,
    moved: bool,
}

/// The tab or stack that an element of the bar stands for.
fn piece_of(element: &Element) -> Option<Piece> {
    let id = |name| element.get_attribute(name)?.parse().ok();
    id("data-tab").map(Piece::Tab).or_else(|| id("data-stack").map(Piece::Stack))
}

/// Where a piece goes when it is let go at `share` of the width of another.
fn spot_at(piece: Piece, other: Piece, share: f64, folded: bool) -> Spot {
    match (piece, other) {
        (Piece::Tab(_), Piece::Tab(id)) if share < 0.3 => Spot::Before(id),
        (Piece::Tab(_), Piece::Tab(id)) if share > 0.7 => Spot::After(id),
        (Piece::Tab(_), Piece::Tab(id)) => Spot::With(id),
        (Piece::Tab(_), Piece::Stack(id)) if share < 0.25 => Spot::Ahead(id),
        // Its tabs are in between when it isn't folded.
        (Piece::Tab(_), Piece::Stack(id)) if share > 0.75 && folded => Spot::Past(id),
        (Piece::Tab(_), Piece::Stack(id)) => Spot::In(id),
        (Piece::Stack(_), Piece::Tab(id)) => if share < 0.5 { Spot::Before(id) } else { Spot::After(id) },
        (Piece::Stack(_), Piece::Stack(id)) => if share < 0.5 { Spot::Ahead(id) } else { Spot::Past(id) },
    }
}

/// Where `piece` goes when it is let go at this point of the window.
fn spot(state: &AppState, bar: &Element, piece: Piece, x: f64, y: f64) -> Option<Spot> {
    let bounds = bar.get_bounding_client_rect();
    if y < bounds.top() - STRAY || y > bounds.bottom() + STRAY || x < bounds.left() {
        return None;
    }
    let middle = (bounds.top() + bounds.bottom()) / 2.0;
    let other = document().element_from_point(x as f32, middle as f32)?.closest("[data-tab], [data-stack]").ok()?;
    let Some(other) = other else {
        let end = bar.query_selector(".tabs").ok()??.last_element_child()?.get_bounding_client_rect().right();
        return (x >= end).then_some(Spot::End);
    };
    let (place, other) = (other.get_bounding_client_rect(), piece_of(&other)?);
    if other == piece {
        return None;
    }
    let is_folded = matches!(other, Piece::Stack(id) if state.tabs.with_untracked(|tabs| tabs.stack(id).is_some_and(|stack| stack.folded)));
    Some(spot_at(piece, other, (x - place.left()) / place.width(), is_folded))
}

#[component]
pub fn TabBar() -> impl IntoView {
    let state = use_app_state();
    let tabs = state.tabs;
    let rows = Memo::new(move |_| tabs.with(shown));
    let current = Memo::new(move |_| tabs.with(Tabs::current));
    let keys = if tauri_ipc::is_mac() { ["\u{2318}W", "\u{2318}T"] } else { ["Ctrl+W", "Ctrl+T"] };
    // One tab shows too, so that it is plain that there can be more.
    let is_shown = Memo::new(move |_| {
        rows.with(Vec::len) > 1 || !phone::is_phone() && (state.active_file_path.with(Option::is_some) || state.is_dirty.get())
    });
    let renaming = RwSignal::new(None::<u32>);

    // Keep the current one in view.
    let bar = NodeRef::<html::Div>::new();
    Effect::new(move |_| {
        (current.track(), rows.track());
        crate::components::navigation::file_list::request_animation_frame(move || {
            let tab = bar.try_get_untracked().flatten().and_then(|bar| bar.query_selector(".current").ok()?);
            if let Some(tab) = tab {
                tab.scroll_into_view_with_bool(false);
            }
        });
    });

    // ---- Dragging ----

    let drag = StoredValue::new(None::<Drag>);
    let dragged = RwSignal::new(None::<Piece>);
    let target = RwSignal::new(None::<Spot>);
    let start = move |event: PointerEvent, piece: Piece| {
        if event.button() == 0 {
            drag.set_value(Some(Drag { piece, from: event.client_x(), moved: false }));
        }
    };
    let stop = move || {
        drag.set_value(None);
        dragged.set(None);
        target.set(None);
    };
    let on_move = window_event_listener(leptos::ev::pointermove, move |event| {
        let Some(mut now) = drag.get_value() else { return };
        // It was let go outside the window.
        if event.buttons() & 1 == 0 {
            return stop();
        }
        if !now.moved {
            if (event.client_x() - now.from).abs() < SHAKE {
                return;
            }
            now.moved = true;
            drag.set_value(Some(now));
            dragged.set(Some(now.piece));
        }
        let Some(bar) = bar.get_untracked().and_then(|bar| bar.parent_element()) else { return };
        let to = spot(&state, &bar, now.piece, event.client_x().into(), event.client_y().into());
        if target.get_untracked() != to {
            target.set(to);
        }
    });
    let on_up = window_event_listener(leptos::ev::pointerup, move |_| {
        if let (Some(piece), Some(to)) = (dragged.get_untracked(), target.get_untracked()) {
            tabs.update(|tabs| tabs.move_to(piece, to));
        }
        // The click that follows is not for the tab.
        if dragged.get_untracked().is_some() {
            gloo_timers::callback::Timeout::new(0, stop).forget();
        } else {
            stop();
        }
    });
    let on_cancel = window_event_listener(leptos::ev::pointercancel, move |_| stop());
    let on_escape = window_event_listener(leptos::ev::keydown, move |event| if event.key() == "Escape" { stop() });
    on_cleanup(move || {
        on_move.remove();
        on_up.remove();
        on_cancel.remove();
        on_escape.remove();
    });
    let was_dragged = move || dragged.get_untracked().is_some();

    // ---- Tabs ----

    let tab = move |id: u32, name: String, path: Option<String>, draft: bool, stacked: bool| {
        // The inbox is in place of the note.
        let is_current = move || current.get() == id && !state.inbox.is_open.get();
        let is_dirty = move || draft || (is_current() && state.is_dirty.get());
        let close = move |event: MouseEvent| {
            event.prevent_default();
            save::close_tab(&state, id);
        };
        let own_path = path.clone();
        let open_menu = move |event: MouseEvent| {
            let mut items = vec![item("Close Tab", keys[0], move |state| save::close_tab(state, id))];
            let (stack, count) = tabs.with_untracked(|tabs| (tabs.get(id).and_then(|tab| tab.stack), tabs.list.len()));
            if count > 1 {
                items.push(item("Close Other Tabs", "", move |state| close_all_but(state, id)));
            }
            if stack.is_some() {
                items.push(item("Take Out of Stack", "", move |state| take_out_tab(state, id)));
            } else if left_of(&state, id).is_some() {
                items.push(item("Stack with Tab on the Left", "", move |state| stack_left(state, id)));
            }
            if let Some(folder) = own_path.as_deref().and_then(parent) {
                items.push(folder_item(folder));
            }
            context_menu::show(&state, &event, items);
        };
        view! {
            <div
                class="tab"
                class:current=is_current
                class:dirty=is_dirty
                class:stacked=stacked
                class:dragged=move || dragged.get() == Some(Piece::Tab(id))
                class:drop-before=move || target.get() == Some(Spot::Before(id))
                class:drop-after=move || target.get() == Some(Spot::After(id))
                class:drop-in=move || target.get() == Some(Spot::With(id))
                data-tab=id.to_string()
                // The middle button.
                on:auxclick=move |event| if event.button() == 1 { close(event) }
                on:contextmenu=open_menu
                on:pointerdown=move |event| start(event, Piece::Tab(id))
            >
                <button
                    class="tab-name"
                    role="tab"
                    aria-selected=move || is_current().to_string()
                    title=path.unwrap_or_else(|| name.clone())
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| if !was_dragged() { save::show_tab(&state, id) }
                >
                    {without_ending(&name).to_owned()}
                </button>
                <button
                    class="tab-close"
                    title=format!("Close tab ({})", keys[0])
                    aria-label=move || format!("Close {name}{}", if is_dirty() { ", not saved" } else { "" })
                    on:mousedown=|event| event.prevent_default()
                    on:pointerdown=|event| event.stop_propagation()
                    on:click=close
                >
                    <Icon name=IconName::Close />
                </button>
            </div>
        }
    };

    // ---- Stacks ----

    let stack = move |id: u32| {
        let about = Memo::new(move |_| {
            tabs.with(|tabs| {
                let stack = tabs.stack(id)?;
                Some((stack.name.clone(), stack.folded, tabs.in_stack(id).len()))
            })
        });
        let name = move || about.get().map(|about| about.0).unwrap_or_default();
        let is_folded = move || about.get().is_some_and(|about| about.1);
        let count = move || about.get().map_or(0, |about| about.2);
        // The current tab and unsaved edits of the tabs that don't show.
        let holds_current = move || is_folded() && !state.inbox.is_open.get() && tabs.with(|tabs| tabs.current_stack() == Some(id));
        let is_dirty = move || {
            is_folded()
                && (holds_current() && state.is_dirty.get()
                    || tabs.with(|tabs| tabs.list.iter().any(|tab| tab.stack == Some(id) && tab.draft.is_some())))
        };
        let fold = move |folded| tabs.update(|tabs| tabs.fold(id, folded));
        let open_menu = move |event: MouseEvent| {
            let folded = untrack(is_folded);
            let items = vec![
                item(if folded { "Unfold" } else { "Fold" }, "", move |_| fold(!folded)),
                item("Rename\u{2026}", "", move |_| renaming.set(Some(id))),
                item("Unstack and Keep Tabs", "", move |state| state.tabs.update(|tabs| tabs.unstack(id))),
                item(format!("Close {} Tabs", untrack(count)), "", move |state| close_whole(state, id)),
            ];
            context_menu::show(&state, &event, items);
        };
        let label = move || {
            view! {
                <button
                    class="stack-name"
                    title=move || format!("{} {}. Double-click to rename", if is_folded() { "Unfold" } else { "Fold" }, name())
                    aria-expanded=move || (!is_folded()).to_string()
                    aria-label=move || format!("Stack {}, {} tabs", name(), count())
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| if !was_dragged() { fold(!untrack(is_folded)) }
                    on:dblclick=move |_| renaming.set(Some(id))
                >
                    <Icon name=IconName::ChevronRight />
                    <span class="name">{name}</span>
                    <span class="stack-count">{count}</span>
                </button>
            }
        };
        let input = NodeRef::<html::Input>::new();
        Effect::new(move |_| {
            if let Some(input) = input.get() {
                let _ = input.focus();
                input.select();
            }
        });
        let done = move |keep: bool| {
            if renaming.get_untracked() != Some(id) {
                return;
            }
            if let Some(input) = input.get_untracked().filter(|_| keep) {
                tabs.update(|tabs| tabs.rename_stack(id, &input.value()));
            }
            renaming.set(None);
        };
        let rename = move || {
            view! {
                <input
                    class="stack-input"
                    type="text"
                    aria-label="Name of the stack"
                    spellcheck="false"
                    autocomplete="off"
                    node_ref=input
                    prop:value=untrack(name)
                    on:pointerdown=|event| event.stop_propagation()
                    on:blur=move |_| done(true)
                    on:keydown=move |event: KeyboardEvent| {
                        event.stop_propagation();
                        match event.key().as_str() {
                            "Enter" if !event.is_composing() => done(true),
                            "Escape" => done(false),
                            _ => return,
                        }
                        save::focus_editor();
                    }
                />
            }
        };
        view! {
            <div
                class="tab-stack"
                class:folded=is_folded
                class:current=holds_current
                class:dirty=is_dirty
                class:dragged=move || dragged.get() == Some(Piece::Stack(id))
                class:drop-before=move || target.get() == Some(Spot::Ahead(id))
                class:drop-after=move || target.get() == Some(Spot::Past(id))
                class:drop-in=move || target.get() == Some(Spot::In(id))
                data-stack=id.to_string()
                on:contextmenu=open_menu
                on:pointerdown=move |event| start(event, Piece::Stack(id))
            >
                <Show when=move || renaming.get() == Some(id) fallback=label>{rename()}</Show>
            </div>
        }
    };

    view! {
        <Show when=move || is_shown.get()>
            <div class="tab-bar" class:dragging=move || dragged.get().is_some() class:drop-end=move || target.get() == Some(Spot::End)>
                <div class="tabs" role="tablist" aria-label="Open notes" node_ref=bar>
                    <For
                        each=move || rows.get()
                        key=Clone::clone
                        children=move |row| match row {
                            Shown::Stack(id) => stack(id).into_any(),
                            Shown::Tab { id, name, path, draft, stacked } => tab(id, name, path, draft, stacked).into_any(),
                        }
                    />
                </div>
                <button
                    class="tab-new"
                    title=format!("New tab ({})", keys[1])
                    aria-label="New tab"
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| save::new_tab(&state)
                >
                    <Icon name=IconName::Plus />
                </button>
            </div>
        </Show>
    }
}

/// The menu items for tabs, which only the folder window has.
pub fn init_menu() {
    let state = use_app_state();
    tauri_ipc::listen_window_event("menu:new-tab", move || save::new_tab(&state));
    tauri_ipc::listen_window_event("menu:close-tab", move || close_current(&state));
}

fn current(state: &AppState) -> u32 {
    state.tabs.with_untracked(Tabs::current)
}

/// Close the tab on screen, or the window with the last one.
pub fn close_current(state: &AppState) {
    if state.tabs.with_untracked(|tabs| tabs.list.len() > 1) {
        save::close_tab(state, current(state));
    } else {
        save::guard(state, PendingAction::CloseWindow);
    }
}

fn close_all_but(state: &AppState, id: u32) {
    let others = state.tabs.with_untracked(|tabs| tabs.list.iter().map(|tab| tab.id).filter(|other| *other != id).collect());
    save::close_tabs(state, others);
}

pub fn close_others(state: &AppState) {
    close_all_but(state, current(state));
}

fn close_whole(state: &AppState, stack: u32) {
    save::close_tabs(state, state.tabs.with_untracked(|tabs| tabs.in_stack(stack)));
}

pub fn close_stack(state: &AppState) {
    if let Some(stack) = state.tabs.with_untracked(Tabs::current_stack) {
        close_whole(state, stack);
    }
}

fn take_out_tab(state: &AppState, id: u32) {
    state.tabs.update(|tabs| {
        if let Some(stack) = tabs.get(id).and_then(|tab| tab.stack) {
            tabs.move_to(Piece::Tab(id), Spot::Past(stack));
        }
    });
}

pub fn take_out(state: &AppState) {
    take_out_tab(state, current(state));
}

/// The tab before this one.
fn left_of(state: &AppState, id: u32) -> Option<u32> {
    state.tabs.with_untracked(|tabs| {
        let at = tabs.list.iter().position(|tab| tab.id == id)?;
        Some(tabs.list[at.checked_sub(1)?].id)
    })
}

fn stack_left(state: &AppState, id: u32) {
    if let Some(left) = left_of(state, id) {
        state.tabs.update(|tabs| tabs.move_to(Piece::Tab(id), Spot::With(left)));
    }
}

pub fn stack_with_left(state: &AppState) {
    stack_left(state, current(state));
}

/// The folder that a note is in.
fn parent(path: &str) -> Option<String> {
    path.rsplit_once(['/', '\\']).map(|(folder, _)| folder.to_owned())
}

/// Open the notes beside the one on screen.
pub fn open_own_folder(state: &AppState) {
    if let Some(folder) = state.active_file_path.get_untracked().as_deref().and_then(parent) {
        save::open_folder(state, folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_a_tab_stacks() {
        let (tab, other, stack) = (Piece::Tab(1), Piece::Tab(2), Piece::Stack(3));
        let drop = |share| spot_at(tab, other, share, false);
        assert_eq!([drop(0.1), drop(0.5), drop(0.9)], [Spot::Before(2), Spot::With(2), Spot::After(2)]);
        assert_eq!(spot_at(tab, stack, 0.9, false), Spot::In(3));
        assert_eq!(spot_at(tab, stack, 0.9, true), Spot::Past(3));
        assert_eq!(spot_at(stack, other, 0.5, false), Spot::After(2), "a stack doesn't go in another");
    }
}
