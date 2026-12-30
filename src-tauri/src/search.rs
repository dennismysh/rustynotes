//! Searching the text of the notes in the open folders.

use std::borrow::Cow;
use std::path::Path;

use regex::Regex;
use rustynotes_common::{LineMatch, NoteMatches, SearchResults};

use crate::fs_ops;

const MAX_NOTES: usize = 100;
/// Listed for one note.
const MAX_LINES: usize = 100;
/// Listed in all, but each note gets `MIN_LINES` even so.
const MAX_TOTAL: usize = 1000;
const MIN_LINES: usize = 5;

/// What to look for: words that must all be in a line, in any order and in
/// either case.
pub struct Query {
    pub words: Vec<Regex>,
    /// The words in the order given.
    pub phrase: Regex,
}

impl Query {
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<String> = text.split_whitespace().map(regex::escape).collect();
        let pattern = |text: &str| Regex::new(&format!("(?i){text}")).ok();
        Some(Self {
            phrase: pattern(&words.join(r"\s+")).filter(|_| !words.is_empty())?,
            words: words.iter().map(|word| pattern(word)).collect::<Option<_>>()?,
        })
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.words.iter().all(|word| word.is_match(text))
    }
}

/// The lines of `note` that match: the first ones, and how many more there are.
fn lines_in(note: &str, query: &Query) -> (Vec<LineMatch>, usize) {
    // Most notes don't have the words at all.
    if !query.is_in(note) {
        return (Vec::new(), 0);
    }
    let mut found = Vec::new();
    let mut more = 0;
    for (line, text) in note.lines().enumerate() {
        // Letters in the data of an image mean nothing.
        let is_data = text.len() > 1000 && text.contains(";base64,");
        if is_data || !query.is_in(text) {
            continue;
        }
        if found.len() < MAX_LINES {
            found.push(LineMatch { line, text: text.to_owned() });
        } else {
            more += 1;
        }
    }
    (found, more)
}

/// The notes under `folders` with a line that matches `query`. The ones that have
/// its words next to each other come first, then the ones closest to the top.
/// `open` is the path of a note with unsaved edits and its text.
pub fn search(folders: &[String], query: &str, open: Option<(&Path, &str)>) -> SearchResults {
    let Some(query) = Query::new(query) else { return SearchResults::default() };
    let mut exact = Vec::new();
    let mut others = Vec::new();
    for path in fs_ops::notes_in_all(folders) {
        let bytes;
        let note = match open {
            Some((open, note)) if open == path => Cow::Borrowed(note),
            _ => {
                // A note that can't be read is left out.
                let Ok(read) = std::fs::read(&path) else { continue };
                bytes = read;
                String::from_utf8_lossy(&bytes)
            }
        };
        let (lines, more) = lines_in(&note, &query);
        if lines.is_empty() {
            continue;
        }
        let list = if query.phrase.is_match(&note) { &mut exact } else { &mut others };
        list.push(NoteMatches { path: path.display().to_string(), lines, more });
        if exact.len() > MAX_NOTES {
            break;
        }
    }
    exact.append(&mut others);
    let more = exact.len() > MAX_NOTES;
    exact.truncate(MAX_NOTES);
    let mut left = MAX_TOTAL;
    for note in &mut exact {
        let listed = note.lines.len().min(left.max(MIN_LINES));
        note.more += note.lines.len() - listed;
        note.lines.truncate(listed);
        left = left.saturating_sub(listed);
    }
    SearchResults { notes: exact, more }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn folders(dir: &tempfile::TempDir) -> [String; 1] {
        [dir.path().display().to_string()]
    }

    /// The matches as `name:line`.
    fn find(dir: &tempfile::TempDir, query: &str) -> Vec<String> {
        let found = search(&folders(dir), query, None);
        let name = |path: &str| Path::new(path).strip_prefix(dir.path()).unwrap().display().to_string();
        let note = |n: &NoteMatches| n.lines.iter().map(|l| format!("{}:{}", name(&n.path), l.line)).collect::<Vec<_>>();
        found.notes.iter().flat_map(note).collect()
    }

    #[test]
    fn finds_lines_with_every_word() {
        let dir = folder(&[
            ("a.md", "# Clocks\nThe long pendulum\nPendulums are long\n"),
            ("sub/b.md", "a long\npendulum"),
            ("c.md", "ÉCOLE (x*) here"),
        ]);
        assert_eq!(find(&dir, "PENDULUM long"), ["a.md:1", "a.md:2"]);
        assert_eq!(find(&dir, "école"), ["c.md:0"]);
        assert_eq!(find(&dir, "(X*"), ["c.md:0"]);
        assert!(find(&dir, " ").is_empty());
        assert!(find(&dir, "missing").is_empty());
    }

    #[test]
    fn puts_exact_phrases_first() {
        let dir = folder(&[("a.md", "time and space"), ("z/b.md", "x\nspace  and time")]);
        assert_eq!(find(&dir, "space and"), ["z/b.md:1", "a.md:0"]);
    }

    #[test]
    fn leaves_out_what_the_file_list_leaves_out() {
        let dir = folder(&[
            ("node_modules/a.md", "word"),
            (".hidden/a.md", "word"),
            ("target/CACHEDIR.TAG", ""),
            ("target/a.md", "word"),
            ("a.txt", "word"),
            ("image.md", &format!("![](data:image/png;base64,{}word)", "A".repeat(1000))),
            ("b.md", "word"),
        ]);
        assert_eq!(find(&dir, "word"), ["b.md:0"]);
    }

    #[test]
    fn searches_unsaved_edits() {
        let dir = folder(&[("a.md", "old text")]);
        let path = dir.path().join("a.md");
        let count = |query| search(&folders(&dir), query, Some((&path, "new text"))).notes.len();
        assert_eq!((count("new"), count("old")), (1, 0));
    }

    #[test]
    fn says_what_it_does_not_list() {
        let dir = folder(&[("a.md", &"word\n".repeat(MAX_LINES + 3))]);
        let found = search(&folders(&dir), "word", None);
        assert_eq!((found.notes[0].lines.len(), found.notes[0].more, found.more), (MAX_LINES, 3, false));

        let names: Vec<String> = (0..MAX_NOTES + 5).map(|n| format!("{n}.md")).collect();
        let dir = folder(&names.iter().map(|name| (name.as_str(), "word")).collect::<Vec<_>>());
        let found = search(&folders(&dir), "word", None);
        assert_eq!((found.notes.len(), found.more), (MAX_NOTES, true));

        let long = "word\n".repeat(MAX_LINES);
        let dir = folder(&names[..20].iter().map(|name| (name.as_str(), long.as_str())).collect::<Vec<_>>());
        let last = search(&folders(&dir), "word", None).notes.pop().unwrap();
        assert_eq!((last.lines.len(), last.more), (MIN_LINES, MAX_LINES - MIN_LINES));
    }
}
