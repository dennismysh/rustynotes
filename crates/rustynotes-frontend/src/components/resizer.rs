//! The edges between panes, which resize them when dragged.
//!
//! A pane's size is a CSS custom property on the root element, which
//! `base.css` uses in place of the usual size, and is kept in local storage.
//! Not in the config, because the settings window saves its own copy of that.

use gloo_storage::{LocalStorage, Storage};
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, KeyboardEvent, PointerEvent};

use super::editor::dom::document;

#[derive(Clone, Copy, PartialEq)]
pub enum Pane {
    /// The sidebar, and the Miller columns while there is only one.
    Sidebar,
    /// Two or more Miller columns.
    Columns,
    /// The share of the outer one of the two columns in view.
    OuterColumn,
    /// The panel with the outline.
    NotePanel,
    /// The notes that link here, under the outline.
    Backlinks,
    /// The share of the source in Split.
    Source,
    /// The list of categories in the settings window.
    Categories,
}

use Pane::*;

const ALL: [Pane; 7] = [Sidebar, Columns, OuterColumn, NotePanel, Backlinks, Source, Categories];

/// How far an arrow key moves an edge, in pixels.
const STEP: f64 = 16.0;

impl Pane {
    /// The name of both the custom property, after `--`, and the stored size.
    fn key(self) -> &'static str {
        match self {
            Sidebar => "pane-sidebar",
            Columns => "pane-columns",
            OuterColumn => "pane-outer-column",
            NotePanel => "pane-note-panel",
            Backlinks => "pane-backlinks",
            Source => "pane-source",
            Categories => "pane-categories",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Sidebar => "Resize the sidebar",
            Columns | OuterColumn => "Resize the columns",
            NotePanel => "Resize the side panel",
            Backlinks => "Resize the linked notes",
            Source => "Resize the source and the preview",
            Categories => "Resize the list of settings",
        }
    }

    /// Whether the size is a share of the room, in percent, or else in pixels.
    fn is_share(self) -> bool {
        matches!(self, OuterColumn | Source)
    }

    /// Whether the pane is after its edge, so to the right of it or under it.
    fn is_after(self) -> bool {
        matches!(self, NotePanel | Backlinks)
    }

    /// Whether the edge moves up and down.
    fn is_height(self) -> bool {
        self == Backlinks
    }

    /// The least and most pixels it can have of `room`. `base.css` has the same
    /// most, for when the window gets smaller.
    fn limits(self, room: f64) -> (f64, f64) {
        let (least, most) = match self {
            Sidebar | NotePanel => (160.0, 0.5),
            Columns => (260.0, 0.5),
            Categories => (140.0, 0.5),
            Backlinks => (60.0, 0.75),
            OuterColumn => (room * 0.25, 0.75),
            Source => (room * 0.2, 0.8),
        };
        let most = room * most;
        (least.min(most), most)
    }

    /// `size` pixels of `room`, as it is stored.
    fn stored(self, size: f64, room: f64) -> f64 {
        if self.is_share() { size / room * 100.0 } else { size.round() }
    }

    fn css(self, stored: f64) -> String {
        format!("{stored:.2}{}", if self.is_share() { "%" } else { "px" })
    }
}

fn root() -> Option<HtmlElement> {
    document().document_element()?.dyn_into().ok()
}

/// Give the panes the sizes they had when the app was last used.
pub fn restore() {
    let Some(root) = root() else { return };
    for pane in ALL {
        if let Ok(size) = LocalStorage::get::<f64>(pane.key()) {
            let _ = root.style().set_property(&format!("--{}", pane.key()), &pane.css(size));
        }
    }
}

/// Tell what is placed over a note, such as the marks of a search, to move.
fn tell_moved() {
    if let (Some(window), Ok(event)) = (web_sys::window(), Event::new("resize")) {
        let _ = window.dispatch_event(&event);
    }
}

/// The size of the pane beside `edge` and of the room it is in.
fn measure(pane: Pane, edge: &Element) -> Option<(f64, f64)> {
    let beside = if pane.is_after() { edge.next_element_sibling() } else { edge.previous_element_sibling() }?;
    let (beside, room) = (beside.get_bounding_client_rect(), edge.parent_element()?);
    // Without its borders, as percentages are in CSS.
    let (size, room) = if pane.is_height() {
        (beside.height(), room.client_height())
    } else {
        (beside.width(), room.client_width())
    };
    (room > 0).then_some((size, room.into()))
}

struct Drag {
    /// Where the pointer was and how big the pane was at the start.
    from: f64,
    size: f64,
    room: f64,
    /// The size to store, once it has changed.
    new: Option<f64>,
}

/// The edge of `pane`. It goes right after the pane, or before it if
/// `Pane::is_after`, in the element that holds the pane.
#[component]
pub fn Resizer(pane: Pane) -> impl IntoView {
    let edge: NodeRef<html::Div> = NodeRef::new();
    let drag = StoredValue::new(None::<Drag>);
    let dragging = RwSignal::new(false);
    // In percent of the room, for screen readers.
    let share = RwSignal::new(None::<i32>);

    let measured = move || measure(pane, edge.get_untracked()?.unchecked_ref());
    let update_share = move || {
        share.set(measured().map(|(size, room)| (size / room * 100.0).round() as i32));
    };
    // Returns the size to store.
    let resize = move |size: f64, room: f64| {
        let (least, most) = pane.limits(room);
        let stored = pane.stored(size.clamp(least, most), room);
        if let Some(root) = root() {
            let _ = root.style().set_property(&format!("--{}", pane.key()), &pane.css(stored));
        }
        update_share();
        tell_moved();
        stored
    };
    let store = move |size: f64| {
        if let Err(e) = LocalStorage::set(pane.key(), size) {
            web_sys::console::error_1(&format!("remember pane size: {e}").into());
        }
    };
    let reset = move || {
        LocalStorage::delete(pane.key());
        if let Some(root) = root() {
            let _ = root.style().remove_property(&format!("--{}", pane.key()));
        }
        update_share();
        tell_moved();
    };
    let position = move |event: &PointerEvent| -> f64 {
        if pane.is_height() { event.client_y() } else { event.client_x() }.into()
    };

    let start = move |event: PointerEvent| {
        if event.button() != 0 {
            return;
        }
        let (Some((size, room)), Some(edge)) = (measured(), edge.get_untracked()) else { return };
        // The pointer can leave the edge without letting go of it.
        let _ = edge.set_pointer_capture(event.pointer_id());
        drag.set_value(Some(Drag { from: position(&event), size, room, new: None }));
        dragging.set(true);
    };
    let follow = move |event: PointerEvent| {
        drag.update_value(|drag| {
            let Some(drag) = drag else { return };
            let moved = position(&event) - drag.from;
            // A click changes nothing.
            if moved != 0.0 || drag.new.is_some() {
                let grown = if pane.is_after() { -moved } else { moved };
                drag.new = Some(resize(drag.size + grown, drag.room));
            }
        });
    };
    let end = move |_: PointerEvent| {
        let new = drag.try_update_value(|drag| drag.take()).flatten().and_then(|drag| drag.new);
        if let Some(size) = new {
            store(size);
        }
        dragging.set(false);
    };

    let on_key = move |event: KeyboardEvent| {
        if event.meta_key() || event.ctrl_key() || event.alt_key() {
            return;
        }
        let Some((size, room)) = measured() else { return };
        let (back, on) = if pane.is_height() { ("ArrowUp", "ArrowDown") } else { ("ArrowLeft", "ArrowRight") };
        let step = if pane.is_after() { -STEP } else { STEP };
        let new = match event.key().as_str() {
            key if key == back => size - step,
            key if key == on => size + step,
            "Home" => 0.0,
            "End" => room,
            "Enter" => {
                reset();
                event.prevent_default();
                return;
            }
            _ => return,
        };
        store(resize(new, room));
        event.prevent_default();
    };

    // While dragging, the whole window has the pointer of the edge.
    let class = if pane.is_height() { "resizing-height" } else { "resizing-width" };
    let mark = move |on: bool| {
        if let Some(root) = root() {
            let _ = root.class_list().toggle_with_force(class, on);
        }
    };
    Effect::new(move |_| mark(dragging.get()));
    on_cleanup(move || mark(false));

    view! {
        <div
            class="resizer"
            class:height=pane.is_height()
            class:dragging=dragging
            node_ref=edge
            role="separator"
            tabindex=0
            aria-label=pane.label()
            aria-orientation=if pane.is_height() { "horizontal" } else { "vertical" }
            aria-valuenow=move || share.get().unwrap_or(50)
            title="Drag to resize, double-click to reset"
            // The cursor stays where it is in the note.
            on:mousedown=|event| event.prevent_default()
            on:pointerdown=start
            on:pointermove=follow
            on:lostpointercapture=end
            on:dblclick=move |_| reset()
            on:focus=move |_| update_share()
            on:keydown=on_key
        />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_leaves_room_for_the_others() {
        for pane in ALL {
            for room in [100.0, 500.0, 2_000.0] {
                let (least, most) = pane.limits(room);
                assert!(0.0 < least && least <= most && most < room, "{} in {room}", pane.key());
            }
        }
        assert_eq!(Sidebar.limits(1_000.0), (160.0, 500.0));
        assert_eq!(Sidebar.limits(200.0), (100.0, 100.0), "too little room for both");
    }

    #[test]
    fn stores_pixels_or_a_share() {
        assert_eq!(Sidebar.css(Sidebar.stored(300.4, 1_000.0)), "300.00px");
        assert_eq!(Source.css(Source.stored(300.0, 1_200.0)), "25.00%");
    }

    /// `base.css` and `settings.css` have to use every size.
    #[test]
    fn the_styles_use_every_size() {
        let css = concat!(include_str!("../../../../styles/base.css"), include_str!("../../../../styles/settings.css"));
        for pane in ALL {
            assert!(css.contains(&format!("var(--{}", pane.key())), "{}", pane.key());
        }
    }
}
