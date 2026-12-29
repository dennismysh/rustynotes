//! What there is to say about a note as a whole: its headings and its length.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use unicode_segmentation::UnicodeSegmentation;

use crate::read::OPTIONS;

/// How fast people read, in words a minute (Brysbaert, 2019).
const READING_SPEED: usize = 238;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// From 1 to 6.
    pub level: u8,
    /// Without its formatting.
    pub text: String,
    /// The line of the note it is on, counted from 0.
    pub line: usize,
}

/// The headings in `note`, in order.
pub fn headings(note: &str) -> Vec<Heading> {
    let mut out: Vec<Heading> = Vec::new();
    let mut inside = false;
    let (mut line, mut counted) = (0, 0);
    for (event, range) in Parser::new_ext(note, OPTIONS).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                line += note[counted..range.start].matches('\n').count();
                counted = range.start;
                inside = true;
                out.push(Heading { level: level as u8, text: String::new(), line });
            }
            Event::End(TagEnd::Heading(_)) => {
                inside = false;
                if let Some(heading) = out.last_mut() {
                    heading.text = heading.text.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            event if inside => {
                if let (Some(text), Some(heading)) = (shown(&event), out.last_mut()) {
                    heading.text.push_str(text);
                }
            }
            _ => {}
        }
    }
    out
}

/// The text that a reader sees for `event`.
pub(crate) fn shown<'a>(event: &'a Event) -> Option<&'a str> {
    match event {
        Event::Text(text) | Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => Some(text),
        Event::SoftBreak | Event::HardBreak => Some(" "),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Length {
    pub words: usize,
    /// With spaces, as people count them.
    pub characters: usize,
}

impl Length {
    /// How many minutes it takes to read, at least 1.
    pub fn minutes(self) -> usize {
        self.words.div_ceil(READING_SPEED).max(1)
    }
}

/// How long the text of `note` is. The markdown around it, addresses, HTML
/// and front matter don't count.
pub fn length(note: &str) -> Length {
    let mut length = Length::default();
    // Formatting can be in the middle of a word, so a whole block at a time.
    let mut block = String::new();
    let mut skipped = false;
    let mut count = |block: &mut String| {
        length.words += block.unicode_words().count();
        length.characters += block.trim().graphemes(true).count();
        block.clear();
    };
    for event in Parser::new_ext(note, OPTIONS) {
        match &event {
            Event::Start(Tag::MetadataBlock(_)) => skipped = true,
            Event::End(TagEnd::MetadataBlock(_)) => skipped = false,
            Event::Start(tag) if is_block(tag) => count(&mut block),
            _ if skipped => {}
            event => block.push_str(shown(event).unwrap_or_default()),
        }
    }
    count(&mut block);
    length
}

fn is_block(tag: &Tag) -> bool {
    !matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_headings() {
        let note = "---\ntitle: x\n---\n\n# One *two* `three`\n\ntext\n\nUnder\nlined\n---\n\n```\n# not one\n```\n> ### In [a](b) quote #\n\n#\n";
        let found: Vec<_> = headings(note).into_iter().map(|h| (h.level, h.text, h.line)).collect();
        let expected = [(1, "One two three", 4), (2, "Under lined", 8), (3, "In a quote", 15), (1, "", 17)];
        assert_eq!(found, expected.map(|(level, text, line)| (level, text.to_owned(), line)));
        assert_eq!(headings("a\r\n\r\n## B\r\n")[0], Heading { level: 2, text: "B".into(), line: 2 });
        assert!(headings("").is_empty());
    }

    #[test]
    fn counts_what_is_read() {
        let words = |note| length(note).words;
        assert_eq!(words("---\ntitle: a b\n---\n# One two\n\nIt's a **bo**ld [link](https://x.org/a/b), <b>5.5</b> km.\n"), 8);
        assert_eq!(words("- a\n- b\n\n| c | d |\n|---|---|\n| e | f |\n"), 6);
        assert_eq!(length("**ab** c\n\nd\n"), Length { words: 3, characters: 5 });
        assert_eq!(length(""), Length::default());
        assert_eq!(Length { words: 239, characters: 0 }.minutes(), 2);
        assert_eq!(Length::default().minutes(), 1);
    }
}
