use leptos::prelude::*;

use super::SourceEditor;
use crate::components::preview::preview::Preview;
use crate::components::resizer::{Pane, Resizer};

/// Split pane component that renders a SourceEditor on the left and a Preview on the right,
/// with an edge between them that can be dragged.
#[component]
pub fn SplitPane() -> impl IntoView {
    view! {
        <div class="split-pane">
            <div class="split-pane-left">
                <SourceEditor />
            </div>
            <Resizer pane=Pane::Source />
            <div class="split-pane-right">
                <Preview />
            </div>
        </div>
    }
}
