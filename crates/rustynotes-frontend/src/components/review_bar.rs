//! Says above the note that another program changed it.

use leptos::prelude::*;

use crate::changes::Known;
use crate::review;
use crate::state::use_app_state;

pub fn count_text(count: usize) -> String {
    if count == 1 { "1 change".into() } else { format!("{count} changes") }
}

#[component]
pub fn ReviewBar() -> impl IntoView {
    let state = use_app_state();
    let held = state.disk_conflict;
    let count = Memo::new(move |_| {
        let path = state.active_file_path.get().unwrap_or_default();
        state.known.with(|known| known.get(&path).map_or(0, Known::count))
    });
    let is_shown = move || !state.inbox.is_open.get() && state.review.with(Option::is_none) && state.history.with(Option::is_none) && (held.get() || count.get() > 0);

    view! {
        <div class="review-bar-place" role="status">
            <Show when=is_shown>
                <div class="review-bar">
                    <span class="review-bar-text">
                        {move || if held.get() {
                            "Another app changed this note while you had unsaved edits".to_owned()
                        } else {
                            format!("Another app made {} to this note", count_text(count.get()))
                        }}
                    </span>
                    <button class="review-button primary" on:click=move |_| review::open(&state)>"Review"</button>
                    <Show when=move || !held.get()>
                        <button class="review-button" on:click=move |_| review::accept_unseen(&state)>"Accept all"</button>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::count_text;

    #[test]
    fn counts() {
        assert_eq!((count_text(1), count_text(2)), ("1 change".into(), "2 changes".into()));
    }
}
