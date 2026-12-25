//! The note's text, with an index of where each line starts.

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Columns between tab stops.
pub const TAB: usize = 4;

/// Text with `\n` line breaks. Positions are byte offsets on character
/// boundaries.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    text: String,
    starts: Vec<usize>,
}

impl Text {
    /// `text` may only use `\n` line breaks.
    pub fn new(text: String) -> Self {
        let starts = std::iter::once(0)
            .chain(text.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i + 1))
            .collect();
        Self { text, starts }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn slice(&self, from: usize, to: usize) -> &str {
        &self.text[from..to]
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The line `pos` is on, counting from 0.
    pub fn line_at(&self, pos: usize) -> usize {
        self.starts.partition_point(|start| *start <= pos) - 1
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.starts[line]
    }

    /// The end of the line, before its line break.
    pub fn line_end(&self, line: usize) -> usize {
        self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1)
    }

    pub fn line(&self, line: usize) -> &str {
        &self.text[self.line_start(line)..self.line_end(line)]
    }

    pub fn char_after(&self, pos: usize) -> Option<char> {
        self.text[pos..].chars().next()
    }

    pub fn char_before(&self, pos: usize) -> Option<char> {
        self.text[..pos].chars().next_back()
    }

    /// The position one visible character along. Line breaks count as one.
    pub fn next_grapheme(&self, pos: usize) -> usize {
        GraphemeCursor::new(pos, self.len(), true)
            .next_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(self.len())
    }

    pub fn prev_grapheme(&self, pos: usize) -> usize {
        GraphemeCursor::new(pos, self.len(), true)
            .prev_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(0)
    }

    /// `pos` moved back to a visible character boundary inside the text.
    pub fn clamp(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// The end of the word, run of symbols or run of spaces next to `pos`. A
    /// single space before a word is skipped with it.
    pub fn group_edge(&self, pos: usize, forward: bool) -> usize {
        let line = self.line_at(pos);
        let edge = if forward { self.line_end(line) } else { self.line_start(line) };
        if pos == edge {
            return if forward { self.next_grapheme(pos) } else { self.prev_grapheme(pos) };
        }
        let (rest, base) = if forward { (&self.text[pos..edge], pos) } else { (&self.text[edge..pos], edge) };
        let mut at = pos;
        let mut class = None;
        let mut step = |offset: usize, grapheme: &str| {
            let next = Class::of(grapheme);
            if class.is_some_and(|class| class != next) {
                return false;
            }
            if grapheme != " " || at != pos {
                class = Some(next);
            }
            at = if forward { base + offset + grapheme.len() } else { base + offset };
            true
        };
        let graphemes = rest.grapheme_indices(true);
        if forward {
            graphemes.into_iter().all(|(i, g)| step(i, g));
        } else {
            graphemes.rev().all(|(i, g)| step(i, g));
        }
        at
    }

    /// Where moving by a word goes: past any spaces, and then to the end of
    /// the word or run of symbols.
    pub fn next_word_edge(&self, pos: usize, forward: bool) -> usize {
        let mut at = pos;
        let mut class = Class::Space;
        let mut step = |grapheme: &str| {
            let next = Class::of(grapheme);
            if class != Class::Space && class != next {
                return false;
            }
            class = next;
            at = if forward { at + grapheme.len() } else { at - grapheme.len() };
            true
        };
        if forward {
            self.text[pos..].graphemes(true).all(&mut step);
        } else {
            self.text[..pos].graphemes(true).rev().all(&mut step);
        }
        at
    }

    /// The word around `pos`, or the run of symbols or spaces if there is none.
    pub fn word_at(&self, pos: usize) -> (usize, usize) {
        let line = self.line_at(pos);
        let (start, end) = (self.line_start(line), self.line_end(line));
        if start == end {
            return (pos, pos);
        }
        let after = self.text[pos..end].graphemes(true).next().map(Class::of);
        let before = self.text[start..pos].graphemes(true).next_back().map(Class::of);
        let class = match (before, after) {
            (Some(Class::Word), _) | (_, Some(Class::Word)) => Class::Word,
            (_, Some(class)) | (Some(class), None) => class,
            (None, None) => return (pos, pos),
        };
        let left = self.text[start..pos]
            .grapheme_indices(true)
            .rev()
            .take_while(|(_, g)| Class::of(g) == class)
            .last()
            .map_or(pos, |(i, _)| start + i);
        let right = self.text[pos..end]
            .graphemes(true)
            .take_while(|g| Class::of(g) == class)
            .map(str::len)
            .sum::<usize>();
        (left, pos + right)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Space,
    Word,
    Symbol,
}

impl Class {
    fn of(grapheme: &str) -> Self {
        if grapheme.chars().all(char::is_whitespace) {
            Class::Space
        } else if grapheme.chars().any(is_word) {
            Class::Word
        } else {
            Class::Symbol
        }
    }
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many columns `text` takes when it starts at column 0.
pub fn columns(text: &str) -> usize {
    text.chars().fold(0, |col, c| if c == '\t' { col + TAB - col % TAB } else { col + 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let text = Text::new("a\nbé\n".into());
        assert_eq!(text.line_count(), 3);
        assert_eq!((text.line(0), text.line(1), text.line(2)), ("a", "bé", ""));
        assert_eq!((text.line_at(0), text.line_at(1), text.line_at(2), text.line_at(6)), (0, 0, 1, 2));
    }

    #[test]
    fn characters_made_of_several_code_points_move_as_one() {
        let family = "👨‍👩‍👧";
        let text = Text::new(format!("a{family}b"));
        assert_eq!(text.next_grapheme(1), 1 + family.len());
        assert_eq!(text.prev_grapheme(1 + family.len()), 1);
    }

    #[test]
    fn groups() {
        let text = Text::new("one two  ++x\nnext".into());
        assert_eq!(text.group_edge(0, true), 3);
        assert_eq!(text.group_edge(3, true), 7);
        assert_eq!(text.group_edge(7, true), 9);
        assert_eq!(text.group_edge(9, true), 11);
        assert_eq!(text.group_edge(12, true), 13);
        assert_eq!(text.group_edge(13, false), 12);
        assert_eq!(text.group_edge(7, false), 4);
        assert_eq!(text.group_edge(4, false), 0);
    }

    #[test]
    fn moving_by_words() {
        let text = Text::new("one  two.\n\n three".into());
        let mut stops = vec![0];
        while stops[stops.len() - 1] < text.len() {
            stops.push(text.next_word_edge(stops[stops.len() - 1], true));
        }
        assert_eq!(stops, [0, 3, 8, 9, 17]);
        assert_eq!(text.next_word_edge(17, false), 12);
        assert_eq!(text.next_word_edge(12, false), 8);
    }

    #[test]
    fn words() {
        let text = Text::new("say héllo, ok".into());
        assert_eq!(text.word_at(7), (4, 10));
        assert_eq!(text.word_at(10), (4, 10));
        assert_eq!(text.word_at(0), (0, 3));
    }
}
