use leptos::prelude::*;
use rustynotes_common::folders::place;

use crate::components::history_view::today;
use crate::components::icon::{Icon, IconName};
use crate::export::count;
use crate::inbox::note_name;
use crate::state::{use_app_state, AppState, PendingAction};
use crate::{daily, inbox, recent, save, tauri_ipc};

/// How many notes are listed.
const RECENT: usize = 5;

/// What to go on with, shown over the blank editor while no note is open. It
/// lets clicks beside its rows through, so typing still starts a new note, and
/// then it disappears.
#[component]
pub fn StartPage() -> impl IntoView {
    let state = use_app_state();
    let shown = Memo::new(move |_| state.shows_start_page());
    let keys = |mac: &'static str, other: &'static str| if tauri_ipc::is_mac() { mac } else { other };
    let action = move |icon, label: Signal<String>, keys: &'static str, run: fn(&AppState)| {
        view! {
            <button class="start-row" on:mousedown=|event| event.prevent_default() on:click=move |_| run(&state)>
                <Icon name=icon />
                <span class="name">{label}</span>
                <span class="place-more" aria-hidden="true">{keys}</span>
            </button>
        }
    };
    let fixed = |label: &'static str| Signal::stored(label.to_owned());
    let captures = Memo::new(move |_| state.inbox.count());
    let notes = Memo::new(move |_| if shown.get() { recent::list(&state, RECENT) } else { Vec::new() });
    let note = move |path: String| {
        let inside = place(&state.folder_paths(), &path).unwrap_or_default();
        let folder = inside.rsplit_once('/').map(|(folder, _)| folder.to_owned());
        let name = note_name(&path);
        view! {
            <button class="start-row" title=path.clone() on:click=move |_| save::guard_file_switch(&state, path.clone())>
                <Icon name=IconName::File />
                <span class="name">{name}</span>
                <span class="place-more">{folder}</span>
            </button>
        }
    };

    view! {
        <Show when=move || shown.get()>
            <div class="start-page">
                <div class="start-rows">
                    <h1>{today()}</h1>
                    {action(IconName::Calendar, fixed("Today's note"), daily::shortcut(), daily::open)}
                    {action(IconName::Plus, fixed("New note"), keys("\u{2318}N", "Ctrl+N"), |state| save::guard(state, PendingAction::NewFile))}
                    {action(IconName::Search, fixed("Find a note or command"), keys("\u{2318}K", "Ctrl+K"), save::open_search)}
                    <Show when=move || { captures.get() > 0 }>
                        {action(
                            IconName::Inbox,
                            Signal::derive(move || format!("File {}", count(captures.get(), "capture"))),
                            inbox::shortcut(),
                            inbox::toggle,
                        )}
                    </Show>
                    <Show when=move || notes.with(|notes| !notes.is_empty())>
                        <h2>"Recent"</h2>
                        <For each=move || notes.get() key=Clone::clone children=note />
                    </Show>
                </div>
            </div>
        </Show>
    }
}
