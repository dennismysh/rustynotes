//! The block structure of a markdown note, line by line: what each line is,
//! and which lists and quotes it is in.
//!
//! This is for editing, not for rendering (the backend does that with comrak),
//! so it only has to know enough to colour, fold and continue blocks.

use crate::text::{Text, TAB};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Rule,
    /// Fenced code.
    Fence,
    /// Indented code.
    Code,
    Html,
    Table,
    FrontMatter,
    Math,
    Quote,
    Item,
}

/// Consecutive lines that belong together.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub first: usize,
    /// The last line that is not blank.
    pub last: usize,
    /// The quote or list item it is directly in, as an index into the blocks.
    pub parent: Option<usize>,
    /// For quotes and list items.
    pub marker: Option<Marker>,
}

/// A `>`, bullet or number, as written on the first line of its block. The
/// positions are byte offsets in that line.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// Before the indent of an item, or at the `>` of a quote.
    pub from: usize,
    /// After the spaces that follow the marker.
    pub to: usize,
    /// Columns before the item's text.
    pub column: usize,
    /// Which list an item is in. Not used for quotes.
    pub list: usize,
    /// For numbered lists.
    pub number: Option<u64>,
    /// `-`, `*`, `+`, `.`, `)` or `>`.
    pub symbol: char,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Quotes and items around the line, outermost first.
    pub inside: Vec<usize>,
    /// The paragraph, heading, code or other text block on the line.
    pub block: Option<usize>,
    /// Where the text starts, after quote marks, list markers and indent.
    pub text: usize,
    /// Where the quote marks and list markers are.
    pub marks: Vec<(usize, usize)>,
    /// The line only marks its block: a code fence, or a heading's underline.
    pub is_mark: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blocks {
    pub blocks: Vec<Block>,
    pub lines: Vec<Line>,
}

/// Reads a line from the left, counting columns so that tabs work.
#[derive(Clone, Copy)]
struct Reader<'a> {
    line: &'a str,
    at: usize,
    column: usize,
    /// Columns of a tab already passed that still count as indent.
    spare: usize,
}

impl<'a> Reader<'a> {
    fn new(line: &'a str) -> Self {
        Self { line, at: 0, column: 0, spare: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.line[self.at..]
    }

    fn is_blank(&self) -> bool {
        self.rest().trim().is_empty()
    }

    fn indent(&self) -> usize {
        let mut column = self.column;
        for b in self.rest().bytes() {
            match b {
                b' ' => column += 1,
                b'\t' => column += TAB - column % TAB,
                _ => break,
            }
        }
        column - self.column + self.spare
    }

    /// Pass up to `columns` of indent.
    fn skip_indent(&mut self, columns: usize) {
        let mut left = columns;
        let from_spare = left.min(self.spare);
        self.spare -= from_spare;
        left -= from_spare;
        while left > 0 {
            let width = match self.line.as_bytes().get(self.at) {
                Some(b' ') => 1,
                Some(b'\t') => TAB - self.column % TAB,
                _ => return,
            };
            self.at += 1;
            self.column += width;
            self.spare = width.saturating_sub(left);
            left = left.saturating_sub(width);
        }
    }

    fn skip(&mut self, bytes: usize) {
        self.at += bytes;
        self.column += bytes;
        self.spare = 0;
    }
}

enum HtmlEnd {
    Blank,
    Text(&'static str),
    Tag,
}

enum Open {
    Nothing,
    Paragraph,
    Fence { symbol: u8, len: usize },
    Html(HtmlEnd),
    Code,
    Table,
    Math,
}

struct Scanner<'a> {
    text: &'a Text,
    out: Blocks,
    /// Open quotes and items, outermost first.
    stack: Vec<usize>,
    open: Open,
    block: usize,
    lists: usize,
}

pub fn scan(text: &Text) -> Blocks {
    let mut scanner = Scanner {
        text,
        out: Blocks { blocks: Vec::new(), lines: Vec::with_capacity(text.line_count()) },
        stack: Vec::new(),
        open: Open::Nothing,
        block: 0,
        lists: 0,
    };
    let start = scanner.front_matter();
    for line in start..text.line_count() {
        scanner.line(line);
    }
    scanner.out
}

impl Scanner<'_> {
    fn front_matter(&mut self) -> usize {
        let text = self.text;
        if text.line(0).trim_end() != "---" || text.line_count() < 2 || text.line(1).trim().is_empty() {
            return 0;
        }
        let Some(end) = (1..text.line_count()).find(|line| text.line(*line).trim_end() == "---") else {
            return 0;
        };
        self.add(BlockKind::FrontMatter, 0, None);
        self.out.blocks[0].last = end;
        for line in 0..=end {
            let is_mark = line == 0 || line == end;
            self.out.lines.push(Line { block: Some(0), is_mark, ..Line::default() });
        }
        end + 1
    }

    fn add(&mut self, kind: BlockKind, line: usize, marker: Option<Marker>) -> usize {
        let parent = self.stack.last().copied();
        self.out.blocks.push(Block { kind, first: line, last: line, parent, marker });
        self.out.blocks.len() - 1
    }

    fn line(&mut self, number: usize) {
        let mut reader = Reader::new(self.text.line(number));
        let mut line = Line::default();

        // Which of the open quotes and items go on here?
        let mut matched = 0;
        while let Some(&index) = self.stack.get(matched) {
            let block = &self.out.blocks[index];
            let marker = block.marker.as_ref().expect("quotes and items have a marker");
            if block.kind == BlockKind::Quote {
                if reader.indent() > 3 || !reader.rest().trim_start().starts_with('>') {
                    break;
                }
                pass_quote_mark(&mut reader, &mut line);
            } else if reader.is_blank() {
                // An item that starts with a blank line cannot go on after it.
                if block.last < number - 1 && block.first == block.last && self.only_marker(block) {
                    break;
                }
            } else if reader.indent() >= marker.column {
                reader.skip_indent(marker.column);
            } else {
                break;
            }
            matched += 1;
        }
        let all = matched == self.stack.len();

        if all && self.goes_on(&mut reader, &mut line) {
            return self.finish(number, line);
        }

        let was_paragraph = matches!(self.open, Open::Paragraph);
        let blank = reader.is_blank();
        // A paragraph goes on without its markers, unless something new starts.
        if !all && was_paragraph && !blank && !self.starts_block(&reader, true) {
            line.block = Some(self.block);
            line.text = text_start(&reader);
            return self.finish(number, line);
        }

        let closed: Vec<usize> = self.stack.split_off(matched);
        if !all {
            self.open = Open::Nothing;
        }
        if blank {
            self.open = Open::Nothing;
            line.text = reader.line.len();
            line.inside.clone_from(&self.stack);
            // An empty `>` line still belongs to its quote.
            let quotes = self.stack.iter().rposition(|i| self.out.blocks[*i].kind == BlockKind::Quote);
            for index in self.stack.iter().take(quotes.map_or(0, |i| i + 1)) {
                self.out.blocks[*index].last = number;
            }
            self.out.lines.push(line);
            return;
        }

        self.new_containers(&mut reader, number, &mut line, closed.first().copied());
        if !matches!(self.open, Open::Paragraph) || !self.extend_paragraph(&reader, number, &mut line) {
            self.new_text_block(&mut reader, number, &mut line);
        }
        self.finish(number, line);
    }

    fn only_marker(&self, block: &Block) -> bool {
        let marker = block.marker.as_ref().expect("items have a marker");
        self.text.line(block.first)[marker.to.min(self.text.line(block.first).len())..].trim().is_empty()
    }

    /// Record a line that is not blank.
    fn finish(&mut self, number: usize, mut line: Line) {
        line.inside.clone_from(&self.stack);
        for index in self.stack.iter().chain(&line.block) {
            self.out.blocks[*index].last = number;
        }
        self.out.lines.push(line);
    }

    /// Code, HTML and math run on until they are closed.
    fn goes_on(&mut self, reader: &mut Reader, line: &mut Line) -> bool {
        let rest = reader.rest();
        let trimmed = rest.trim();
        line.text = reader.at;
        match &self.open {
            Open::Fence { symbol, len } => {
                let run = trimmed.bytes().take_while(|b| b == symbol).count();
                if reader.indent() < 4 && run >= *len && run == trimmed.len() {
                    line.is_mark = true;
                    line.text = text_start(reader);
                    self.open = Open::Nothing;
                }
            }
            Open::Math => {
                if trimmed.ends_with("$$") {
                    self.open = Open::Nothing;
                }
            }
            Open::Html(end) => match end {
                HtmlEnd::Blank if trimmed.is_empty() => return false,
                HtmlEnd::Blank => {}
                HtmlEnd::Text(end) if !rest.contains(end) => {}
                HtmlEnd::Tag if !closes_raw_tag(rest) => {}
                _ => self.open = Open::Nothing,
            },
            Open::Code => {
                if reader.indent() < 4 {
                    self.open = Open::Nothing;
                    return false;
                }
                reader.skip_indent(4);
                line.text = reader.at;
            }
            Open::Table => {
                if trimmed.is_empty() || self.starts_block(reader, false) {
                    self.open = Open::Nothing;
                    return false;
                }
                line.text = text_start(reader);
            }
            Open::Nothing | Open::Paragraph => return false,
        }
        line.block = Some(self.block);
        true
    }

    /// Whether anything but plain paragraph text starts here. Fewer list
    /// markers count inside the paragraph's own list item than after it.
    fn starts_block(&self, reader: &Reader, after_item: bool) -> bool {
        if reader.indent() > 3 {
            return false;
        }
        let rest = reader.rest().trim_start();
        rest.starts_with('>')
            || heading_level(rest).is_some()
            || is_rule(rest)
            || fence(rest).is_some()
            || rest.starts_with("$$")
            || html_start(rest).is_some_and(|(_, interrupts)| interrupts)
            || list_marker(rest)
                .is_some_and(|m| after_item || m.number.is_none_or(|n| n == 1) && !rest[m.len..].trim().is_empty())
    }

    fn new_containers(&mut self, reader: &mut Reader, number: usize, line: &mut Line, closed: Option<usize>) {
        let mut closed = closed;
        loop {
            let indent = reader.indent();
            if indent > 3 {
                return;
            }
            let rest = reader.rest().trim_start();
            let from = text_start(reader);
            if rest.starts_with('>') {
                pass_quote_mark(reader, line);
                let marker = Marker { from, to: reader.at, column: 0, list: 0, number: None, symbol: '>' };
                let index = self.add(BlockKind::Quote, number, Some(marker));
                self.stack.push(index);
            } else if let Some(found) = (!is_rule(rest)).then(|| list_marker(rest)).flatten() {
                let empty = rest[found.len..].trim().is_empty();
                let interrupts = (!empty || rest == "- " && !self.stack.is_empty()) && found.number.is_none_or(|n| n == 1);
                if matches!(self.open, Open::Paragraph) && !interrupts {
                    return;
                }
                reader.skip_indent(indent);
                reader.skip(found.len);
                line.marks.push((from, reader.at));
                let space = reader.indent();
                // More than four is one space and then indented code.
                let space = if empty || space > 4 { 1 } else { space };
                reader.skip_indent(space);
                let list = self.list_of(closed, found.symbol, found.number.is_some());
                let marker = Marker {
                    from: from - indent.min(from),
                    to: reader.at,
                    column: indent + found.len + space,
                    list,
                    number: found.number,
                    symbol: found.symbol,
                };
                let index = self.add(BlockKind::Item, number, Some(marker));
                self.stack.push(index);
            } else {
                return;
            }
            self.open = Open::Nothing;
            closed = None;
            if reader.is_blank() {
                return;
            }
        }
    }

    /// The list of the item that just ended, if this one carries it on.
    fn list_of(&mut self, closed: Option<usize>, symbol: char, numbered: bool) -> usize {
        let before = closed.map(|index| &self.out.blocks[index]).filter(|b| b.kind == BlockKind::Item);
        if let Some(marker) = before.and_then(|b| b.marker.as_ref()) {
            if marker.symbol == symbol && marker.number.is_some() == numbered {
                return marker.list;
            }
        }
        self.lists += 1;
        self.lists
    }

    /// Add the line to the open paragraph, or turn that into something else.
    fn extend_paragraph(&mut self, reader: &Reader, number: usize, line: &mut Line) -> bool {
        let rest = reader.rest().trim();
        line.text = text_start(reader);
        line.block = Some(self.block);
        if reader.indent() < 4 {
            let level = match rest.as_bytes()[0] {
                b'=' if rest.bytes().all(|b| b == b'=') => Some(1),
                // In a list, a dash and a space is about to become an item.
                b'-' if rest.bytes().all(|b| b == b'-') && (self.stack.is_empty() || !reader.rest().ends_with("- ")) => {
                    Some(2)
                }
                _ => None,
            };
            if let Some(level) = level {
                self.out.blocks[self.block].kind = BlockKind::Heading(level);
                line.is_mark = true;
                self.open = Open::Nothing;
                return true;
            }
            if self.starts_block(reader, false) {
                return false;
            }
            let block = &self.out.blocks[self.block];
            if block.first == number - 1 && is_table_divider(rest) {
                let header = &self.text.line(number - 1)[self.out.lines[number - 1].text..];
                if cells(header) == cells(rest) {
                    self.out.blocks[self.block].kind = BlockKind::Table;
                    line.is_mark = true;
                    self.open = Open::Table;
                }
            }
        }
        true
    }

    fn new_text_block(&mut self, reader: &mut Reader, number: usize, line: &mut Line) {
        self.open = Open::Nothing;
        if reader.is_blank() {
            line.text = reader.line.len();
            return;
        }
        let kind = if reader.indent() > 3 {
            reader.skip_indent(4);
            line.text = reader.at;
            self.open = Open::Code;
            BlockKind::Code
        } else {
            line.text = text_start(reader);
            let rest = reader.rest().trim();
            if let Some(level) = heading_level(rest) {
                BlockKind::Heading(level)
            } else if is_rule(rest) {
                line.is_mark = true;
                BlockKind::Rule
            } else if let Some((symbol, len)) = fence(rest) {
                line.is_mark = true;
                self.open = Open::Fence { symbol, len };
                BlockKind::Fence
            } else if rest.starts_with("$$") {
                if rest.len() < 4 || !rest.ends_with("$$") {
                    self.open = Open::Math;
                }
                BlockKind::Math
            } else if let Some((end, _)) = html_start(rest) {
                let ended = match end {
                    HtmlEnd::Blank => false,
                    HtmlEnd::Text(end) => rest.contains(end),
                    HtmlEnd::Tag => closes_raw_tag(rest),
                };
                if !ended {
                    self.open = Open::Html(end);
                }
                BlockKind::Html
            } else {
                self.open = Open::Paragraph;
                BlockKind::Paragraph
            }
        };
        self.block = self.add(kind, number, None);
        line.block = Some(self.block);
    }
}

fn text_start(reader: &Reader) -> usize {
    reader.line.len() - reader.rest().trim_start().len()
}

fn pass_quote_mark(reader: &mut Reader, line: &mut Line) {
    reader.skip_indent(reader.indent());
    line.marks.push((reader.at, reader.at + 1));
    reader.skip(1);
    reader.skip_indent(1);
}

/// `rest` has no indent, here and below.
fn heading_level(rest: &str) -> Option<u8> {
    let level = rest.bytes().take_while(|b| *b == b'#').count();
    let ends = matches!(rest.as_bytes().get(level), None | Some(b' ' | b'\t'));
    ((1..=6).contains(&level) && ends).then_some(level as u8)
}

fn is_rule(rest: &str) -> bool {
    let Some(first @ (b'-' | b'*' | b'_')) = rest.bytes().next() else { return false };
    rest.bytes().all(|b| b == first || b == b' ' || b == b'\t') && rest.bytes().filter(|b| *b == first).count() >= 3
}

fn fence(rest: &str) -> Option<(u8, usize)> {
    let symbol = rest.bytes().next().filter(|b| matches!(b, b'`' | b'~'))?;
    let len = rest.bytes().take_while(|b| *b == symbol).count();
    (len >= 3 && (symbol == b'~' || !rest[len..].contains('`'))).then_some((symbol, len))
}

struct FoundMarker {
    len: usize,
    symbol: char,
    number: Option<u64>,
}

fn list_marker(rest: &str) -> Option<FoundMarker> {
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let symbol = *rest.as_bytes().get(digits)?;
    let fits = match digits {
        0 => matches!(symbol, b'-' | b'*' | b'+'),
        1..=9 => matches!(symbol, b'.' | b')'),
        _ => false,
    };
    let ends = matches!(rest.as_bytes().get(digits + 1), None | Some(b' ' | b'\t'));
    (fits && ends).then(|| FoundMarker {
        len: digits + 1,
        symbol: symbol as char,
        number: rest[..digits].parse().ok(),
    })
}

fn is_table_divider(rest: &str) -> bool {
    rest.contains('-')
        && rest.contains(['|', ':'])
        && rest.trim_matches('|').split('|').all(|cell| {
            let dashes = cell.trim().trim_start_matches(':').trim_end_matches(':');
            !dashes.is_empty() && dashes.bytes().all(|b| b == b'-')
        })
}

fn cells(row: &str) -> usize {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let mut count = 1;
    let mut escaped = false;
    for (i, b) in row.bytes().enumerate() {
        if b == b'|' && !escaped && i + 1 < row.len() {
            count += 1;
        }
        escaped = b == b'\\' && !escaped;
    }
    count
}

const HTML_BLOCKS: &[&str] = &[
    "address", "article", "aside", "base", "basefont", "blockquote", "body", "caption", "center", "col", "colgroup",
    "dd", "details", "dialog", "dir", "div", "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form", "frame",
    "frameset", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hr", "html", "iframe", "legend", "li", "link",
    "main", "menu", "menuitem", "nav", "noframes", "ol", "optgroup", "option", "p", "param", "search", "section",
    "summary", "table", "tbody", "td", "tfoot", "th", "thead", "title", "tr", "track", "ul",
];
const RAW_TAGS: &[&str] = &["script", "pre", "style", "textarea"];

fn closes_raw_tag(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    RAW_TAGS.iter().any(|tag| line.contains(&format!("</{tag}>")))
}

/// How an HTML block that starts here ends, and whether it may cut into a
/// paragraph.
fn html_start(rest: &str) -> Option<(HtmlEnd, bool)> {
    let after = rest.strip_prefix('<')?;
    if after.starts_with("!--") {
        return Some((HtmlEnd::Text("-->"), true));
    }
    if after.starts_with('?') {
        return Some((HtmlEnd::Text("?>"), true));
    }
    if after.starts_with("![CDATA[") {
        return Some((HtmlEnd::Text("]]>"), true));
    }
    if after.starts_with('!') && after[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Some((HtmlEnd::Text(">"), true));
    }
    let closing = after.starts_with('/');
    let name_part = after.strip_prefix('/').unwrap_or(after);
    let len = name_part.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'-').count();
    let name = name_part[..len].to_ascii_lowercase();
    let next = name_part[len..].chars().next();
    let ends = next.is_none_or(|c| c.is_whitespace() || c == '>');
    if !closing && ends && RAW_TAGS.contains(&name.as_str()) {
        return Some((HtmlEnd::Tag, true));
    }
    if (ends || name_part[len..].starts_with("/>")) && HTML_BLOCKS.contains(&name.as_str()) {
        return Some((HtmlEnd::Blank, true));
    }
    // Any other tag, if it is alone on the line.
    let tag = crate::inline::html_tag(rest)?;
    rest[tag..].trim().is_empty().then_some((HtmlEnd::Blank, false))
}
