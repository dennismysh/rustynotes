//! The tasks in a note: list items with a box to tick, such as `- [ ] Call Ann`.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use rustynotes_common::due::{self, Due};
use rustynotes_common::{Task, TaskChange};

use crate::outline::shown;
use crate::read::OPTIONS;

struct Found {
    done: bool,
    /// Where the box is in the note.
    at: Range<usize>,
    task: Task,
    /// Where it says when it is due, in the note.
    due: Option<Due>,
    /// Where what it says ends.
    end: usize,
    /// The code and math in it.
    code: Vec<Range<usize>>,
}

/// Every task in `note` that says something, in order.
fn find(note: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    // For each list item around this place, whether it is a task to do.
    let mut around: Vec<bool> = Vec::new();
    let mut in_label = false;
    let (mut line, mut counted) = (0, 0);
    for (event, at) in Parser::new_ext(note, OPTIONS).into_offset_iter() {
        match event {
            Event::Start(Tag::Item) => {
                around.push(false);
                in_label = false;
            }
            Event::End(TagEnd::Item) => {
                around.pop();
                in_label = false;
            }
            Event::TaskListMarker(done) => {
                line += note[counted..at.start].matches('\n').count();
                counted = at.start;
                let depth = around.iter().filter(|to_do| **to_do).count();
                if let Some(own) = around.last_mut() {
                    *own = !done;
                }
                let start = note[..at.start].rfind('\n').map_or(0, |end| end + 1);
                let source = note[start..].lines().next().unwrap_or_default().to_owned();
                out.push(Found { done, end: at.end, at, due: None, code: Vec::new(), task: Task { line, source, label: String::new(), depth, due: None } });
                in_label = true;
            }
            // Only its first paragraph.
            Event::End(TagEnd::Paragraph) | Event::Start(Tag::List(_)) => in_label = false,
            event if in_label => {
                if let (Some(text), Some(found)) = (shown(&event), out.last_mut()) {
                    found.task.label.push_str(text);
                    found.end = at.end;
                    if !matches!(event, Event::Text(_)) {
                        found.code.push(at);
                    }
                }
            }
            _ => {}
        }
    }
    for Found { task, at, due, end, code, .. } in &mut out {
        task.label = task.label.split_whitespace().collect::<Vec<_>>().join(" ");
        let start = at.end;
        let is_text = |due: &Due| !code.iter().any(|code| code.start < due.at.end && due.at.start < code.end);
        let here = |at: Range<usize>| start + at.start..start + at.end;
        *due = due::find(&note[start..*end]).into_iter().map(|due| Due { at: here(due.at), date: here(due.date) }).find(is_text);
        if let Some(due) = due {
            let date = &note[due.date.clone()];
            task.label = due::without(&task.label, date);
            task.due = Some(date.to_owned());
        }
    }
    out.retain(|found| !found.task.label.is_empty());
    out
}

/// The tasks in `note` that aren't done.
pub fn to_do(note: &str) -> Vec<Task> {
    // Most notes have none.
    if !note.contains("[ ]") {
        return Vec::new();
    }
    find(note).into_iter().filter(|found| !found.done).map(|found| found.task).collect()
}

/// What to do to `note` to change the task on `line`, where it says `source`:
/// which bytes to replace, what to put there, and the line it is on now. The note
/// can have changed since it was read, so the closest line that says the same is
/// used. `None` if there is none.
pub fn edit(note: &str, line: usize, source: &str, change: &TaskChange) -> Option<(Range<usize>, String, usize)> {
    let fits = |found: &Found| found.task.source == source && *change != TaskChange::Done(found.done);
    let found = find(note).into_iter().filter(fits).min_by_key(|found| found.task.line.abs_diff(line))?;
    let Found { at, task, due, .. } = found;
    let (range, text) = match (change, due) {
        (TaskChange::Done(done), _) => (at.start + 1..at.end - 1, if *done { "x" } else { " " }.to_owned()),
        // However it is written.
        (TaskChange::Due(Some(date)), Some(due)) => (due.date, date.clone()),
        (TaskChange::Due(Some(date)), None) => {
            let line = note[at.end..].lines().next().unwrap_or_default().trim_end();
            // Or the line wouldn't break any more.
            let line = line.strip_suffix('\\').unwrap_or(line).trim_end();
            let end = at.end + line.len();
            (end..end, format!(" {}", due::write(date)))
        }
        (TaskChange::Due(None), Some(due)) => {
            let before = note[at.end..due.at.start].trim_end();
            if before.is_empty() {
                let after = &note[due.at.end..];
                (due.at.start..due.at.end + after.len() - after.trim_start_matches(' ').len(), String::new())
            } else {
                (at.end + before.len()..due.at.end, String::new())
            }
        }
        (TaskChange::Due(None), None) => (at.end..at.end, String::new()),
    };
    Some((range, text, task.line))
}

/// `note` with that change, and the line.
pub fn change(note: &str, line: usize, source: &str, change: &TaskChange) -> Option<(String, usize)> {
    let (at, text, line) = edit(note, line, source, change)?;
    Some((format!("{}{text}{}", &note[..at.start], &note[at.end..]), line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_done(note: &str, line: usize, source: &str, done: bool) -> Option<(String, usize)> {
        change(note, line, source, &TaskChange::Done(done))
    }

    #[test]
    fn finds_what_is_left_to_do() {
        let note = "---\na: b\n---\n- [ ] Call **Ann** about [[Trip|the trip]]\n  - [x] number\n  - [ ] time\n- [x] Pay\n  - [ ] late fee\n\n\
            1. [ ] One\n\n   more\n2. [ ] Two\n   lines\n\n> * [ ] Quoted `code`\n\n```\n- [ ] not one\n```\n[ ] nor this\n- [ ]\n- [ ] \n- - [ ] Inner\n";
        let found: Vec<_> = to_do(note).into_iter().map(|task| (task.line, task.depth, task.label)).collect();
        let expected = [
            (3, 0, "Call Ann about the trip"),
            (5, 1, "time"),
            (7, 0, "late fee"),
            (9, 0, "One"),
            (12, 0, "Two lines"),
            (15, 0, "Quoted code"),
            (23, 0, "Inner"),
        ];
        assert_eq!(found, expected.map(|(line, depth, label)| (line, depth, label.to_owned())));
        assert_eq!(to_do(note)[1].source, "  - [ ] time");
        assert_eq!(to_do("a\r\n\r\n- [ ] b\r\n")[0], Task { line: 2, source: "- [ ] b".into(), label: "b".into(), depth: 0, due: None });
        assert!(to_do("").is_empty());
    }

    #[test]
    fn ticks_a_task() {
        let note = "- [ ] a\r\n- [ ] b\r\n\r\n> 1. [ ] a [ ]\n";
        let (ticked, line) = set_done(note, 1, "- [ ] b", true).unwrap();
        assert_eq!((ticked.as_str(), line), ("- [ ] a\r\n- [x] b\r\n\r\n> 1. [ ] a [ ]\n", 1));
        assert_eq!(set_done(&ticked, 1, "- [x] b", false).unwrap().0, note);
        assert_eq!(set_done(note, 3, "> 1. [ ] a [ ]", true).unwrap().0, "- [ ] a\r\n- [ ] b\r\n\r\n> 1. [x] a [ ]\n");
    }

    #[test]
    fn ticks_the_closest_that_says_the_same() {
        let note = "- [ ] a\n- [ ] b\n- [ ] c\n- [ ] a\n";
        assert_eq!(set_done(note, 4, "- [ ] a", true), Some(("- [ ] a\n- [ ] b\n- [ ] c\n- [x] a\n".into(), 3)));
        assert_eq!(set_done(note, 1, "- [ ] a", true).unwrap().1, 0);
        assert_eq!(set_done(note, 0, "- [ ] gone", true), None);
        assert_eq!(set_done(note, 0, "- [ ] a", false), None);
        assert_eq!(set_done("```\n- [ ] a\n```\n", 1, "- [ ] a", true), None);
    }

    #[test]
    fn reads_when_tasks_are_due() {
        let note = "- [ ] a **due:2026-12-31** b\n- [ ] c `due:2026-12-31`\n- [ ] d\n  📅 2027-01-02\n- [ ] [e](x) [due:: 2027-01-03]\n\n  due:2026-01-01\n\
            - [ ] due:2027-01-04\n- [ ] `due:2027-01-05` f due:2027-01-05\n";
        let found: Vec<_> = to_do(note).into_iter().map(|task| (task.label, task.due.unwrap_or_default())).collect();
        let expected = [
            ("a b", "2026-12-31"),
            ("c due:2026-12-31", ""),
            ("d", "2027-01-02"),
            ("e", "2027-01-03"),
            ("due:2027-01-04", "2027-01-04"),
        ];
        assert_eq!(found[..5], expected.map(|(label, due)| (label.to_owned(), due.to_owned())));
        assert_eq!(found[5].1, "2027-01-05");
    }

    #[test]
    fn sets_when_a_task_is_due() {
        let due = |note: &str, date: Option<&str>| {
            let source = note.lines().next().unwrap();
            change(note, 0, source, &TaskChange::Due(date.map(str::to_owned))).unwrap().0
        };
        let new = Some("2027-01-01");
        for (note, with) in [
            ("- [ ] a\n- [ ] b\n", "- [ ] a due:2027-01-01\n- [ ] b\n"),
            ("> 1. [ ] a  \r\n>    b\r\n", "> 1. [ ] a due:2027-01-01  \r\n>    b\r\n"),
            ("- [ ] a\\\n  b", "- [ ] a due:2027-01-01\\\n  b"),
        ] {
            assert_eq!(due(note, new), with);
            assert_eq!(due(with, None), note);
            assert_eq!(due(note, None), note);
        }
        assert_eq!(due("- [ ] a 📅 2026-12-31 b", new), "- [ ] a 📅 2027-01-01 b");
        assert_eq!(due("- [ ] a [due:: 2026-12-31] b", None), "- [ ] a b");
        assert_eq!(due("- [ ] due:2026-12-31 a", None), "- [ ] a");
        assert_eq!(due("- [ ] a\n  due:2026-12-31\n- [ ] b\n", None), "- [ ] a\n- [ ] b\n");
    }
}
