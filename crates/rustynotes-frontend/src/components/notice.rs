use std::time::Duration;

use leptos::prelude::*;

use crate::state::use_app_state;

/// Says what was just done, for a few seconds.
#[component]
pub fn Notice() -> impl IntoView {
    let notice = use_app_state().notice;

    Effect::new(move |timer: Option<Option<TimeoutHandle>>| {
        if let Some(timer) = timer.flatten() {
            timer.clear();
        }
        let detail = notice.with(|notice| notice.as_ref().map(|notice| notice.detail.len()))?;
        // Longer when there is more to read.
        let time = Duration::from_millis(2_500 + 40 * detail.min(150) as u64);
        set_timeout_with_handle(move || notice.set(None), time).ok()
    });

    view! {
        <div class="notice-place" role="status">
            {move || notice.get().map(|notice| view! {
                <div class="notice">
                    <div>{notice.text}</div>
                    {(!notice.detail.is_empty()).then(|| view! { <div class="notice-detail">{notice.detail}</div> })}
                </div>
            })}
        </div>
    }
}
