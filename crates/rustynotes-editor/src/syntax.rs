//! What the editor knows about the markdown in a note: how to colour it, what
//! can fold, and what surrounds a position.

use std::rc::Rc;

use crate::blocks::{scan, BlockKind, Blocks};
use crate::inline::{paint_html, style::*, Inline};
use crate::text::Text;

/// A run of one line with the same styles, as byte offsets in the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub style: u16,
}

/// The styled runs of a line. Shared, so that unchanged lines cost nothing.
pub type Spans = Rc<[Span]>;

#[derive(Clone, Debug, PartialEq)]
pub struct Syntax {
    pub blocks: Blocks,
    pub spans: Vec<Spans>,
}

impl Syntax {
    pub fn new(text: &Text) -> Self {
        Self::parse(text, None)
    }

    /// Parse again after an edit that left the first `before` and the last
    /// `after` lines as they were. Their colours are reused where possible.
    pub fn update(&self, text: &Text, before: usize, after: usize) -> Self {
        Self::parse(text, Some((self, before, after)))
    }

    fn parse(text: &Text, old: Option<(&Self, usize, usize)>) -> Self {
        let blocks = scan(text);
        let count = text.line_count();
        let mut spans: Vec<Spans> = Vec::with_capacity(count);
        // The line's number before the edit, if it is the same line.
        let was = |line: usize| {
            let (old, before, after) = old?;
            if line < before {
                Some((old, line))
            } else {
                (line >= count - after).then(|| (old, line + old.spans.len() - count))
            }
        };
        let mut line = 0;
        while line < count {
            let block = blocks.lines[line].block;
            let mut end = line + 1;
            // A paragraph's emphasis can run over several lines.
            while block.is_some() && end < count && blocks.lines[end].block == block {
                end += 1;
            }
            // All on the same side of the edit.
            let same = was(line).filter(|(_, first)| {
                was(end - 1).is_some_and(|(_, last)| last - first == end - 1 - line)
                    && old.is_some_and(|(_, before, after)| end <= before || line >= count - after)
            });
            match same {
                Some((old, first))
                    if (0..end - line).all(|i| blocks.looks_like(line + i, &old.blocks, first + i))
                        && (first + end - line == old.spans.len()
                            || block.is_none()
                            || old.blocks.lines[first + end - line].block != old.blocks.lines[first].block)
                        && (first == 0
                            || block.is_none()
                            || old.blocks.lines[first - 1].block != old.blocks.lines[first].block) =>
                {
                    spans.extend_from_slice(&old.spans[first..first + end - line]);
                }
                _ => colour(text, &blocks, line, end, &mut spans),
            }
            line = end;
        }
        Self { blocks, spans }
    }

    /// The last line that hides if `line` folds.
    pub fn fold_end(&self, line: usize) -> Option<usize> {
        let blocks = &self.blocks.blocks;
        let here = &self.blocks.lines[line];
        let heading = here.block.and_then(|index| match blocks[index].kind {
            BlockKind::Heading(level) => Some((index, level)),
            _ => None,
        });
        if let Some((index, level)) = heading {
            if blocks[index].last != line {
                return None;
            }
            // Up to the next heading like it, not counting blank lines there.
            let parent = blocks[index].parent;
            let next = blocks[index + 1..].iter().find(|block| {
                block.first > parent.map_or(usize::MAX, |p| blocks[p].last)
                    || block.parent == parent && matches!(block.kind, BlockKind::Heading(l) if l <= level)
            });
            let limit = next.map_or(self.blocks.lines.len(), |block| block.first);
            let end = (line + 1..limit).rev().find(|l| self.blocks.lines[*l].block.is_some());
            return end;
        }
        here.inside
            .iter()
            .chain(&here.block)
            .map(|i| &blocks[*i])
            .filter(|block| block.first == line && block.last > line)
            .map(|block| block.last)
            .max()
    }

    /// The smallest piece of markdown around `from..to` that is larger.
    pub fn parent_range(&self, text: &Text, from: usize, to: usize) -> (usize, usize) {
        let mut found = (0, text.len());
        let mut consider = |start: usize, end: usize| {
            let holds = start <= from && end >= to && (start, end) != (from, to);
            if holds && end - start < found.1 - found.0 {
                found = (start, end);
            }
        };
        let line = text.line_at(from);
        let here = &self.blocks.lines[line];
        for index in here.inside.iter().chain(&here.block) {
            let block = &self.blocks.blocks[*index];
            let start = text.line_start(block.first) + self.block_start(*index);
            consider(start, text.line_end(block.last));
        }
        if let Some(index) = here.block.filter(|index| has_inline(self.blocks.blocks[*index].kind)) {
            let (joined, starts) = join(text, &self.blocks, self.blocks.blocks[index].first, {
                self.blocks.blocks[index].last + 1
            });
            let to_note = |at: usize| {
                let piece = starts.partition_point(|(joined, _)| *joined <= at) - 1;
                starts[piece].1 + at - starts[piece].0
            };
            for (start, end) in Inline::parse(&joined).nodes {
                consider(to_note(start), to_note(end));
            }
        }
        found
    }

    fn block_start(&self, index: usize) -> usize {
        let block = &self.blocks.blocks[index];
        block.marker.as_ref().map_or(self.blocks.lines[block.first].text, |marker| marker.from)
    }
}

impl Blocks {
    /// Whether a line would be coloured as one from another parse, given that
    /// their text is the same.
    fn looks_like(&self, line: usize, other: &Blocks, other_line: usize) -> bool {
        let (a, b) = (&self.lines[line], &other.lines[other_line]);
        let kind = |blocks: &Blocks, block: Option<usize>| block.map(|i| blocks.blocks[i].kind);
        a.text == b.text
            && a.marks == b.marks
            && a.is_mark == b.is_mark
            && kind(self, a.block) == kind(other, b.block)
            && self.in_quote(line) == other.in_quote(other_line)
    }

    fn in_quote(&self, line: usize) -> bool {
        self.lines[line].inside.iter().any(|i| self.blocks[*i].kind == BlockKind::Quote)
    }
}

fn has_inline(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Paragraph | BlockKind::Heading(_) | BlockKind::Table)
}

/// The text of a block without the indent and marks before each line, and
/// where in that text and in the note each line starts.
fn join(text: &Text, blocks: &Blocks, from: usize, to: usize) -> (String, Vec<(usize, usize)>) {
    let mut joined = String::new();
    let mut starts = Vec::with_capacity(to - from);
    for line in from..to {
        if line > from {
            joined.push('\n');
        }
        starts.push((joined.len(), text.line_start(line) + blocks.lines[line].text));
        joined.push_str(&text.line(line)[blocks.lines[line].text..]);
    }
    (joined, starts)
}

/// Colour lines `from..to`, which are one block or a line without any.
fn colour(text: &Text, blocks: &Blocks, from: usize, to: usize, spans: &mut Vec<Spans>) {
    let kind = blocks.lines[from].block.map(|i| blocks.blocks[i].kind);
    let mut joined = None;
    match kind {
        Some(kind) if has_inline(kind) => {
            let (block, starts) = join(text, blocks, from, to);
            joined = Some((Inline::parse(&block).styles, starts));
        }
        Some(BlockKind::Html) => {
            let (block, starts) = join(text, blocks, from, to);
            let mut styles = vec![0; block.len()];
            paint_html(&block, &mut styles);
            joined = Some((styles, starts));
        }
        _ => {}
    }
    for number in from..to {
        let source = text.line(number);
        let line = &blocks.lines[number];
        let mut styles = vec![0u16; source.len()];
        if let Some((all, starts)) = &joined {
            let start = starts[number - from].0;
            let len = source.len() - line.text;
            styles[line.text..].copy_from_slice(&all[start..start + len]);
        }
        let rest = &mut styles[line.text..];
        match kind {
            Some(BlockKind::Heading(_)) => {
                rest.iter_mut().for_each(|s| *s |= HEADING);
                if line.is_mark {
                    rest.fill(HEADING | MARK);
                } else {
                    let hashes = source[line.text..].bytes().take_while(|b| *b == b'#').count();
                    // An underlined heading can start with a `#` too.
                    if blocks.blocks[line.block.unwrap_or(0)].last == number {
                        rest[..hashes].iter_mut().for_each(|s| *s |= MARK);
                    }
                }
            }
            Some(BlockKind::Rule | BlockKind::FrontMatter) if line.is_mark => rest.fill(MARK),
            Some(BlockKind::Table) if line.is_mark => rest.fill(MARK),
            Some(BlockKind::Table) => {
                let mut escaped = false;
                for (style, b) in rest.iter_mut().zip(source[line.text..].bytes()) {
                    if b == b'|' && !escaped {
                        *style = MARK;
                    }
                    escaped = b == b'\\' && !escaped;
                }
            }
            Some(BlockKind::Fence) if line.is_mark => {
                let code = source[line.text..].trim_start_matches(['`', '~']);
                let info = source.len() - code.len();
                styles[line.text..info].fill(MARK);
                styles[info..].fill(LABEL);
            }
            Some(BlockKind::Fence | BlockKind::Code) => rest.fill(CODE),
            _ => {}
        }
        if blocks.in_quote(number) {
            styles.iter_mut().for_each(|s| *s |= QUOTE);
        }
        for (from, to) in &line.marks {
            styles[*from..*to].iter_mut().for_each(|s| *s |= MARK);
        }
        spans.push(runs(&styles));
    }
}

fn runs(styles: &[u16]) -> Spans {
    let mut spans: Vec<Span> = Vec::new();
    for (i, style) in styles.iter().enumerate() {
        match spans.last_mut() {
            Some(span) if span.style == *style => span.to = i + 1,
            _ => spans.push(Span { from: i, to: i + 1, style: *style }),
        }
    }
    spans.into()
}
