//! The bar at the top of the app on a phone, and asking for the name of a new
//! note. `phone.rs` keeps track of what is under the bar.

use leptos::html;
use leptos::prelude::*;
use rustynotes_common::EditorMode;

use super::export_menu::close_on_click_outside;
use super::find_bar;
use super::icon::{Icon, IconName};
use super::save_indicator::SaveIndicator;
use super::toolbar::forget_saved;
use crate::export::{self, Action};
use crate::phone::{self, Screen};
use crate::state::{use_app_state, AppState};
use crate::{daily, save};

#[component]
fn BarButton(label: &'static str, icon: IconName, on_press: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button class="toolbar-icon-btn" aria-label=label on:click=move |_| on_press()>
            <Icon name=icon />
        </button>
    }
}

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::List | Screen::Naming => "Notes",
        Screen::Note => "",
        Screen::Outline => "Outline",
        Screen::Versions => "Earlier versions",
        Screen::Tasks => "Tasks",
        Screen::Settings => "Settings",
    }
}

#[component]
pub fn PhoneBar() -> impl IntoView {
    let state = use_app_state();
    forget_saved(state.save_status);
    let screen = Memo::new(move |_| state.phone.screen());
    let toggle_search = move || {
        if state.show_search.get_untracked() {
            state.show_search.set(false);
        } else {
            save::open_file_filter(&state);
        }
    };
    let bar = move || match screen.get() {
        Screen::List | Screen::Naming => view! {
            <h1 class="phone-title">{title(Screen::List)}</h1>
            <BarButton label="Search notes" icon=IconName::Search on_press=toggle_search />
            <BarButton label="Today's note" icon=IconName::Calendar on_press=move || daily::open(&state) />
            <BarButton label="New note" icon=IconName::Plus on_press=move || phone::go(&state, Screen::Naming) />
            <ListMenu />
        }
        .into_any(),
        Screen::Note => view! {
            <BarButton label="Back" icon=IconName::ChevronLeft on_press=move || { phone::back(&state); } />
            <SaveIndicator />
            <NoteMenu />
        }
        .into_any(),
        other => view! {
            <BarButton label="Back" icon=IconName::ChevronLeft on_press=move || { phone::back(&state); } />
            <h1 class="phone-title">{title(other)}</h1>
        }
        .into_any(),
    };
    view! { <header class="toolbar phone-bar">{bar}</header> }
}

/// The button at the end of the bar, with a menu.
#[component]
fn Menu(open: RwSignal<bool>, children: ChildrenFn) -> impl IntoView {
    let wrapper = NodeRef::<html::Div>::new();
    close_on_click_outside(open, wrapper);
    let children = StoredValue::new(children);
    view! {
        <div class="overflow-menu-wrapper" node_ref=wrapper>
            <button
                class="toolbar-icon-btn"
                aria-label="More"
                aria-haspopup="menu"
                aria-expanded=move || open.get().to_string()
                // The keyboard and what is selected stay.
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| open.update(|open| *open = !*open)
            >
                <Icon name=IconName::Ellipsis />
            </button>
            <Show when=move || open.get()>
                <div class="overflow-menu" role="menu">{children.with_value(|children| children())}</div>
            </Show>
        </div>
    }
}

#[component]
fn Item(open: RwSignal<bool>, label: &'static str, #[prop(optional, into)] checked: Option<Signal<bool>>, on_press: fn(&AppState)) -> impl IntoView {
    let state = use_app_state();
    view! {
        <button
            class="overflow-item"
            role=if checked.is_some() { "menuitemradio" } else { "menuitem" }
            aria-checked=move || checked.map(|checked| checked.get().to_string())
            on:mousedown=|event| event.prevent_default()
            on:click=move |_| {
                open.set(false);
                on_press(&state);
            }
        >
            {label}
            {move || checked.is_some_and(|checked| checked.get()).then(|| view! { <Icon name=IconName::Check /> })}
        </button>
    }
}

#[component]
fn ListMenu() -> impl IntoView {
    let open = RwSignal::new(false);
    view! {
        <Menu open>
            <Item open label="Tasks" on_press=|state| phone::go(state, Screen::Tasks) />
            <Item open label="New from template" on_press=daily::pick_template />
            <div class="overflow-sep" />
            <Item open label="Settings" on_press=|state| phone::go(state, Screen::Settings) />
        </Menu>
    }
}

#[component]
fn NoteMenu() -> impl IntoView {
    let state = use_app_state();
    let open = RwSignal::new(false);
    let mode = state.editor_mode;
    let is_rich = Signal::derive(move || matches!(mode.get(), EditorMode::Wysiwyg | EditorMode::Split));
    let is_source = Signal::derive(move || mode.get() == EditorMode::Source);
    let is_preview = Signal::derive(move || mode.get() == EditorMode::Preview);
    view! {
        <Menu open>
            <Item open label="Rich text" checked=is_rich on_press=|state| state.editor_mode.set(EditorMode::Wysiwyg) />
            <Item open label="Markdown source" checked=is_source on_press=|state| state.editor_mode.set(EditorMode::Source) />
            <Item open label="Preview" checked=is_preview on_press=|state| state.editor_mode.set(EditorMode::Preview) />
            <div class="overflow-sep" />
            // Source has its own way to search, with keys only.
            <Show when=move || !is_source.get()>
                <Item open label="Find in note" on_press=|state| { find_bar::open(state); } />
            </Show>
            <Item open label="Outline" on_press=|state| phone::go(state, Screen::Outline) />
            <Item open label="Earlier versions" on_press=|state| phone::go(state, Screen::Versions) />
            <Item open label="Copy as Markdown" on_press=|state| export::run(state, Action::CopyMarkdown) />
        </Menu>
    }
}

/// Asks for the name of a new note, and makes it.
#[component]
pub fn NewNote() -> impl IntoView {
    let state = use_app_state();
    let name = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
            });
        }
    });
    let make = move || {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        leptos::task::spawn_local(async move {
            if let Err(e) = phone::new_note(&state, &name.get_untracked()).await {
                error.try_set(e);
            }
            // It is gone if that worked.
            busy.try_set(false);
        });
    };
    view! {
        <div class="modal-overlay new-note" on:click=move |_| { phone::back(&state); }>
            <form
                class="modal-dialog"
                role="dialog"
                aria-modal="true"
                aria-label="New note"
                on:click=|event| event.stop_propagation()
                on:submit=move |event| {
                    event.prevent_default();
                    make();
                }
            >
                <label>
                    "Name"
                    <input
                        node_ref=input
                        type="text"
                        placeholder="Untitled"
                        autocomplete="off"
                        autocapitalize="sentences"
                        enterkeyhint="done"
                        on:input=move |event| name.set(event_target_value(&event))
                    />
                </label>
                <p class="capture-error" role="alert">{error}</p>
                <div class="modal-actions">
                    <button type="button" class="modal-btn" on:click=move |_| { phone::back(&state); }>"Cancel"</button>
                    <button type="submit" class="modal-btn primary">"Create"</button>
                </div>
            </form>
        </div>
    }
}
