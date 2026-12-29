//! Reading markdown into a tree of blocks.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use pulldown_cmark::{Alignment, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag};

use crate::inline::{Escape, Inline, Link, LinkStyle, Marks, Raw, Run, BREAK};
use crate::node::{Align, Kind, Node, RawBlock};

/// The link definitions of a note, such as `[label]: https://example.com`.
#[derive(Debug, Default)]
pub struct Definitions {
    targets: HashMap<String, (String, String)>,
    /// Each as written.
    pub sources: Vec<String>,
}

fn label_key(label: &str) -> String {
    label.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub struct Read {
    /// Blank space before the first block.
    pub head: Rc<str>,
    pub root: Node,
    /// What follows the last block.
    pub tail: Rc<str>,
    pub definitions: Definitions,
}

/// What markdown is read as, here, in `outline` and in `tasks`.
pub const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_MATH)
    .union(Options::ENABLE_WIKILINKS)
    .union(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);

/// `source` has only `\n` line breaks. `known` are definitions to use besides
/// the ones in `source`.
pub fn read(source: &str, known: Option<&Definitions>) -> Read {
    let mut find = |link: BrokenLink| {
        let (url, title) = known?.targets.get(&label_key(&link.reference))?;
        Some((CowStr::from(url.clone()), CowStr::from(title.clone())))
    };
    let parser = Parser::new_with_broken_link_callback(source, OPTIONS, Some(&mut find));
    let mut definitions = Definitions::default();
    let mut found: Vec<_> = parser.reference_definitions().iter().collect();
    found.sort_by_key(|(_, definition)| definition.span.start);
    for (label, definition) in found {
        let title = definition.title.as_deref().unwrap_or_default().to_owned();
        definitions.targets.insert(label_key(label), (definition.dest.to_string(), title));
        definitions.sources.push(source[definition.span.clone()].trim().to_owned());
    }
    let events = parser.into_offset_iter().collect();
    let mut reader = Reader { source, events, at: 0, around: Vec::new() };
    let mut children = Vec::new();
    let mut end = 0;
    let mut head = "".into();
    while reader.at < reader.events.len() {
        let (node, range) = reader.block();
        let Some(mut node) = node else { continue };
        let lead = &source[end..range.start];
        let blanks = if children.is_empty() { 0 } else { newlines(lead).saturating_sub(2) / 2 };
        add_blanks(&mut children, blanks);
        node.lead = Some(source[end + 2 * blanks..range.start].into());
        if children.is_empty() {
            let blank = lead.len() - lead.trim_start().len();
            head = lead[..blank].into();
            node.lead = (blank < lead.len()).then(|| lead[blank..].into());
        }
        node.nth = children.len() + 1;
        children.push(Rc::new(node));
        end = range.end;
    }
    let blanks = if children.is_empty() { 0 } else { newlines(&source[end..]).saturating_sub(1) / 2 };
    add_blanks(&mut children, blanks);
    let tail = source[end + 2 * blanks..].into();
    Read { head, root: Node::parent(Kind::Root, children), tail, definitions }
}

/// How many line breaks `text` is, if it is nothing else.
fn newlines(text: &str) -> usize {
    if text.bytes().all(|b| b == b'\n') { text.len() } else { 0 }
}

/// More blank lines than needed show as blank paragraphs.
fn add_blanks(children: &mut Vec<Rc<Node>>, count: usize) {
    for _ in 0..count {
        let blank = Node { lead: Some("\n\n".into()), src: Some("".into()), nth: children.len() + 1, ..Node::paragraph(Inline::default()) };
        children.push(Rc::new(blank));
    }
}

/// A quote or list item that is being read.
struct Around {
    /// Columns before the text of an item. `None` for a quote.
    width: Option<usize>,
    first_line: usize,
    /// Where its text starts on its first line.
    content: usize,
}

struct Reader<'a> {
    source: &'a str,
    events: Vec<(Event<'a>, Range<usize>)>,
    at: usize,
    around: Vec<Around>,
}

fn is_inline(event: &Event) -> bool {
    match event {
        Event::Start(tag) => matches!(
            tag,
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
        ),
        Event::End(_) | Event::Rule | Event::Html(_) => false,
        _ => true,
    }
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> (Event<'a>, Range<usize>) {
        self.at += 1;
        self.events[self.at - 1].clone()
    }

    fn at_end(&self) -> bool {
        matches!(self.events.get(self.at), None | Some((Event::End(_), _)))
    }

    /// Pass over everything up to and including the end of the current block.
    fn skip(&mut self) {
        let mut depth = 1;
        while depth > 0 && self.at < self.events.len() {
            match self.next().0 {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
        }
    }

    fn trim(&self, range: Range<usize>) -> Range<usize> {
        let text = self.source[range.clone()].trim_end_matches([' ', '\t', '\n']);
        range.start..range.start + text.len()
    }

    /// Where the text of the line that starts at `line` begins, inside all
    /// quotes and items. The second value is whether they are all there.
    fn inside(&self, line: usize) -> (usize, bool) {
        let source = self.source;
        let mut at = line;
        for around in &self.around {
            if around.first_line == line {
                at = around.content;
                continue;
            }
            let rest = source[at..].split('\n').next().unwrap_or_default();
            let spaces = rest.bytes().take_while(|b| *b == b' ').count();
            match around.width {
                Some(width) if spaces >= width => at += width,
                Some(_) if spaces == rest.len() => return (at + spaces, true),
                Some(_) => return (at + spaces, false),
                None if spaces < 4 && rest[spaces..].starts_with('>') => {
                    at += spaces + 1;
                    at += usize::from(source[at..].starts_with(' '));
                }
                None => return (at, false),
            }
        }
        (at, true)
    }

    /// The source without the marks of the quotes and items around it, and
    /// whether that is all that is missing.
    fn text_of(&self, range: Range<usize>) -> (String, bool) {
        let mut out = String::new();
        let mut exact = true;
        let mut at = range.start;
        for line in self.source[range].split_inclusive('\n') {
            if out.is_empty() {
                out.push_str(line);
            } else {
                let (from, whole) = self.inside(at);
                exact &= whole;
                out.push_str(&self.source[from.min(at + line.len())..at + line.len()]);
            }
            at += line.len();
        }
        (out, exact)
    }

    fn src_of(&self, range: Range<usize>) -> Option<Rc<str>> {
        let (text, exact) = self.text_of(range);
        exact.then(|| text.into())
    }

    /// One block, and where it is. `None` for something to leave out.
    fn block(&mut self) -> (Option<Node>, Range<usize>) {
        let (event, range) = self.events[self.at].clone();
        if is_inline(&event) {
            // Text right in a list item, without a paragraph around it.
            let start = self.at;
            let text = self.inline();
            let mut from = self.events[start].1.start;
            if matches!(event, Event::TaskListMarker(_)) {
                from = self.events.get(start + 1).filter(|_| start + 1 < self.at).map_or(range.end, |(_, r)| r.start);
            }
            if from > 0 && self.source.as_bytes()[from - 1] == b'\\' {
                from -= 1;
            }
            let end = self.events[self.at - 1].1.end;
            return (Some(self.paragraph(text, from..end)), from..end);
        }
        self.at += 1;
        let range = self.trim(range);
        let node = match event {
            Event::Rule => Node { src: self.src_of(range.clone()), ..Node::leaf(Kind::Rule, Inline::default()) },
            Event::Start(tag) => match self.start(tag, range.clone()) {
                Some(node) => node,
                None => return (None, range),
            },
            _ => return (None, range),
        };
        (Some(node), range)
    }

    fn paragraph(&self, text: Inline, range: Range<usize>) -> Node {
        let src = self.src_of(range.clone());
        if self.source[range.clone()].trim() == "&nbsp;" {
            return Node { src, ..Node::paragraph(Inline::default()) };
        }
        if let [run] = text.runs() {
            if run.marks.raw == Some(Raw::Math) && run.text.starts_with("$$") {
                return Node { src, ..Node::leaf(Kind::Raw(RawBlock::Math), Inline::plain(&self.text_of(range).0)) };
            }
        }
        Node { src, ..Node::paragraph(text) }
    }

    /// The block that `tag` starts, up to and including its end.
    fn start(&mut self, tag: Tag<'a>, range: Range<usize>) -> Option<Node> {
        let raw = |reader: &mut Self, kind: RawBlock| {
            reader.skip();
            Node::leaf(Kind::Raw(kind), Inline::plain(&reader.text_of(range.clone()).0))
        };
        let mut node = match tag {
            Tag::Paragraph => {
                let mut from = range.start;
                if matches!(self.events[self.at].0, Event::TaskListMarker(_)) {
                    from = self.events[self.at + 1].1.start;
                    from -= usize::from(self.source.as_bytes()[from - 1] == b'\\');
                }
                let text = self.inline();
                self.at += 1;
                return Some(self.paragraph(text, from.min(range.end)..range.end));
            }
            Tag::Heading { level, .. } => {
                let text = self.inline();
                self.at += 1;
                Node::leaf(Kind::Heading(level as u8), text)
            }
            Tag::CodeBlock(kind) => {
                let mut text = String::new();
                while let (Event::Text(piece), _) = self.next() {
                    text.push_str(&piece);
                }
                if text.ends_with('\n') {
                    text.pop();
                }
                let (info, fence) = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let symbol = self.source[range.start..].chars().next().filter(|c| "`~".contains(*c)).unwrap_or('`');
                        let len = self.source[range.start..].chars().take_while(|c| *c == symbol).count().max(3);
                        (info.to_string(), (symbol, len))
                    }
                    CodeBlockKind::Indented => (String::new(), ('`', 3)),
                };
                Node::leaf(Kind::Code { info, fence }, Inline::plain(&text))
            }
            Tag::HtmlBlock => raw(self, RawBlock::Html),
            Tag::MetadataBlock(_) => raw(self, RawBlock::FrontMatter),
            Tag::FootnoteDefinition(_) => raw(self, RawBlock::Footnote),
            Tag::BlockQuote(_) => {
                let line = self.line_start(range.start);
                let mark = range.start + self.source[range.start..].find('>').unwrap_or(0) + 1;
                let content = mark + usize::from(self.source[mark..].starts_with(' '));
                self.around.push(Around { width: None, first_line: line, content });
                let children = self.children();
                self.around.pop();
                Node::parent(Kind::Quote, children)
            }
            Tag::List(start) => {
                let children = self.children();
                self.list(start, children, range.clone())
            }
            Tag::Item => self.item(range.clone()),
            Tag::Table(aligns) => self.table(&aligns, range.clone()),
            _ => {
                self.skip();
                return None;
            }
        };
        node.src = self.src_of(range);
        if matches!(node.kind, Kind::Item { .. }) {
            // Written again with its list, so that numbers can change.
            node.src = None;
        }
        Some(node)
    }

    fn line_start(&self, at: usize) -> usize {
        self.source[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn children(&mut self) -> Vec<Rc<Node>> {
        let mut children: Vec<Rc<Node>> = Vec::new();
        let mut end = None;
        while !self.at_end() {
            let (node, range) = self.block();
            let Some(mut node) = node else { continue };
            if let Some(end) = end {
                let breaks = self.source.get(end..range.start).unwrap_or_default().matches('\n').count();
                node.lead = Some("\n".repeat(breaks.max(1)).into());
            }
            node.nth = children.len() + 1;
            end = Some(range.end);
            children.push(Rc::new(node));
        }
        self.at += 1;
        if children.is_empty() {
            children.push(Rc::new(Node::paragraph(Inline::default())));
        }
        children
    }

    fn list(&self, start: Option<u64>, children: Vec<Rc<Node>>, range: Range<usize>) -> Node {
        let source = self.source[range].trim_start();
        let digits = source.bytes().take_while(u8::is_ascii_digit).count();
        let marker = source[digits..].chars().next().unwrap_or('-');
        let loose = |node: &Rc<Node>| node.lead.as_ref().is_some_and(|lead| lead.len() > 1);
        // The number of the second item, if it starts a line of its own.
        let second = children.get(1).filter(|_| start.is_some()).and_then(|_| {
            source.lines().skip(1).find_map(|line| {
                let line = line.trim_start_matches([' ', '>']);
                let digits = line.bytes().take_while(u8::is_ascii_digit).count();
                line[digits..].starts_with(marker).then(|| line[..digits].parse::<u64>().ok()).flatten()
            })
        });
        let kind = Kind::List {
            start,
            marker,
            same_number: second.is_some() && second == start,
            tight: !children.iter().any(loose),
        };
        Node::parent(kind, children)
    }

    fn item(&mut self, range: Range<usize>) -> Node {
        let source = self.source;
        let line = self.line_start(range.start);
        let digits = source[range.start..].bytes().take_while(u8::is_ascii_digit).count();
        let marker_end = range.start + digits + 1;
        let rest = source.get(marker_end..).unwrap_or_default().split('\n').next().unwrap_or_default();
        let space = rest.bytes().take_while(|b| *b == b' ').count();
        let space = if space == rest.len() || space > 4 { 1 } else { space.max(1) };
        let content = (marker_end + space).min(source.len());
        let (from, _) = self.inside(line);
        self.around.push(Around { width: Some(content.saturating_sub(from)), first_line: line, content });
        let task = self.events[self.at..].iter().take(2).find_map(|(event, _)| match event {
            Event::TaskListMarker(done) => Some(*done),
            _ => None,
        });
        // Only this item's own.
        let own = match &self.events[self.at].0 {
            Event::TaskListMarker(_) | Event::Start(Tag::Paragraph) => task,
            _ => None,
        };
        let mut children = self.children();
        self.around.pop();
        if children[0].kind != Kind::Paragraph {
            children.insert(0, Rc::new(Node::paragraph(Inline::default())));
        }
        Node::parent(Kind::Item { task: own, space }, children)
    }

    fn table(&mut self, aligns: &[Alignment], range: Range<usize>) -> Node {
        let aligns = aligns
            .iter()
            .map(|align| match align {
                Alignment::None => Align::None,
                Alignment::Left => Align::Left,
                Alignment::Center => Align::Center,
                Alignment::Right => Align::Right,
            })
            .collect();
        let mut rows = Vec::new();
        while !self.at_end() {
            let (_, row) = self.next();
            let mut cells = Vec::new();
            while !self.at_end() {
                self.at += 1;
                let text = self.inline();
                self.at += 1;
                cells.push(Rc::new(Node::leaf(Kind::Cell, text)));
            }
            self.at += 1;
            let src = Some(self.source[self.trim(row)].into());
            rows.push(Rc::new(Node { src, ..Node::parent(Kind::Row, cells) }));
        }
        self.at += 1;
        let (text, _) = self.text_of(range);
        let pipes = |line: &str| {
            let line = line.trim_end();
            line.char_indices().filter(|(i, c)| *c == '|' && !line[..*i].ends_with('\\')).map(|(i, _)| line[..i].chars().count()).collect::<Vec<_>>()
        };
        let first = text.lines().next().map(pipes);
        let even = text.lines().all(|line| Some(pipes(line)) == first);
        let divider = text.lines().nth(1).map(|line| line.trim().into());
        Node::parent(Kind::Table { aligns, even, divider }, rows)
    }

    /// Text with formatting, up to the end of its block.
    fn inline(&mut self) -> Inline {
        let source = self.source;
        let mut runs: Vec<Run> = Vec::new();
        let mut stack: Vec<Marks> = vec![Marks::default()];
        // Links that are open: the number of runs before them.
        let mut links: Vec<(usize, Rc<Link>, LinkType)> = Vec::new();
        // What of the source has been dealt with.
        let mut done = self.events.get(self.at).map_or(0, |(_, range)| range.start.saturating_sub(1));
        while let Some((event, range)) = self.events.get(self.at).cloned() {
            let closes = matches!(event, Event::End(_)) && stack.len() > 1;
            if !closes && !is_inline(&event) {
                break;
            }
            self.at += 1;
            let marks = stack.last().cloned().unwrap_or_default();
            let piece = &source[range.clone()];
            let raw = |kind: Raw, text: &str| Run { text: text.into(), marks: Marks { raw: Some(kind), ..marks.clone() } };
            let mut end = range.end;
            match event {
                Event::Text(text) => {
                    let entity = piece.starts_with('&') && *text != *piece;
                    if entity && ["&lt;", "&gt;", "&amp;", "&quot;"].contains(&piece) {
                        runs.push(Run { text: text.into(), marks: Marks { escape: Escape::Entity, ..marks } });
                    } else if entity {
                        runs.push(raw(Raw::Entity, piece));
                    } else {
                        let escaped = range.start > done
                            && source.as_bytes()[range.start - 1] == b'\\'
                            && text.starts_with(|c: char| c.is_ascii_punctuation());
                        let (first, rest) = text.split_at(usize::from(escaped));
                        runs.push(Run { text: first.into(), marks: Marks { escape: Escape::Backslash, ..marks.clone() } });
                        runs.push(Run { text: rest.into(), marks });
                    }
                }
                Event::Code(text) => runs.push(Run { text: text.into(), marks: Marks { code: true, ..marks } }),
                Event::InlineMath(_) | Event::DisplayMath(_) => runs.push(raw(Raw::Math, &self.text_of(range).0)),
                Event::InlineHtml(_) => runs.push(raw(Raw::Html, &self.text_of(range).0)),
                Event::FootnoteReference(_) => runs.push(raw(Raw::Footnote, piece)),
                Event::SoftBreak => runs.push(Run { text: "\n".into(), marks }),
                Event::HardBreak => {
                    let escape = if piece.starts_with('\\') { Escape::Backslash } else { Escape::None };
                    runs.push(Run { text: BREAK.into(), marks: Marks { escape, ..marks } });
                }
                Event::Start(tag) => {
                    let symbol = piece.chars().next();
                    let mut inner = marks.clone();
                    end = range.start + 1;
                    match tag {
                        Tag::Strong => {
                            inner.strong = symbol;
                            end += 1;
                        }
                        Tag::Emphasis => inner.emphasis = symbol,
                        Tag::Strikethrough => {
                            let len = if piece.starts_with("~~") { 2 } else { 1 };
                            inner.strike = Some(len);
                            end = range.start + usize::from(len);
                        }
                        Tag::Link { link_type, dest_url, title, .. } if !matches!(link_type, LinkType::WikiLink { .. }) => {
                            let style = LinkStyle::Inline(None);
                            let link = Rc::new(Link { url: dest_url.into(), title: title.into(), style });
                            inner.link = Some(link.clone());
                            links.push((runs.len(), link, link_type));
                        }
                        other => {
                            let kind = if matches!(other, Tag::Link { .. }) { Raw::Wikilink } else { Raw::Image };
                            runs.push(raw(kind, &self.text_of(range.clone()).0));
                            self.skip();
                            done = range.end;
                            continue;
                        }
                    }
                    stack.push(inner);
                }
                Event::End(tag) => {
                    stack.pop();
                    if matches!(tag, pulldown_cmark::TagEnd::Link) {
                        let Some((first, link, kind)) = links.pop() else { continue };
                        // The reader leaves out the end of `[text][]`.
                        let collapsed = matches!(kind, LinkType::Collapsed | LinkType::CollapsedUnknown);
                        if collapsed && source[..range.end].ends_with(']') && source[range.end..].starts_with("[]") {
                            end += 2;
                        }
                        if first == runs.len() {
                            // A link without text would not be there at all.
                            let outer = stack.last().cloned().unwrap_or_default();
                            runs.push(Run { text: piece.into(), marks: Marks { raw: Some(Raw::Html), ..outer } });
                        }
                        let rest = source.get(done..end).unwrap_or_default();
                        let style = match kind {
                            LinkType::Autolink | LinkType::Email => LinkStyle::Angle,
                            LinkType::Inline => LinkStyle::Inline(Some(self.text_of(done..range.end).0.into())),
                            _ => LinkStyle::Reference(rest.into()),
                        };
                        let new = Rc::new(Link { style, ..(*link).clone() });
                        for run in &mut runs[first..] {
                            if run.marks.link.as_ref().is_some_and(|other| Rc::ptr_eq(other, &link)) {
                                run.marks.link = Some(new.clone());
                            }
                        }
                    }
                }
                _ => {}
            }
            done = end;
        }
        // Raw pieces keep apart, but an escaped character is ordinary text.
        Inline::new(runs)
    }
}
