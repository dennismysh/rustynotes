//! Turning pasted HTML into blocks.

use std::rc::Rc;

use crate::html::is_safe;
use crate::inline::{Format, Inline, Link, Marks, Run, BREAK};
use crate::node::{Kind, Node};
use crate::paste::Slice;

/// HTML as the browser read it.
#[derive(Clone, Debug)]
pub enum Dom {
    Text(String),
    Element { tag: String, attributes: Vec<(String, String)>, children: Vec<Dom> },
}

impl Dom {
    fn attribute(&self, name: &str) -> Option<&str> {
        match self {
            Dom::Element { attributes, .. } => attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()),
            Dom::Text(_) => None,
        }
    }

    fn style(&self, name: &str) -> Option<&str> {
        self.attribute("style")?.split(';').find_map(|rule| {
            let (key, value) = rule.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    /// The text as written, for code.
    fn text(&self) -> String {
        match self {
            Dom::Text(text) => text.clone(),
            Dom::Element { tag, .. } if tag == "br" => "\n".into(),
            Dom::Element { children, .. } => children.iter().map(Dom::text).collect(),
        }
    }

    fn find(&self, wanted: &str, out: &mut Vec<Dom>) {
        if let Dom::Element { tag, children, .. } = self {
            if tag == wanted {
                out.push(self.clone());
            } else {
                children.iter().for_each(|child| child.find(wanted, out));
            }
        }
    }
}

const SKIPPED: &[&str] = &["script", "style", "head", "title", "meta", "link", "template", "noscript", "svg", "button", "select"];
const BLOCKS: &[&str] = &[
    "address", "article", "aside", "blockquote", "dd", "details", "div", "dl", "dt", "figcaption", "figure", "footer",
    "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "li", "main", "nav", "ol", "p", "pre", "section",
    "summary", "table", "ul",
];

#[derive(Default)]
struct Builder {
    blocks: Vec<Rc<Node>>,
    /// The text of the paragraph so far.
    runs: Vec<Run>,
}

impl Builder {
    fn end(&mut self, kind: Kind) {
        let text = tidy(std::mem::take(&mut self.runs));
        if !text.is_empty() {
            self.blocks.push(Rc::new(Node::leaf(kind, text)));
        }
    }

    fn add(&mut self, node: Node) {
        self.end(Kind::Paragraph);
        self.blocks.push(Rc::new(node));
    }

    fn text(&mut self, text: &str, marks: &Marks) {
        let mut out = String::new();
        for c in text.chars() {
            match c {
                ' ' | '\t' | '\n' | '\r' if out.ends_with(' ') => {}
                ' ' | '\t' | '\n' | '\r' => out.push(' '),
                // Browsers copy spaces at the ends like this.
                '\u{a0}' => out.push(' '),
                c => out.push(c),
            }
        }
        self.runs.push(Run { text: out, marks: marks.clone() });
    }

    fn read_all(&mut self, children: &[Dom], marks: &Marks) {
        children.iter().for_each(|child| self.read(child, marks));
    }

    fn read(&mut self, dom: &Dom, marks: &Marks) {
        let (tag, children) = match dom {
            Dom::Text(text) => return self.text(text, marks),
            Dom::Element { tag, children, .. } => (tag.as_str(), children),
        };
        if SKIPPED.contains(&tag) {
            return;
        }
        match tag {
            "br" => self.runs.push(Run { text: BREAK.into(), marks: Marks::default() }),
            "hr" => self.add(Node::leaf(Kind::Rule, Inline::default())),
            "img" => {
                if let Some(alt) = dom.attribute("alt").filter(|alt| !alt.trim().is_empty()) {
                    self.text(alt, marks);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end(Kind::Paragraph);
                self.read_all(children, marks);
                let level = tag.as_bytes()[1] - b'0';
                let runs = self.runs.iter_mut();
                runs.for_each(|run| run.text = run.text.replace(BREAK, " "));
                self.end(Kind::Heading(level));
            }
            "pre" => {
                let mut code = dom.text();
                if code.ends_with('\n') {
                    code.pop();
                }
                let mut inner = Vec::new();
                dom.find("code", &mut inner);
                let class = inner.first().and_then(|code| code.attribute("class")).or(dom.attribute("class"));
                let info = class.and_then(|class| class.split_whitespace().find_map(|name| name.strip_prefix("language-")));
                self.add(Node::leaf(Kind::code(info.unwrap_or_default()), Inline::plain(&code)));
            }
            "blockquote" => {
                let blocks = blocks_of(children, marks);
                if !blocks.is_empty() {
                    self.add(Node::parent(Kind::Quote, blocks));
                }
            }
            "ul" | "ol" => {
                let mut items: Vec<Rc<Node>> = Vec::new();
                for child in children {
                    match child {
                        Dom::Element { tag, children, .. } if tag == "li" => items.push(Rc::new(item(child, children, marks))),
                        // Google Docs puts nested lists next to the items.
                        Dom::Element { tag, .. } if tag == "ul" || tag == "ol" => {
                            let nested = blocks_of(std::slice::from_ref(child), marks);
                            match items.last_mut() {
                                Some(last) => Rc::make_mut(last).children.extend(nested),
                                None => self.blocks.extend(nested),
                            }
                        }
                        _ => {}
                    }
                }
                if !items.is_empty() {
                    let start = dom.attribute("start").and_then(|start| start.parse().ok()).unwrap_or(1);
                    let kind = if tag == "ol" { Kind::numbers(start) } else { Kind::bullets() };
                    self.add(Node::parent(kind, items));
                }
            }
            "table" => self.table(dom, marks),
            _ if BLOCKS.contains(&tag) => {
                self.end(Kind::Paragraph);
                self.read_all(children, marks);
                self.end(Kind::Paragraph);
            }
            _ => self.read_all(children, &marks_of(dom, tag, marks)),
        }
    }

    fn table(&mut self, dom: &Dom, marks: &Marks) {
        let mut rows = Vec::new();
        dom.find("tr", &mut rows);
        let mut columns = 0;
        let mut out: Vec<Vec<Rc<Node>>> = Vec::new();
        for row in &rows {
            let Dom::Element { children, .. } = row else { continue };
            let cells = children.iter().filter_map(|cell| match cell {
                Dom::Element { tag, children, .. } if tag == "td" || tag == "th" => {
                    let blocks = blocks_of(children, marks);
                    let mut runs: Vec<Run> = Vec::new();
                    for (i, block) in blocks.iter().enumerate() {
                        if i > 0 {
                            runs.push(Run { text: " ".into(), marks: Marks::default() });
                        }
                        if block.kind.has_format() {
                            runs.extend(block.text.runs().iter().cloned());
                        } else {
                            runs.push(Run { text: block.plain_text(), marks: Marks::default() });
                        }
                    }
                    runs.iter_mut().for_each(|run| run.text = run.text.replace(['\n', '\t', BREAK], " "));
                    Some(Rc::new(Node::leaf(Kind::Cell, tidy(runs))))
                }
                _ => None,
            });
            let cells: Vec<Rc<Node>> = cells.collect();
            columns = columns.max(cells.len());
            out.push(cells);
        }
        if columns == 0 {
            return;
        }
        let rows = out.into_iter().map(|mut cells| {
            cells.resize_with(columns, || Rc::new(Node::leaf(Kind::Cell, Inline::default())));
            Rc::new(Node::parent(Kind::Row, cells))
        });
        let kind = Kind::Table { aligns: vec![Default::default(); columns], even: true, divider: None };
        self.add(Node::parent(kind, rows.collect()));
    }
}

fn blocks_of(children: &[Dom], marks: &Marks) -> Vec<Rc<Node>> {
    let mut builder = Builder::default();
    builder.read_all(children, marks);
    builder.end(Kind::Paragraph);
    builder.blocks
}

fn item(dom: &Dom, children: &[Dom], marks: &Marks) -> Node {
    let mut boxes = Vec::new();
    // Not the ones of nested lists.
    for child in children {
        match child {
            Dom::Element { tag, .. } if tag == "ul" || tag == "ol" => {}
            child => child.find("input", &mut boxes),
        }
    }
    let task = boxes.first().filter(|input| input.attribute("type") == Some("checkbox")).map(|input| input.attribute("checked").is_some());
    let task = task.or_else(|| dom.attribute("data-checked").map(|checked| checked == "true"));
    let mut blocks = blocks_of(children, marks);
    if let Some(first) = blocks.first_mut().filter(|first| matches!(first.kind, Kind::Heading(_))) {
        Rc::make_mut(first).kind = Kind::Paragraph;
    }
    if blocks.first().is_none_or(|first| first.kind != Kind::Paragraph) {
        blocks.insert(0, Rc::new(Node::paragraph(Inline::default())));
    }
    Node::parent(Kind::item(task), blocks)
}

fn marks_of(dom: &Dom, tag: &str, marks: &Marks) -> Marks {
    let mut marks = marks.clone();
    match tag {
        "b" | "strong" => marks.set(Format::Strong, true),
        "i" | "em" => marks.set(Format::Emphasis, true),
        "s" | "del" | "strike" => marks.set(Format::Strike, true),
        "code" | "kbd" | "samp" | "tt" => marks.set(Format::Code, true),
        "a" => {
            if let Some(url) = dom.attribute("href").filter(|url| !url.is_empty() && !url.starts_with('#') && is_safe(url)) {
                marks.link = Some(Link::to(url));
            }
        }
        _ => {}
    }
    // Google Docs says it all with styles, and puts everything in a <b> that
    // is not bold.
    if let Some(weight) = dom.style("font-weight") {
        marks.set(Format::Strong, weight == "bold" || weight.parse::<u32>().is_ok_and(|weight| weight >= 600));
    }
    if let Some(style) = dom.style("font-style") {
        marks.set(Format::Emphasis, style == "italic");
    }
    if dom.style("text-decoration").is_some_and(|line| line.contains("line-through")) {
        marks.set(Format::Strike, true);
    }
    marks
}

/// Without spaces at the ends, or two in a row.
fn tidy(runs: Vec<Run>) -> Inline {
    let mut out: Vec<Run> = Vec::new();
    let mut last = BREAK;
    for run in runs {
        let mut text = String::new();
        for c in run.text.chars() {
            if c == ' ' && matches!(last, ' ' | BREAK) {
                continue;
            }
            text.push(c);
            last = c;
        }
        out.push(Run { text, marks: run.marks });
    }
    while let Some(run) = out.last_mut() {
        run.text.truncate(run.text.trim_end_matches([' ', BREAK]).len());
        if !run.text.is_empty() {
            break;
        }
        out.pop();
    }
    Inline::new(out)
}

impl Slice {
    /// `None` if the HTML has nothing that its plain text does not.
    pub fn from_html(body: &[Dom]) -> Option<Self> {
        let blocks = blocks_of(body, &Marks::default());
        let plain = |node: &Rc<Node>| node.kind == Kind::Paragraph && node.text.runs().iter().all(|run| run.marks == Marks::default());
        if blocks.iter().all(plain) {
            return None;
        }
        Some(Slice::new(blocks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rich;

    fn element(tag: &str, attributes: &[(&str, &str)], children: Vec<Dom>) -> Dom {
        let attributes = attributes.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        Dom::Element { tag: tag.into(), attributes, children }
    }

    fn text(text: &str) -> Dom {
        Dom::Text(text.into())
    }

    fn pasted(body: &[Dom]) -> String {
        let mut rich = Rich::new("");
        rich.paste(Slice::from_html(body).expect("has formatting"));
        rich.note()
    }

    #[test]
    fn a_web_page() {
        let link = element("a", &[("href", "https://a.b/c")], vec![text("link")]);
        let body = [
            element("h2", &[], vec![text(" Title\n ")]),
            text("\n  "),
            element("p", &[], vec![text("Some  "), element("b", &[], vec![text("bold")]), text("\n text, "), link]),
            element("ul", &[], vec![
                element("li", &[], vec![text("a"), element("ol", &[], vec![element("li", &[], vec![text("b")])])]),
                element("li", &[], vec![element("p", &[], vec![text("c")])]),
            ]),
            element("pre", &[], vec![element("code", &[("class", "language-rust")], vec![text("let a;\n  b\n")])]),
        ];
        assert_eq!(
            pasted(&body),
            "## Title\n\nSome **bold** text, [link](https://a.b/c)\n\n- a\n  1. b\n- c\n\n```rust\nlet a;\n  b\n```\n"
        );
    }

    #[test]
    fn google_docs() {
        let bold = element("span", &[("style", "color:#000;font-weight:700")], vec![text("bold")]);
        let body = [element("b", &[("style", "font-weight:normal;")], vec![element("p", &[], vec![text("not "), bold])])];
        assert_eq!(pasted(&body), "not **bold**\n");
    }

    #[test]
    fn a_table() {
        let cell = |tag: &str, inside: &str| element(tag, &[], vec![text(inside)]);
        let rows = vec![
            element("tr", &[], vec![cell("th", "a"), cell("th", "b")]),
            element("tr", &[], vec![cell("td", "c")]),
        ];
        let body = [element("table", &[], vec![element("tbody", &[], rows)])];
        assert_eq!(pasted(&body), "| a   | b   |\n| --- | --- |\n| c   |     |\n");
    }

    #[test]
    fn plain_text_is_left_to_the_plain_text() {
        assert!(Slice::from_html(&[element("span", &[], vec![text("a *b*")])]).is_none());
    }

    #[test]
    fn scripts_are_not_links() {
        let body = [element("p", &[], vec![element("a", &[("href", "javascript:alert(1)")], vec![text("a")]), element("i", &[], vec![text("b")])])];
        assert_eq!(pasted(&body), "a*b*\n");
    }
}
