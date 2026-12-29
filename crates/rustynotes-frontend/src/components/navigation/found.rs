//! The part of a search that looks inside the notes: asking the backend, and
//! listing the lines it finds under the notes that match by name.

use std::cell::Cell;

use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use rustynotes_common::SearchResults;

use super::file_list::move_cursor;
use super::tree::Row;
use crate::save;
use crate::state::{AppState, Place};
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

fn row(name: String, path: String, depth: usize, location: String, found: Found) -> Row {
    Row { name, path, is_dir: false, open: false, depth, location, found: Some(found) }
}

/// `results` as rows. They can be from before the last change to `query`, so
/// lines that no longer match are left out.
fn rows_of(results: &SearchResults, folder: &str, query: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for note in &results.notes {
        let place = |line: &rustynotes_common::LineMatch| Place {
            path: note.path.clone(),
            line: line.line,
            text: line.text.clone(),
            query: query.to_owned(),
        };
        let lines: Vec<Place> =
            note.lines.iter().filter(|l| !marks(&l.text, query).is_empty()).map(place).collect();
        let Some(first) = lines.first() else { continue };
        let inside = note.path.strip_prefix(folder).unwrap_or(&note.path).trim_start_matches('/');
        let (location, name) = inside.rsplit_once('/').unwrap_or(("", inside));
        // Each row needs a path of its own.
        let key = |end: &str| format!("{}#{end}", note.path);
        rows.push(row(name.into(), key("note"), 0, location.into(), Found::Note(first.clone())));
        for place in lines {
            let text = place.text.trim().to_owned();
            rows.push(row(text, key(&place.line.to_string()), 1, String::new(), Found::Line(place)));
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

/// A search inside the notes of a folder.
#[derive(Clone, Copy)]
pub struct TextSearch {
    pub rows: Memo<Vec<Row>>,
    /// The results of what was last typed are not in yet.
    pub busy: RwSignal<bool>,
}

/// Search the notes in `folder` whenever `query` changes.
pub fn text_search(state: &AppState, query: Signal<String>, folder: Signal<Option<String>>) -> TextSearch {
    let state = *state;
    let results = RwSignal::new(SearchResults::default());
    let busy = RwSignal::new(false);
    // Counts the searches, so that only the latest one is used.
    let latest = StoredValue::new(0u32);
    let timer: StoredValue<Cell<Option<Timeout>>, LocalStorage> = StoredValue::new_local(Cell::new(None));

    let wanted = Memo::new(move |_| {
        let query = query.with(|q| q.split_whitespace().collect::<Vec<_>>().join(" "));
        // One letter is in every note. One character can be a word in Chinese.
        let enough = query.chars().count() > 1 || !query.is_ascii();
        folder.get().filter(|_| enough).map(|folder| (folder, query))
    });
    let searched_folder: StoredValue<Option<String>> = StoredValue::new(None);
    Effect::new(move || {
        let wanted = wanted.get();
        latest.update_value(|n| *n += 1);
        let own = latest.get_value();
        let folder = wanted.as_ref().map(|(folder, _)| folder.clone());
        if folder.is_none() || folder != searched_folder.get_value() {
            results.set(SearchResults::default());
        }
        searched_folder.set_value(folder);
        busy.set(wanted.is_some());
        let search = wanted.map(|(folder, query)| {
            Timeout::new(TYPING_MS, move || {
                leptos::task::spawn_local(async move {
                    let path = state.active_file_path.get_untracked().filter(|_| state.is_dirty.get_untracked());
                    let open = path.map(|path| (path, state.active_file_content.get_untracked()));
                    let found = tauri_ipc::search_notes(&folder, &query, open).await;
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
        Some((folder, query)) => results.with(|results| rows_of(results, &folder, &query)),
        None => Vec::new(),
    });
    TextSearch { rows, busy }
}

/// While searching, keep the cursor on a row that is there.
pub fn keep_cursor(rows: Memo<Vec<Row>>, cursor: RwSignal<Option<String>>, searching: Signal<bool>) {
    Effect::new(move || {
        rows.with(|rows| {
            let is_there = cursor.with_untracked(|c| rows.iter().any(|row| Some(&row.path) == c.as_ref()));
            if searching.get() && !is_there {
                cursor.set(None);
                move_cursor(rows, cursor, "Home", true);
            }
        });
    });
}

/// Open the note of a row that isn't a folder.
pub fn open_row(state: &AppState, row: Row) {
    match row.found {
        None => save::guard_file_switch(state, row.path),
        Some(Found::Note(place) | Found::Line(place)) => save::open_at(state, place),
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
        let names = |query| rows_of(&results, "/n", query).into_iter().map(|r| r.name).collect::<Vec<_>>();
        assert_eq!(names("one"), ["In notes", "b.md", "one two", "one", "1 more line"]);
        // Typed since the search.
        assert_eq!(names("one t"), ["In notes", "b.md", "one two", "1 more line"]);
        assert!(names("three").is_empty());
        let rows = rows_of(&results, "/n", "one");
        assert_eq!(rows[1].location, "a");
        let paths: std::collections::HashSet<_> = rows.iter().map(|r| &r.path).collect();
        assert_eq!(paths.len(), rows.len());
    }
}
