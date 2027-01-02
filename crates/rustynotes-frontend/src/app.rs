use leptos::prelude::*;
use leptos_router::components::*;
use leptos_router::path;
use rustynotes_common::{AppConfig, EditorMode, NavMode};

use crate::components::capture_window::CaptureWindow;
use crate::components::context_menu::ContextMenuView;
use crate::components::copy_code::CopyCode;
use crate::components::find_bar::FindBar;
use crate::components::focus::FocusShades;
use crate::components::format_menu::{FormatAsk, FormatBar};
use crate::components::editor::{SourceEditor, SplitPane, WysiwygEditor};
use crate::components::history_view::HistoryView;
use crate::components::inbox_view::InboxView;
use crate::components::navigation::{Breadcrumb, MatchBar, MillerColumns, SearchPalette, Sidebar};
use crate::components::note_panel::{self, NotePanel};
use crate::components::notice::Notice;
use crate::components::onboarding::{StartPage, WelcomeEmptyState};
use crate::components::deleted_notes::DeletedNotes;
use crate::components::phone_bar::{FolderMenu, NewFolder, NewNote, PhoneBar, RenameNote};
use crate::components::share_view::ShareView;
use crate::components::preview::preview::Preview;
use crate::components::review_bar::ReviewBar;
use crate::components::review_view::ReviewView;
use crate::components::resizer::{self, Pane, Resizer};
use crate::components::settings::SettingsWindow;
use crate::components::single_file::SingleFileView;
use crate::components::tab_bar::{self, TabBar};
use crate::components::titlebar::TitleBar;
use crate::components::template_picker::TemplatePicker;
use crate::components::toolbar::Toolbar;
use crate::components::unsaved_prompt::UnsavedPrompt;
use crate::components::workspace_dialog::WorkspaceDialog;
use crate::phone::{self, Screen};
use crate::{folders, recent, save, workspaces};
use crate::state::{provide_app_state, use_app_state, AppState};
use crate::tauri_ipc;

/// Parse editor_mode and nav_mode strings from config and update state signals.
/// Setting one draws its part of the window again, so only when it changed.
fn sync_modes_from_config(state: &AppState, config: &AppConfig) {
    if let Ok(mode) = serde_json::from_str::<EditorMode>(&format!("\"{}\"", config.editor_mode)) {
        if state.editor_mode.get_untracked() != mode {
            state.editor_mode.set(mode);
        }
    }
    // A phone has room for one kind of list.
    if phone::is_phone() {
        return;
    }
    if let Ok(mode) = serde_json::from_str::<NavMode>(&format!("\"{}\"", config.nav_mode)) {
        if state.nav_mode.get_untracked() != mode {
            state.nav_mode.set(mode);
        }
    }
}

/// Save the view when it is switched, so that the app opens with it again.
fn init_save_view(state: &AppState) {
    let state = *state;
    Effect::new(move |_| {
        let (editor, nav) = (state.editor_mode.get(), state.nav_mode.get());
        let (editor_mode, nav_mode) = (editor.to_string(), nav.to_string());
        let is_new = state.app_config.with_untracked(|config| {
            config.as_ref().is_some_and(|c| c.editor_mode != editor_mode || c.nav_mode != nav_mode)
        });
        if !is_new {
            return;
        }
        // Our copy too: opening a folder saves all of it.
        state.app_config.update_untracked(|config| {
            if let Some(config) = config {
                config.editor_mode = editor_mode;
                config.nav_mode = nav_mode;
            }
        });
        leptos::task::spawn_local(async move {
            if let Err(e) = tauri_ipc::save_view(editor, nav).await {
                web_sys::console::error_1(&format!("save_view: {e}").into());
            }
        });
    });
}

#[component]
pub fn App() -> impl IntoView {
    provide_app_state();
    crate::theme::provide_system_theme();
    resizer::restore();
    tauri_ipc::make_room_for_window_buttons();
    if phone::is_phone() {
        let _ = document().document_element().map(|root| root.class_list().add_1("phone"));
    }

    // leptos_router 0.7 uses history-based routing via BrowserUrl.
    // This works in Tauri 2 because it serves from a custom scheme (tauri://localhost)
    // which supports the History API. No hash-based router is needed.
    view! {
        <Router>
            <main>
                <Routes fallback=|| view! { <p>"Not found"</p> }>
                    <Route path=path!("") view=MainView />
                    <Route path=path!("/settings") view=SettingsView />
                    <Route path=path!("/file") view=SingleFileView />
                    <Route path=path!("/capture") view=CaptureWindow />
                </Routes>
            </main>
        </Router>
    }
}

#[component]
fn MainView() -> impl IntoView {
    let state = use_app_state();
    // Initialize save handlers (keyboard shortcuts, auto-save timer, focus-loss)
    save::init_save_handlers(&state);
    folders::init(&state);
    recent::init(&state);
    tab_bar::init_menu();
    crate::export::init_menu(&state);
    crate::format::init_menu(&state);
    note_panel::restore_side(&state);
    state.only_due.set(crate::tasks::was_only_due());
    crate::context_tray::init(&state);
    crate::tasks::init(&state);
    crate::inbox::init(&state);
    crate::daily::init(&state);

    // The first frame already has the theme, and the folder and note of last time.
    if let Some(start) = tauri_ipc::start_info() {
        crate::theme::apply_config(&start.config);
        sync_modes_from_config(&state, &start.config);
        state.app_config.set(Some(start.config.clone()));
        workspaces::init(&state, start.workspaces.clone());
        save::show_remembered(&state, start);
    }
    save::init_remember_note(&state);
    phone::init(&state);
    init_save_view(&state);

    // Load config on mount, apply theme, then show window
    {
        let state = state.clone();
        Effect::new(move |_| {
            let state = state.clone();
            leptos::task::spawn_local(async move {
                match tauri_ipc::get_config().await {
                    Ok(config) => {
                        // Apply theme before showing window to prevent flash
                        crate::theme::apply_config(&config);
                        sync_modes_from_config(&state, &config);
                        let open = config.open_folders();
                        state.app_config.set(Some(config));
                        // The window doesn't wait for the disk.
                        leptos::task::spawn_local(async move { folders::start(&state, open).await });
                        tauri_ipc::show_current_window();
                    }
                    Err(e) => {
                        web_sys::console::error_1(&format!("get_config: {e}").into());
                        // Still show window even if config fails
                        tauri_ipc::show_current_window();
                    }
                }
            });
        });
    }

    // Listen for config changes from settings window
    {
        let state = state.clone();
        tauri_ipc::listen_config_changed(move |config| {
            crate::theme::apply_config(&config);
            sync_modes_from_config(&state, &config);
            state.app_config.set(Some(config));
        });
    }

    // Listen for open-folder-with-file (emitted by open_folder_in_window command)
    {
        let state = state.clone();
        tauri_ipc::listen_open_folder_with_file(move |folder, file| {
            if !file.is_empty() {
                save::guard_file_switch(&state, format!("{folder}/{file}"));
            }
            leptos::task::spawn_local(async move {
                if file.is_empty() {
                    folders::open(&state, folder).await;
                } else {
                    folders::open_for_note(&state, folder).await;
                }
            });
        });
    }

    let has_folder = Memo::new(move |_| state.has_folder());
    let nav_mode = state.nav_mode;
    let editor_mode = state.editor_mode;
    let in_inbox = Memo::new(move |_| state.inbox.is_open.get());
    let in_history = Memo::new(move |_| state.history.with(Option::is_some));
    let is_phone = phone::is_phone();
    let screen = Memo::new(move |_| state.phone.screen());
    let reviewing = Memo::new(move |_| state.review.with(Option::is_some));

    view! {
        <div
            class="app-shell"
            class:nav-breadcrumb=move || nav_mode.get() == NavMode::Breadcrumb
            class:sidebar-hidden=state.sidebar_hidden
            class:focus-mode=state.focus_mode
        >
            {if is_phone { view! { <PhoneBar /> }.into_any() } else { view! { <Toolbar /> }.into_any() }}
            <div class="app-body" style:display=move || if has_folder.get() { "flex" } else { "none" }>
                {move || match nav_mode.get() {
                    NavMode::Sidebar => view! { <Sidebar /><Resizer pane=Pane::Sidebar /> }.into_any(),
                    NavMode::Miller => view! { <MillerColumns /> }.into_any(),
                    NavMode::Breadcrumb => view! { <Breadcrumb /> }.into_any(),
                }}
                <div class="note-area">
                <div class="note-column">
                <TabBar />
                <div class="content-area">
                    // Before the mode, so that picking one can end the others.
                    {move || if in_inbox.get() { view! { <InboxView /> }.into_any() } else if in_history.get() { view! { <HistoryView /> }.into_any() } else if reviewing.get() { view! { <ReviewView /> }.into_any() } else { match editor_mode.get() {
                        EditorMode::Source => view! { <SourceEditor /> }.into_any(),
                        EditorMode::Wysiwyg => view! { <WysiwygEditor /> }.into_any(),
                        EditorMode::Split if is_phone => view! { <WysiwygEditor /> }.into_any(),
                        EditorMode::Split => view! { <SplitPane /> }.into_any(),
                        EditorMode::Preview => view! { <Preview /> }.into_any(),
                    }}}
                    {(!is_phone).then(|| view! { <StartPage /> })}
                    <FocusShades />
                    <FindBar />
                    {(!is_phone).then(|| view! { <MatchBar /> })}
                    <ReviewBar />
                </div>
                {is_phone.then(|| view! { <FormatBar /> })}
                </div>
                <NotePanel tabs=!is_phone />
                </div>
            </div>
            <Show when=move || !is_phone && !has_folder.get()>
                <WelcomeEmptyState />
            </Show>
            <Show when=move || screen.get() == Screen::Settings>
                <SettingsWindow />
            </Show>
            <Show when=move || screen.get() == Screen::Naming>
                <NewNote />
            </Show>
            <Show when=move || screen.get() == Screen::NamingFolder>
                <NewFolder />
            </Show>
            <Show when=move || screen.get() == Screen::Folder>
                <FolderMenu />
            </Show>
            <Show when=move || screen.get() == Screen::Renaming>
                <RenameNote />
            </Show>
            <Show when=move || screen.get() == Screen::Deleted>
                <DeletedNotes />
            </Show>
            <Show when=move || screen.get() == Screen::Share>
                <ShareView />
            </Show>
            <Show when=move || !is_phone && state.show_search.get()>
                <SearchPalette />
            </Show>
            <CopyCode />
            <FormatAsk />
            <Show when=move || state.picking_template.get()>
                <TemplatePicker />
            </Show>
            <ContextMenuView />
            <WorkspaceDialog />
            <UnsavedPrompt />
            <Notice />
        </div>
    }
}

#[component]
fn SettingsView() -> impl IntoView {
    view! {
        <SettingsWindow />
    }
}
