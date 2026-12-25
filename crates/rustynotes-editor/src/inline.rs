//! Markdown inside a paragraph, heading or table: emphasis, links, code and so
//! on. Marks each byte with the styles it gets.

/// Styles as bits, because they combine.
pub mod style {
    pub const HEADING: u16 = 1;
    pub const STRONG: u16 = 1 << 1;
    pub const EMPHASIS: u16 = 1 << 2;
    pub const STRIKE: u16 = 1 << 3;
    pub const LINK: u16 = 1 << 4;
    pub const CODE: u16 = 1 << 5;
    pub const QUOTE: u16 = 1 << 6;
    /// Markdown's own characters, such as `**`.
    pub const MARK: u16 = 1 << 7;
    pub const LABEL: u16 = 1 << 8;
    pub const COMMENT: u16 = 1 << 9;
    pub const STRING: u16 = 1 << 10;
}
use style::*;

/// The text of one block.
pub struct Inline<'a> {
    text: &'a str,
    pub styles: Vec<u16>,
    /// Where each link, emphasis and so on is.
    pub nodes: Vec<(usize, usize)>,
}

struct Delimiter {
    symbol: u8,
    at: usize,
    len: usize,
    opens: bool,
    closes: bool,
    /// Run length before any of it was used.
    original: usize,
}

struct Bracket {
    at: usize,
    image: bool,
    active: bool,
    delimiters: usize,
}

impl<'a> Inline<'a> {
    pub fn parse(text: &'a str) -> Self {
        let mut inline = Self { text, styles: vec![0; text.len()], nodes: Vec::new() };
        if !inline.definition() {
            inline.run();
        }
        inline
    }

    fn paint(&mut self, from: usize, to: usize, style: u16) {
        for s in &mut self.styles[from..to] {
            *s |= style;
        }
    }

    /// `[label]: target "title"`, or a footnote's `[^label]:`.
    fn definition(&mut self) -> bool {
        let text = self.text;
        if !text.starts_with('[') {
            return false;
        }
        let Some(end) = label_end(text, 1).filter(|end| text[*end..].starts_with("]:")) else { return false };
        self.paint(0, end + 1, LABEL);
        self.paint(end + 1, end + 2, MARK);
        if text.starts_with("[^") {
            let rest = Inline::parse(&text[end + 2..]);
            self.styles[end + 2..].copy_from_slice(&rest.styles);
            self.nodes.extend(rest.nodes.iter().map(|(a, b)| (a + end + 2, b + end + 2)));
            return true;
        }
        let from = skip_space(text, end + 2);
        let Some(to) = target_end(text, from) else { return true };
        self.paint(from, to, LINK);
        let title = skip_space(text, to);
        if let Some(end) = title_end(text, title) {
            self.paint(title, end, STRING);
        }
        // Another definition may follow on the next line.
        if let Some(next) = text[to..].find("\n[").map(|i| to + i + 1) {
            let rest = Inline::parse(&text[next..]);
            self.styles[next..].copy_from_slice(&rest.styles);
        }
        true
    }

    fn run(&mut self) {
        let text = self.text;
        let bytes = text.as_bytes();
        let mut delimiters: Vec<Delimiter> = Vec::new();
        let mut brackets: Vec<Bracket> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) { 2 } else { 1 },
                b'`' => {
                    let len = run(bytes, i);
                    i = match self.code_end(i + len, len) {
                        Some(end) => {
                            self.paint(i, end, CODE);
                            self.paint(i, i + len, MARK);
                            self.paint(end - len, end, MARK);
                            self.nodes.push((i, end));
                            end
                        }
                        None => i + len,
                    };
                }
                b'<' => {
                    if text[i..].starts_with("<!--") {
                        let end = text[i + 4..].find("-->").map_or(i + 1, |n| i + 4 + n + 3);
                        if end > i + 1 {
                            self.paint(i, end, COMMENT);
                            self.nodes.push((i, end));
                        }
                        i = end;
                    } else if let Some(end) = autolink_end(text, i) {
                        self.paint(i, end, LINK);
                        self.paint(i, i + 1, MARK);
                        self.paint(end - 1, end, MARK);
                        self.nodes.push((i, end));
                        i = end;
                    } else if let Some(len) = html_tag(&text[i..]) {
                        self.html(i, i + len);
                        self.nodes.push((i, i + len));
                        i += len;
                    } else {
                        i += 1;
                    }
                }
                b'&' => {
                    let len = entity(&text[i..]).unwrap_or(0);
                    self.paint(i, i + len, STRING);
                    i += len.max(1);
                }
                b'$' => i = math_end(text, i).unwrap_or(i + run(bytes, i)),
                symbol @ (b'*' | b'_' | b'~') => {
                    let len = run(bytes, i);
                    if symbol != b'~' || len <= 2 {
                        delimiters.push(delimiter(text, symbol, i, len));
                    }
                    i += len;
                }
                b'[' if text[i..].starts_with("[[") && wikilink_end(text, i).is_some() => {
                    let end = wikilink_end(text, i).unwrap_or(i + 2);
                    self.paint(i, end, LINK);
                    self.paint(i, i + 2, MARK);
                    self.paint(end - 2, end, MARK);
                    self.nodes.push((i, end));
                    i = end;
                }
                b'[' if text[i..].starts_with("[^") => {
                    let end = label_end(text, i + 2).map_or(i + 1, |end| end + 1);
                    if end > i + 1 {
                        self.paint(i, end, LABEL);
                    }
                    i = end;
                }
                b'[' => {
                    let image = i > 0 && bytes[i - 1] == b'!' && !(i > 1 && bytes[i - 2] == b'\\');
                    brackets.push(Bracket { at: i, image, active: true, delimiters: delimiters.len() });
                    i += 1;
                }
                b']' => i = self.close_bracket(i, &mut brackets, &mut delimiters),
                _ => i += 1,
            }
        }
        self.emphasis(&mut delimiters, 0);
    }

    fn code_end(&self, from: usize, len: usize) -> Option<usize> {
        let bytes = self.text.as_bytes();
        let mut i = from;
        while i < bytes.len() {
            if bytes[i] == b'`' {
                let found = run(bytes, i);
                i += found;
                if found == len {
                    return Some(i);
                }
            } else {
                i += 1;
            }
        }
        None
    }

    fn close_bracket(&mut self, at: usize, brackets: &mut Vec<Bracket>, delimiters: &mut Vec<Delimiter>) -> usize {
        let Some(open) = brackets.pop() else { return at + 1 };
        if !open.active {
            return at + 1;
        }
        let text = self.text;
        let start = if open.image { open.at - 1 } else { open.at };
        let rest = &text[at + 1..];
        let end = if rest.starts_with('(') {
            self.link_target(at + 1)
        } else if rest.starts_with('[') {
            label_end(text, at + 2).map(|end| {
                self.paint(at + 1, end + 1, LABEL);
                end + 1
            })
        } else {
            None
        };
        let Some(end) = end else { return at + 1 };
        self.paint(start, end, LINK);
        self.paint(start, open.at + 1, MARK);
        self.paint(at, at + 1, MARK);
        self.nodes.push((start, end));
        self.emphasis(delimiters, open.delimiters);
        if !open.image {
            for bracket in brackets.iter_mut().filter(|b| !b.image) {
                bracket.active = false;
            }
        }
        end
    }

    /// `(target "title")` from its opening parenthesis.
    fn link_target(&mut self, open: usize) -> Option<usize> {
        let text = self.text;
        let from = skip_space(text, open + 1);
        let to = if text[from..].starts_with(')') { from } else { target_end(text, from)? };
        let mut end = skip_space(text, to);
        let mut title = None;
        if end > to {
            if let Some(title_end) = title_end(text, end) {
                title = Some((end, title_end));
                end = skip_space(text, title_end);
            }
        }
        if !text[end..].starts_with(')') {
            return None;
        }
        if let Some((from, to)) = title {
            self.paint(from, to, STRING);
        }
        self.paint(open, open + 1, MARK);
        self.paint(end, end + 1, MARK);
        Some(end + 1)
    }

    /// Pair up the delimiters from index `bottom` on, and drop them.
    fn emphasis(&mut self, delimiters: &mut Vec<Delimiter>, bottom: usize) {
        let mut closer = bottom;
        while closer < delimiters.len() {
            if !delimiters[closer].closes || delimiters[closer].len == 0 {
                closer += 1;
                continue;
            }
            let opener = (bottom..closer).rev().find(|i| {
                let (open, close) = (&delimiters[*i], &delimiters[closer]);
                let threes = (open.closes || close.opens)
                    && (open.original + close.original).is_multiple_of(3)
                    && !(open.original.is_multiple_of(3) && close.original.is_multiple_of(3));
                open.opens
                    && open.len > 0
                    && open.symbol == close.symbol
                    && if open.symbol == b'~' { open.len == close.len } else { !threes }
            });
            let Some(opener) = opener else {
                closer += 1;
                continue;
            };
            let used = delimiters[opener].len.min(delimiters[closer].len).min(2);
            let from = delimiters[opener].at + delimiters[opener].len - used;
            let to = delimiters[closer].at + used;
            let style = match (delimiters[closer].symbol, used) {
                (b'~', _) => STRIKE,
                (_, 2) => STRONG,
                _ => EMPHASIS,
            };
            self.paint(from, to, style);
            self.paint(from, from + used, MARK);
            self.paint(to - used, to, MARK);
            self.nodes.push((from, to));
            delimiters[opener].len -= used;
            delimiters[closer].len -= used;
            delimiters[closer].at += used;
            for between in &mut delimiters[opener + 1..closer] {
                between.len = 0;
            }
        }
        delimiters.truncate(bottom);
    }

    /// Colour the strings and comments of a piece of HTML.
    fn html(&mut self, from: usize, to: usize) {
        paint_html(&self.text[from..to], &mut self.styles[from..to]);
    }
}

/// Colour the strings, entities and comments in `html`.
pub fn paint_html(html: &str, styles: &mut [u16]) {
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut in_tag = false;
    while i < bytes.len() {
        let (end, style) = match bytes[i] {
            b'<' if html[i..].starts_with("<!--") => {
                (html[i..].find("-->").map_or(html.len(), |n| i + n + 3), COMMENT)
            }
            b'<' => {
                in_tag = bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'));
                (i + 1, 0)
            }
            b'>' => {
                in_tag = false;
                (i + 1, 0)
            }
            quote @ (b'"' | b'\'') if in_tag => {
                (html[i + 1..].find(quote as char).map_or(html.len(), |n| i + n + 2), STRING)
            }
            b'=' if in_tag => {
                let unquoted = bytes[i + 1..]
                    .iter()
                    .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'>' | b'"' | b'\''))
                    .count();
                for s in &mut styles[i + 1..i + 1 + unquoted] {
                    *s |= STRING;
                }
                (i + 1 + unquoted, 0)
            }
            b'&' => entity(&html[i..]).map_or((i + 1, 0), |len| (i + len, STRING)),
            _ => (i + 1, 0),
        };
        for s in &mut styles[i..end] {
            *s |= style;
        }
        i = end;
    }
}

fn run(bytes: &[u8], at: usize) -> usize {
    bytes[at..].iter().take_while(|b| **b == bytes[at]).count()
}

fn delimiter(text: &str, symbol: u8, at: usize, len: usize) -> Delimiter {
    let before = text[..at].chars().next_back();
    let after = text[at + len..].chars().next();
    let is_space = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let is_symbol = |c: Option<char>| c.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
    let left = !is_space(after) && (!is_symbol(after) || is_space(before) || is_symbol(before));
    let right = !is_space(before) && (!is_symbol(before) || is_space(after) || is_symbol(after));
    let word_rule = symbol == b'_';
    Delimiter {
        symbol,
        at,
        len,
        opens: left && (!word_rule || !right || is_symbol(before)),
        closes: right && (!word_rule || !left || is_symbol(after)),
        original: len,
    }
}

fn skip_space(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start().len()
}

/// The `]` that ends a label starting at `from`.
fn label_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' => return None,
            b']' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn target_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(from) == Some(&b'<') {
        let end = from + text[from..].find(['>', '\n'])?;
        return (bytes[end] == b'>').then_some(end + 1);
    }
    let mut depth = 0;
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => break,
            b')' => depth -= 1,
            b if b.is_ascii_whitespace() => break,
            _ => {}
        }
        i += 1;
    }
    (i > from && depth == 0).then_some(i)
}

fn title_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let close = match bytes.get(from)? {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return None,
    };
    let mut i = from + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b if b == close => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

fn autolink_end(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at + 1..];
    let end = rest.find(|c: char| c == '>' || c == '<' || c.is_whitespace())?;
    let inside = &rest[..end];
    let scheme = inside.find(':').is_some_and(|n| {
        (2..=32).contains(&n)
            && inside.starts_with(|c: char| c.is_ascii_alphabetic())
            && inside[..n].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    });
    let email = inside.split_once('@').is_some_and(|(name, host)| {
        !name.is_empty()
            && !name.contains(['\\', '/', '"', ':'])
            && !host.is_empty()
            && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    });
    (rest[end..].starts_with('>') && (scheme || email)).then_some(at + 1 + end + 1)
}

fn wikilink_end(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at + 2..];
    let end = rest.find(['[', ']', '\n'])?;
    (end > 0 && rest[end..].starts_with("]]")).then_some(at + 2 + end + 2)
}

/// Math is left plain, so that `_` and `*` in it do not read as emphasis.
/// The rule for one dollar is Pandoc's, which leaves "$5 or $10" alone.
fn math_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if text[at..].starts_with("$$") {
        return text[at + 2..].find("$$").map(|n| at + 2 + n + 2);
    }
    if bytes.get(at + 1).is_none_or(u8::is_ascii_whitespace) {
        return None;
    }
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\n' => return None,
            b'$' => {
                let fits = !bytes[i - 1].is_ascii_whitespace() && !bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
                return fits.then_some(i + 1);
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The length of the entity `text` starts with.
fn entity(text: &str) -> Option<usize> {
    let end = text.bytes().take(34).position(|b| b == b';')?;
    let name = &text[1..end];
    let valid = match name.strip_prefix('#') {
        Some(number) => match number.strip_prefix(['x', 'X']) {
            Some(hex) => !hex.is_empty() && hex.len() <= 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
            None => !number.is_empty() && number.len() <= 7 && number.bytes().all(|b| b.is_ascii_digit()),
        },
        None => name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.bytes().all(|b| b.is_ascii_alphanumeric()),
    };
    valid.then_some(end + 1)
}

/// The length of the HTML tag `text` starts with.
pub fn html_tag(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let closing = bytes.get(1) == Some(&b'/');
    let mut i = if closing { 2 } else { 1 };
    if bytes.first() != Some(&b'<') || !bytes.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    let is_name = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.' | b'@');
    i += bytes[i..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'-').count();
    loop {
        let space = bytes[i..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        i += space;
        match bytes.get(i)? {
            b'>' => return Some(i + 1),
            b'/' if !closing && bytes.get(i + 1) == Some(&b'>') => return Some(i + 2),
            b if space > 0 && !closing && is_name(b) => {}
            _ => return None,
        }
        i += bytes[i..].iter().take_while(|b| is_name(b)).count();
        let value = i + bytes[i..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        if bytes.get(value) != Some(&b'=') {
            continue;
        }
        i = value + 1;
        i += bytes[i..].iter().take_while(|b| b.is_ascii_whitespace()).count();
        i += match bytes.get(i)? {
            quote @ (b'"' | b'\'') => bytes[i + 1..].iter().position(|b| b == quote)? + 2,
            _ => {
                let len = bytes[i..]
                    .iter()
                    .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`'))
                    .count();
                if len == 0 {
                    return None;
                }
                len
            }
        };
    }
}
