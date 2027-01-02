//! A scrolling list of notes and folders that draws only the rows in view, so
//! that its speed doesn't depend on how many there are.

use std::hash::{DefaultHasher, Hash, Hasher};

use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

use super::found::{snippet, Found};
use super::tree::{without_ending, Row};
use crate::components::context_menu::note_menu;
use crate::components::context_tray::PickButton;
use crate::components::folder_menu::HideButton;
use crate::components::icon::{Icon, IconName};
use crate::context_tray;
use crate::phone::{self, Screen};
use crate::state::{use_app_state, AppState};

/// The height of `.tree-item` in base.css, in pixels.
const ROW_HEIGHT: usize = 26;
/// The same in phone.css, for fingers.
const PHONE_ROW_HEIGHT: usize = 48;
/// Rows drawn above and below the ones in view.
const SPARE_ROWS: usize = 8;

/// Schedule a callback on the next animation frame.
pub fn request_animation_frame(f: impl FnOnce() + 'static) {
    let closure = Closure::once_into_js(f);
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(closure.unchecked_ref());
    }
}

/// Call `show` with the folders that lead to the open note, and the note, when
/// another one is opened. It waits for the tree when that isn't there yet, and
/// a later change to the tree doesn't call it again.
pub fn on_note_opened(state: &AppState, show: impl Fn(Vec<String>, String) + 'static) {
    let AppState { active_file_path, file_tree, .. } = *state;
    Effect::new(move |shown: Option<Option<String>>| {
        let file = active_file_path.get()?;
        if shown.flatten().as_ref() != Some(&file) {
            let folders = file_tree.with(|tree| super::tree::folders_to(tree, &file))?;
            show(folders, file.clone());
        }
        Some(file)
    });
}

/// The DOM id of a row, for `aria-activedescendant`.
pub fn row_id(path: &str) -> String {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    format!("file-row-{:x}", hasher.finish())
}

/// Move the cursor for a key press. False when the key is not for that.
/// `files_only` skips the folders. Labels and the names above found lines are
/// always skipped.
pub fn move_cursor(
    rows: &[Row],
    cursor: RwSignal<Option<String>>,
    key: &str,
    files_only: bool,
) -> bool {
    let stops = |row: &&Row| {
        !(files_only && row.is_dir) && !matches!(row.found, Some(Found::Label | Found::Note(_)))
    };
    let at = cursor.with_untracked(|c| rows.iter().position(|r| Some(&r.path) == c.as_ref()));
    let to = match (key, at) {
        ("ArrowDown", Some(at)) => rows[at + 1..].iter().find(stops),
        ("ArrowDown", None) | ("Home", _) => rows.iter().find(stops),
        ("ArrowUp", Some(at)) => rows[..at].iter().rfind(stops),
        ("ArrowUp", None) | ("End", _) => rows.iter().rfind(stops),
        _ => return false,
    };
    if let Some(row) = to {
        cursor.set(Some(row.path.clone()));
    }
    true
}

/// Move the cursor past the other lines of the note it is on, to the first one
/// found in the next note, or in the one before.
pub fn move_to_note(rows: &[Row], cursor: RwSignal<Option<String>>, down: bool) {
    let at = cursor.with_untracked(|c| rows.iter().position(|r| Some(&r.path) == c.as_ref()));
    let is_note = |row: &Row| !row.is_dir && !matches!(row.found, Some(Found::Label | Found::Line(_) | Found::Command(_)));
    let start = |at: usize| (0..=at).rev().find(|index| is_note(&rows[*index]));
    let to = match at {
        Some(at) if down => (at + 1..rows.len()).find(|index| is_note(&rows[*index])),
        Some(at) => start(at).and_then(|own| own.checked_sub(1)).and_then(start),
        None => (0..rows.len()).find(|index| is_note(&rows[*index])),
    };
    let Some(to) = to else { return };
    // The name above found lines is skipped.
    let to = if matches!(rows[to].found, Some(Found::Note(_))) { to + 1 } else { to };
    if let Some(row) = rows.get(to) {
        cursor.set(Some(row.path.clone()));
    }
}

/// Put the note or folder that the cursor is on in the AI context tray, or take
/// it out.
pub fn pick_at(state: &AppState, rows: &[Row], cursor: RwSignal<Option<String>>) {
    if let Some(path) = row_at(rows, cursor).as_ref().and_then(Row::real_path) {
        context_tray::toggle_notes(state, path);
    }
}

/// The row that the cursor is on.
pub fn row_at(rows: &[Row], cursor: RwSignal<Option<String>>) -> Option<Row> {
    cursor.with_untracked(|c| rows.iter().find(|r| Some(&r.path) == c.as_ref()).cloned())
}

/// `cursor` is the path of the row that the keyboard is on. It is kept in view.
#[component]
pub fn FileList(
    rows: Memo<Vec<Row>>,
    cursor: RwSignal<Option<String>>,
    /// What each row is: `treeitem` or `option`.
    item_role: &'static str,
    activate: Callback<Row>,
) -> impl IntoView {
    let row_height = if crate::phone::is_phone() { PHONE_ROW_HEIGHT } else { ROW_HEIGHT };
    let state = use_app_state();
    let current = Memo::new(move |_| state.current_note());
    let scroller: NodeRef<Div> = NodeRef::new();
    let top_row = RwSignal::new(0usize);

    // No list is taller than the window.
    let window_rows = move || {
        let height = web_sys::window().and_then(|w| w.inner_height().ok()?.as_f64());
        height.unwrap_or(0.0) as usize / row_height + 1
    };
    let rows_in_window = RwSignal::new(window_rows());
    let on_resize =
        window_event_listener(leptos::ev::resize, move |_| rows_in_window.set(window_rows()));
    on_cleanup(move || on_resize.remove());

    let first_drawn = Memo::new(move |_| {
        let last_top = rows.with(Vec::len).saturating_sub(rows_in_window.get());
        top_row.get().min(last_top).saturating_sub(SPARE_ROWS)
    });
    let drawn = move || {
        let first = first_drawn.get();
        let count = rows_in_window.get() + 2 * SPARE_ROWS;
        rows.with(|rows| rows.iter().skip(first).take(count).cloned().collect::<Vec<_>>())
    };

    // Runs after the list has been given its new height.
    Effect::new(move || {
        cursor.track();
        request_animation_frame(move || {
            let index = cursor.try_get_untracked().flatten().and_then(|path| {
                rows.try_with_untracked(|rows| rows.iter().position(|r| r.path == path))?
            });
            let (Some(index), Some(list)) = (index, scroller.try_get_untracked().flatten()) else {
                return;
            };
            let top = (index * row_height) as i32;
            let bottom = top + row_height as i32;
            if top < list.scroll_top() {
                list.set_scroll_top(top);
            } else if bottom > list.scroll_top() + list.client_height() {
                list.set_scroll_top(bottom - list.client_height());
            }
        });
    });

    let draw_row = move |row: Row| {
        if let Some(Found::Label) = row.found {
            let indent = format!("{}px", 12 + row.depth * 14);
            return view! { <div class="tree-label" role="presentation" style:padding-left=indent>{row.name}</div> }
                .into_any();
        }
        let line = match &row.found {
            Some(Found::Line(place)) => Some(snippet(&place.text, &place.query)),
            _ => None,
        };
        let is_line = line.is_some();
        let is_command = matches!(row.found, Some(Found::Command(_)));
        let menu_path = row.real_path().map(str::to_owned);
        let pick = row.real_path().filter(|_| !is_line).map(str::to_owned);
        let Row { name, is_dir, open, depth, location, .. } = row.clone();
        let path = StoredValue::new(row.path.clone());
        let is_current = move || current.with(|c| path.with_value(|p| c.as_ref() == Some(p)));
        let is_cursor = move || cursor.with(|c| path.with_value(|p| c.as_ref() == Some(p)));
        // Capped, so that a deep tree can't push the names out of view.
        let indent = format!("{}px", 12 + depth.min(6) * 14);
        let is_root = is_dir && untrack(|| state.is_open_folder(&row.path));
        let hide = is_root.then(|| row.path.clone());
        let is_tree = item_role == "treeitem";
        let folder = (is_dir && phone::is_phone()).then(|| row.path.clone());
        let row_name = name.clone();
        view! {
            <div
                id=row_id(&row.path)
                class="tree-item"
                class:folder=is_dir
                class:root=is_root
                class:found-line=is_line
                class:command=is_command
                class:file=!is_dir && row.found.is_none()
                class:open=open
                class:active=is_current
                class:cursor=is_cursor
                style:padding-left=indent
                role=item_role
                aria-label=format!("{}: {}", if is_dir { "Folder" } else if is_line { "Line" } else if is_command { "Command" } else { "File" }, name)
                attr:aria-level=is_tree.then(|| (depth + 1).to_string())
                aria-expanded=(is_tree && is_dir).then(|| open.to_string())
                aria-selected=move || is_current().to_string()
                on:contextmenu=move |event| {
                    if let Some(path) = &menu_path {
                        note_menu(&state, &event, path, is_dir);
                    }
                }
                on:click=move |_| activate.run(row.clone())
            >
                {(!is_line).then(|| view! { <Icon name=if is_dir { IconName::ChevronRight } else if is_command { IconName::Terminal } else { IconName::File } /> })}
                <span class="name" title=name.clone()>
                    {match line {
                        None if is_dir => name.clone().into_any(),
                        None => without_ending(&name).to_owned().into_any(),
                        Some(pieces) => {
                            let draw = |(text, is_match): (String, bool)| {
                                if is_match { view! { <mark>{text}</mark> }.into_any() } else { text.into_any() }
                            };
                            pieces.into_iter().map(draw).collect_view().into_any()
                        }
                    }}
                </span>
                {(!location.is_empty())
                    .then(|| view! { <span class="location" title=location.clone()>{location.clone()}</span> })}
                {hide.map(|path| view! { <HideButton path /> })}
                {folder.map(|path| view! {
                    <button
                        class="folder-more"
                        aria-label=format!("More for {}", row_name)
                        on:click=move |event| {
                            event.stop_propagation();
                            state.phone.folder.set(path.clone());
                            phone::go(&state, Screen::Folder);
                        }
                    >
                        <Icon name=IconName::Ellipsis />
                    </button>
                })}
                {pick.map(|path| view! { <PickButton path is_dir /> })}
            </div>
        }
        .into_any()
    };

    view! {
        <div
            class="file-list"
            role="presentation"
            node_ref=scroller
            on:scroll=move |_| {
                if let Some(list) = scroller.get_untracked() {
                    let top = list.scroll_top().max(0) as usize / row_height;
                    if top != top_row.get_untracked() {
                        top_row.set(top);
                    }
                }
            }
        >
            <div role="presentation" style:height=move || format!("{}px", rows.with(Vec::len) * row_height)>
                <div
                    role="presentation"
                    style:transform=move || format!("translateY({}px)", first_drawn.get() * row_height)
                >
                    <For each=drawn key=|row| row.clone() children=draw_row />
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, is_dir: bool) -> Row {
        Row {
            name: name.into(),
            path: name.into(),
            is_dir,
            open: false,
            depth: 0,
            location: String::new(),
            found: None,
        }
    }

    #[test]
    fn skips_to_another_note() {
        let owner = Owner::new();
        owner.set();
        let place = crate::state::Place { path: String::new(), line: 0, text: String::new(), query: String::new(), heading: None };
        let found = |name: &str, found| Row { found: Some(found), ..row(name, false) };
        let line = |name| found(name, Found::Line(place.clone()));
        let note = |name| found(name, Found::Note(place.clone()));
        let rows = [
            row("folder", true),
            row("a.md", false),
            found("label", Found::Label),
            note("b"), line("b1"), line("b2"),
            note("c"), line("c1"), line("c2"),
        ];
        let cursor = RwSignal::new(Some("a.md".to_string()));
        let press = |down| {
            move_to_note(&rows, cursor, down);
            cursor.get_untracked().unwrap()
        };
        assert_eq!([press(true), press(true), press(true)], ["b1", "c1", "c1"]);
        cursor.set(Some("c2".into()));
        assert_eq!([press(false), press(false), press(false)], ["b1", "a.md", "a.md"]);
    }

    #[test]
    fn keys_move_the_cursor() {
        let owner = Owner::new();
        owner.set();
        let rows = [row("folder", true), row("a.md", false), row("b.md", false)];
        let cursor = RwSignal::new(None);
        let press = |key: &str, files_only| {
            assert!(move_cursor(&rows, cursor, key, files_only));
            cursor.get_untracked().unwrap()
        };
        assert_eq!(press("ArrowDown", false), "folder");
        assert_eq!(press("ArrowDown", false), "a.md");
        assert_eq!(press("End", false), "b.md");
        assert_eq!(press("ArrowDown", false), "b.md");
        assert_eq!(press("Home", true), "a.md");
        assert_eq!(press("ArrowUp", true), "a.md");
        assert_eq!(press("ArrowUp", false), "folder");
        assert!(!move_cursor(&rows, cursor, "x", false));
    }
}
