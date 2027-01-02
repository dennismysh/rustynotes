//! The part of a search that looks inside the notes: asking the backend, and
//! listing the lines it finds under the notes that match by name.

use std::cell::Cell;

use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use rustynotes_common::folders::place;
use rustynotes_common::SearchResults;
use wasm_bindgen::prelude::*;
use web_sys::KeyboardEvent;

use super::file_list::move_cursor;
use super::tree::Row;
use crate::components::icon::{Icon, IconName};
use crate::{commands, save};
use crate::state::{use_app_state, AppState, Matches, Place};
use crate::tauri_ipc;

/// How long to wait for more typing before searching.
const TYPING_MS: u32 = 120;
/// How much of a line is shown before the first match, in characters.
const LEAD: usize = 24;
/// And in all. More than fits in any panel.
const SNIPPET: usize = 200;

/// What a row is when it isn't a file or folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    /// Says something about the rows around it.
    Label,
    /// A note with lines that match. Opens at the first.
    Note(Place),
    Line(Place),
    /// Something the app can do. See `commands`.
    Command(commands::Pick),
}

/// Where `query` is in `text`: the words next to each other, or else each word.
pub fn marks(text: &str, query: &str) -> Vec<(usize, usize)> {
    let find = |wanted: &str| rustynotes_editor::search::find(text, wanted, false, false);
    let words: Vec<&str> = query.split_whitespace().collect();
    let phrase = find(&words.join(" "));
    if !phrase.is_empty() {
        return phrase;
    }
    let each: Vec<_> = words.iter().map(|word| find(word)).collect();
    if each.iter().any(Vec::is_empty) {
        return Vec::new();
    }
    let mut all = each.concat();
    all.sort_unstable();
    // Words can overlap, as "in" and "inside" do.
    all.dedup_by(|next, last| {
        let joined = next.0 <= last.1;
        if joined {
            last.1 = last.1.max(next.1);
        }
        joined
    });
    all
}

/// The part of a line around the first match, in pieces, and whether each is a
/// match.
pub fn snippet(text: &str, query: &str) -> Vec<(String, bool)> {
    let marks = marks(text, query);
    let first = marks.first().map_or(0, |mark| mark.0);
    let indent = text.len() - text.trim_start().len();
    let lead = text[..first].char_indices().rev().nth(LEAD).map_or(0, |(at, _)| at);
    let mut from = lead.max(indent.min(first));
    if from > indent {
        // Start with a whole word, if there is one.
        from = text[from..first].find(char::is_whitespace).map_or(from, |space| from + space + 1);
    }
    let to = text[from..].char_indices().nth(SNIPPET).map_or(text.trim_end().len().max(from), |(at, _)| from + at);

    let mut pieces = Vec::new();
    let mut push = |piece: &str, is_match| {
        if !piece.is_empty() {
            pieces.push((piece.to_owned(), is_match));
        }
    };
    if from > indent {
        push("\u{2026}", false);
    }
    let mut at = from;
    for (start, end) in marks.into_iter().filter(|mark| mark.1 <= to) {
        push(&text[at..start], false);
        push(&text[start..end], true);
        at = end;
    }
    push(&text[at..to], false);
    pieces
}

pub(super) fn row(name: String, path: String, depth: usize, location: String, found: Found) -> Row {
    Row { name, path, is_dir: false, open: false, depth, location, found: Some(found) }
}

/// `results` as rows. They can be from before the last change to `query`, so
/// lines that no longer match are left out.
///
/// `folders` are what to say where a note is by.
fn rows_of(results: &SearchResults, folders: &[String], query: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for note in &results.notes {
        let to_place = |line: &rustynotes_common::LineMatch| Place {
            path: note.path.clone(),
            line: line.line,
            text: line.text.clone(),
            query: query.to_owned(),
            heading: None,
        };
        let lines: Vec<Place> =
            note.lines.iter().filter(|l| !marks(&l.text, query).is_empty()).map(to_place).collect();
        let Some(first) = lines.first() else { continue };
        let inside = place(folders, &note.path).unwrap_or_else(|| note.path.clone());
        let (location, name) = inside.rsplit_once('/').unwrap_or(("", &inside));
        // Each row needs a path of its own.
        let key = |end: &str| format!("{}#{end}", note.path);
        rows.push(row(name.into(), key("note"), 0, location.into(), Found::Note(first.clone())));
        for place in lines {
            let text = place.text.trim().to_owned();
            rows.push(row(text, line_key(&place), 1, String::new(), Found::Line(place)));
        }
        if note.more > 0 {
            let lines = if note.more == 1 { "line" } else { "lines" };
            rows.push(row(format!("{} more {lines}", note.more), key("more"), 1, String::new(), Found::Label));
        }
    }
    if !rows.is_empty() {
        rows.insert(0, row("In notes".into(), "#found".into(), 0, String::new(), Found::Label));
        if results.more {
            let text = "More notes match. Type more to narrow it down.";
            rows.push(row(text.into(), "#more".into(), 0, String::new(), Found::Label));
        }
    }
    rows
}

/// The commands that match what is typed, as rows.
pub fn command_rows(state: &AppState, query: Signal<String>) -> Memo<Vec<Row>> {
    let state = *state;
    Memo::new(move |_| {
        let (found, more) = query.with(|query| if query.trim().is_empty() { Default::default() } else { commands::search(&state, query) });
        if found.is_empty() {
            return Vec::new();
        }
        let label = |text: String, key: &str| row(text, key.into(), 0, String::new(), Found::Label);
        let mut rows = vec![label("Commands".into(), "#commands")];
        rows.extend(found.into_iter().map(|c| {
            row(c.name, format!("#command-{:?}", c.pick), 0, c.keys.into(), Found::Command(c.pick))
        }));
        if more > 0 {
            rows.push(label(format!("{more} more. Type {} first to see only commands", commands::ONLY), "#more-commands"));
        }
        rows
    })
}

/// A search inside the notes of folders.
#[derive(Clone, Copy)]
pub struct TextSearch {
    pub rows: Memo<Vec<Row>>,
    /// The results of what was last typed are not in yet.
    pub busy: RwSignal<bool>,
}

/// Search the notes in `folders` whenever `query` changes.
pub fn text_search(state: &AppState, query: Signal<String>, folders: Signal<Vec<String>>) -> TextSearch {
    let state = *state;
    let results = RwSignal::new(SearchResults::default());
    let busy = RwSignal::new(false);
    // Counts the searches, so that only the latest one is used.
    let latest = StoredValue::new(0u32);
    let timer: StoredValue<Cell<Option<Timeout>>, LocalStorage> = StoredValue::new_local(Cell::new(None));

    let wanted = Memo::new(move |_| {
        let query = query.with(|q| q.split_whitespace().collect::<Vec<_>>().join(" "));
        let is_for_commands = commands::only(&query).is_some();
        // One letter is in every note. One character can be a word in Chinese.
        let enough = query.chars().count() > 1 || !query.is_ascii();
        let folders = folders.get();
        (enough && !is_for_commands && !folders.is_empty()).then_some((folders, query))
    });
    let searched: StoredValue<Vec<String>> = StoredValue::new(Vec::new());
    Effect::new(move || {
        let wanted = wanted.get();
        latest.update_value(|n| *n += 1);
        let own = latest.get_value();
        let folders = wanted.as_ref().map(|(folders, _)| folders.clone()).unwrap_or_default();
        if folders.is_empty() || folders != searched.get_value() {
            results.set(SearchResults::default());
        }
        searched.set_value(folders);
        busy.set(wanted.is_some());
        let search = wanted.map(|(folders, query)| {
            Timeout::new(TYPING_MS, move || {
                leptos::task::spawn_local(async move {
                    let path = state.active_file_path.get_untracked().filter(|_| state.is_dirty.get_untracked());
                    let open = path.map(|path| (path, state.active_file_content.get_untracked()));
                    let found = tauri_ipc::search_notes(&folders, &query, open).await;
                    // The list can be gone by now.
                    if latest.try_get_value() != Some(own) {
                        return;
                    }
                    match found {
                        Ok(found) => results.set(found),
                        Err(error) => web_sys::console::error_1(&error.into()),
                    }
                    busy.set(false);
                });
            })
        });
        // Dropping the one before stops it.
        timer.with_value(|timer| timer.set(search));
    });

    let rows = Memo::new(move |_| match wanted.get() {
        Some((folders, query)) => {
            // Several are all the ones that are shown. A hidden one can have the
            // same name.
            let folders = if folders.len() > 1 { state.folder_paths() } else { folders };
            results.with(|results| rows_of(results, &folders, &query))
        }
        None => Vec::new(),
    });
    TextSearch { rows, busy }
}

/// What `Row::path` is for a line.
pub(super) fn line_key(place: &Place) -> String {
    format!("{}#{}", place.path, place.line)
}

/// While searching, keep the cursor on a row that is there, and in step with
/// the match that is open.
pub fn follow_search(state: &AppState, rows: Memo<Vec<Row>>, cursor: RwSignal<Option<String>>, searching: Signal<bool>) {
    let matches = state.matches;
    let places = Memo::new(move |_| {
        let line = |row: &Row| match &row.found {
            Some(Found::Line(place)) => Some(place.clone()),
            _ => None,
        };
        rows.with(|rows| rows.iter().filter_map(line).collect::<Vec<_>>())
    });
    Effect::new(move || {
        // The breadcrumb's menu closes when a note opens. Its matches stay.
        if !searching.get() {
            return;
        }
        let places = places.get();
        matches.update(|matches| {
            let old = matches.at.and_then(|at| matches.places.get(at)).map(line_key);
            matches.at = places.iter().position(|place| Some(line_key(place)) == old);
            matches.opened &= matches.at.is_some();
            matches.places = places;
        });
    });
    Effect::new(move || {
        rows.with(|rows| {
            let is_there = cursor.with_untracked(|c| rows.iter().any(|row| Some(&row.path) == c.as_ref()));
            if searching.get() && !is_there {
                cursor.set(None);
                move_cursor(rows, cursor, "Home", true);
            }
        });
    });
    // The user moved the cursor to a line.
    Effect::new(move || {
        let Some(key) = cursor.get() else { return };
        let (at, now) = matches.with_untracked(|m| (m.places.iter().position(|p| line_key(p) == key), m.at));
        if at.is_some() && at != now {
            matches.update(|matches| (matches.at, matches.opened) = (at, false));
        }
    });
    // A match was opened some other way.
    Effect::new(move || {
        let key = matches.with(|m| m.at.filter(|_| m.opened).and_then(|at| m.places.get(at)).map(line_key));
        if searching.get_untracked() && key.is_some() && cursor.with_untracked(|c| *c != key) {
            cursor.set(key);
        }
    });
}

/// The match after the one at `at`, or before it, going round at the ends.
fn next(matches: &Matches, forward: bool) -> Option<usize> {
    let count = matches.places.len();
    if count == 0 {
        return None;
    }
    Some(match matches.at {
        Some(at) if !matches.opened => at,
        Some(at) => (at + if forward { 1 } else { count - 1 }) % count,
        None if forward => 0,
        None => count - 1,
    })
}

/// Open the next or previous match, which can be in another note.
fn step(state: &AppState, forward: bool) {
    let next = state.matches.with_untracked(|m| next(m, forward).map(|at| (at, m.places[at].clone())));
    if let Some((at, place)) = next {
        state.matches.update(|matches| (matches.at, matches.opened) = (Some(at), true));
        save::open_at(state, place);
    }
}

/// Cmd+G and Shift+Cmd+G go through the matches wherever the keyboard is. The
/// find bar in Source has the same keys, and gets them while it is open.
pub fn init_match_keys(state: &AppState) {
    let state = *state;
    let mac = tauri_ipc::is_mac();
    let handler = Closure::<dyn Fn(KeyboardEvent)>::new(move |event: KeyboardEvent| {
        let modifier = if mac { event.meta_key() } else { event.ctrl_key() };
        if !modifier || event.alt_key() || event.key().to_lowercase() != "g" {
            return;
        }
        let find_bar = document().query_selector("input[name=find]").ok().flatten();
        if find_bar.is_none() && state.matches.with_untracked(|m| !m.places.is_empty()) {
            event.prevent_default();
            event.stop_propagation();
            step(&state, !event.shift_key());
        }
    });
    let callback = handler.as_ref().unchecked_ref();
    // Before the editors see the key.
    let _ = window().add_event_listener_with_callback_and_bool("keydown", callback, true);
    handler.forget();
}

/// How many lines match, and buttons to go through them.
#[component]
pub fn MatchSteps() -> impl IntoView {
    let state = use_app_state();
    let matches = state.matches;
    let shortcuts = if tauri_ipc::is_mac() { ["\u{21e7}\u{2318}G", "\u{2318}G"] } else { ["Ctrl+Shift+G", "Ctrl+G"] };
    let count = move || {
        matches.with(|m| match (m.at, m.places.len()) {
            (Some(at), count) => format!("{} of {count}", at + 1),
            (None, 1) => "1 line".to_owned(),
            (None, count) => format!("{count} lines"),
        })
    };
    let button = move |label: &'static str, shortcut: &str, icon, forward| {
        view! {
            <button
                title=format!("{label} ({shortcut})")
                aria-label=label
                // The keyboard stays where it is.
                on:mousedown=|event| event.prevent_default()
                on:click=move |_| step(&state, forward)
            >
                <Icon name=icon />
            </button>
        }
    };
    view! {
        <Show when=move || matches.with(|m| !m.places.is_empty())>
            <div class="match-steps">
                <span role="status">{count}</span>
                {button("Previous match", shortcuts[0], IconName::ChevronUp, false)}
                {button("Next match", shortcuts[1], IconName::ChevronDown, true)}
            </div>
        </Show>
    }
}

/// Open the note of a row that isn't a folder.
pub fn open_row(state: &AppState, row: Row) {
    match row.found {
        None => save::guard_file_switch(state, row.path),
        Some(Found::Note(place) | Found::Line(place)) => {
            state.matches.update(|matches| {
                matches.at = matches.places.iter().position(|other| *other == place);
                matches.opened = true;
            });
            save::open_at(state, place);
        }
        Some(Found::Command(pick)) => commands::run(state, pick),
        Some(Found::Label) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::{LineMatch, NoteMatches};

    #[test]
    fn marks_the_phrase_or_else_the_words() {
        assert_eq!(marks("The long, LONG day", "long day"), [(10, 18)]);
        assert_eq!(marks("day by long day", "long  by"), [(4, 6), (7, 11)]);
        assert_eq!(marks("inside", "side in"), [(0, 6)]);
        assert!(marks("long night", "long day").is_empty());
    }

    #[test]
    fn shows_the_line_around_the_match() {
        let show = |text: &str, query: &str| {
            let piece = |(text, is_match): (String, bool)| if is_match { format!("[{text}]") } else { text };
            snippet(text, query).into_iter().map(piece).collect::<String>()
        };
        assert_eq!(show("  - A short line ", "short"), "- A [short] line");
        assert_eq!(show("  short", "short"), "[short]");
        assert_eq!(
            show("There are many words before the one that matters here", "matters"),
            "\u{2026}before the one that [matters] here"
        );
        assert_eq!(show(&format!("{}é", "é".repeat(60)), "z"), "é".repeat(61));
        assert!(show(&"word ".repeat(100), "word").len() < 500);
    }

    #[test]
    fn lists_lines_under_their_notes() {
        let line = |line, text: &str| LineMatch { line, text: text.into() };
        let note = NoteMatches { path: "/n/a/b.md".into(), lines: vec![line(2, " one two"), line(4, "one")], more: 1 };
        let results = SearchResults { notes: vec![note], more: false };
        let names = |query| rows_of(&results, &["/n".to_owned()], query).into_iter().map(|r| r.name).collect::<Vec<_>>();
        assert_eq!(names("one"), ["In notes", "b.md", "one two", "one", "1 more line"]);
        // Typed since the search.
        assert_eq!(names("one t"), ["In notes", "b.md", "one two", "1 more line"]);
        assert!(names("three").is_empty());
        let rows = rows_of(&results, &["/n".to_owned()], "one");
        assert_eq!(rows[1].location, "a");
        let paths: std::collections::HashSet<_> = rows.iter().map(|r| &r.path).collect();
        assert_eq!(paths.len(), rows.len());
    }

    #[test]
    fn goes_round_the_matches() {
        let place = |line| Place { path: "/n/a.md".into(), line, text: "one".into(), query: "one".into(), heading: None };
        let after = |at, opened, forward| {
            next(&Matches { places: vec![place(1), place(2), place(3)], at, opened }, forward)
        };
        assert_eq!((after(None, false, true), after(None, false, false)), (Some(0), Some(2)));
        // The cursor is on it, but it isn't open yet.
        assert_eq!(after(Some(1), false, true), Some(1));
        assert_eq!((after(Some(1), true, true), after(Some(1), true, false)), (Some(2), Some(0)));
        assert_eq!((after(Some(2), true, true), after(Some(0), true, false)), (Some(0), Some(2)));
        assert_eq!(next(&Matches::default(), true), None);
    }
}
