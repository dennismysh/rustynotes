//! Finding and replacing.

use crate::change::{Change, Changes};
use crate::editor::{EditKind, Editor};
use crate::selection::{Range, Selection};
use crate::text::is_word;

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub from: usize,
    pub to: usize,
    pub replacement: String,
}

/// `\n`, `\t` and `\\` in the find box stand for what they usually do.
pub fn unescape(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut chars = query.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'r') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') | None => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
        }
    }
    out
}

/// Every place `query` occurs in `text`, without overlaps.
pub fn find(text: &str, query: &str, match_case: bool, whole_word: bool) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let fold = |c: char| (!match_case).then(|| c.to_lowercase()).into_iter().flatten().chain(match_case.then_some(c));
    let wanted: Vec<char> = query.chars().flat_map(fold).collect();
    let mut found = Vec::new();
    let mut from = 0;
    for (at, _) in text.char_indices() {
        if at < from {
            continue;
        }
        let mut left = &wanted[..];
        let mut end = at;
        for c in text[at..].chars() {
            let folded = fold(c);
            let mut matched = true;
            for f in folded {
                match left.split_first() {
                    Some((first, rest)) if *first == f => left = rest,
                    _ => matched = false,
                }
            }
            if !matched {
                break;
            }
            end += c.len_utf8();
            if left.is_empty() {
                break;
            }
        }
        if left.is_empty() && end > at && (!whole_word || is_whole_word(text, at, end)) {
            found.push((at, end));
            from = end;
        }
    }
    found
}

/// Whether no word goes on past either edge of `from..to`.
pub fn is_whole_word(text: &str, from: usize, to: usize) -> bool {
    let joined = |pos: usize| {
        text[..pos].chars().next_back().is_some_and(is_word) && text[pos..].chars().next().is_some_and(is_word)
    };
    !joined(from) && !joined(to)
}

impl Editor {
    /// Select the next match after the selection, going round at the end.
    pub fn select_match(&mut self, matches: &[Match], forward: bool) -> bool {
        let main = self.selection().main();
        let is_current = |m: &&Match| (m.from, m.to) == (main.from(), main.to());
        let found = if forward {
            matches.iter().find(|m| m.from >= main.to() && !is_current(m)).or(matches.first())
        } else {
            matches.iter().rev().find(|m| m.to <= main.from() && !is_current(m)).or(matches.last())
        };
        let Some(found) = found else { return false };
        self.select(Selection::single(Range::new(found.from, found.to)));
        true
    }

    /// Replace the selected match. Returns whether there was one; if not, the
    /// next match should be selected.
    pub fn replace_match(&mut self, matches: &[Match]) -> bool {
        let main = self.selection().main();
        let Some(found) = matches.iter().find(|m| (m.from, m.to) == (main.from(), main.to())) else { return false };
        let end = found.from + found.replacement.len();
        let change = Change::new(found.from, found.to, found.replacement.as_str());
        self.edit(Changes::new(vec![change]), Some(Selection::cursor(end)), EditKind::Other);
        true
    }

    pub fn replace_all(&mut self, matches: &[Match]) {
        let changes = matches.iter().map(|m| Change::new(m.from, m.to, m.replacement.as_str()));
        self.edit(Changes::new(changes.collect()), None, EditKind::Other);
    }

    pub fn select_matches(&mut self, matches: &[Match]) {
        if !matches.is_empty() {
            self.select(Selection::new(matches.iter().map(|m| Range::new(m.from, m.to)).collect(), 0));
        }
    }

    /// Go to a line as written in the "go to line" box: `12`, `12:5` for a
    /// column, `+3` or `-3` from here, or `50%` through the note.
    pub fn go_to_line(&mut self, input: &str) -> bool {
        let input = input.trim();
        let (line, column) = input.split_once(':').unwrap_or((input, ""));
        let column: usize = if column.is_empty() { 0 } else { column.parse().unwrap_or(0) };
        let (sign, digits) = match line.chars().next() {
            Some(c @ ('+' | '-')) => (Some(c), &line[1..]),
            _ => (None, line),
        };
        let (digits, percent) = digits.strip_suffix('%').map_or((digits, false), |d| (d, true));
        let current = self.text().line_at(self.selection().main().head) + 1;
        let count = self.text().line_count();
        let mut wanted: f64 = if digits.is_empty() { current as f64 } else {
            match digits.parse() {
                Ok(number) => number,
                Err(_) => return false,
            }
        };
        if percent {
            let share = wanted / 100.0;
            let here = current as f64 / count as f64;
            let share = match sign {
                Some('-') => here - share,
                Some(_) => here + share,
                None => share,
            };
            wanted = (count as f64 * share).round();
        } else if !digits.is_empty() {
            match sign {
                Some('-') => wanted = current as f64 - wanted,
                Some(_) => wanted += current as f64,
                None => {}
            }
        }
        let line = (wanted.max(1.0) as usize).min(count) - 1;
        let start = self.text().line_start(line);
        let pos = self.text().clamp((start + column).min(self.text().line_end(line)));
        self.select(Selection::cursor(pos));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding() {
        assert_eq!(find("Ab ab AB", "ab", false, false), [(0, 2), (3, 5), (6, 8)]);
        assert_eq!(find("Ab ab AB", "ab", true, false), [(3, 5)]);
        assert_eq!(find("cat concat cat_", "cat", false, true), [(0, 3)]);
        assert_eq!(find("aaaa", "aa", false, false), [(0, 2), (2, 4)]);
        assert_eq!(find("ÉCOLE école", "école", false, false), [(0, 6), (7, 13)]);
        assert_eq!(find("a\nb", &unescape("a\\nb"), false, false), [(0, 3)]);
        assert_eq!(find("aab", "ab", false, false), [(1, 3)]);
    }

    fn matches(editor: &Editor, query: &str, replacement: &str) -> Vec<Match> {
        find(editor.text().as_str(), query, false, false)
            .into_iter()
            .map(|(from, to)| Match { from, to, replacement: replacement.into() })
            .collect()
    }

    #[test]
    fn going_through_matches() {
        let mut editor = Editor::new("x a x a x");
        let found = matches(&editor, "a", "");
        let heads = |editor: &Editor| editor.selection().main().from();
        editor.select_match(&found, true);
        assert_eq!(heads(&editor), 2);
        editor.select_match(&found, true);
        assert_eq!(heads(&editor), 6);
        editor.select_match(&found, true);
        assert_eq!(heads(&editor), 2);
        editor.select_match(&found, false);
        assert_eq!(heads(&editor), 6);
    }

    #[test]
    fn replacing() {
        let mut editor = Editor::new("a b a");
        let found = matches(&editor, "a", "long");
        assert!(!editor.replace_match(&found));
        editor.select_match(&found, true);
        assert!(editor.replace_match(&found));
        assert_eq!(editor.note(), "long b a");
        let found = matches(&editor, "b", "c");
        editor.replace_all(&found);
        assert_eq!(editor.note(), "long c a");
        editor.undo();
        editor.undo();
        assert_eq!(editor.note(), "a b a");
    }

    #[test]
    fn going_to_a_line() {
        let mut editor = Editor::new("1\n2\n3\n4\n5\n6\n7\n8\n9\n10");
        let mut line_after = |input: &str| {
            assert!(editor.go_to_line(input));
            editor.text().line_at(editor.selection().main().head) + 1
        };
        assert_eq!(line_after("4"), 4);
        assert_eq!(line_after("+2"), 6);
        assert_eq!(line_after("-1"), 5);
        assert_eq!(line_after("50%"), 5);
        assert_eq!(line_after("99:1"), 10);
        assert!(!editor.go_to_line("x"));
    }
}
