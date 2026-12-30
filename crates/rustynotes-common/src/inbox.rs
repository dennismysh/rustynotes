//! What quick capture saved in the inbox, and moving it to other notes. Each
//! capture starts with a heading that is its date and time.

use serde::{Deserialize, Serialize};
use std::ops::Range;

use crate::template::Moment;
use crate::{append_entry, due};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Capture {
    /// As in `2026-12-29 15:06`.
    pub time: String,
    /// What was typed.
    pub text: String,
    /// Claude added it, and not the person.
    #[serde(default)]
    pub from_claude: bool,
    /// The line of its heading, counted from 0.
    pub line: usize,
    /// All of it as it is in the inbox, without the empty lines after it.
    pub source: String,
}

/// The inbox as it is on disk.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Inbox {
    /// None if no folder was ever opened, and no note was chosen.
    pub path: Option<String>,
    /// The oldest first.
    pub captures: Vec<Capture>,
}

/// Where a capture goes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// The end of the note at this path.
    Note(String),
    /// The same, as a task.
    TaskIn(String),
    /// The note for tasks.
    Tasks,
    /// The daily note of this time, as in `2026-12-29 15:06`.
    Daily(String),
    /// The inbox itself.
    Inbox,
    /// A new note at this path.
    New(String),
    /// It is deleted.
    Nowhere,
}

/// A note, and what it says now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Written {
    pub path: String,
    pub content: String,
}

/// A capture that was taken out of the inbox.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Filed {
    pub capture: Capture,
    /// How many captures came before it.
    pub index: usize,
    pub inbox: Written,
    /// None if it was deleted.
    pub to: Option<FiledIn>,
    pub pictures: Vec<MovedPicture>,
}

/// The file of a picture in a capture that was filed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MovedPicture {
    pub from: String,
    pub to: String,
    /// The file at `to` wasn't there before.
    pub is_new: bool,
    /// The one at `from` is gone.
    pub is_gone: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FiledIn {
    pub note: Written,
    /// What was added to it.
    pub entry: String,
    /// The note wasn't there before.
    pub is_new: bool,
}

/// What putting a capture back did.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Unfiled {
    pub inbox: Written,
    pub note: Leftover,
}

/// The note that a capture had gone to, after it was put back in the inbox.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Leftover {
    /// There was none, or the note itself is gone too.
    Nothing,
    Note(Written),
    /// What was added has been edited since, so it is still there.
    Edited,
}

/// Ends the heading of what Claude added.
const FROM_CLAUDE: &str = " from Claude";

/// The time in the heading of a capture, and whether it is from Claude.
fn heading(line: &str) -> Option<(&str, bool)> {
    const PATTERN: &str = "0000-00-00 00:00";
    let text = line.trim_end().strip_prefix("## ")?.trim_start();
    let (time, from_claude) = text.strip_suffix(FROM_CLAUDE).map_or((text, false), |time| (time, true));
    let fits = |(c, wanted): (u8, u8)| if wanted == b'0' { c.is_ascii_digit() } else { c == wanted };
    (time.len() == PATTERN.len() && time.bytes().zip(PATTERN.bytes()).all(fits)).then_some((time, from_claude))
}

/// What Claude adds to the inbox at `time`. It stays one capture, whatever it says.
pub fn from_claude(text: &str, time: &str) -> String {
    let line = |line: &str| if heading(line).is_some() { format!("#{line}") } else { line.to_owned() };
    let text: String = without_empty_lines(text).split_inclusive('\n').map(line).collect();
    format!("## {time}{FROM_CLAUDE}\n\n{text}\n")
}

/// `text` without the empty lines around it, but with any indent of its first line.
pub fn without_empty_lines(text: &str) -> &str {
    let start = text.len() - text.trim_start().len();
    let start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    text[start..].trim_end()
}

/// The captures in a note and where they are, each up to the next one. Those
/// without any text are left out.
fn find(note: &str) -> Vec<(Range<usize>, Capture)> {
    let mut starts = Vec::new();
    let mut at = 0;
    for (number, line) in note.split_inclusive('\n').enumerate() {
        if let Some(heading) = heading(line) {
            starts.push((at, at + line.len(), number, heading));
        }
        at += line.len();
    }
    let ends = starts.iter().skip(1).map(|next| next.0).chain([note.len()]);
    let found = starts.iter().zip(ends).map(|(&(start, body, line, (time, from_claude)), end)| {
        let text = without_empty_lines(&note[body..end]).to_owned();
        (start..end, Capture { time: time.to_owned(), text, from_claude, line, source: note[start..end].trim_end().to_owned() })
    });
    found.filter(|(_, capture)| !capture.text.is_empty()).collect()
}

/// The captures in `note`, from top to bottom.
pub fn captures(note: &str) -> Vec<Capture> {
    find(note).into_iter().map(|(_, capture)| capture).collect()
}

/// `note` without `capture`, and how many come before it. The note can have
/// changed since, so the closest one that says the same is meant. `None` if there
/// is none.
pub fn take(note: &str, capture: &Capture) -> Option<(String, usize)> {
    let same = find(note).into_iter().enumerate().filter(|(_, (_, other))| other.source == capture.source);
    let (index, (at, _)) = same.min_by_key(|(_, (_, other))| other.line.abs_diff(capture.line))?;
    Some((without(note, at), index))
}

fn without(note: &str, at: Range<usize>) -> String {
    let (before, after) = (&note[..at.start], note[at.end..].trim_start_matches(['\r', '\n']));
    if !after.is_empty() {
        return format!("{before}{after}");
    }
    let before = before.trim_end();
    if before.is_empty() { String::new() } else { format!("{before}\n") }
}

/// `note` with `capture` in it again, after `index` others.
pub fn put_back(note: &str, capture: &Capture, index: usize) -> String {
    match find(note).get(index) {
        Some((next, _)) => format!("{}{}\n\n{}", &note[..next.start], capture.source, &note[next.start..]),
        None => append_entry(note, &format!("{}\n", capture.source)),
    }
}

/// `note` without the `entry` that was added to it. `None` if it isn't there as
/// it was.
pub fn take_out(note: &str, entry: &str) -> Option<String> {
    let entry = entry.trim_end();
    let is_whole = |at: &usize| {
        let after = &note[at + entry.len()..];
        (*at == 0 || note[..*at].ends_with('\n')) && (after.is_empty() || after.starts_with(['\r', '\n']))
    };
    let at = note.rmatch_indices(entry).map(|(at, _)| at).find(is_whole)?;
    Some(without(note, at..at + entry.len()))
}

/// The mark that `line` starts with if it is an item of a list, such as `- `.
fn list_mark(line: &str) -> Option<&str> {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let is_mark = match line.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' => digits == 0,
        b'.' | b')' => (1..=9).contains(&digits),
        _ => false,
    };
    (is_mark && line[digits + 1..].starts_with(' ')).then(|| &line[..digits + 2])
}

/// Whether `entry` goes on with the list at the end of `note`.
pub(crate) fn continues_list(note: &str, entry: &str) -> bool {
    let is_item = |line: &str| list_mark(line.trim_start()).is_some();
    list_mark(entry).is_some() && note.lines().next_back().is_some_and(is_item)
}

/// `text`, which was written at `time`, as a task, or as several if it is a list.
/// A word like `due:friday` in the first line of one becomes the date.
pub fn as_task(text: &str, time: &str) -> String {
    let Some(today) = Moment::parse(time) else { return to_task(text, time) };
    let line = |line: &str| if is_task(line) { due::fill(line, today) } else { line.to_owned() };
    to_task(text, time).split_inclusive('\n').map(line).collect()
}

/// Whether `line` starts with a box to tick, and isn't ticked.
pub fn is_task(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t', '>']);
    list_mark(line).is_some_and(|mark| line[mark.len()..].trim_start().starts_with("[ ] "))
}

fn to_task(text: &str, time: &str) -> String {
    let text = text.trim_start();
    if list_mark(text).is_some() {
        let item = |line: &str| match list_mark(line) {
            Some(mark) if !["[ ] ", "[x] ", "[X] "].iter().any(|b| line[mark.len()..].starts_with(b)) => {
                format!("{mark}[ ] {}\n", line[mark.len()..].trim_start())
            }
            _ => format!("{line}\n"),
        };
        return text.lines().map(item).collect();
    }
    let text = ["[ ] ", "[] "].iter().find_map(|b| text.strip_prefix(b)).unwrap_or(text);
    let heading = text.trim_start_matches('#');
    let text = if (1..=6).contains(&(text.len() - heading.len())) && heading.starts_with(' ') { heading } else { text }.trim_start();
    // The box has to be in front of a line of plain text.
    let is_block = ["```", "~~~", "|", ">", "$$", "---", "***"].iter().any(|start| text.starts_with(start));
    let label = is_block.then(|| format!("From {time}\n\n"));
    let mut task = format!("- [ ] {}", label.as_deref().unwrap_or_default());
    for (number, line) in text.lines().enumerate() {
        if !line.trim().is_empty() && (number > 0 || is_block) {
            task.push_str("  ");
        }
        task.push_str(line);
        task.push('\n');
    }
    task
}

#[cfg(test)]
mod tests {
    use super::*;

    const INBOX: &str = "# Inbox\n\n## 2026-12-28 09:00\n\nCall Ann\n\n## 2026-12-29 15:06\n\n  - a\n\n## Not a time\nb\n\n## 2026-12-29 15:07\n\n";

    fn capture(note: &str, index: usize) -> Capture {
        captures(note)[index].clone()
    }

    #[test]
    fn finds_captures_by_their_time() {
        let found: Vec<_> = captures(INBOX).into_iter().map(|c| (c.line, c.time, c.text)).collect();
        let expected = [(2, "2026-12-28 09:00", "Call Ann"), (6, "2026-12-29 15:06", "  - a\n\n## Not a time\nb")];
        assert_eq!(found, expected.map(|(line, time, text)| (line, time.to_owned(), text.to_owned())));
        assert_eq!(capture("## 2026-12-28 09:00\r\n\r\na\r\n", 0).text, "a");
        assert!(captures("## 2026-12-28\n\na\n\n### 2026-12-28 09:00\n\nb\n\n## ２026-12-28 09:0\n").is_empty());
    }

    #[test]
    fn knows_what_claude_added() {
        let entry = from_claude("\nA\n## 2026-12-28 09:00\nb\n", "2026-12-29 10:00");
        let found = captures(&append_entry("# Inbox\n\n## 2026-12-28 09:00\n\na\n", &entry));
        let found: Vec<_> = found.iter().map(|c| (c.time.as_str(), c.from_claude, c.text.as_str())).collect();
        assert_eq!(found, [("2026-12-28 09:00", false, "a"), ("2026-12-29 10:00", true, "A\n### 2026-12-28 09:00\nb")]);
    }

    #[test]
    fn takes_one_out_and_puts_it_back() {
        let note = "# Inbox\n\n## 2026-12-28 09:00\n\na\n\n## 2026-12-28 09:01\n\nb\n\n## 2026-12-28 09:02\n\nc\n";
        for index in 0..3 {
            let one = capture(note, index);
            let (left, at) = take(note, &one).unwrap();
            assert_eq!((at, captures(&left).len()), (index, 2));
            assert!(left.ends_with('\n') && !left.ends_with("\n\n"));
            assert_eq!(put_back(&left, &one, at), note);
            assert_eq!(take(&left, &one), None);
        }
        let only = "## 2026-12-28 09:00\n\na\n";
        assert_eq!(take(only, &capture(only, 0)), Some((String::new(), 0)));
        // More was captured since.
        let one = capture("## 2026-12-28 09:00\n\na", 0);
        assert_eq!(take("## 2026-12-28 09:00\n\na\n\n## 2026-12-28 09:01\n\nb", &one).unwrap().0, "## 2026-12-28 09:01\n\nb");
    }

    #[test]
    fn takes_the_closest_of_two_that_are_the_same() {
        let note = "## 2026-12-28 09:00\n\na\n\n## 2026-12-28 09:00\n\na\n";
        assert_eq!(take(note, &capture(note, 1)).unwrap().1, 1);
        assert_eq!(take(note, &capture(note, 0)).unwrap().1, 0);
    }

    #[test]
    fn takes_back_what_was_added() {
        for (note, entry) in [("", "a\n"), ("a\n", "a\n"), ("# T\n\n- [ ] x\n", "- [ ] y\n"), ("x\n", "a\n\nb\n")] {
            assert_eq!(take_out(&append_entry(note, entry), entry).as_deref(), Some(note));
        }
        assert_eq!(take_out("x\n\na\n\ny\n", "a\n").as_deref(), Some("x\n\ny\n"));
        assert_eq!(take_out("x\n\nab\n\nba\n", "a\n"), None);
    }

    #[test]
    fn makes_tasks() {
        let task = |text| as_task(text, "2026-12-28 09:00");
        assert_eq!(task("Call Ann"), "- [ ] Call Ann\n");
        assert_eq!(task("## Call Ann\n\nabout this:\n- a"), "- [ ] Call Ann\n\n  about this:\n  - a\n");
        assert_eq!(task("- milk\n  - oat\n- [x] eggs\n2. bread"), "- [ ] milk\n  - oat\n- [x] eggs\n2. [ ] bread\n");
        assert_eq!(task("Call Ann due:tomorrow\ndue:tomorrow"), "- [ ] Call Ann due:2026-12-29\n  due:tomorrow\n");
        assert_eq!(task("- milk due:1w\n- [x] eggs due:1w"), "- [ ] milk due:2027-01-04\n- [x] eggs due:1w\n");
        assert_eq!(task("[ ] Call Ann"), "- [ ] Call Ann\n");
        assert_eq!(task("#idea to try"), "- [ ] #idea to try\n");
        assert_eq!(task("*Now* call"), "- [ ] *Now* call\n");
        assert_eq!(task("```\na\n```"), "- [ ] From 2026-12-28 09:00\n\n  ```\n  a\n  ```\n");
    }

    #[test]
    fn goes_on_with_a_list() {
        assert_eq!(append_entry("- [ ] a\n", "- [ ] b\n"), "- [ ] a\n- [ ] b\n");
        assert_eq!(append_entry("1. a", "- [ ] b\n"), "1. a\n- [ ] b\n");
        for note in ["text\n", "---\n", "-5 degrees\n"] {
            assert_eq!(append_entry(note, "- [ ] b\n"), format!("{note}\n- [ ] b\n"));
        }
        assert_eq!(append_entry("- a\n", "b\n"), "- a\n\nb\n");
    }
}
