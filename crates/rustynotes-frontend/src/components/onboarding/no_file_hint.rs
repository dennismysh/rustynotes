use leptos::prelude::*;

use super::welcome::is_mac;
use crate::state::use_app_state;

/// Shown over the blank editor while a folder is open but no file is. It lets
/// clicks through, so typing still starts a new note, and then disappears.
#[component]
pub fn NoFileHint() -> impl IntoView {
    let state = use_app_state();
    let visible = move || {
        !state.inbox.is_open.get() && state.active_file_path.get().is_none() && state.active_file_content.get().is_empty()
    };
    let modifier = if is_mac() { "\u{2318}" } else { "Ctrl+" };

    view! {
        <Show when=visible>
            <div class="no-file-hint">
                <p>"No file open"</p>
                <div class="shortcut-row">
                    <kbd>{format!("{modifier}K")}</kbd>
                    <span>"Find a note or command"</span>
                </div>
                <div class="shortcut-row">
                    <kbd>{format!("{modifier}N")}</kbd>
                    <span>"New note"</span>
                </div>
                <Show when=move || state.has_folder()>
                    <div class="shortcut-row">
                        <kbd>{crate::daily::shortcut()}</kbd>
                        <span>"Today's note"</span>
                    </div>
                </Show>
            </div>
        </Show>
    }
}
