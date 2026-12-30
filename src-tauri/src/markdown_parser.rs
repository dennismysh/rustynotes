use crate::diagrams::{self, render_diagrams};
use crate::math::{math_as_source, render_math};
use crate::sanitize::sanitize;
use comrak::nodes::{AstNode, NodeValue};
use comrak::{markdown_to_html, parse_document, Arena, Options};
use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use syntect::html::{ClassStyle, ClassedHTMLGenerator};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

static SYNTAX_SET: Lazy<SyntaxSet> = Lazy::new(SyntaxSet::load_defaults_newlines);

/// Classes rather than inline colours, so code follows the app theme. The
/// colours are in `styles/code.css`.
const CLASS_STYLE: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "syn-" };

pub struct MarkdownParser;

impl MarkdownParser {
    #[cfg(test)]
    pub fn parse(input: &str) -> String {
        Self::parse_with_images(input, &diagrams::Colors::new(), |_| None)
    }

    /// The note as HTML that is safe to show. `image` gets the address of each
    /// image and can return another one. `colors` are for diagrams.
    pub fn parse_with_images(
        input: &str,
        colors: &diagrams::Colors,
        image: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> String {
        let html = sanitize(&markdown_to_html(input, &Self::default_options()), image);
        // After cleaning, because these write HTML that the cleaner doesn't know.
        highlight_code_blocks(&render_diagrams(&render_math(&html), colors))
    }

    /// The note as plain HTML without a stylesheet, which other apps can take
    /// from the clipboard. They can't show MathML, so equations stay LaTeX.
    pub fn parse_for_pasting(input: &str, image: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> String {
        let mut options = Self::default_options();
        options.extension.header_ids = None;
        let html = sanitize(&markdown_to_html(input, &options), image);
        let html = unlink_wikilinks(&math_as_source(&html));
        let html = CHECKBOX.replace_all(&html, |caps: &Captures| {
            if caps[0].contains("checked") { "\u{2611}" } else { "\u{2610}" }
        });
        CELL.replace_all(&html, r#"<$1 style="border: 1px solid #ccc; padding: 4px 8px"$2"#).into_owned()
    }

    pub fn default_options() -> Options<'static> {
        let mut options = Options::default();

        // GFM extensions
        options.extension.strikethrough = true;
        options.extension.table = true;
        options.extension.autolink = true;
        options.extension.tasklist = true;
        options.extension.footnotes = true;
        options.extension.description_lists = true;

        // GitHub-style alerts (admonitions)
        options.extension.alerts = true;

        // Math support
        options.extension.math_dollars = true;

        // Heading IDs for anchor links
        options.extension.header_ids = Some(String::new());

        // Front matter
        options.extension.front_matter_delimiter = Some("---".to_string());

        // Wiki-links
        options.extension.wikilinks_title_after_pipe = true;

        // Allow raw HTML passthrough
        options.render.r#unsafe = true;

        options
    }
}

static CHECKBOX: Lazy<Regex> = Lazy::new(|| Regex::new("<input [^>]*>").unwrap());
static CELL: Lazy<Regex> = Lazy::new(|| Regex::new("<(td|th)([ >])").unwrap());
static IMAGE_SOURCE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<img [^>]*?src="([^"]*)""#).unwrap());
static WIKILINK: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<a href="[^"]*" data-wikilink="true">"#).unwrap());
static CODE_BLOCK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"<pre><code class="language-([^"]+)">([^<]*)</code></pre>"#).unwrap());

/// Outside the app there is nothing for `[[links]]` to lead to.
pub fn unlink_wikilinks(html: &str) -> String {
    WIKILINK.replace_all(html, r#"<a class="wikilink">"#).into_owned()
}

/// The part of a small note's HTML that can stand in a line of text, if it has
/// something that is better than its markdown.
pub fn drawing(html: &str) -> String {
    let html = html.trim();
    let inner = html.strip_prefix("<p>").and_then(|rest| rest.strip_suffix("</p>"));
    let html = inner.unwrap_or(html);
    // A picture that wasn't found keeps the address it has in the note.
    let missing = IMAGE_SOURCE.captures(html).is_some_and(|caps| crate::images::is_local(&caps[1]) && !caps[1].starts_with("asset:"));
    let is_drawn = ["<math", "math-error", "<img", "data-wikilink", "diagram-error"].iter().any(|sign| html.contains(sign));
    if missing || !is_drawn || inner.is_some() && html.contains("<p>") { String::new() } else { html.to_owned() }
}

/// A link to a file, not to the web.
#[derive(Debug, PartialEq)]
pub struct Link {
    pub target: String,
    /// Whether it is a `[[link]]`, which goes by the name of a note.
    pub is_wikilink: bool,
    /// Counted from 0.
    pub line: usize,
}

/// What a note points at.
#[derive(Default)]
pub struct References {
    pub links: Vec<Link>,
    /// How many images it shows.
    pub images: usize,
}

pub fn references(markdown: &str) -> References {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
    let decode = |url: &str| urlencoding::decode(url).map_or_else(|_| url.to_owned(), |url| url.into_owned());
    let mut found = References::default();
    for node in root.descendants() {
        let node = node.data.borrow();
        let mut add = |url: &str, is_wikilink| {
            found.links.push(Link { target: decode(url), is_wikilink, line: node.sourcepos.start.line.saturating_sub(1) });
        };
        match &node.value {
            NodeValue::WikiLink(link) => add(&link.url, true),
            NodeValue::Link(link) if crate::images::is_local(&link.url) => add(&link.url, false),
            NodeValue::Image(_) => found.images += 1,
            _ => {}
        }
    }
    found
}

/// `markdown` with other addresses for its images. `new` gets each address and
/// can return another one, for which only what markdown needs is escaped.
pub fn with_images_at(markdown: &str, mut new: impl FnMut(&str) -> Option<String>) -> String {
    with_changes(markdown, |node, source| {
        let NodeValue::Image(image) = node else { return None };
        // Images by reference have their address elsewhere.
        let end = source.strip_suffix(')').filter(|source| source.starts_with("!["))?.len();
        Some((source.rfind("](")? + 2..end, new(&image.url)?))
    })
}

/// `markdown` with other addresses for its links to files. `new` gets each
/// link and can return what to write in its place, which has to be escaped.
/// Links by reference stay as they are.
pub fn with_links_at(markdown: &str, mut new: impl FnMut(&Link) -> Option<String>) -> String {
    let link = |url: &str, is_wikilink| {
        let target = urlencoding::decode(url).map_or_else(|_| url.to_owned(), |url| url.into_owned());
        Link { target, is_wikilink, line: 0 }
    };
    with_changes(markdown, |node, source| match node {
        NodeValue::WikiLink(found) => {
            // In a table the line before the text is escaped, and the source can
            // be a little short.
            let inner = source.strip_prefix("[[")?;
            let end = inner[..inner.find(['|', ']'])?].trim_end_matches('\\').len();
            Some((2..2 + end, new(&link(&found.url, true))?))
        }
        NodeValue::Link(found) if crate::images::is_local(&found.url) => {
            let end = source.strip_suffix(')').filter(|source| source.starts_with('['))?.len();
            let title = if found.title.is_empty() { String::new() } else { format!(" \"{}\"", found.title.replace('"', "\\\"")) };
            Some((source.rfind("](")? + 2..end, new(&link(&found.url, false))? + &title))
        }
        _ => None,
    })
}

/// `markdown` after `change`, which gets each node and its source, and can
/// return a part of that and what to write there.
fn with_changes(markdown: &str, mut change: impl FnMut(&NodeValue, &str) -> Option<(std::ops::Range<usize>, String)>) -> String {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
    let starts: Vec<usize> = std::iter::once(0).chain(markdown.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let at = |line: usize, column: usize| Some(starts.get(line.checked_sub(1)?)? + column.checked_sub(1)?);
    let mut changes = Vec::new();
    for node in root.descendants() {
        let node = node.data.borrow();
        let (from, to) = (node.sourcepos.start, node.sourcepos.end);
        let Some((from, to)) = at(from.line, from.column).zip(at(to.line, to.column + 1)) else { continue };
        let Some(source) = markdown.get(from..to) else { continue };
        if let Some((range, text)) = change(&node.value, source) {
            changes.push((from + range.start..from + range.end, text));
        }
    }
    let mut markdown = markdown.to_owned();
    changes.sort_by_key(|(range, _)| range.start);
    for (range, address) in changes.into_iter().rev() {
        markdown.replace_range(range, &address);
    }
    markdown
}

/// The `title` in the front matter, or else the first top-level heading.
pub fn title(markdown: &str) -> Option<String> {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
    let mut heading = None;
    for node in root.children() {
        match &node.data.borrow().value {
            NodeValue::FrontMatter(text) => {
                let title = text.lines().find_map(|line| line.strip_prefix("title:"));
                let title = title.map(|title| title.trim().trim_matches(['"', '\'']).trim());
                if let Some(title) = title.filter(|title| !title.is_empty()) {
                    return Some(title.to_owned());
                }
            }
            NodeValue::Heading(found) if found.level == 1 && heading.is_none() => {
                heading = Some(text_of(node)).filter(|text| !text.is_empty());
            }
            _ => {}
        }
    }
    heading
}

fn text_of<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for node in node.descendants() {
        match &node.data.borrow().value {
            NodeValue::Text(text) => out.push_str(text),
            NodeValue::Code(code) => out.push_str(&code.literal),
            NodeValue::Math(math) => out.push_str(&math.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// The syntax for what follows a code fence, such as `c++` or `rust,ignore`.
fn syntax_for(info: &str) -> Option<&'static SyntaxReference> {
    let name = info.split([',', ' ', '{', ':']).next().unwrap_or_default();
    SYNTAX_SET.find_syntax_by_token(name)
}

fn highlight_code_blocks(html: &str) -> String {
    CODE_BLOCK
        .replace_all(html, |caps: &Captures| {
            let info = html_escape::decode_html_entities(&caps[1]);
            let code = html_escape::decode_html_entities(&caps[2]);
            let syntax = syntax_for(&info).unwrap_or_else(|| SYNTAX_SET.find_syntax_plain_text());
            match highlight(&code, syntax) {
                Ok(highlighted) => {
                    format!(r#"<div class="shiki-wrapper"><pre><code>{highlighted}</code></pre></div>"#)
                }
                Err(_) => caps[0].to_string(),
            }
        })
        .into_owned()
}

fn highlight(code: &str, syntax: &SyntaxReference) -> Result<String, syntect::Error> {
    let mut generator =
        ClassedHTMLGenerator::new_with_class_style(syntax, &SYNTAX_SET, CLASS_STYLE);
    for line in LinesWithEndings::from(code) {
        generator.parse_html_for_line_which_includes_newline(line)?;
    }
    Ok(generator.finalize())
}

/// The colours of `code` for the Rich editor: how many bytes, and the class
/// for them, as in Preview. Nothing for an unknown language.
pub fn code_colours(language: &str, code: &str) -> Vec<(usize, String)> {
    let Some(syntax) = syntax_for(language) else { return Vec::new() };
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut colours: Vec<(usize, String)> = Vec::new();
    for line in LinesWithEndings::from(code) {
        let Ok(changes) = state.parse_line(line, &SYNTAX_SET) else { return Vec::new() };
        let mut at = 0;
        // Everything up to a change has the scopes from before it.
        let end = (line.len(), None);
        for (to, change) in changes.iter().map(|(to, change)| (*to, Some(change))).chain([end]) {
            if to > at {
                let class = class_of(&stack);
                match colours.last_mut().filter(|(_, last)| *last == class) {
                    Some((len, _)) => *len += to - at,
                    None => colours.push((to - at, class)),
                }
                at = to;
            }
            if change.is_some_and(|change| stack.apply(change).is_err()) {
                return Vec::new();
            }
        }
    }
    colours
}

/// The innermost scope that `styles/code.css` has a colour for.
fn class_of(stack: &ScopeStack) -> String {
    const COLOURED: &[&str] = &[
        "comment", "keyword", "storage", "constant.language", "constant.numeric", "string", "entity.name", "entity.other.attribute-name",
        "support.function", "support.type",
    ];
    let scope = stack.scopes.iter().rev().map(|scope| scope.build_string());
    let scope = scope.into_iter().find(|scope| COLOURED.iter().any(|coloured| scope.starts_with(coloured)));
    scope.map_or_else(String::new, |scope| {
        scope.split('.').map(|part| format!("syn-{part}")).collect::<Vec<_>>().join(" ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_images_other_addresses() {
        let change = |markdown| with_images_at(markdown, |url| url.strip_suffix(".png").map(|name| format!("{name}2.png")));
        assert_eq!(change("é ![a [b]](x.png \"t\") `![](x.png)`\n\n> ![](y%20z.png)\n- ![](w.jpg)"), "é ![a [b]](x2.png) `![](x.png)`\n\n> ![](y%20z2.png)\n- ![](w.jpg)");
        assert_eq!(change("![a][b]\n\n[b]: x.png"), "![a][b]\n\n[b]: x.png");
        assert_eq!(change("![](a.png)![](b.png)"), "![](a2.png)![](b2.png)");
    }

    #[test]
    fn test_code_colours_cover_the_code() {
        let code = "// é\nlet a = \"<b>\";\n";
        let colours = code_colours("rust", code);
        assert_eq!(colours.iter().map(|(len, _)| len).sum::<usize>(), code.len());
        assert!(colours[0].1.starts_with("syn-comment"));
        let mut at = 0;
        let string = colours.iter().find(|(len, class)| {
            at += len;
            class.contains("syn-string") && code[at - len..at].contains("<b>")
        });
        assert!(string.is_some(), "{colours:?}");
        assert!(code_colours("nonsense", code).is_empty());
    }

    #[test]
    fn draws_pieces_of_a_note() {
        let draw = |markdown| drawing(&MarkdownParser::parse(markdown));
        assert!(draw("$x^2$").starts_with("<math"));
        assert!(draw("$$\nx\n$$").starts_with("<span class=\"math-display\"><math"));
        assert!(draw("~~~~~~math\nx\n~~~~~~").contains("<math"));
        assert!(draw("~~~~~~mermaid\nflowchart LR\nA --> B\n~~~~~~").starts_with("<img class=\"diagram\""));
        assert!(draw("[[A note|that]]").contains(">that</a>"));
        assert!(draw("![a](https://x.org/a.png)").starts_with("<img "));
        assert_eq!(draw("![a](gone.png)"), "");
        assert_eq!(draw("![a][label]"), "");
    }

    #[test]
    fn test_basic_markdown() {
        let html = MarkdownParser::parse("# Hello\n\nWorld");
        assert!(html.contains("<h1"));
        assert!(html.contains("Hello"));
        assert!(html.contains("<p>World</p>"));
    }

    #[test]
    fn test_bold_italic() {
        let html = MarkdownParser::parse("**bold** and *italic*");
        assert!(html.contains("<strong>bold</strong>"));
        assert!(html.contains("<em>italic</em>"));
    }

    #[test]
    fn test_gfm_strikethrough() {
        let html = MarkdownParser::parse("~~deleted~~");
        assert!(html.contains("<del>deleted</del>"));
    }

    #[test]
    fn test_gfm_table() {
        let md = "| A | B |\n|---|---|\n| 1 | 2 |";
        let html = MarkdownParser::parse(md);
        assert!(html.contains("<table>"));
        assert!(html.contains("<td>1</td>"));
    }

    #[test]
    fn test_gfm_tasklist() {
        let md = "- [x] Done\n- [ ] Todo";
        let html = MarkdownParser::parse(md);
        assert!(html.contains("checked"));
        assert!(html.contains("type=\"checkbox\""));
    }

    #[test]
    fn test_fenced_code_block_highlighted() {
        let md = "```rust\nfn main() {}\n```";
        let html = MarkdownParser::parse(md);
        assert!(html.contains("shiki-wrapper"));
    }

    #[test]
    fn test_highlighted_code_has_no_inline_colours() {
        let html = MarkdownParser::parse("```rust\n// note\nlet a = \"<b>\";\n```");
        assert!(html.contains("syn-comment"));
        assert!(html.contains("syn-string"));
        assert!(html.contains("&lt;b&gt;"));
        assert!(!html.contains("style="));
    }

    #[test]
    fn test_languages_with_symbols_are_coloured() {
        for (info, code) in [("c++", "int a = 1;"), ("objective-c", "int a = 1;"), ("rust,ignore", "let a = 1;")] {
            let html = MarkdownParser::parse(&format!("```{info}\n{code}\n```"));
            assert!(html.contains("syn-constant"), "{info} gave {html}");
            assert!(!code_colours(info, code).is_empty(), "{info}");
        }
    }

    #[test]
    fn test_references() {
        let found = references("[[A b|c]] `[[no]]` [x](sub/y%20z.md) [w](https://a.b) ![i](i.png)");
        let link = |target: &str, is_wikilink| Link { target: target.into(), is_wikilink, line: 0 };
        assert_eq!(found.links, [link("A b", true), link("sub/y z.md", false)]);
        assert_eq!(found.images, 1);
    }

    #[test]
    fn test_footnotes() {
        let md = "Text[^1]\n\n[^1]: Footnote content";
        let html = MarkdownParser::parse(md);
        assert!(html.contains("footnote"));
    }

    #[test]
    fn test_autolink() {
        let html = MarkdownParser::parse("Visit https://example.com");
        assert!(html.contains("<a href=\"https://example.com\">"));
    }

    #[test]
    fn test_unknown_language_fallback() {
        let md = "```obscurelang\nsome code\n```";
        let html = MarkdownParser::parse(md);
        // Should still produce output (falls back to plain text highlighting)
        assert!(html.contains("shiki-wrapper") || html.contains("<pre"));
    }
}
