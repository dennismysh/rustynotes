//! The bar at the top of the app on a phone, and asking for the name of a new
//! note. `phone.rs` keeps track of what is under the bar.

use leptos::html;
use leptos::prelude::*;
use rustynotes_common::EditorMode;

use super::export_menu::close_on_click_outside;
use super::find_bar;
use super::icon::{Icon, IconName};
use super::inbox_view::InboxCount;
use super::navigation::contents;
use super::save_indicator::SaveIndicator;
use super::toolbar::forget_saved;
use crate::export::{self, Action};
use crate::phone::{self, Screen};
use crate::state::{use_app_state, AppState};
use crate::{daily, inbox, note_files, save, share, tauri_ipc};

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
        Screen::List | Screen::Naming | Screen::NamingFolder | Screen::Folder => "Notes",
        Screen::Note | Screen::Renaming => "",
        Screen::Outline => "Outline",
        Screen::Versions => "Earlier versions",
        Screen::Tasks => "Tasks",
        Screen::Settings => "Settings",
        Screen::Inbox => "Inbox",
        Screen::Deleted => "Recently deleted",
        Screen::Share => "Save to RustyNotes",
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
    let has_captures = Memo::new(move |_| state.inbox.count() > 0);
    let drop_share = move || {
        if !share::back(&state) {
            tauri_ipc::leave_app("");
        }
    };
    let bar = move || match screen.get() {
        Screen::List | Screen::Naming | Screen::NamingFolder | Screen::Folder => view! {
            <h1 class="phone-title">{title(Screen::List)}</h1>
            <Show when=move || has_captures.get()>
                <button class="toolbar-icon-btn inbox-toggle" aria-label="Inbox" on:click=move |_| phone::go(&state, Screen::Inbox)>
                    <Icon name=IconName::Inbox />
                    <InboxCount />
                </button>
            </Show>
            <BarButton label="Search notes" icon=IconName::Search on_press=toggle_search />
            <BarButton label="Today's note" icon=IconName::Calendar on_press=move || daily::open(&state) />
            <BarButton label="New note" icon=IconName::Plus on_press=move || phone::go_at_top(&state, Screen::Naming) />
            <ListMenu />
        }
        .into_any(),
        Screen::Note | Screen::Renaming => view! {
            <BarButton label="Back" icon=IconName::ChevronLeft on_press=move || { phone::back(&state); } />
            <SaveIndicator />
            <NoteMenu />
        }
        .into_any(),
        Screen::Share => view! {
            <BarButton label="Don't save" icon=IconName::Close on_press=drop_share />
            <h1 class="phone-title">{title(Screen::Share)}</h1>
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
            <Item open label="New folder" on_press=|state| phone::go_at_top(state, Screen::NamingFolder) />
            <Item open label="Tasks" on_press=|state| phone::go(state, Screen::Tasks) />
            <Item open label="Inbox" on_press=|state| phone::go(state, Screen::Inbox) />
            <Item open label="New from template" on_press=daily::pick_template />
            <Item open label="Recently deleted" on_press=|state| phone::go(state, Screen::Deleted) />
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
            <div class="overflow-sep" />
            <Item open label="Rename or move" on_press=|state| phone::go(state, Screen::Renaming) />
            <Item open label="Delete" on_press=note_files::delete />
        </Menu>
    }
}

/// Asks for the name of a new note, and makes it.
#[component]
pub fn NewNote() -> impl IntoView {
    let state = use_app_state();
    let folder = RwSignal::new(state.phone.folder.get_untracked());
    let run = move |name: String| async move { phone::new_note(&state, &folder.get_untracked(), &name).await };
    view! { <NameDialog title="New note" action="Create" old=String::new() folder run /> }
}

/// Asks for the name of a new folder, and makes it.
#[component]
pub fn NewFolder() -> impl IntoView {
    let state = use_app_state();
    let folder = RwSignal::new(state.phone.folder.get_untracked());
    let run = move |name: String| async move { note_files::new_folder(&state, &folder.get_untracked(), &name).await };
    view! { <NameDialog title="New folder" action="Create" old=String::new() folder run /> }
}

/// Run `leave` once the tap is over. It takes the dialog away, whose own
/// handlers the tap still has to go through.
fn soon(leave: impl FnOnce() + 'static) {
    set_timeout(leave, std::time::Duration::ZERO);
}

/// What can be done with the folder that was picked in the list.
#[component]
pub fn FolderMenu() -> impl IntoView {
    let state = use_app_state();
    let path = StoredValue::new(state.phone.folder.get_untracked());
    let name = path.with_value(|path| path.rsplit('/').next().unwrap_or_default().to_owned());
    // Screen readers go there, or they would stay in the list.
    let first = NodeRef::<html::Button>::new();
    Effect::new(move |_| {
        if let Some(first) = first.get() {
            request_animation_frame(move || {
                let _ = first.focus();
            });
        }
    });
    let is_empty = state.file_tree.with_untracked(|tree| path.with_value(|path| contents(tree, path).is_empty()));
    view! {
        <div class="modal-overlay new-note" on:click=move |_| { phone::back(&state); }>
            <div class="modal-dialog folder-menu" role="dialog" aria-modal="true" aria-label=name.clone() on:click=|event| event.stop_propagation()>
                <h2>{name.clone()}</h2>
                <button node_ref=first class="overflow-item" on:click=move |_| soon(move || phone::go(&state, Screen::Naming))>"New note here"</button>
                <button class="overflow-item" on:click=move |_| soon(move || phone::go(&state, Screen::NamingFolder))>"New folder here"</button>
                {is_empty.then(|| view! {
                    <button class="overflow-item" on:click=move |_| note_files::delete_folder(&state, path.get_value())>"Delete folder"</button>
                })}
            </div>
        </div>
    }
}

/// Picks one of the folders, if there are several.
#[component]
fn FolderField(folder: RwSignal<String>) -> impl IntoView {
    let state = use_app_state();
    let all = state.file_tree.with_untracked(|tree| untrack(|| inbox::all_folders(tree, &state.shown_folders(), &state.folder_paths())));
    let option = move |(path, place): (String, String)| {
        let is_it = folder.with_untracked(|folder| *folder == path);
        view! { <option value=path selected=is_it>{place}</option> }
    };
    (all.len() > 1).then(|| view! {
        <label>
            "Folder"
            <select on:change=move |event| folder.set(event_target_value(&event))>{all.into_iter().map(option).collect_view()}</select>
        </label>
    })
}

/// Asks for another name for the open note, or another folder.
#[component]
pub fn RenameNote() -> impl IntoView {
    let state = use_app_state();
    let path = state.active_file_path.get_untracked().unwrap_or_default();
    let folder = RwSignal::new(note_files::folder_of(&path));
    let run = move |name: String| async move { note_files::rename(&state, &name, &folder.get_untracked()).await };
    view! { <NameDialog title="Rename or move" action="Save" old=inbox::note_name(&path) folder run /> }
}

/// Asks for a name, and does `run` with it, which goes to another screen if it
/// works. `old` is the name so far.
#[component]
fn NameDialog<F>(title: &'static str, action: &'static str, old: String, folder: RwSignal<String>, run: impl Fn(String) -> F + Copy + 'static) -> impl IntoView
where
    F: std::future::Future<Output = Result<(), String>> + 'static,
{
    let state = use_app_state();
    let name = RwSignal::new(old.clone());
    let error = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if let Some(input) = input.get() {
            request_animation_frame(move || {
                let _ = input.focus();
                input.select();
            });
        }
    });
    let make = move || {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        leptos::task::spawn_local(async move {
            if let Err(e) = run(name.get_untracked()).await {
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
                aria-label=title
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
                        value=old
                        placeholder=if title == "New folder" { "" } else { "Untitled" }
                        autocomplete="off"
                        autocapitalize="sentences"
                        enterkeyhint="done"
                        on:input=move |event| name.set(event_target_value(&event))
                    />
                </label>
                <FolderField folder />
                <p class="capture-error" role="alert">{error}</p>
                <div class="modal-actions">
                    <button type="button" class="modal-btn" on:click=move |_| soon(move || { phone::back(&state); })>"Cancel"</button>
                    <button type="submit" class="modal-btn primary">{action}</button>
                </div>
            </form>
        </div>
    }
}
