//! The text of a note as the text of a Word document.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use comrak::nodes::{AlertType, AstNode, ListType, NodeValue, TableAlignment};
use once_cell::sync::Lazy;
use regex::Regex;

use super::{escape, math, Drawn};
use crate::images;

/// The width of the text on a page, in twentieths of a point.
const TEXT_WIDTH: i64 = 9360;
/// Of each level of a list, and of a quote.
const INDENT: i64 = 420;
/// The deepest level that Word has.
const MAX_LEVEL: usize = 8;

static TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?s)<!--.*?-->|<(/?)([a-zA-Z][a-zA-Z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>"#).unwrap());
static SOURCE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)\bsrc\s*=\s*["']([^"']*)["']"#).unwrap());
static ALT: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)\balt\s*=\s*["']([^"']*)["']"#).unwrap());

/// How text looks.
#[derive(Clone, Default)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    highlight: bool,
    code: bool,
    link: bool,
    /// `superscript` or `subscript`.
    raised: Option<&'static str>,
}

/// Where a block is.
#[derive(Clone, Default)]
struct Place {
    /// How far from the left.
    indent: i64,
    /// The colour of the line beside a quote or alert.
    quote: Option<&'static str>,
    /// How many lists it is in.
    lists: usize,
    /// The list that the next paragraph starts an item of.
    item: Option<usize>,
    /// What goes before the text of the next paragraph.
    lead: String,
    align: Option<&'static str>,
    footnote: bool,
    /// In a list whose items have no space between them.
    tight: bool,
}

pub struct List {
    pub ordered: bool,
    pub start: usize,
}

pub struct Picture {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

pub struct Body<'a> {
    pub folder: Option<PathBuf>,
    pub drawn: &'a HashMap<String, Drawn>,
    pub xml: String,
    pub footnotes: String,
    pub lists: Vec<List>,
    /// The addresses of links. They come after the pictures.
    pub links: Vec<String>,
    pub pictures: Vec<Picture>,
    /// Images on this computer that were not found.
    pub missing: usize,
    notes: HashMap<String, usize>,
    shapes: usize,
}

impl<'a> Body<'a> {
    pub fn new(note: Option<&Path>, drawn: &'a HashMap<String, Drawn>) -> Self {
        Self {
            folder: note.and_then(Path::parent).map(Path::to_path_buf),
            drawn,
            xml: String::new(),
            footnotes: String::new(),
            lists: Vec::new(),
            links: Vec::new(),
            pictures: Vec::new(),
            missing: 0,
            notes: HashMap::new(),
            shapes: 0,
        }
    }

    pub fn write<'n>(&mut self, root: &'n AstNode<'n>) {
        self.blocks(root, &mut Place::default());
    }

    fn blocks<'n>(&mut self, node: &'n AstNode<'n>, place: &mut Place) {
        for child in node.children() {
            self.block(child, place);
        }
    }

    fn block<'n>(&mut self, node: &'n AstNode<'n>, place: &mut Place) {
        let data = node.data.borrow();
        match &data.value {
            NodeValue::Paragraph => {
                let runs = self.inlines(node, &Look::default(), place);
                self.paragraph("", &runs, place);
            }
            NodeValue::Heading(heading) => {
                let runs = self.inlines(node, &Look::default(), place);
                self.paragraph(&format!("Heading{}", heading.level), &runs, place);
            }
            NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => {
                self.blocks(node, &mut Place { quote: Some("CFCBC5"), indent: place.indent + INDENT / 2, ..place.clone() });
            }
            NodeValue::Alert(alert) => {
                let title = alert.title.clone().unwrap_or_else(|| alert.alert_type.default_title().to_string());
                let colour = match alert.alert_type {
                    AlertType::Tip => "1A7F37",
                    AlertType::Important => "8250DF",
                    AlertType::Warning => "9A6700",
                    AlertType::Caution => "CF222E",
                    AlertType::Note => "0969DA",
                };
                let mut inner = Place { quote: Some(colour), indent: place.indent + INDENT / 2, ..place.clone() };
                let runs = format!("<w:r><w:rPr><w:b/><w:color w:val=\"{colour}\"/></w:rPr><w:t>{}</w:t></w:r>", escape(&title));
                self.paragraph("", &runs, &mut inner);
                self.blocks(node, &mut inner);
            }
            NodeValue::List(list) => {
                let id = self.lists.len();
                self.lists.push(List { ordered: list.list_type == ListType::Ordered, start: list.start });
                for item in node.children() {
                    let mut inner = Place {
                        lists: place.lists + 1,
                        indent: place.indent + INDENT,
                        item: Some(id),
                        tight: list.tight,
                        lead: String::new(),
                        ..place.clone()
                    };
                    if let NodeValue::TaskItem(task) = &item.data.borrow().value {
                        inner.item = None;
                        inner.lead = run(if task.symbol.is_some() { "\u{2611}\u{fe0e}\u{a0} " } else { "\u{2610}\u{a0} " }, &Look::default());
                    }
                    if item.first_child().is_none() {
                        self.paragraph("", "", &mut inner);
                    }
                    self.blocks(item, &mut inner);
                }
            }
            NodeValue::DescriptionTerm => {
                for paragraph in node.children() {
                    let runs = self.inlines(paragraph, &Look { bold: true, ..Look::default() }, place);
                    self.paragraph("", &runs, place);
                }
            }
            NodeValue::DescriptionDetails => self.blocks(node, &mut Place { indent: place.indent + INDENT, ..place.clone() }),
            NodeValue::CodeBlock(code) => self.code(&code.info, &code.literal, place),
            NodeValue::HtmlBlock(html) => {
                let mut looks = vec![Look::default()];
                let runs = self.html(&html.literal, &mut looks, place, true);
                if !runs.is_empty() {
                    self.paragraph("", &runs, place);
                }
            }
            NodeValue::ThematicBreak => {
                self.out(place).push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"CFCBC5\"/></w:pBdr></w:pPr></w:p>");
            }
            NodeValue::Table(table) => self.table(node, &table.alignments, place),
            NodeValue::FootnoteDefinition(note) => {
                let id = self.note(&note.name);
                let _ = write!(self.footnotes, "<w:footnote w:id=\"{id}\">");
                let mark = "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> </w:t></w:r>";
                let mut inner = Place { footnote: true, lead: mark.into(), ..Place::default() };
                self.blocks(node, &mut inner);
                if !inner.lead.is_empty() {
                    self.paragraph("", "", &mut inner);
                }
                self.footnotes.push_str("</w:footnote>");
            }
            NodeValue::FrontMatter(_) => {}
            _ => self.blocks(node, place),
        }
    }

    /// The id of a footnote. Word keeps 0 and 1 for itself.
    fn note(&mut self, name: &str) -> usize {
        let next = self.notes.len() + 2;
        *self.notes.entry(name.to_owned()).or_insert(next)
    }

    fn out(&mut self, place: &Place) -> &mut String {
        if place.footnote { &mut self.footnotes } else { &mut self.xml }
    }

    fn paragraph(&mut self, style: &str, runs: &str, place: &mut Place) {
        let mut properties = String::new();
        let style = match style {
            "" if place.footnote => "FootnoteText",
            "" if place.lists > 0 && place.tight => "ListParagraph",
            "" if place.quote == Some("CFCBC5") => "Quote",
            style => style,
        };
        if !style.is_empty() {
            let _ = write!(properties, "<w:pStyle w:val=\"{style}\"/>");
        }
        let item = place.item.take();
        if let Some(list) = item {
            let level = (place.lists - 1).min(MAX_LEVEL);
            let _ = write!(properties, "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{}\"/></w:numPr>", list + 1);
        }
        if let Some(colour) = place.quote {
            let _ = write!(properties, "<w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"10\" w:color=\"{colour}\"/></w:pBdr>");
        }
        if place.indent > 0 {
            let own = if style == "Code" { 120 } else { 0 };
            let hanging = if item.is_some() || !place.lead.is_empty() && !place.footnote { " w:hanging=\"340\"" } else { "" };
            let _ = write!(properties, "<w:ind w:left=\"{}\"{hanging}/>", place.indent + own);
        }
        if let Some(align) = place.align {
            let _ = write!(properties, "<w:jc w:val=\"{align}\"/>");
        }
        let lead = std::mem::take(&mut place.lead);
        let _ = write!(self.out(place), "<w:p><w:pPr>{properties}</w:pPr>{lead}{runs}</w:p>");
    }

    fn code(&mut self, info: &str, text: &str, place: &mut Place) {
        let language = info.split([' ', ',', '{']).next().unwrap_or_default();
        if language == "math" {
            if let Some(equation) = math::equation(text.trim(), true) {
                let runs = format!("<m:oMathPara>{equation}</m:oMathPara>");
                return self.paragraph("", &runs, place);
            }
        }
        if language == "mermaid" && !place.footnote {
            if let Some(runs) = self.drawn(text, "Diagram", place) {
                return self.paragraph("", &runs, &mut Place { align: Some("center"), ..place.clone() });
            }
        }
        let lines: Vec<String> = text.trim_end_matches('\n').split('\n').map(|line| format!("<w:t xml:space=\"preserve\">{}</w:t>", escape(line))).collect();
        self.paragraph("Code", &format!("<w:r>{}</w:r>", lines.join("<w:br/>")), place);
    }

    fn table<'n>(&mut self, node: &'n AstNode<'n>, aligns: &[TableAlignment], place: &mut Place) {
        let columns = aligns.len().max(1) as i64;
        let width = TEXT_WIDTH - place.indent;
        let mut xml = format!(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"NoteTable\"/><w:tblW w:w=\"{width}\" w:type=\"dxa\"/><w:tblInd w:w=\"{}\" w:type=\"dxa\"/><w:tblLook w:val=\"0020\" w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"1\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>{}</w:tblGrid>",
            place.indent,
            format!("<w:gridCol w:w=\"{}\"/>", width / columns).repeat(columns as usize),
        );
        for row in node.children() {
            let is_header = matches!(row.data.borrow().value, NodeValue::TableRow(true));
            xml.push_str("<w:tr>");
            if is_header {
                xml.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            for (cell, align) in row.children().zip(aligns) {
                let look = Look { bold: is_header, ..Look::default() };
                let runs = self.inlines(cell, &look, &Place { footnote: place.footnote, ..Place::default() });
                let align = match align {
                    TableAlignment::Center => "<w:jc w:val=\"center\"/>",
                    TableAlignment::Right => "<w:jc w:val=\"right\"/>",
                    _ => "",
                };
                let _ = write!(
                    xml,
                    "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p><w:pPr><w:spacing w:after=\"0\"/>{align}</w:pPr>{runs}</w:p></w:tc>",
                    width / columns
                );
            }
            xml.push_str("</w:tr>");
        }
        // Word joins tables that have nothing between them.
        xml.push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"60\" w:line=\"120\" w:lineRule=\"exact\"/></w:pPr></w:p>");
        self.out(place).push_str(&xml);
    }

    // ---- Text ----

    fn inlines<'n>(&mut self, node: &'n AstNode<'n>, look: &Look, place: &Place) -> String {
        let mut out = String::new();
        // The formatting of HTML tags, which are not around what is in them.
        let mut looks = vec![look.clone()];
        for child in node.children() {
            let look = looks.last().cloned().unwrap_or_default();
            if let NodeValue::HtmlInline(html) = &child.data.borrow().value {
                out.push_str(&self.html(html, &mut looks, place, false));
            } else {
                out.push_str(&self.inline(child, &look, place));
            }
        }
        out
    }

    fn inline<'n>(&mut self, node: &'n AstNode<'n>, look: &Look, place: &Place) -> String {
        let look = look.clone();
        match &node.data.borrow().value {
            NodeValue::Text(text) => run(text, &look),
            NodeValue::SoftBreak => run(" ", &look),
            NodeValue::LineBreak => "<w:r><w:br/></w:r>".into(),
            NodeValue::Code(code) => run(&code.literal, &Look { code: true, ..look }),
            NodeValue::Emph => self.inlines(node, &Look { italic: true, ..look }, place),
            NodeValue::Strong => self.inlines(node, &Look { bold: true, ..look }, place),
            NodeValue::Strikethrough => self.inlines(node, &Look { strike: true, ..look }, place),
            NodeValue::Link(link) => {
                let is_web = ["http://", "https://", "mailto:", "tel:"].iter().any(|scheme| link.url.to_lowercase().starts_with(scheme));
                if !is_web || place.footnote {
                    return self.inlines(node, &look, place);
                }
                let runs = self.inlines(node, &Look { link: true, ..look }, place);
                self.linked(&link.url, &runs)
            }
            NodeValue::WikiLink(_) => self.inlines(node, &look, place),
            NodeValue::Image(image) => {
                let mut alt = String::new();
                for child in node.descendants() {
                    match &child.data.borrow().value {
                        NodeValue::Text(text) => alt.push_str(text),
                        NodeValue::Code(code) => alt.push_str(&code.literal),
                        _ => {}
                    }
                }
                self.image(&image.url, &alt, &look, place)
            }
            NodeValue::Math(math) => {
                let source = math.literal.trim();
                match math::equation(source, math.display_math) {
                    Some(equation) if math.display_math => format!("<m:oMathPara>{equation}</m:oMathPara>"),
                    Some(equation) => equation,
                    None => run(source, &Look { code: true, ..look }),
                }
            }
            NodeValue::FootnoteReference(note) => {
                let id = self.note(&note.name);
                format!("<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{id}\"/></w:r>")
            }
            _ => self.inlines(node, &look, place),
        }
    }

    fn linked(&mut self, url: &str, runs: &str) -> String {
        // Word can't open a document with an address that is not a proper one.
        let mut address = String::new();
        for byte in url.bytes() {
            if byte.is_ascii_graphic() && !b"<>\"{}|\\^`".contains(&byte) {
                address.push(byte.into());
            } else {
                let _ = write!(address, "%{byte:02X}");
            }
        }
        self.links.push(address);
        format!("<w:hyperlink r:id=\"link{}\">{runs}</w:hyperlink>", self.links.len())
    }

    /// HTML in the note: a few tags, and otherwise only the text. A `block` has
    /// all of its text here, and others only their tags.
    fn html(&mut self, html: &str, looks: &mut Vec<Look>, place: &Place, block: bool) -> String {
        let mut out = String::new();
        let mut last = 0;
        let mut hidden = false;
        let mut words = |out: &mut String, text: &str, looks: &[Look], hidden: bool| {
            if block && !hidden && !text.trim().is_empty() {
                let text = html_escape::decode_html_entities(text);
                let mut joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.starts_with(char::is_whitespace) && !out.is_empty() {
                    joined.insert(0, ' ');
                }
                if text.ends_with([' ', '\n']) {
                    joined.push(' ');
                }
                out.push_str(&run(&joined, looks.last().unwrap_or(&Look::default())));
            }
        };
        for tag in TAG.captures_iter(html) {
            let whole = tag.get(0).expect("a match has a whole");
            words(&mut out, &html[last..whole.start()], looks, hidden);
            last = whole.end();
            let Some(name) = tag.get(2).map(|name| name.as_str().to_ascii_lowercase()) else { continue };
            let closes = !tag[1].is_empty();
            let mut look = looks.last().cloned().unwrap_or_default();
            match name.as_str() {
                "br" | "p" | "div" | "tr" | "li" | "summary" if name == "br" || closes => {
                    out.push_str("<w:r><w:br/></w:r>");
                    continue;
                }
                "img" => {
                    let get = |pattern: &Regex| pattern.captures(&tag[3]).map(|caps| html_escape::decode_html_entities(&caps[1]).into_owned());
                    if let Some(source) = get(&SOURCE) {
                        out.push_str(&self.image(&source, &get(&ALT).unwrap_or_default(), &look, place));
                    }
                    continue;
                }
                "script" | "style" => {
                    hidden = !closes;
                    continue;
                }
                "b" | "strong" => look.bold = true,
                "i" | "em" => look.italic = true,
                "s" | "del" | "strike" => look.strike = true,
                "u" | "ins" => look.underline = true,
                "mark" => look.highlight = true,
                "code" | "kbd" | "samp" => look.code = true,
                "sup" => look.raised = Some("superscript"),
                "sub" => look.raised = Some("subscript"),
                _ => continue,
            }
            if !closes {
                looks.push(look);
            } else if looks.len() > 1 {
                looks.pop();
            }
        }
        words(&mut out, &html[last..], looks, hidden);
        while let Some(rest) = out.strip_suffix("<w:r><w:br/></w:r>").filter(|_| block) {
            out.truncate(rest.len());
        }
        out
    }

    // ---- Pictures ----

    fn image(&mut self, source: &str, alt: &str, look: &Look, place: &Place) -> String {
        let fallback = if alt.is_empty() { source } else { alt };
        if place.footnote {
            return run(fallback, look);
        }
        if let Some(runs) = self.drawn(source, alt, place) {
            return runs;
        }
        let bytes = if let Some(data) = source.strip_prefix("data:").and_then(|data| data.split_once(";base64,")) {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(data.1.trim()).ok()
        } else if images::is_local(source) {
            let bytes = images::find(self.folder.as_deref(), source).and_then(|path| std::fs::read(path).ok());
            self.missing += usize::from(bytes.is_none());
            bytes
        } else {
            // On the web, so it is not in here.
            let runs = run(fallback, &Look { link: true, ..look.clone() });
            return self.linked(source, &runs);
        };
        let picture = bytes.and_then(|bytes| {
            let size = imagesize::blob_size(&bytes).ok()?;
            self.picture(bytes, (size.width as f64, size.height as f64), alt, place)
        });
        picture.unwrap_or_else(|| run(&format!("[{fallback}]"), look))
    }

    /// A picture that the window drew, because Word can't.
    fn drawn(&mut self, key: &str, alt: &str, place: &Place) -> Option<String> {
        let drawn = self.drawn.get(key)?;
        self.picture(drawn.png.clone(), (drawn.width, drawn.height), alt, place)
    }

    /// `size` is in pixels, 96 in an inch.
    fn picture(&mut self, bytes: Vec<u8>, (width, height): (f64, f64), alt: &str, place: &Place) -> Option<String> {
        const PIXEL: f64 = 9525.0;
        let extension = kind_of(&bytes)?;
        if width < 1.0 || height < 1.0 {
            return None;
        }
        let room = (TEXT_WIDTH - place.indent).max(1000) as f64 / 15.0;
        // No taller than a page.
        let scale = (room / width).min(860.0 / height).min(1.0);
        let (width, height) = ((width * scale * PIXEL) as i64, (height * scale * PIXEL) as i64);
        self.pictures.push(Picture { bytes, extension });
        self.shapes += 1;
        let (id, picture, alt) = (self.shapes, self.pictures.len(), escape(alt));
        Some(format!(
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{width}\" cy=\"{height}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\" descr=\"{alt}\"/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{alt}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"picture{picture}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
        ))
    }
}

/// The extension for a picture that Word can show.
pub fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "tiff",
        _ => return None,
    })
}

fn run(text: &str, look: &Look) -> String {
    let mut properties = String::new();
    if look.code || look.link {
        let _ = write!(properties, "<w:rStyle w:val=\"{}\"/>", if look.code { "InlineCode" } else { "Hyperlink" });
    }
    for (is_on, tag) in [(look.bold, "<w:b/>"), (look.italic, "<w:i/>"), (look.strike, "<w:strike/>")] {
        if is_on {
            properties.push_str(tag);
        }
    }
    if look.highlight {
        properties.push_str("<w:highlight w:val=\"yellow\"/>");
    }
    if look.underline {
        properties.push_str("<w:u w:val=\"single\"/>");
    }
    if let Some(raised) = look.raised {
        let _ = write!(properties, "<w:vertAlign w:val=\"{raised}\"/>");
    }
    format!("<w:r><w:rPr>{properties}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", escape(text))
}
