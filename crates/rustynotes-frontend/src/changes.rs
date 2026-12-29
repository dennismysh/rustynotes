//! What another program changed in a note, and the choice to keep it or not,
//! one change at a time. No DOM.
//!
//! Texts are compared line by line. Whether a note ends in a line break is not
//! a change to ask about: most programs add one.

use std::ops::Range;

use similar::{capture_diff_slices, Algorithm, DiffOp};
use unicode_segmentation::UnicodeSegmentation;

/// Lines of the old text that became lines of the new one. Either can be empty,
/// but not both.
#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The lines of a text, without their line breaks.
pub fn lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.strip_suffix('\n').unwrap_or(text).split('\n').collect()
}

fn join(lines: &[&str], line_break_at_end: bool) -> String {
    let mut text = lines.join("\n");
    // Without a line break after it, an empty last line isn't there.
    if lines.last().is_some_and(|last| line_break_at_end || last.is_empty()) {
        text.push('\n');
    }
    text
}

fn ops<T: Eq + std::hash::Hash>(old: &[T], new: &[T]) -> Vec<Hunk> {
    let hunk = |op: &DiffOp| Hunk { old: op.old_range(), new: op.new_range() };
    let mut hunks: Vec<Hunk> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, old, new).iter().filter(|op| !matches!(op, DiffOp::Equal { .. })) {
        let next = hunk(op);
        match hunks.last_mut() {
            Some(last) if last.old.end == next.old.start && last.new.end == next.new.start => {
                (last.old.end, last.new.end) = (next.old.end, next.new.end);
            }
            _ => hunks.push(next),
        }
    }
    hunks
}

pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    if old == new {
        return Vec::new();
    }
    line_hunks(&lines(old), &lines(new))
}

fn line_hunks(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    // Notes are full of empty lines, and one that happens to fit says nothing
    // about what became of the paragraphs around it.
    let mut areas = ops(old, new);
    areas.dedup_by(|next, last| {
        let is_empty = old[last.old.end..next.old.start].iter().all(|line| line.trim().is_empty());
        if is_empty {
            (last.old.end, last.new.end) = (next.old.end, next.new.end);
        }
        is_empty
    });
    areas.iter().flat_map(|area| pair_up(old, new, area)).collect()
}

/// More pairs of lines than this aren't compared one by one.
const MAX_PAIRS: usize = 20_000;

/// The changes in an area, with each paragraph next to the one it was before.
fn pair_up(old: &[&str], new: &[&str], area: &Hunk) -> Vec<Hunk> {
    let (old, new) = (&old[area.old.clone()], &new[area.new.clone()]);
    let moved = |hunk: Hunk| Hunk {
        old: hunk.old.start + area.old.start..hunk.old.end + area.old.start,
        new: hunk.new.start + area.new.start..hunk.new.end + area.new.start,
    };
    if old.is_empty() || new.is_empty() || old.len() * new.len() > MAX_PAIRS {
        return ops(old, new).into_iter().map(moved).collect();
    }

    // The best score for the lines from here on, and whether these two are a pair.
    let old_words: Vec<_> = old.iter().map(|line| sorted_words(line)).collect();
    let new_words: Vec<_> = new.iter().map(|line| sorted_words(line)).collect();
    let width = new.len() + 1;
    let mut best = vec![0.0_f64; (old.len() + 1) * width];
    let mut is_pair = vec![false; best.len()];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let at = i * width + j;
            let likeness = match (old[i] == new[j], old[i].trim().is_empty()) {
                (true, true) => 0.05,
                (true, false) => 1.0,
                _ => Some(in_common(&old_words[i], &new_words[j])).filter(|part| *part >= MIN_IN_COMMON).unwrap_or(0.0),
            };
            let apart = best[at + 1].max(best[at + width]);
            let paired = best[at + width + 1] + likeness;
            is_pair[at] = likeness > 0.0 && paired >= apart;
            best[at] = if is_pair[at] { paired } else { apart };
        }
    }

    let mut found = Vec::new();
    let mut from = (0, 0);
    let mut change_until = |to: (usize, usize), next: (usize, usize)| {
        if from != to {
            found.push(Hunk { old: from.0..to.0, new: from.1..to.1 });
        }
        from = next;
    };
    let is_empty = |lines: &[&str], at: usize| lines.get(at).is_some_and(|line| line.trim().is_empty());
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        let at = i * width + j;
        if is_pair[at] {
            if old[i] == new[j] {
                change_until((i, j), (i + 1, j + 1));
            } else {
                // A changed paragraph is apart from new ones before and after.
                if i > 0 && is_empty(old, i - 1) || j > 0 && is_empty(new, j - 1) {
                    change_until((i, j), (i, j));
                }
                if is_empty(old, i + 1) || is_empty(new, j + 1) {
                    change_until((i + 1, j + 1), (i + 1, j + 1));
                }
            }
            (i, j) = (i + 1, j + 1);
        } else if best[at + width] >= best[at + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let end = (old.len(), new.len());
    change_until(end, end);
    found.into_iter().map(moved).collect()
}

fn sorted_words(line: &str) -> Vec<&str> {
    let mut words: Vec<_> = line.unicode_words().collect();
    words.sort_unstable();
    words
}

/// How much two lists of sorted words share, from 0 to 1.
fn in_common(one: &[&str], other: &[&str]) -> f64 {
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while let (Some(a), Some(b)) = (one.get(i), other.get(j)) {
        match a.cmp(b) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => (i, j, shared) = (i + 1, j + 1, shared + 1),
        }
    }
    2.0 * f64::from(shared) / (one.len() + other.len()).max(1) as f64
}

/// `text` with the lines in `range` replaced.
fn replace(text: &str, range: &Range<usize>, with: &[&str]) -> String {
    let mut all = lines(text);
    all.splice(range.clone(), with.iter().copied());
    join(&all, text.ends_with('\n'))
}

/// Both the changes from `base` to `mine` and those from `base` to `theirs`.
/// Where they changed the same lines, `theirs` wins. Where both only added
/// something, both stay.
pub fn merge(base: &str, mine: &str, theirs: &str) -> String {
    if mine == base || mine == theirs {
        return theirs.to_owned();
    }
    if theirs == base {
        return mine.to_owned();
    }
    let (base_lines, my_lines, their_lines) = (lines(base), lines(mine), lines(theirs));
    let (my_hunks, their_hunks) = (line_hunks(&base_lines, &my_lines), line_hunks(&base_lines, &their_lines));
    let (mut my_rest, mut their_rest) = (&my_hunks[..], &their_hunks[..]);
    let mut out: Vec<&str> = Vec::new();
    let mut done = 0;

    loop {
        let start = |hunks: &[Hunk]| hunks.first().map(|hunk| (hunk.old.start, hunk.old.end));
        let Some((from, mut to)) = start(my_rest).into_iter().chain(start(their_rest)).min() else { break };
        // Everything that touches the same lines goes together.
        let (mut my_count, mut their_count) = (0, 0);
        loop {
            let overlaps = |hunk: &Hunk| {
                let is_same_point = hunk.old.is_empty() && from == to && hunk.old.start == from;
                hunk.old.start < to && hunk.old.end > from || is_same_point || hunk.old == (from..to)
            };
            if let Some(hunk) = my_rest.get(my_count).filter(|hunk| overlaps(hunk)) {
                (my_count, to) = (my_count + 1, to.max(hunk.old.end));
            } else if let Some(hunk) = their_rest.get(their_count).filter(|hunk| overlaps(hunk)) {
                (their_count, to) = (their_count + 1, to.max(hunk.old.end));
            } else {
                break;
            }
        }
        let (my_part, their_part);
        (my_part, my_rest) = my_rest.split_at(my_count);
        (their_part, their_rest) = their_rest.split_at(their_count);
        out.extend(&base_lines[done..from]);
        done = to;

        let mine = side(&my_lines, my_part, &(from..to));
        let theirs = side(&their_lines, their_part, &(from..to));
        match (mine, theirs) {
            (Some(mine), Some(theirs)) => {
                if from == to && mine != theirs {
                    out.extend(mine);
                }
                out.extend(theirs);
            }
            (one, other) => out.extend(one.or(other).unwrap_or_default()),
        }
    }
    out.extend(&base_lines[done..]);

    let ends = |text: &str| text.ends_with('\n');
    join(&out, if ends(mine) == ends(base) { ends(theirs) } else { ends(mine) })
}

/// What one side made of the lines in `range` of the base.
fn side<'a, 'b>(lines: &'b [&'a str], hunks: &[Hunk], range: &Range<usize>) -> Option<&'b [&'a str]> {
    let (first, last) = (hunks.first()?, hunks.last()?);
    let from = first.new.start - (first.old.start - range.start);
    let to = last.new.end + (range.end - last.old.end);
    Some(&lines[from..to])
}

// ---- A note that may have changes to review ----

/// A note that was on screen at some point.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// The note without the changes that weren't reviewed yet, if there are any.
    before: Option<String>,
    /// The note that `before` goes with.
    text: String,
}

impl Known {
    pub fn new(text: &str) -> Self {
        Self { before: None, text: text.to_owned() }
    }

    /// `before` is the note without the changes to review, from last time.
    pub fn opened(text: &str, before: Option<String>) -> Self {
        let mut known = Self { before, text: text.to_owned() };
        known.tidy();
        known
    }

    pub fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }

    /// The person changed the note to `text`. There is nothing to review in that.
    pub fn edited(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        if let Some(before) = &mut self.before {
            *before = merge(&self.text, text, before);
        }
        text.clone_into(&mut self.text);
        self.tidy();
    }

    /// Another program changed the note to `text`.
    pub fn changed(&mut self, text: &str) {
        let old = std::mem::replace(&mut self.text, text.to_owned());
        self.before.get_or_insert(old);
        self.tidy();
    }

    pub fn accept(&mut self) {
        self.before = None;
    }

    fn tidy(&mut self) {
        if self.before.as_ref().is_some_and(|before| lines(before) == lines(&self.text)) {
            self.before = None;
        }
    }

    /// How many changes there are to review.
    pub fn count(&self) -> usize {
        self.before.as_ref().map_or(0, |before| hunks(before, &self.text).len())
    }

    /// The note without the changes, and with them.
    pub fn review(&self) -> Option<Review> {
        Review::new(self.before.clone()?, self.text.clone())
    }

    /// Go on with what is left of a review.
    pub fn reviewed(review: &Review) -> Self {
        let mut known = Self { before: Some(review.old.clone()), text: review.new.clone() };
        known.tidy();
        known
    }
}

/// Going through the changes in a note. An accepted one is made in `old` too,
/// and a rejected one is taken out of `new`, so in the end they are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub old: String,
    pub new: String,
    undo: Vec<(String, String)>,
}

impl Review {
    /// None if there is nothing to choose between.
    pub fn new(old: String, new: String) -> Option<Self> {
        (lines(&old) != lines(&new)).then(|| Self { old, new, undo: Vec::new() })
    }

    pub fn hunks(&self) -> Vec<Hunk> {
        hunks(&self.old, &self.new)
    }

    pub fn is_done(&self) -> bool {
        self.old == self.new
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Accept or reject one change, counted from 0.
    pub fn decide(&mut self, index: usize, accept: bool) {
        let Some(hunk) = self.hunks().get(index).cloned() else { return };
        self.remember();
        if accept {
            self.old = replace(&self.old, &hunk.old, &lines(&self.new)[hunk.new]);
        } else {
            self.new = replace(&self.new, &hunk.new, &lines(&self.old)[hunk.old]);
        }
        if lines(&self.old) == lines(&self.new) {
            self.settle(accept);
        }
    }

    pub fn decide_all(&mut self, accept: bool) {
        if !self.is_done() {
            self.remember();
            self.settle(accept);
        }
    }

    fn settle(&mut self, accept: bool) {
        if accept {
            self.old.clone_from(&self.new);
        } else {
            self.new.clone_from(&self.old);
        }
    }

    fn remember(&mut self) {
        self.undo.push((self.old.clone(), self.new.clone()));
    }

    /// What was decided so far can't be undone any more.
    pub fn forget(&mut self) {
        self.undo.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else { return false };
        (self.old, self.new) = before;
        true
    }
}

// ---- Marking the words that changed ----

/// Part of a line, and whether it is what changed in it.
pub type Part = (String, bool);

/// More than this isn't worth the wait.
const MAX_WORDS: usize = 6_000;

/// With less than this in common, it is another text and not a changed one.
const MIN_IN_COMMON: f64 = 0.4;

/// The lines on both sides of a change, with the words that differ marked. None
/// are when there is little in common.
pub fn marked(old: &[&str], new: &[&str]) -> (Vec<Vec<Part>>, Vec<Vec<Part>>) {
    let (old_text, new_text) = (old.join("\n"), new.join("\n"));
    let (old_words, new_words) = (words(&old_text), words(&new_text));
    let plain = |lines: &[&str]| lines.iter().map(|line| vec![((*line).to_owned(), false)]).collect::<Vec<_>>();
    if old.is_empty() || new.is_empty() || old_words.len() + new_words.len() > MAX_WORDS {
        return (plain(old), plain(new));
    }

    let mut changes = ops(&old_words, &new_words);
    let size = |words: &[&str]| words.iter().map(|word| word.trim().len()).sum::<usize>();
    let changed: usize = changes.iter().map(|c| size(&old_words[c.old.clone()]) + size(&new_words[c.new.clone()])).sum();
    let total = size(&old_words) + size(&new_words);
    if total == 0 || ((total - changed) as f64) < MIN_IN_COMMON * total as f64 {
        return (plain(old), plain(new));
    }
    // A space between two changed words is part of the change.
    changes.dedup_by(|next, last| {
        let between = old_words[last.old.end..next.old.start].concat();
        let is_space = between.chars().all(|c| c == ' ');
        if is_space {
            (last.old.end, last.new.end) = (next.old.end, next.new.end);
        }
        is_space
    });
    let in_old: Vec<_> = changes.iter().map(|change| change.old.clone()).collect();
    let in_new: Vec<_> = changes.iter().map(|change| change.new.clone()).collect();
    (parts(&old_words, &in_old), parts(&new_words, &in_new))
}

fn words(text: &str) -> Vec<&str> {
    text.split_word_bounds().collect()
}

fn parts(words: &[&str], changed: &[Range<usize>]) -> Vec<Vec<Part>> {
    let mut lines: Vec<Vec<Part>> = vec![Vec::new()];
    let mut changed = changed.iter().peekable();
    for (index, word) in words.iter().enumerate() {
        while changed.next_if(|range| range.end <= index).is_some() {}
        let is_changed = changed.peek().is_some_and(|range| range.contains(&index));
        // A Windows line break is one word.
        for (at, piece) in word.split('\n').enumerate() {
            if at > 0 {
                lines.push(Vec::new());
            }
            let Some(line) = lines.last_mut().filter(|_| !piece.is_empty()) else { continue };
            match line.last_mut() {
                Some((text, same)) if *same == is_changed => text.push_str(piece),
                _ => line.push((piece.to_owned(), is_changed)),
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "# Plan\n\nBuy milk.\n\nCall Ann.\n";

    #[test]
    fn a_change_for_each_paragraph() {
        let new = "# Plan\n\nBuy oat milk.\n\nCall Bob.\n\nSleep.\n";
        let mut review = Review::new(OLD.into(), new.into()).unwrap();
        assert_eq!(review.hunks().len(), 3);
        review.decide(0, false);
        assert_eq!(review.new, "# Plan\n\nBuy milk.\n\nCall Bob.\n\nSleep.\n");
        review.decide(1, true);
        assert_eq!(review.old, "# Plan\n\nBuy milk.\n\nCall Ann.\n\nSleep.\n");
        assert!(!review.is_done());
        review.decide(0, true);
        assert!(review.is_done());
        assert_eq!(review.old, review.new);
        assert!(review.undo() && review.undo() && review.undo() && !review.undo());
        assert_eq!((review.old.as_str(), review.new.as_str()), (OLD, new));
    }

    #[test]
    fn a_new_paragraph_is_not_mixed_up_with_a_changed_one() {
        let old = "One two three.\n\nFour five six.\n\nEnd\n";
        let new = "New here.\n\nOne two 3.\n\nAlso new.\n\nFour five 6.\n\nEnd\n";
        let changes = [(0..0, 0..2), (0..1, 2..3), (2..2, 4..6), (2..3, 6..7)];
        assert_eq!(hunks(old, new), changes.map(|(old, new)| Hunk { old, new }));
    }

    #[test]
    fn rejecting_everything_gives_the_same_file() {
        for old in ["", "a", "a\n", "a\n\n\nb", "\n", "a\r\nb\r\n"] {
            for new in ["", "x", "a\nx\n", "b\n", "x\n\n", "a\nb\n"] {
                for accept in [true, false] {
                    let Some(mut review) = Review::new(old.into(), new.into()) else { continue };
                    for _ in 0..review.hunks().len() {
                        review.decide(0, accept);
                    }
                    assert!(review.is_done(), "{old:?} {new:?}");
                    assert_eq!(review.new, if accept { new } else { old });
                }
            }
        }
    }

    #[test]
    fn the_last_line_break_is_no_change() {
        assert_eq!(Review::new("a".into(), "a\n".into()), None);
        let review = Review::new("a".into(), "a\n\nb\n".into()).unwrap();
        assert_eq!(review.hunks(), [Hunk { old: 1..1, new: 1..3 }]);
    }

    #[test]
    fn merging_keeps_both() {
        assert_eq!(merge(OLD, "# Plan\n\nBuy tea.\n\nCall Ann.\n", "# Plan\n\nBuy milk.\n\nCall Bob.\n"), "# Plan\n\nBuy tea.\n\nCall Bob.\n");
        // Next to each other.
        assert_eq!(merge("a\nb\nc\n", "A\nb\nc\n", "a\nB\nc\n"), "A\nB\nc\n");
        assert_eq!(merge("a\nb\nc\n", "x\na\nb\nc\n", "A\nb\nc\n"), "x\nA\nb\nc\n");
        // Both added something at the end.
        assert_eq!(merge("a", "a\n\nmine", "a\n\ntheirs\n"), "a\n\nmine\n\ntheirs\n");
    }

    #[test]
    fn theirs_wins_where_both_changed_a_line() {
        assert_eq!(merge("a\nb\nc\nd\n", "a\nmine\nc\nD\n", "a\ntheirs\nC\nd\n"), "a\ntheirs\nC\nD\n");
        assert_eq!(merge("a\nb\n", "a\n", "a\nb!\n"), "a\nb!\n");
        assert_eq!(merge("a\nb\n", "a\nx\n", "a\nx\n"), "a\nx\n");
    }

    /// A merge that leaves out or repeats lines would lose someone's text.
    #[test]
    fn merging_random_changes() {
        let mut seed = 7_u64;
        let mut next = move |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        let mut text = |change: &str| -> String {
            (0..8).map(|line| match next(if change.is_empty() { 1 } else { 5 }) {
                4 => String::new(),
                3 => format!("{line}\n{change}{line}\n"),
                2 => format!("{change}\n"),
                _ => format!("{line}\n"),
            }).collect()
        };
        for _ in 0..3_000 {
            let (base, mine, theirs) = (text(""), text("m"), text("t"));
            assert_eq!(merge(&base, &mine, &base), mine);
            assert_eq!(merge(&base, &base, &theirs), theirs);
            let merged = merge(&base, &mine, &theirs);
            // Nothing of theirs is lost, and rejecting it all gives mine.
            for line in lines(&theirs).into_iter().filter(|line| line.starts_with('t')) {
                assert!(lines(&merged).contains(&line), "{mine:?} {theirs:?} {merged:?}");
            }
            if let Some(mut review) = Review::new(mine.clone(), merged) {
                while !review.is_done() {
                    review.decide(0, false);
                }
                assert_eq!(review.new, mine);
            }
        }
    }

    #[test]
    fn typing_is_not_up_for_review() {
        let mut known = Known::new(OLD);
        known.changed("# Plan\n\nBuy oat milk.\n\nCall Ann.\n");
        known.edited("# My plan\n\nBuy oat milk.\n\nCall Ann.\n\nMore\n");
        assert_eq!(known.count(), 1);
        assert_eq!(known.review().unwrap().old, "# My plan\n\nBuy milk.\n\nCall Ann.\n\nMore\n");
        known.changed("# My plan\n\nBuy oat milk.\n\nCall Bob.\n\nMore\n");
        assert_eq!(known.count(), 2);
        // The other program takes it all back.
        known.changed("# My plan\n\nBuy milk.\n\nCall Ann.\n\nMore\n");
        assert_eq!(known.review(), None);
    }

    #[test]
    fn what_was_not_reviewed_is_there_again_next_time() {
        let mut known = Known::new(OLD);
        known.changed("# Plan\n\nBuy oat milk.\n\nCall Bob.\n");
        let again = Known::opened("# Plan\n\nBuy oat milk.\n\nCall Bob.\n", known.before().map(str::to_owned));
        assert_eq!((again.count(), &again), (2, &known));
        assert_eq!(Known::opened("a\n", Some("a".into())), Known::new("a\n"));
    }

    #[test]
    fn marks_the_words_that_changed() {
        let text = |lines: &[Vec<Part>]| {
            let part = |(text, changed): &Part| if *changed { format!("[{text}]") } else { text.clone() };
            lines.iter().map(|line| line.iter().map(part).collect::<String>()).collect::<Vec<_>>()
        };
        let (old, new) = marked(&["Buy the red milk today.", "And bread"], &["Buy some oat milk today.", "And bread"]);
        assert_eq!(text(&old), ["Buy [the red] milk today.", "And bread"]);
        assert_eq!(text(&new), ["Buy [some oat] milk today.", "And bread"]);
        let (old, new) = marked(&["Buy milk today"], &["Something else entirely"]);
        assert_eq!((text(&old), text(&new)), (vec!["Buy milk today".into()], vec!["Something else entirely".to_owned()]));
        let (old, new) = marked(&[], &["", "a"]);
        assert_eq!((old.len(), new.len()), (0, 2));
    }
}
