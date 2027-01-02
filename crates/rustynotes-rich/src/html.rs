//! The tree as HTML: for the page, where each block with text has a
//! `data-leaf` attribute, and for the clipboard.
//!
//! The page compares this with what it shows, so it has to be written just
//! like browsers write HTML.

use std::fmt::Write;
use std::rc::Rc;

use crate::alerts::Alert;
use crate::inline::{Inline, Marks, Raw, BREAK};
use crate::node::{Align, Kind, Node, RawBlock};
use crate::paste::Slice;

/// A coloured piece of code: how many bytes, and its class.
pub type Colour = (usize, String);

pub fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            _ => out.push(c),
        }
    }
}

fn attribute(out: &mut String, name: &str, value: &str) {
    let value = value.replace('&', "&amp;").replace('\u{a0}', "&nbsp;").replace('"', "&quot;");
    let value = value.replace('<', "&lt;").replace('>', "&gt;");
    let _ = write!(out, " {name}=\"{value}\"");
}

/// Addresses that a link may go to.
pub fn is_safe(url: &str) -> bool {
    let scheme = url.split([':', '/', '?', '#']).next().unwrap_or_default();
    !url[scheme.len()..].starts_with(':') || ["http", "https", "mailto", "tel"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
}

/// The tag of a block, and the rest of what goes in it.
fn open_tag(node: &Node, align: Align, header: bool) -> (&'static str, String) {
    let mut rest = String::new();
    let tag = match &node.kind {
        Kind::Root => "div",
        Kind::Quote => {
            if let Some(alert) = Alert::of(node) {
                attribute(&mut rest, "class", &format!("markdown-alert markdown-alert-{}", alert.name().to_lowercase()));
            }
            "blockquote"
        }
        Kind::List { start: None, .. } => "ul",
        Kind::List { start: Some(start), .. } => {
            if *start != 1 {
                attribute(&mut rest, "start", &start.to_string());
            }
            "ol"
        }
        Kind::Item { task, .. } => {
            if task.is_some() {
                attribute(&mut rest, "class", "task");
            }
            "li"
        }
        Kind::Table { .. } => "table",
        Kind::Row => "tr",
        Kind::Paragraph => "p",
        Kind::Heading(level) => ["h1", "h2", "h3", "h4", "h5", "h6"][usize::from(level.clamp(&1, &6) - 1)],
        Kind::Code { .. } => "pre",
        Kind::Raw(kind) => {
            attribute(&mut rest, "class", "raw-block");
            attribute(&mut rest, "data-raw", kind.name());
            "pre"
        }
        Kind::Rule => "hr",
        Kind::Cell => {
            match align {
                Align::None => {}
                Align::Left => attribute(&mut rest, "align", "left"),
                Align::Center => attribute(&mut rest, "align", "center"),
                Align::Right => attribute(&mut rest, "align", "right"),
            }
            if header { "th" } else { "td" }
        }
    };
    (tag, rest)
}

/// What the element of `node` looks like without what is in it. If this
/// changes, the element has to be replaced.
pub fn shell(node: &Node) -> String {
    let (tag, rest) = open_tag(node, Align::None, false);
    let aligns = if let Kind::Table { aligns, .. } = &node.kind { format!("{aligns:?}") } else { String::new() };
    let task = if let Kind::Item { task, .. } = &node.kind { format!("{task:?}") } else { String::new() };
    format!("{tag}{rest}{aligns}{task}")
}

/// How the page shows what is in the blocks.
pub struct Look<'a> {
    /// The colours for the code in a block.
    pub colours: &'a dyn Fn(&Node) -> Vec<Colour>,
    /// What to show for a piece of markdown such as an equation, as HTML just
    /// like the browser writes it. Without one, the markdown itself shows.
    pub drawing: &'a dyn Fn(&str) -> Option<Rc<str>>,
    /// The leaf with the cursor, and where it is in there. The markdown of a
    /// piece shows while the cursor is in it.
    pub cursor: Option<(*const Node, usize)>,
}

impl Look<'_> {
    fn cursor_in(&self, node: &Node) -> Option<usize> {
        self.cursor.filter(|(leaf, _)| std::ptr::eq(*leaf, node)).map(|(_, at)| at)
    }
}

/// The markdown of a block that is drawn as a whole.
fn drawn_block(node: &Node) -> Option<String> {
    let text = || Some(node.text.text()).filter(|text| !text.trim().is_empty());
    match &node.kind {
        Kind::Raw(RawBlock::Math) => text(),
        Kind::Code { info, .. } => {
            let language = info.split([' ', ',', '{']).next().filter(|language| ["mermaid", "math"].contains(language))?;
            text().map(|text| format!("~~~~~~{language}\n{text}\n~~~~~~"))
        }
        _ => None,
    }
}

fn is_drawn(raw: Raw) -> bool {
    matches!(raw, Raw::Math | Raw::Image | Raw::Wikilink)
}

/// The pieces of a leaf that may be drawn, as markdown.
pub fn pieces(node: &Node) -> Vec<String> {
    let runs = node.text.runs().iter().filter(|run| run.marks.raw.is_some_and(is_drawn)).map(|run| run.text.clone());
    drawn_block(node).into_iter().chain(runs).collect()
}

/// Stands for the first line of an alert, which is shown in another way too.
const ALERT_MARK: usize = usize::MAX;

/// Which of the drawn pieces of a leaf a cursor at `at` is in or next to.
pub fn piece_at(node: &Node, at: usize) -> Option<usize> {
    if drawn_block(node).is_some() {
        return Some(0);
    }
    if Alert::starting(&node.text).is_some_and(|(_, len)| at <= len) {
        return Some(ALERT_MARK);
    }
    let pieces = node.text.spans().filter(|(_, run)| run.marks.raw.is_some_and(is_drawn));
    pieces.enumerate().find(|(_, (span, _))| span.start <= at && at <= span.end).map(|(index, _)| index)
}

/// `source` with `drawing` after it, of which the page shows one or both.
fn write_drawing(source: &str, drawing: &str, open: bool, out: &mut String) {
    let class = if open { "source open" } else { "source" };
    let _ = write!(
        out,
        "<span class=\"{class}\">{source}</span><span class=\"drawing\" data-drawing=\"\" contenteditable=\"false\">{drawing}</span>"
    );
}

pub fn page(node: &Node, look: &Look, out: &mut String) {
    write(node, Align::None, false, Some(look), out);
}

pub fn row(node: &Node, aligns: &[Align], header: bool, look: &Look, out: &mut String) {
    write_row(node, aligns, header, Some(look), out);
}

fn write_row(node: &Node, aligns: &[Align], header: bool, look: Option<&Look>, out: &mut String) {
    out.push_str("<tr>");
    for (cell, align) in node.children.iter().zip(aligns.iter().copied().chain(std::iter::repeat(Align::None))) {
        write(cell, align, header, look, out);
    }
    out.push_str("</tr>");
}

/// Without a `look`, for the clipboard.
fn write(node: &Node, align: Align, header: bool, look: Option<&Look>, out: &mut String) {
    let (tag, rest) = open_tag(node, align, header);
    let _ = write!(out, "<{tag}{rest}");
    if node.kind.is_leaf() && look.is_some() {
        out.push_str(" data-leaf=\"\"");
        if node.kind == Kind::Rule {
            out.push_str(" contenteditable=\"false\"");
        }
    }
    out.push('>');
    match &node.kind {
        Kind::Rule => return,
        Kind::Item { task: Some(done), .. } => {
            let checked = if *done { " checked=\"\"" } else { "" };
            let _ = write!(out, "<input type=\"checkbox\" contenteditable=\"false\"{checked}>");
        }
        Kind::Table { .. } => out.push_str("<tbody>"),
        _ => {}
    }
    if node.kind.is_leaf() {
        match look {
            Some(look) => text(node, look, out),
            None if node.kind.is_verbatim() => {
                out.push_str("<code>");
                escape_into(out, &node.text.text());
                out.push_str("</code>");
            }
            None => inline(&node.text, None, out),
        }
    }
    for (i, child) in node.children.iter().enumerate() {
        match &node.kind {
            Kind::Table { aligns, .. } => write_row(child, aligns, i == 0, look, out),
            _ => write(child, Align::None, false, look, out),
        }
    }
    if matches!(node.kind, Kind::Table { .. }) {
        out.push_str("</tbody>");
    }
    let _ = write!(out, "</{tag}>");
}

/// What is in the element of a leaf.
pub fn text(node: &Node, look: &Look, out: &mut String) {
    let drawing = drawn_block(node).and_then(|piece| (look.drawing)(&piece));
    if let Some(drawing) = drawing {
        let mut source = String::new();
        undrawn(node, look, &mut source);
        write_drawing(&source, &drawing, look.cursor_in(node).is_some(), out);
    } else {
        undrawn(node, look, out);
    }
}

fn undrawn(node: &Node, look: &Look, out: &mut String) {
    let content = node.text.text();
    if node.kind.is_verbatim() {
        let mut at = 0;
        for (len, class) in &(look.colours)(node) {
            let end = at + len;
            let Some(piece) = content.get(at..end) else { break };
            if class.is_empty() {
                escape_into(out, piece);
            } else {
                let _ = write!(out, "<span class=\"{class}\">");
                escape_into(out, piece);
                out.push_str("</span>");
            }
            at = end;
        }
        escape_into(out, &content[at..]);
    } else {
        inline(&node.text, Some((look, look.cursor_in(node))), out);
    }
    // Browsers do not show an empty last line without this.
    if content.is_empty() || content.ends_with(['\n', BREAK]) {
        out.push_str("<br>");
    }
}

fn tags(marks: &Marks, editing: bool) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(link) = &marks.link {
        let mut tag = String::from("a");
        if is_safe(&link.url) {
            attribute(&mut tag, "href", &link.url);
        }
        if !link.title.is_empty() {
            attribute(&mut tag, "title", &link.title);
        }
        out.push(tag);
    }
    for (on, tag) in [(marks.strong.is_some(), "strong"), (marks.emphasis.is_some(), "em"), (marks.strike.is_some(), "s")] {
        if on {
            out.push(tag.into());
        }
    }
    if let Some(raw) = marks.raw.filter(|_| editing) {
        out.push(format!("span class=\"raw-inline\" data-raw=\"{}\"", raw.name()));
    } else if marks.code {
        out.push("code".into());
    }
    out
}

/// `look` is with where the cursor is in this text.
fn inline(inline: &Inline, look: Option<(&Look, Option<usize>)>, out: &mut String) {
    let editing = look.is_some();
    let alert = Alert::starting(inline);
    let mut open: Vec<String> = Vec::new();
    let mut last_raw = false;
    let close = |out: &mut String, tag: String| {
        let _ = write!(out, "</{}>", tag.split(' ').next().unwrap_or_default());
    };
    for (span, run) in inline.spans() {
        if run.marks.raw == Some(Raw::Html) && !editing {
            continue; // The clipboard has no use for half a tag as text.
        }
        let wanted = tags(&run.marks, editing);
        let mut same = open.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
        if last_raw && run.marks.raw.is_some() {
            same = same.min(wanted.len() - 1);
        }
        while open.len() > same {
            let tag = open.pop().expect("not empty");
            close(out, tag);
        }
        for tag in &wanted[same..] {
            let _ = write!(out, "<{tag}>");
            open.push(tag.clone());
        }
        last_raw = run.marks.raw.is_some() && editing;
        let drawing = look.filter(|_| run.marks.raw.is_some_and(is_drawn)).and_then(|(look, _)| (look.drawing)(&run.text));
        if let Some(drawing) = drawing {
            let mut source = String::new();
            escape_into(&mut source, &run.text);
            let open = look.and_then(|(_, cursor)| cursor).is_some_and(|at| span.start <= at && at <= span.end);
            write_drawing(&source, &drawing, open, out);
            continue;
        }
        let plain = run.marks.link.is_none() && run.marks.raw.is_none() && !run.marks.code;
        let mut content = run.text.as_str();
        if let Some(((alert, len), (_, cursor))) = alert.zip(look).filter(|_| span.start == 0) {
            // It only looks different at the start of a quote.
            let open = if cursor.is_some_and(|at| at <= len) { " open" } else { "" };
            let _ = write!(out, "<span class=\"alert-mark{open}\" data-alert=\"{}\">{}</span>", alert.name(), &content[..len]);
            content = &content[len..];
        }
        for (i, line) in content.split(BREAK).enumerate() {
            if i > 0 {
                out.push_str("<br data-break=\"\">");
            }
            if plain {
                with_addresses(line, out);
            } else {
                escape_into(out, line);
            }
        }
    }
    while let Some(tag) = open.pop() {
        close(out, tag);
    }
}

/// Show addresses in plain text as links, as Preview does.
fn with_addresses(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some((from, to)) = find_address(rest) {
        escape_into(out, &rest[..from]);
        out.push_str("<a");
        let url = &rest[from..to];
        let address = if url.starts_with("www.") { format!("http://{url}") } else { url.to_owned() };
        attribute(out, "href", &address);
        out.push('>');
        escape_into(out, url);
        out.push_str("</a>");
        rest = &rest[to..];
    }
    escape_into(out, rest);
}

fn find_address(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    loop {
        let start = from + ["https://", "http://", "www."].iter().filter_map(|scheme| text[from..].find(scheme)).min()?;
        let free = text[..start].chars().next_back().is_none_or(|c| c.is_whitespace() || "*_~(".contains(c));
        let end = text[start..].find(|c: char| c.is_whitespace() || c == '<').map_or(text.len(), |n| start + n);
        let mut url = &text[start..end];
        loop {
            let open = url.matches('(').count();
            let less = url.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~', '\'', '"', ';']);
            let less = if less.ends_with(')') && less.matches(')').count() > open { &less[..less.len() - 1] } else { less };
            if less.len() == url.len() {
                break;
            }
            url = less;
        }
        let host = url.trim_start_matches("https://").trim_start_matches("http://");
        let host = host.split(['/', '?', '#', ':']).next().unwrap_or_default();
        if free && host.contains('.') && !host.ends_with('.') {
            return Some((start, start + url.len()));
        }
        from = start + 4;
    }
}

pub fn clipboard(slice: &Slice) -> String {
    let mut out = String::new();
    match slice {
        Slice::Text(text) => inline(text, None, &mut out),
        Slice::Blocks(blocks) => blocks.iter().for_each(|block| write(block, Align::None, false, None, &mut out)),
    }
    out
}
