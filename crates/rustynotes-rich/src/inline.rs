//! The text of one paragraph, heading, table cell or code block, and its
//! formatting.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Stands for a line break the writer put in. A plain `\n` is only where the
/// line was wrapped in the file.
pub const BREAK: char = '\u{2028}';

/// Markdown that is shown as its source, because the editor has no better way
/// to show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raw {
    Html,
    Math,
    Wikilink,
    Entity,
    Image,
    Footnote,
}

impl Raw {
    pub fn name(self) -> &'static str {
        match self {
            Raw::Html => "html",
            Raw::Math => "math",
            Raw::Wikilink => "wikilink",
            Raw::Entity => "entity",
            Raw::Image => "image",
            Raw::Footnote => "footnote",
        }
    }
}

/// How a character that could have been markdown was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Escape {
    #[default]
    None,
    Backslash,
    /// As `&lt;` and the like.
    Entity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStyle {
    /// `[text](url "title")`. Holds what follows the text, as written.
    Inline(Option<Rc<str>>),
    /// `[text][label]`, `[text][]` or `[text]`. Holds what follows the text.
    Reference(Rc<str>),
    /// `<url>`
    Angle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub title: String,
    pub style: LinkStyle,
}

impl Link {
    pub fn to(url: &str) -> Rc<Self> {
        Rc::new(Self { url: url.into(), title: String::new(), style: LinkStyle::Inline(None) })
    }
}

/// The formatting of a run of text. Bold and italic hold the character they
/// were written with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub strong: Option<char>,
    pub emphasis: Option<char>,
    /// How many `~` it was written with.
    pub strike: Option<u8>,
    pub code: bool,
    pub link: Option<Rc<Link>>,
    pub raw: Option<Raw>,
    pub escape: Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Strong,
    Emphasis,
    Strike,
    Code,
}

impl Marks {
    pub fn has(&self, format: Format) -> bool {
        match format {
            Format::Strong => self.strong.is_some(),
            Format::Emphasis => self.emphasis.is_some(),
            Format::Strike => self.strike.is_some(),
            Format::Code => self.code,
        }
    }

    pub fn set(&mut self, format: Format, on: bool) {
        match format {
            Format::Strong => self.strong = on.then_some('*'),
            Format::Emphasis => self.emphasis = on.then_some('*'),
            Format::Strike => self.strike = on.then_some(2),
            Format::Code => {
                self.code = on;
                if on {
                    // Code is only ever itself.
                    self.raw = None;
                    self.escape = Escape::None;
                }
            }
        }
    }

    pub fn with(&self, format: Format) -> Self {
        let mut marks = self.clone();
        marks.set(format, true);
        marks
    }

    /// Whether both look the same to the reader of the note.
    pub fn same_look(&self, other: &Self) -> bool {
        let link = |marks: &Self| marks.link.as_ref().map(|link| (link.url.clone(), link.title.clone()));
        // A footnote mark is only text while its footnote is missing.
        let raw = |marks: &Self| marks.raw.filter(|raw| *raw != Raw::Footnote);
        self.strong.is_some() == other.strong.is_some()
            && self.emphasis.is_some() == other.emphasis.is_some()
            && self.strike.is_some() == other.strike.is_some()
            && self.code == other.code
            && raw(self) == raw(other)
            && link(self) == link(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub marks: Marks,
}

/// Where text is written, which decides what has to be escaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Paragraph,
    Heading,
    Cell,
}

/// Text with formatting. Never changed in place; edits make a new one.
#[derive(Clone, Debug, Default)]
pub struct Inline {
    runs: Vec<Run>,
    /// The markdown for it, once it has been worked out.
    pub(crate) written: RefCell<Option<(Place, Rc<str>)>>,
}

impl PartialEq for Inline {
    fn eq(&self, other: &Self) -> bool {
        self.runs == other.runs
    }
}

impl Inline {
    pub fn new(runs: impl IntoIterator<Item = Run>) -> Self {
        let mut out: Vec<Run> = Vec::new();
        for run in runs {
            match out.last_mut() {
                _ if run.text.is_empty() => {}
                // Raw pieces side by side are still separate pieces.
                Some(last) if last.marks == run.marks && run.marks.raw.is_none() => last.text.push_str(&run.text),
                _ => out.push(run),
            }
        }
        Self { runs: out, written: RefCell::default() }
    }

    pub fn plain(text: &str) -> Self {
        Self::styled(text, Marks::default())
    }

    pub fn styled(text: &str, marks: Marks) -> Self {
        Self::new([Run { text: text.into(), marks }])
    }

    /// Without line breaks, for where there is only one line.
    pub(crate) fn one_line(&self) -> Self {
        Self::new(self.runs.iter().map(|run| Run { text: run.text.replace(['\n', BREAK], " "), marks: run.marks.clone() }))
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn len(&self) -> usize {
        self.runs.iter().map(|run| run.text.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// Each run with where it is in the text.
    pub fn spans(&self) -> impl Iterator<Item = (Range<usize>, &Run)> {
        let mut at = 0;
        self.runs.iter().map(move |run| {
            let from = at;
            at += run.text.len();
            (from..at, run)
        })
    }

    pub fn slice(&self, range: Range<usize>) -> Self {
        Self::new(self.spans().filter_map(|(span, run)| {
            let (from, to) = (span.start.max(range.start), span.end.min(range.end));
            (from < to).then(|| Run { text: run.text[from - span.start..to - span.start].into(), marks: run.marks.clone() })
        }))
    }

    pub fn join(&self, after: &Self) -> Self {
        Self::new(self.runs.iter().chain(&after.runs).cloned())
    }

    pub fn replace(&self, range: Range<usize>, with: &Self) -> Self {
        let whole = self.slice(0..range.start).join(with).join(&self.slice(range.end..self.len()));
        // Joining keeps halves of a raw piece apart; there may be nothing
        // between them now.
        let mut runs: Vec<Run> = Vec::new();
        let mut at = 0;
        for run in whole.runs {
            let seam = at == range.start && with.is_empty() || at == range.start + with.len() || at == range.start;
            at += run.text.len();
            match runs.last_mut() {
                Some(last) if seam && last.marks == run.marks => last.text.push_str(&run.text),
                _ => runs.push(run),
            }
        }
        Self { runs, written: RefCell::default() }
    }

    /// Change the formatting of a part of the text.
    pub fn restyle(&self, range: Range<usize>, change: impl Fn(&mut Marks)) -> Self {
        let mut middle = self.slice(range.clone());
        middle.runs.iter_mut().for_each(|run| change(&mut run.marks));
        let middle = Self::new(middle.runs);
        self.slice(0..range.start).join(&middle).join(&self.slice(range.end..self.len()))
    }

    /// The formatting text typed at `at` gets.
    pub fn marks_at(&self, at: usize) -> Marks {
        let before = self.spans().find(|(span, _)| span.start < at && at <= span.end).map(|(span, run)| (span, &run.marks));
        let after = self.spans().find(|(span, _)| span.start <= at && at < span.end).map(|(_, run)| &run.marks);
        let inside = before.as_ref().is_some_and(|(span, _)| at < span.end);
        let mut marks = before.as_ref().map(|(_, marks)| *marks).or(after).cloned().unwrap_or_default();
        marks.escape = Escape::None;
        if !inside {
            marks.raw = None;
            // Typing right after a link is not part of it.
            if at == 0 || after.and_then(|marks| marks.link.as_ref()) != marks.link.as_ref() {
                marks.link = None;
            }
        }
        marks
    }

    /// Whether all of a part of the text, not counting spaces, is formatted.
    pub fn all_have(&self, range: Range<usize>, format: Format) -> bool {
        self.slice(range).runs.iter().all(|run| run.marks.has(format) || run.text.trim().is_empty())
    }
}
