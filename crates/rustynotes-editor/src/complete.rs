//! Suggestions while writing HTML in a note: tags, their attributes and the
//! values those take.

use crate::blocks::BlockKind;
use crate::change::{Change, Changes};
use crate::editor::{EditKind, Editor};
use crate::inline::{html_tag, style};
use crate::selection::{Range, Selection};

#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// Shown in the list, and inserted.
    pub label: String,
}

/// Suggestions for the text from `from` to the cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Completions {
    pub from: usize,
    pub items: Vec<Completion>,
}

const TAGS: &[&str] = &[
    "a", "abbr", "address", "area", "article", "aside", "audio", "b", "base", "bdi", "bdo", "blockquote", "body", "br",
    "button", "canvas", "caption", "cite", "code", "col", "colgroup", "data", "datalist", "dd", "del", "details", "dfn",
    "dialog", "div", "dl", "dt", "em", "embed", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3",
    "h4", "h5", "h6", "head", "header", "hgroup", "hr", "html", "i", "iframe", "img", "input", "ins", "kbd", "label",
    "legend", "li", "link", "main", "map", "mark", "menu", "meta", "meter", "nav", "noscript", "object", "ol",
    "optgroup", "option", "output", "p", "param", "picture", "pre", "progress", "q", "rp", "rt", "ruby", "s", "samp",
    "script", "search", "section", "select", "slot", "small", "source", "span", "strong", "style", "sub", "summary",
    "sup", "table", "tbody", "td", "template", "textarea", "tfoot", "th", "thead", "time", "title", "tr", "track", "u",
    "ul", "var", "video", "wbr",
];
/// Tags that have no content and are never closed.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];
const ANY_TAG: &[&str] = &[
    "accesskey", "aria-describedby", "aria-expanded", "aria-hidden", "aria-label", "aria-labelledby", "aria-live",
    "autocapitalize", "autocorrect", "class", "contenteditable", "dir", "draggable", "hidden", "id", "inert", "itemid",
    "itemprop", "itemref", "itemscope", "itemtype", "lang", "rel", "role", "spellcheck", "style", "tabindex", "title",
    "translate",
];
const MEDIA: &[&str] = &["autoplay", "controls", "crossorigin", "loop", "muted", "preload", "src"];
const TRUE_FALSE: &[&str] = &["true", "false"];

fn attributes(tag: &str) -> &'static [&'static str] {
    match tag {
        "a" => &["download", "href", "hreflang", "media", "ping", "referrerpolicy", "target", "type"],
        "area" => &["alt", "coords", "href", "ping", "shape", "target"],
        "audio" => MEDIA,
        "base" => &["href", "target"],
        "blockquote" | "q" => &["cite"],
        "button" => &["autofocus", "disabled", "form", "name", "type", "value"],
        "canvas" => &["height", "width"],
        "col" | "colgroup" => &["span"],
        "data" | "li" => &["value"],
        "del" | "ins" => &["cite", "datetime"],
        "details" | "dialog" => &["name", "open"],
        "embed" => &["height", "src", "type", "width"],
        "fieldset" => &["disabled", "form", "name"],
        "form" => &["accept-charset", "action", "autocomplete", "enctype", "method", "name", "novalidate", "target"],
        "iframe" => &["allow", "height", "loading", "name", "sandbox", "src", "srcdoc", "width"],
        "img" => &["alt", "crossorigin", "decoding", "height", "ismap", "loading", "sizes", "src", "srcset", "usemap", "width"],
        "input" => &[
            "accept", "alt", "autocomplete", "autofocus", "checked", "disabled", "form", "list", "max", "maxlength",
            "min", "multiple", "name", "pattern", "placeholder", "readonly", "required", "size", "src", "step", "type",
            "value",
        ],
        "label" => &["for"],
        "link" => &["href", "hreflang", "media", "sizes", "type"],
        "map" | "slot" => &["name"],
        "meta" => &["charset", "content", "http-equiv", "name"],
        "meter" => &["high", "low", "max", "min", "optimum", "value"],
        "object" => &["data", "form", "height", "name", "type", "width"],
        "ol" => &["reversed", "start", "type"],
        "optgroup" => &["disabled", "label"],
        "option" => &["disabled", "label", "selected", "value"],
        "output" => &["for", "form", "name"],
        "param" => &["name", "value"],
        "progress" => &["max", "value"],
        "script" => &["async", "crossorigin", "defer", "integrity", "src", "type"],
        "select" => &["autofocus", "disabled", "form", "multiple", "name", "required", "size"],
        "source" => &["height", "media", "sizes", "src", "srcset", "type", "width"],
        "style" => &["media", "type"],
        "td" => &["align", "colspan", "headers", "rowspan"],
        "textarea" => &[
            "autofocus", "cols", "disabled", "form", "maxlength", "name", "placeholder", "readonly", "required", "rows",
            "wrap",
        ],
        "th" => &["align", "colspan", "headers", "rowspan", "scope"],
        "time" => &["datetime"],
        "track" => &["default", "kind", "label", "src", "srclang"],
        "video" => &["autoplay", "controls", "crossorigin", "height", "loop", "muted", "poster", "preload", "src", "width"],
        _ => &[],
    }
}

fn values(tag: &str, attribute: &str) -> &'static [&'static str] {
    match (tag, attribute) {
        (_, "target") => &["_blank", "_self", "_top", "_parent"],
        (_, "dir") => &["ltr", "rtl", "auto"],
        (_, "translate") => &["yes", "no"],
        (_, "autocomplete") => &["on", "off"],
        (_, "loading") => &["lazy", "eager"],
        (_, "preload") => &["none", "metadata", "auto"],
        (_, "crossorigin") => &["anonymous", "use-credentials"],
        (_, "align") => &["left", "center", "right"],
        (_, "aria-live") => &["off", "polite", "assertive"],
        (
            _,
            "contenteditable" | "draggable" | "spellcheck" | "autocorrect" | "autocapitalize" | "aria-hidden"
            | "aria-expanded",
        ) => TRUE_FALSE,
        (_, "lang") => &["ar", "bn", "de", "en-GB", "en-US", "es", "fr", "hi", "id", "ja", "pa", "pt", "ru", "tr", "zh"],
        (_, "rel") => &[
            "alternate", "author", "bookmark", "help", "license", "next", "nofollow", "noopener", "noreferrer",
            "prefetch", "prev", "search", "stylesheet", "tag",
        ],
        (_, "role") => &[
            "alert", "application", "article", "banner", "button", "cell", "checkbox", "complementary", "contentinfo",
            "dialog", "document", "feed", "figure", "form", "grid", "gridcell", "heading", "img", "list", "listbox",
            "listitem", "main", "navigation", "region", "row", "rowgroup", "search", "switch", "tab", "table",
            "tabpanel", "textbox", "timer",
        ],
        ("area", "shape") => &["default", "rect", "circle", "poly"],
        ("button", "type") => &["submit", "reset", "button"],
        ("form", "method") => &["get", "post", "dialog"],
        ("form", "enctype") => &["application/x-www-form-urlencoded", "multipart/form-data", "text/plain"],
        ("input", "type") => &[
            "button", "checkbox", "color", "date", "datetime-local", "email", "file", "hidden", "image", "month",
            "number", "password", "radio", "range", "reset", "search", "submit", "tel", "text", "time", "url", "week",
        ],
        ("ol", "type") => &["1", "a", "A", "i", "I"],
        ("th", "scope") => &["row", "col", "rowgroup", "colgroup"],
        ("track", "kind") => &["subtitles", "captions", "descriptions", "chapters", "metadata"],
        ("textarea", "wrap") => &["soft", "hard"],
        _ => &[],
    }
}

impl Editor {
    /// What could be typed at the cursor, best first. `None` when nothing
    /// fits, or there is a selection or more than one cursor.
    pub fn completions(&self) -> Option<Completions> {
        let range = self.selection().main();
        let pos = range.head;
        if !range.is_empty() || self.selection().ranges().len() > 1 || self.is_code(pos) {
            return None;
        }
        let start = self.last_tag_start(pos)?;
        let tag = self.text().slice(start, pos);
        let (typed, options) = if let Some(typed) = tag.strip_prefix("</") {
            if !typed.bytes().all(is_name) {
                return None;
            }
            let mut open = self.open_tags(start);
            open.reverse();
            let mut seen = Vec::new();
            for name in open {
                let label = format!("</{name}>");
                if !seen.contains(&label) {
                    seen.push(label);
                }
            }
            (tag, seen)
        } else if tag[1..].bytes().all(is_name) {
            (tag, TAGS.iter().map(|name| format!("<{name}")).collect())
        } else {
            inside_tag(tag)?
        };
        let mut items: Vec<(u8, String)> =
            options.into_iter().filter_map(|label| Some((rank(&label, typed)?, label))).collect();
        items.sort_by_key(|(rank, _)| *rank);
        // Nothing left to complete.
        if items.is_empty() || (items.len() == 1 && items[0].1 == typed) {
            return None;
        }
        let items = items.into_iter().map(|(_, label)| Completion { label }).collect();
        Some(Completions { from: pos - typed.len(), items })
    }

    pub fn accept_completion(&mut self, from: usize, label: &str) {
        let pos = self.selection().main().head;
        let change = Change::new(from, pos, label);
        let cursor = Range::cursor(from + label.len());
        self.edit(Changes::new(vec![change]), Some(Selection::single(cursor)), EditKind::Other);
    }

    /// The text before the cursor in its line, and where that line starts.
    /// `None` in code, or with a selection.
    pub fn before_cursor(&self) -> Option<(usize, String)> {
        let range = self.selection().main();
        let is_one = range.is_empty() && self.selection().ranges().len() == 1;
        if !is_one || self.is_code(range.head) {
            return None;
        }
        let start = self.text().line_start(self.text().line_at(range.head));
        Some((start, self.text().slice(start, range.head).to_owned()))
    }

    /// Finish a `[[link` to `name`, whose own name starts at `from`.
    pub fn accept_link(&mut self, from: usize, name: &str) {
        let pos = self.selection().main().head;
        let line_end = self.text().line_start(self.text().line_at(pos)) + self.text().line(self.text().line_at(pos)).len();
        let is_closed = self.text().slice(pos, line_end).starts_with("]]");
        let link = format!("{name}]]");
        let change = Change::new(from, if is_closed { pos + 2 } else { pos }, link.as_str());
        let cursor = Range::cursor(from + link.len());
        self.edit(Changes::new(vec![change]), Some(Selection::single(cursor)), EditKind::Other);
    }

    /// Whether `pos` is in code, a comment or another place HTML means nothing.
    pub(crate) fn is_code(&self, pos: usize) -> bool {
        let line = self.text().line_at(pos);
        let column = pos - self.text().line_start(line);
        self.is_code_line(line)
            || self.syntax().spans[line]
                .iter()
                .any(|span| span.from < column && column <= span.to && span.style & (style::CODE | style::COMMENT) != 0)
    }

    fn is_code_line(&self, line: usize) -> bool {
        let blocks = &self.syntax().blocks;
        let kind = blocks.lines[line].block.map(|i| blocks.blocks[i].kind);
        matches!(kind, Some(BlockKind::Fence | BlockKind::Code | BlockKind::FrontMatter | BlockKind::Math))
    }

    /// The `<` of the tag `pos` is in.
    fn last_tag_start(&self, pos: usize) -> Option<usize> {
        let line = self.text().line_at(pos);
        // Tags can go over a few lines, but not over a blank one.
        let first = (line.saturating_sub(10)..=line).rev().take_while(|l| !self.text().line(*l).trim().is_empty()).last()?;
        let from = self.text().line_start(first);
        let before = self.text().slice(from, pos);
        let mut start = None;
        let mut quote = None;
        for (i, b) in before.bytes().enumerate() {
            match (b, quote) {
                (b, Some(q)) => {
                    if b == q {
                        quote = None;
                    }
                }
                (b'<', _) => start = Some(from + i),
                (b'>', _) => start = None,
                (b'"' | b'\'', _) if start.is_some() => quote = Some(b),
                _ => {}
            }
        }
        start
    }

    /// The name of the tag that a `>` typed at `pos` would open, unless it is
    /// closed already.
    pub(crate) fn tag_opened_at(&self, pos: usize) -> Option<String> {
        if self.is_code(pos) {
            return None;
        }
        let start = self.last_tag_start(pos)?;
        let tag = format!("{}>", self.text().slice(start, pos));
        if html_tag(&tag) != Some(tag.len()) || tag.starts_with("</") || tag.ends_with("/>") {
            return None;
        }
        let name = tag_name(&tag[1..]);
        if VOID.contains(&name.to_ascii_lowercase().as_str()) {
            return None;
        }
        let mut depth = 0;
        for (closes, other) in self.tags(pos, self.text().len()) {
            if other == name.to_ascii_lowercase() {
                depth += if closes { -1 } else { 1 };
                if depth < 0 {
                    return None;
                }
            }
        }
        Some(name.to_owned())
    }

    /// Tags opened before `pos` and not closed, outermost first.
    pub(crate) fn open_tags(&self, pos: usize) -> Vec<String> {
        let mut open: Vec<String> = Vec::new();
        for (closes, name) in self.tags(0, pos) {
            if !closes {
                open.push(name);
            } else if let Some(at) = open.iter().rposition(|other| *other == name) {
                open.truncate(at);
            }
        }
        open
    }

    /// The tags between two positions that need closing, or do the closing.
    fn tags(&self, from: usize, to: usize) -> Vec<(bool, String)> {
        let text = self.text().slice(from, to);
        text.match_indices('<')
            .filter_map(|(i, _)| {
                let len = html_tag(&text[i..])?;
                let tag = &text[i..i + len];
                let closes = tag.starts_with("</");
                let name = tag_name(&tag[if closes { 2 } else { 1 }..]).to_ascii_lowercase();
                let counts = !tag.ends_with("/>") && !VOID.contains(&name.as_str()) && !self.is_code(from + i + 1);
                counts.then_some((closes, name))
            })
            .collect()
    }
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

fn tag_name(rest: &str) -> &str {
    &rest[..rest.bytes().take_while(|b| is_name(*b)).count()]
}

/// Options for an attribute or its value. `tag` runs from its `<` to the
/// cursor.
fn inside_tag(tag: &str) -> Option<(&str, Vec<String>)> {
    let name = tag_name(&tag[1..]).to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let mut quote: Option<(u8, usize)> = None;
    for (i, b) in tag.bytes().enumerate() {
        match quote {
            Some((q, _)) if q == b => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some((b, i)),
            _ => {}
        }
    }
    let value = match quote {
        Some((_, at)) => Some((tag[..at].trim_end().strip_suffix('=')?, &tag[at + 1..])),
        None => {
            let word = &tag[tag.rfind(char::is_whitespace)? + 1..];
            word.find('=').map(|i| (&tag[..tag.len() - word.len() + i], &word[i + 1..]))
        }
    };
    if let Some((before, typed)) = value {
        let attribute = before.rsplit(char::is_whitespace).next()?.to_ascii_lowercase();
        let options = values(&name, &attribute).iter().map(|v| v.to_string()).collect();
        return Some((typed, options));
    }
    let typed = &tag[tag.rfind(char::is_whitespace)? + 1..];
    if !typed.bytes().all(is_name) {
        return None;
    }
    let used: Vec<&str> = tag[..tag.len() - typed.len()].split(|c: char| c.is_whitespace() || c == '=').collect();
    let own = attributes(&name).iter();
    let options = own.chain(ANY_TAG).filter(|a| !used.contains(a)).map(|a| a.to_string()).collect();
    Some((typed, options))
}

/// How well `label` fits what was typed; lower is better.
fn rank(label: &str, typed: &str) -> Option<u8> {
    let (label, typed) = (label.to_ascii_lowercase(), typed.to_ascii_lowercase());
    if label.starts_with(&typed) {
        return Some(0);
    }
    if typed.len() > 1 && label.contains(typed.trim_start_matches(['<', '/'])) {
        return Some(1);
    }
    let mut rest = label.chars();
    typed.chars().all(|c| rest.any(|l| l == c)).then_some(2)
}
