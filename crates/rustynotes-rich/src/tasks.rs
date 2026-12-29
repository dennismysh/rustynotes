//! The tasks in a note: list items with a box to tick, such as `- [ ] Call Ann`.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use rustynotes_common::Task;

use crate::outline::shown;
use crate::read::OPTIONS;

struct Found {
    done: bool,
    /// Where the box is in the note.
    at: Range<usize>,
    task: Task,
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
                out.push(Found { done, at, task: Task { line, source, label: String::new(), depth } });
                in_label = true;
            }
            // Only its first paragraph.
            Event::End(TagEnd::Paragraph) | Event::Start(Tag::List(_)) => in_label = false,
            event if in_label => {
                if let (Some(text), Some(found)) = (shown(&event), out.last_mut()) {
                    found.task.label.push_str(text);
                }
            }
            _ => {}
        }
    }
    for Found { task, .. } in &mut out {
        task.label = task.label.split_whitespace().collect::<Vec<_>>().join(" ");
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

/// What to change in `note` to tick the task on `line`, where it says `source`,
/// or untick it: which bytes, what to put there, and the line it is on now. The
/// note can have changed since it was read, so the closest line that says the
/// same is used. `None` if there is none.
pub fn tick(note: &str, line: usize, source: &str, done: bool) -> Option<(Range<usize>, &'static str, usize)> {
    let same = find(note).into_iter().filter(|found| found.done != done && found.task.source == source);
    let Found { at, task, .. } = same.min_by_key(|found| found.task.line.abs_diff(line))?;
    Some((at.start + 1..at.end - 1, if done { "x" } else { " " }, task.line))
}

/// `note` with that change, and the line.
pub fn set_done(note: &str, line: usize, source: &str, done: bool) -> Option<(String, usize)> {
    let (at, mark, line) = tick(note, line, source, done)?;
    Some((format!("{}{mark}{}", &note[..at.start], &note[at.end..]), line))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(to_do("a\r\n\r\n- [ ] b\r\n")[0], Task { line: 2, source: "- [ ] b".into(), label: "b".into(), depth: 0 });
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
}
