pub mod overflow_menu;
pub mod slim_titlebar;

use leptos::prelude::*;

use rustynotes_common::EditorMode;

use crate::components::copy_code::CopyCode;
use crate::components::editor::{SourceEditor, SplitPane, WysiwygEditor};
use crate::components::find_bar::FindBar;
use crate::components::focus::FocusShades;
use crate::components::format_menu::FormatAsk;
use crate::components::history_view::HistoryView;
use crate::components::note_panel::NotePanel;
use crate::components::notice::Notice;
use crate::components::preview::preview::Preview;
use crate::components::review_bar::ReviewBar;
use crate::components::review_view::ReviewView;
use crate::components::unsaved_prompt::UnsavedPrompt;
use crate::save;
use crate::state::use_app_state;
use crate::tauri_ipc;

use slim_titlebar::SlimTitleBar;

fn read_path_param() -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    let trimmed = search.trim_start_matches('?');
    for pair in trimmed.split('&') {
        if let Some(rest) = pair.strip_prefix("path=") {
            return js_sys::decode_uri_component(rest)
                .ok()
                .and_then(|v| v.as_string());
        }
    }
    None
}

#[component]
pub fn SingleFileView() -> impl IntoView {
    let state = use_app_state();
    // Initialize save handlers (keyboard shortcuts, auto-save timer, focus-loss)
    save::init_save_handlers(&state);
    crate::export::init_menu(&state);
    crate::format::init_menu(&state);

    // Signal to track file loading errors
    let load_error = RwSignal::new(Option::<String>::None);

    // Load config on mount, apply theme, load the file, then show window
    {
        let state = state.clone();
        let load_error = load_error.clone();
        Effect::new(move |_| {
            let state = state.clone();
            let load_error = load_error.clone();
            leptos::task::spawn_local(async move {
                match tauri_ipc::get_config().await {
                    Ok(config) => {
                        // Apply theme before showing window to prevent flash
                        crate::theme::apply_config(&config);
                        state.app_config.set(Some(config));
                        // Load the file specified in the query param
                        if let Some(path) = read_path_param() {
                            match tauri_ipc::open_note(&path).await {
                                Ok(note) => {
                                    save::show_document(&state, path, note.content, note.before);
                                }
                                Err(e) => {
                                    load_error.set(Some(e));
                                }
                            }
                        } else {
                            load_error.set(Some("No file path provided.".to_string()));
                        }
                        tauri_ipc::show_current_window();
                    }
                    Err(e) => {
                        web_sys::console::error_1(&format!("get_config: {e}").into());
                        // Still try to load file and show window even if config fails
                        if let Some(path) = read_path_param() {
                            match tauri_ipc::open_note(&path).await {
                                Ok(note) => {
                                    save::show_document(&state, path, note.content, note.before);
                                }
                                Err(e) => {
                                    load_error.set(Some(e));
                                }
                            }
                        } else {
                            load_error.set(Some("No file path provided.".to_string()));
                        }
                        tauri_ipc::show_current_window();
                    }
                }
            });
        });
    }

    // Listen for config changes from other windows
    {
        let state = state.clone();
        tauri_ipc::listen_config_changed(move |config| {
            crate::theme::apply_config(&config);
            state.app_config.set(Some(config));
        });
    }

    let editor_mode = state.editor_mode;
    let in_history = Memo::new(move |_| state.history.with(Option::is_some));
    let reviewing = Memo::new(move |_| state.review.with(Option::is_some));

    let focus_mode = use_app_state().focus_mode;
    view! {
        <div class="single-file-shell" class:focus-mode=focus_mode>
            <SlimTitleBar />
            <div class="note-area">
            <div class="single-file-content">
                {move || if load_error.get().is_some() {
                    view! {
                        <div class="single-file-error">
                            <h2>"Can't open this file"</h2>
                            <p>{move || load_error.get().unwrap_or_default()}</p>
                            <button on:click=move |_| tauri_ipc::close_current_window()>"Close"</button>
                        </div>
                    }.into_any()
                } else if in_history.get() {
                    view! { <HistoryView /> }.into_any()
                } else if reviewing.get() {
                    view! { <ReviewView /> }.into_any()
                } else {
                    match editor_mode.get() {
                        EditorMode::Source => view! { <SourceEditor /> }.into_any(),
                        EditorMode::Wysiwyg => view! { <WysiwygEditor /> }.into_any(),
                        EditorMode::Split => view! { <SplitPane /> }.into_any(),
                        EditorMode::Preview => view! { <Preview /> }.into_any(),
                    }
                }}
                <FocusShades />
                <FindBar />
                <ReviewBar />
            </div>
            <NotePanel />
            </div>
            <CopyCode />
            <FormatAsk />
            <UnsavedPrompt />
            <Notice />
        </div>
    }
}
