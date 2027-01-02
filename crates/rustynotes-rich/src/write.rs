//! Writing the tree back as markdown.
//!
//! Text is written with as little escaping as possible. To be sure that it
//! comes back the same, it is read again right away; only if that gives
//! something else, more is escaped.

use std::rc::Rc;

use crate::inline::{Escape, Inline, Link, LinkStyle, Marks, Place, Raw, Run, BREAK};
use crate::node::{Align, Kind, Node, RawBlock};
use crate::read::{read, Definitions};

/// More special characters than this in one paragraph all stay escaped,
/// rather than finding out which of them need it.
const MAX_TRIES: usize = 48;

pub struct Writer<'a> {
    pub definitions: &'a Definitions,
}

fn is_blank_line(line: &str) -> bool {
    line.trim_matches([' ', '\t']).is_empty()
}

/// Whether a blank line comes right after the block before `lead`.
fn has_blank_line(lead: &str) -> bool {
    let mut lines = lead.split('\n');
    lines.next().is_some_and(is_blank_line) && lines.next().is_some_and(is_blank_line) && lines.next().is_some()
}

/// Whether the source starts further right than its line.
fn is_indented(node: &Node) -> bool {
    let space = [' ', '\t'];
    node.lead.as_ref().is_some_and(|lead| lead.ends_with(space)) || node.src.as_ref().is_some_and(|src| src.starts_with(space))
}

/// Whether `node` can be on the line right after `before`.
fn can_touch(before: &Node, node: &Node) -> bool {
    if before.src.is_some() && node.src.is_some() && before.nth > 0 && before.nth + 1 == node.nth {
        return true;
    }
    if before.writes_nothing() || node.writes_nothing() || matches!(node.kind, Kind::Code { .. }) && is_indented(node) {
        return false;
    }
    let interrupts = match &node.kind {
        Kind::Heading(_) => node.src.as_ref().is_none_or(|src| src.starts_with('#')),
        Kind::Code { .. } | Kind::Quote => true,
        Kind::List { start, .. } => {
            let first = &node.children[0].children[0];
            // A break alone is written as nothing.
            let is_empty = first.writes_nothing() || (first.kind == Kind::Paragraph && first.text.text().trim().is_empty());
            start.is_none_or(|n| n == 1) && !is_empty
        }
        _ => false,
    };
    match before.kind {
        Kind::Heading(_) | Kind::Code { .. } | Kind::Rule | Kind::Raw(RawBlock::FrontMatter) => true,
        Kind::Paragraph | Kind::Table { .. } => interrupts,
        Kind::List { .. } => interrupts && !matches!(node.kind, Kind::List { .. }),
        Kind::Quote => interrupts && node.kind != Kind::Quote,
        _ => false,
    }
}

/// Put `first` before the first line of `text`, and `rest` before the others.
fn prefix(text: &str, first: &str, rest: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mark = if i == 0 { first } else { rest };
        out.push_str(if line.is_empty() { mark.trim_end() } else { mark });
        out.push_str(line);
    }
    out
}

/// How a list is marked, for telling neighbouring lists apart.
fn list_marker(node: &Node) -> Option<(bool, char)> {
    match node.kind {
        Kind::List { start, marker, .. } => Some((start.is_some(), marker)),
        _ => None,
    }
}

fn other_marker(marker: char) -> char {
    match marker {
        '-' => '*',
        '.' => ')',
        ')' => '.',
        _ => '-',
    }
}

impl Writer<'_> {
    pub fn note(&self, root: &Node, head: &str, tail: &str) -> String {
        // Blank paragraphs at the end are only there to write in.
        let count = root.children.iter().rposition(|node| !node.writes_nothing() || node.src.is_some()).map_or(0, |i| i + 1);
        // Nor are new ones at the start, before anything is written in them.
        let start = root.children[..count].iter().take_while(|node| node.writes_nothing() && node.src.is_none()).count();
        let blocks = &root.children[start..count];
        let mut out = String::new();
        if start < count {
            out.push_str(head);
            self.blocks(blocks, true, &mut out);
        }
        let empty = out.trim().is_empty();
        if empty && start == count {
            out.clear();
        } else if tail.trim().is_empty() || has_blank_line(tail) {
            out.push_str(tail);
        } else {
            out.push_str("\n\n");
            out.push_str(tail.trim_start());
        }
        // Definitions are not shown, so taking out what is around them must
        // not take them along.
        let lost: Vec<&str> =
            self.definitions.sources.iter().filter(|source| !out.contains(source.as_str())).map(String::as_str).collect();
        if !lost.is_empty() {
            let kept = out.trim_end().len();
            out.truncate(kept);
            if kept > 0 {
                out.push_str("\n\n");
            }
            out.push_str(&lost.join("\n"));
            out.push('\n');
        }
        out
    }

    /// Blocks one after the other, with what is between them.
    fn blocks(&self, blocks: &[Rc<Node>], top: bool, out: &mut String) {
        let mut before: Option<&Node> = None;
        // The last list, if nothing but blank paragraphs came after it, and
        // how it was marked.
        let mut list: Option<(bool, char)> = None;
        for (i, node) in blocks.iter().enumerate() {
            let next_is_list = blocks.get(i + 1).is_some_and(|next| list_marker(next).is_some());
            // Only the note itself has a way to write blank paragraphs.
            if !top && node.writes_nothing() && blocks.len() > 1 && !(i == 0 && next_is_list) {
                continue;
            }
            let mut lead = node.lead.as_deref();
            let mut again = false;
            if let Some(before) = before {
                // An item ends at a second blank line before anything is in it.
                let opens = !top && i == 1 && before.writes_nothing();
                let fits = !opens && lead.is_some_and(|lead| has_blank_line(lead) || lead.trim_matches([' ', '\t']) == "\n" && can_touch(before, node));
                if !fits {
                    again = is_indented(node);
                    let joins = !top && list_marker(node).is_some() && before.kind == Kind::Paragraph
                        && (before.writes_nothing() || can_touch(before, node));
                    lead = Some(if joins { "\n" } else { "\n\n" });
                }
                if is_indented(node) && (node.src.is_none() || list.is_some() && before.src.is_none()) {
                    again = true;
                }
            } else {
                again = is_indented(node) && (node.nth != 1 || !top);
                lead = lead.map(str::trim_start).filter(|lead| !lead.is_empty());
            }
            let lead = lead.unwrap_or_default();
            out.push_str(if again { lead.trim_end_matches([' ', '\t']) } else { lead });

            let mut marker = list_marker(node);
            // The same marker would carry on the list before.
            let clash = marker.is_some() && marker == list;
            if let Some((_, symbol)) = marker.as_mut().filter(|_| clash) {
                *symbol = other_marker(*symbol);
            }
            match &node.src {
                Some(src) if !again && !clash => out.push_str(src),
                _ => out.push_str(&self.block(node, marker.map(|(_, symbol)| symbol), !top)),
            }
            if !node.writes_nothing() {
                list = marker;
            }
            before = Some(node);
        }
    }

    fn block(&self, node: &Node, marker: Option<char>, nested: bool) -> String {
        match &node.kind {
            Kind::Paragraph => self.inline(&node.text, Place::Paragraph).to_string(),
            Kind::Heading(level) => {
                let hashes = "#".repeat(usize::from(*level));
                format!("{hashes} {}", self.inline(&node.text, Place::Heading)).trim_end().to_owned()
            }
            // In a list, dashes could be a marker.
            Kind::Rule => if nested { "___" } else { "---" }.to_owned(),
            Kind::Code { info, fence: (symbol, len) } => {
                let code = node.text.text();
                let symbol = if info.contains('`') { '~' } else { *symbol };
                let longest = code.split(|c| c != symbol).map(str::len).max().unwrap_or(0);
                let fence = symbol.to_string().repeat((*len).max(longest + 1));
                let end = if code.is_empty() { "" } else { "\n" };
                format!("{fence}{info}\n{code}{end}{fence}")
            }
            Kind::Raw(_) => node.text.text(),
            Kind::Quote => prefix(&self.nested(&node.children), "> ", "> "),
            Kind::List { start, marker: own, same_number, tight } => {
                let symbol = marker.unwrap_or(*own);
                let mut out = String::new();
                for (i, item) in node.children.iter().enumerate() {
                    if i > 0 {
                        out.push_str(item.lead.as_deref().unwrap_or(if *tight { "\n" } else { "\n\n" }));
                    }
                    let number = start.map(|n| if *same_number { n } else { n + i as u64 });
                    out.push_str(&self.item(item, number, symbol));
                }
                out
            }
            Kind::Table { aligns, even, divider } => self.table(node, aligns, *even, divider.as_deref()),
            // These are written by what they are in.
            Kind::Root | Kind::Item { .. } | Kind::Row | Kind::Cell => String::new(),
        }
    }

    fn nested(&self, blocks: &[Rc<Node>]) -> String {
        let mut out = String::new();
        self.blocks(blocks, false, &mut out);
        out
    }

    fn item(&self, node: &Node, number: Option<u64>, symbol: char) -> String {
        let Kind::Item { task, space } = node.kind else { return String::new() };
        let marker = format!("{}{symbol}{}", number.map_or(String::new(), |n| n.to_string()), " ".repeat(space));
        let task_box = match task {
            Some(true) => "[x] ",
            Some(false) => "[ ] ",
            None => "",
        };
        let mut body = self.nested(&node.children);
        // Only text can be on the line of the box.
        if task.is_some() && node.children.len() > 1 && node.children[0].writes_nothing() {
            body = format!("\n{}", self.nested(&node.children[1..]));
        }
        // Text that would make this a task.
        if task.is_none() && ["[ ]", "[x]", "[X]"].iter().any(|b| body.strip_prefix(b).is_some_and(|rest| !rest.starts_with(|c: char| !c.is_whitespace()))) {
            body.insert(0, '\\');
        }
        prefix(&body, &format!("{marker}{task_box}"), &" ".repeat(marker.len()))
    }

    fn table(&self, node: &Node, aligns: &[Align], even: bool, divider: Option<&str>) -> String {
        let rows: Vec<Vec<Rc<str>>> = node
            .children
            .iter()
            .map(|row| {
                let mut cells: Vec<Rc<str>> = row.children.iter().map(|cell| self.inline(&cell.text, Place::Cell)).collect();
                cells.resize(aligns.len(), "".into());
                cells
            })
            .collect();
        let width = |column: usize| rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0).max(3);
        let widths: Vec<usize> = (0..aligns.len()).map(|column| if even { width(column) } else { 0 }).collect();
        let mut lines: Vec<String> = Vec::new();
        for (row, cells) in node.children.iter().zip(&rows) {
            match &row.src {
                Some(src) if !even => lines.push(src.to_string()),
                _ => {
                    let cells: Vec<String> = cells
                        .iter()
                        .zip(&widths)
                        .map(|(cell, width)| format!(" {cell}{} ", " ".repeat(width.saturating_sub(cell.chars().count()))))
                        .collect();
                    lines.push(format!("|{}|", cells.join("|")));
                }
            }
        }
        let new_divider = || {
            let cells = aligns.iter().zip(&widths).map(|(align, width)| {
                let dashes = |less: usize| "-".repeat((*width).max(3) - less);
                match align {
                    Align::None => format!(" {} ", dashes(0)),
                    Align::Left => format!(" :{} ", dashes(1)),
                    Align::Center => format!(" :{}: ", dashes(2)),
                    Align::Right => format!(" {}: ", dashes(1)),
                }
            });
            format!("|{}|", cells.collect::<Vec<_>>().join("|"))
        };
        let line = divider.filter(|_| !even).map_or_else(new_divider, str::to_owned);
        lines.insert(1.min(lines.len()), line);
        lines.join("\n")
    }

    // ---- Text ----

    pub(crate) fn inline(&self, inline: &Inline, place: Place) -> Rc<str> {
        if let Some((_, written)) = inline.written.borrow().as_ref().filter(|(at, _)| *at == place) {
            return written.clone();
        }
        let written: Rc<str> = self.find(&tidy(inline, place), place).into();
        *inline.written.borrow_mut() = Some((place, written.clone()));
        written
    }

    /// The markdown with the least escaping that reads back as `text`.
    fn find(&self, text: &[Letter], place: Place) -> String {
        let traps = preview_traps(text, place);
        let mut special = specials(text, place);
        special.extend(&traps);
        special.sort_unstable();
        special.dedup();
        let has = |test: &dyn Fn(&Marks) -> bool| text.iter().any(|(_, marks)| test(marks));
        let emphasis = has(&|marks| marks.strong.is_some() || marks.emphasis.is_some() || marks.strike.is_some());
        let references = has(&|marks| marks.link.as_ref().is_some_and(|link| matches!(link.style, LinkStyle::Reference(_))));
        for shrink in 0..=usize::from(emphasis) {
            for inline_links in 0..=usize::from(references) {
                for symbols in if emphasis { &["", "_*", "*_"][..] } else { &[""] } {
                    let style = Style { shrink: shrink > 0, inline_links: inline_links > 0, symbols };
                    let text = trimmed(text, &style);
                    let text = text.as_slice();
                    let reads_back = |escape: &[usize]| {
                        let written = emit(text, place, &style, escape);
                        self.reads_as(&written, text, place).then_some(written)
                    };
                    if let Some(written) = reads_back(&traps) {
                        return written;
                    }
                    let mut escape = special.clone();
                    let Some(mut best) = reads_back(&escape) else { continue };
                    if special.len() <= MAX_TRIES {
                        for at in special.iter().rev().filter(|at| !traps.contains(at)) {
                            let less: Vec<usize> = escape.iter().copied().filter(|other| other != at).collect();
                            if let Some(written) = reads_back(&less) {
                                (escape, best) = (less, written);
                            }
                        }
                    }
                    return best;
                }
            }
        }
        // Better to lose the formatting than the text, and then what is not
        // text, such as a tag that would start a block of HTML here.
        let plain = |raw: bool| -> String {
            let plain = |marks: &Marks| Marks { raw: marks.raw.filter(|_| raw), escape: marks.escape, ..Marks::default() };
            // Spaces that were in code are at the ends of lines now.
            let runs = text.iter().map(|(c, marks)| Run { text: c.to_string(), marks: plain(marks) });
            let text = tidy(&Inline::new(runs), place);
            let mut escape = specials(&text, place);
            escape.extend(preview_traps(&text, place));
            escape.sort_unstable();
            escape.dedup();
            let written = emit(&text, place, &Style::default(), &escape);
            if raw && !self.reads_as(&written, &text, place) { String::new() } else { written }
        };
        let kept = plain(true);
        if kept.is_empty() { plain(false) } else { kept }
    }

    fn reads_as(&self, written: &str, text: &[Letter], place: Place) -> bool {
        let (note, wanted) = match place {
            Place::Paragraph => (written.to_owned(), Kind::Paragraph),
            Place::Heading => (format!("# {written}"), Kind::Heading(1)),
            Place::Cell => (format!("|{written}|\n|-|"), Kind::Cell),
        };
        let root = read(&note, Some(self.definitions)).root;
        let mut found = root;
        while !found.kind.is_leaf() {
            match found.children.as_slice() {
                [] => return text.is_empty(),
                [only] => found = (**only).clone(),
                _ => return false,
            }
        }
        if found.kind == Kind::Raw(RawBlock::Math) {
            let raw = Marks { raw: Some(Raw::Math), ..Marks::default() };
            found = Node::paragraph(Inline::styled(&found.text.text(), raw));
        }
        found.kind == wanted && {
            let found = tidy(&found.text, place);
            found.len() == text.len()
                && found.iter().zip(text).all(|((a, x), (b, y))| {
                    let space = |marks: &Marks| Marks { strong: None, emphasis: None, strike: None, ..marks.clone() };
                    a == b && (x.same_look(y) || a.is_whitespace() && space(x).same_look(&space(y)))
                })
        }
    }
}

/// One character and its formatting.
type Letter = (char, Rc<Marks>);

fn is_space(letter: &Letter) -> bool {
    matches!(letter.0, ' ' | '\t' | '\n' | BREAK) && !letter.1.code && letter.1.raw.is_none()
}

fn is_line_end(letter: &Letter) -> bool {
    is_space(letter) && matches!(letter.0, '\n' | BREAK)
}

/// The text without what markdown has no way to write: spaces at the ends of
/// lines, and blank lines.
fn tidy(inline: &Inline, place: Place) -> Vec<Letter> {
    let mut out: Vec<Letter> = Vec::new();
    let drop_spaces = |out: &mut Vec<Letter>, all: bool| {
        while out.last().is_some_and(|last| is_space(last) && (all || !is_line_end(last))) {
            out.pop();
        }
    };
    for run in inline.runs() {
        let marks = Rc::new(run.marks.clone());
        for c in run.text.chars() {
            let mut letter = (c, marks.clone());
            if place != Place::Paragraph && matches!(c, '\n' | BREAK) {
                letter.0 = ' ';
            }
            if is_line_end(&letter) {
                drop_spaces(&mut out, false);
                // A wrapped line adds nothing next to another line break.
                if letter.0 == '\n' && out.last().is_none_or(is_line_end) {
                    continue;
                }
                if letter.0 == BREAK && out.last().is_some_and(|last| last.0 == '\n' && is_line_end(last)) {
                    out.pop();
                }
            } else if is_space(&letter) && out.last().is_none_or(is_line_end) {
                continue;
            }
            out.push(letter);
        }
    }
    drop_spaces(&mut out, true);
    out
}

/// Where a character could be taken for markdown.
fn specials(text: &[Letter], place: Place) -> Vec<usize> {
    let mut out = Vec::new();
    let mut line = 0;
    for (i, letter) in text.iter().enumerate() {
        let (c, marks) = letter;
        if is_line_end(letter) {
            line = i + 1;
            continue;
        }
        if marks.code || marks.raw.is_some() || marks.escape != Escape::None {
            continue;
        }
        let starts = i == line && "#+-=>:".contains(*c);
        let number = matches!(c, '.' | ')') && i > line && text[line..i].iter().all(|(c, _)| c.is_ascii_digit());
        let closes = *c == '#' && place == Place::Heading && text[i..].iter().all(|(c, _)| *c == '#');
        if starts || number || closes || "\\`*_[]<&$~|".contains(*c) {
            out.push(i);
        }
    }
    out
}

/// Where Preview, which reads markdown in another way, would see formatting
/// that is not there. These are always escaped.
fn preview_traps(text: &[Letter], place: Place) -> Vec<usize> {
    let is_plain = |i: usize| !text[i].1.code && text[i].1.raw.is_none() && text[i].1.escape == Escape::None;
    let mut out = Vec::new();
    // `: ` at the start of a line explains the word on the line above it.
    for i in 0..text.len() {
        let starts = i == 0 || is_line_end(&text[i - 1]);
        let is_followed = text.get(i + 1).is_some_and(|(c, _)| [' ', '\t'].contains(c));
        if place == Place::Paragraph && starts && is_followed && text[i].0 == ':' && is_plain(i) {
            out.push(i);
        }
    }
    // `~` strikes out, also in the middle of a word.
    let mut openers: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let len = text[i..].iter().take_while(|(c, _)| *c == '~').count();
        if len == 0 {
            i += 1;
            continue;
        }
        let (before, after) = (i.checked_sub(1).map(|i| text[i].0), text.get(i + len).map(|(c, _)| *c));
        let is_space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let is_edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let opens = !is_space(after) && (!is_edge(after) || is_edge(before));
        let closes = !is_space(before) && (!is_edge(before) || is_edge(after));
        if len <= 2 && (i..i + len).all(is_plain) {
            let opener = openers.iter().rposition(|(_, other)| closes && *other == len);
            if let Some(opener) = opener {
                let (at, len) = openers[opener];
                out.extend(at..at + len);
                openers.truncate(opener);
            }
            if opens {
                openers.push((i, len));
            }
        }
        i += len;
    }
    out.sort_unstable();
    out
}

#[derive(Default)]
struct Style<'a> {
    /// Leave punctuation at the edges out of bold and italic, where markdown
    /// does not see it otherwise.
    shrink: bool,
    /// Write all links with their address.
    inline_links: bool,
    /// The characters for italic and bold, or nothing for the ones in the file.
    symbols: &'a str,
}

/// Something that goes around text.
#[derive(Clone, PartialEq)]
enum Wrap {
    Strong(char),
    Emphasis(char),
    Strike(u8),
    Link(Rc<Link>),
}

fn wraps(marks: &Marks) -> Vec<Wrap> {
    let link = marks.link.clone().map(Wrap::Link);
    let strong = marks.strong.map(Wrap::Strong);
    let emphasis = marks.emphasis.map(Wrap::Emphasis);
    let strike = marks.strike.map(Wrap::Strike);
    [strong, emphasis, strike, link].into_iter().flatten().collect()
}

/// Take a format off the edges of where it is, as long as `test` holds.
fn trim_marks(text: &mut [Letter], has: fn(&Marks) -> bool, clear: fn(&mut Marks), test: impl Fn(&Letter) -> bool) {
    let mut from = 0;
    while from < text.len() {
        if !has(&text[from].1) {
            from += 1;
            continue;
        }
        let end = (from..text.len()).find(|i| !has(&text[*i].1)).unwrap_or(text.len());
        let start = (from..end).find(|i| !test(&text[*i])).unwrap_or(end);
        let last = (start..end).rev().find(|i| !test(&text[*i])).map_or(end, |i| i + 1);
        for letter in (from..start).chain(last.max(start)..end) {
            clear(Rc::make_mut(&mut text[letter].1));
        }
        from = end;
    }
}

/// The text with formatting only where markdown can put it.
fn trimmed(text: &[Letter], style: &Style) -> Vec<Letter> {
    let mut text = text.to_vec();
    let trims = |letter: &Letter| {
        let plain = !letter.1.code && letter.1.raw.is_none() && letter.1.link.is_none();
        is_space(letter) || style.shrink && plain && !letter.0.is_alphanumeric()
    };
    trim_marks(&mut text, |m| m.strong.is_some(), |m| m.strong = None, trims);
    trim_marks(&mut text, |m| m.emphasis.is_some(), |m| m.emphasis = None, trims);
    trim_marks(&mut text, |m| m.strike.is_some(), |m| m.strike = None, trims);
    let mut symbols = style.symbols.chars();
    if let (Some(emphasis), Some(strong)) = (symbols.next(), symbols.next()) {
        for (_, marks) in &mut text {
            let marks = Rc::make_mut(marks);
            marks.emphasis = marks.emphasis.map(|_| emphasis);
            marks.strong = marks.strong.map(|_| strong);
        }
    }

    text
}

fn emit(text: &[Letter], place: Place, style: &Style, escape: &[usize]) -> String {
    let mut out = String::new();
    // What is open, and where its text starts in `out`.
    let mut open: Vec<Wrap> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let marks = text[i].1.clone();
        let end = (i..text.len()).find(|j| *text[*j].1 != *marks).unwrap_or(text.len());
        let wanted = wraps(&marks);
        while open.iter().any(|wrap| !wanted.contains(wrap)) {
            let wrap = open.pop().expect("not empty");
            close(&mut out, &wrap, style);
        }
        // What goes on for longest goes on the outside.
        let mut new: Vec<(usize, Wrap)> = wanted
            .into_iter()
            .filter(|wrap| !open.contains(wrap))
            .map(|wrap| {
                let reach = (i..text.len()).find(|j| !wraps(&text[*j].1).contains(&wrap)).unwrap_or(text.len());
                (reach, wrap)
            })
            .collect();
        new.sort_by_key(|(reach, _)| std::cmp::Reverse(*reach));
        for (_, wrap) in new {
            match &wrap {
                Wrap::Strong(symbol) => out.extend([symbol, symbol]),
                Wrap::Emphasis(symbol) => out.push(*symbol),
                Wrap::Strike(count) => out.push_str(&"~".repeat(usize::from(*count))),
                Wrap::Link(link) => out.push(if link.style == LinkStyle::Angle && is_whole(text, i, link) { '<' } else { '[' }),
            }
            open.push(wrap);
        }
        let angle = marks.link.as_ref().is_some_and(|link| link.style == LinkStyle::Angle && out.ends_with('<') && is_whole(text, i, link));
        let run: String = text[i..end].iter().map(|(c, _)| c).collect();
        if angle {
            // Nothing in it can be escaped, and it closes itself.
            out.push_str(&run);
            out.push('>');
            open.retain(|wrap| !matches!(wrap, Wrap::Link(_)));
            // Its other formatting is still open around it.
            i = end;
            continue;
        }
        if marks.raw.is_some() || marks.code {
            let written = if marks.code && marks.raw.is_none() { code_span(&run) } else { run };
            out.push_str(&if place == Place::Cell { escape_pipes(&written) } else { written });
        } else {
            for (j, (c, _)) in text[i..end].iter().enumerate() {
                match (c, marks.escape) {
                    (&BREAK, escape) => {
                        let lonely = out.is_empty() || out.ends_with('\n');
                        out.push_str(if lonely || escape == Escape::Backslash { "\\\n" } else { "  \n" });
                    }
                    ('&', Escape::Entity) => out.push_str("&amp;"),
                    ('<', Escape::Entity) => out.push_str("&lt;"),
                    ('>', Escape::Entity) => out.push_str("&gt;"),
                    ('"', Escape::Entity) => out.push_str("&quot;"),
                    (c, by) => {
                        let needs = by == Escape::Backslash && c.is_ascii_punctuation() || *c == '|' && place == Place::Cell;
                        if needs || escape.binary_search(&(i + j)).is_ok() {
                            out.push('\\');
                        }
                        out.push(*c);
                    }
                }
            }
        }
        i = end;
    }
    while let Some(wrap) = open.pop() {
        close(&mut out, &wrap, style);
    }
    out
}

/// Whether the link at `at` still has its own address as its text.
fn is_whole(text: &[Letter], at: usize, link: &Rc<Link>) -> bool {
    let marks = &text[at].1;
    let run: String = text[at..].iter().take_while(|(_, m)| m == marks).map(|(c, _)| c).collect();
    let before = at.checked_sub(1).is_some_and(|i| text[i].1.link.as_ref() == Some(link));
    let after = text.get(at + run.chars().count()).is_some_and(|(_, m)| m.link.as_ref() == Some(link));
    !before && !after && !marks.code && (run == link.url || format!("mailto:{run}") == link.url)
}

fn close(out: &mut String, wrap: &Wrap, style: &Style) {
    match wrap {
        Wrap::Strong(symbol) => out.extend([symbol, symbol]),
        Wrap::Emphasis(symbol) => out.push(*symbol),
        Wrap::Strike(count) => out.push_str(&"~".repeat(usize::from(*count))),
        Wrap::Link(link) => match &link.style {
            LinkStyle::Inline(Some(tail)) => out.push_str(tail),
            LinkStyle::Reference(tail) if !style.inline_links => out.push_str(tail),
            _ => {
                let plain = !link.url.is_empty() && !link.url.contains(|c: char| c.is_whitespace() || "()<>\\".contains(c));
                let url = if plain { link.url.clone() } else { format!("<{}>", link.url.replace('\\', "\\\\").replace('<', "\\<").replace('>', "\\>")) };
                let title = match link.title.as_str() {
                    "" => String::new(),
                    title => format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")),
                };
                out.push_str(&format!("]({url}{title})"));
            }
        },
    }
}

/// A code span with more backticks around it than there are inside.
fn code_span(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let spaced = text.starts_with(' ') && text.ends_with(' ') && !text.trim_matches(' ').is_empty();
    let pad = if longest > 0 || spaced { " " } else { "" };
    format!("{fence}{pad}{text}{pad}{fence}")
}

fn escape_pipes(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c == '|' && !out.ends_with('\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
