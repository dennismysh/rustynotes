//! A note as a Word document.

mod body;
mod math;
mod zip;

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use base64::Engine;
use comrak::nodes::NodeValue;
use comrak::{parse_document, Arena};
use serde::{Deserialize, Serialize};

use crate::markdown_parser::MarkdownParser;
use crate::{diagrams, images};
use body::{kind_of, Body, List};

const STYLES: &str = include_str!("styles.xml");
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NAMES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A picture that Word can't show, for the window to turn into one it can.
#[derive(Debug, Serialize)]
pub struct ToDraw {
    /// Where the picture is in the note: its address, or the diagram.
    key: String,
    /// The picture itself.
    url: String,
}

/// What the window made of it.
#[derive(Debug, Deserialize)]
pub struct DrawnPicture {
    key: String,
    /// In base64.
    png: String,
    width: f64,
    height: f64,
}

pub struct Drawn {
    png: Vec<u8>,
    width: f64,
    height: f64,
}

pub struct Document {
    pub bytes: Vec<u8>,
    /// Images on this computer that were not found.
    pub missing: usize,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            // XML can't have these at all, and Word would not open the file.
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The pictures in the note that have to be drawn first.
pub fn to_draw(markdown: &str, note: Option<&Path>) -> Vec<ToDraw> {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
    let mut found: Vec<ToDraw> = Vec::new();
    for node in root.descendants() {
        let (key, url) = match &node.data.borrow().value {
            NodeValue::CodeBlock(code) if code.info.split([' ', ',', '{']).next() == Some("mermaid") => {
                (code.literal.clone(), diagrams::address(&code.literal))
            }
            NodeValue::Image(image) => {
                let path = images::find(note.and_then(Path::parent), &image.url);
                let is_foreign = |path: &std::path::PathBuf| std::fs::read(path).is_ok_and(|bytes| kind_of(&bytes).is_none());
                (image.url.clone(), path.filter(is_foreign).and_then(|path| images::data_url(&path)))
            }
            _ => continue,
        };
        if let Some(url) = url.filter(|_| found.iter().all(|other| other.key != key)) {
            found.push(ToDraw { key, url });
        }
    }
    found
}

pub fn document(markdown: &str, note: Option<&Path>, drawn: Vec<DrawnPicture>) -> std::io::Result<Document> {
    // Its own thread, because equations need a large stack.
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(crate::math::STACK_SIZE);
        let made = thread.spawn_scoped(scope, || build(markdown, note, drawn))?.join();
        made.unwrap_or_else(|_| Err(std::io::Error::other("The note could not be converted")))
    })
}

fn build(markdown: &str, note: Option<&Path>, drawn: Vec<DrawnPicture>) -> std::io::Result<Document> {
    let drawn: HashMap<String, Drawn> = drawn
        .into_iter()
        .filter_map(|picture| {
            let png = base64::engine::general_purpose::STANDARD.decode(picture.png).ok()?;
            Some((picture.key, Drawn { png, width: picture.width, height: picture.height }))
        })
        .collect();
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
    let mut body = Body::new(note, &drawn);
    body.write(root);

    let title = escape(&super::html::title(markdown, note));
    let document = format!(
        "{HEAD}<w:document {NAMES}><w:body>{}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        body.xml
    );
    let footnotes = format!(
        "{HEAD}<w:footnotes {NAMES}><w:footnote w:type=\"separator\" w:id=\"0\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type=\"continuationSeparator\" w:id=\"1\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>{}</w:footnotes>",
        body.footnotes
    );

    let mut relations = String::new();
    for name in ["styles", "numbering", "footnotes"] {
        let _ = write!(relations, "<Relationship Id=\"{name}\" Type=\"{RELATIONS}/{name}\" Target=\"{name}.xml\"/>");
    }
    for (index, url) in body.links.iter().enumerate() {
        let (id, url) = (index + 1, escape(url));
        let _ = write!(relations, "<Relationship Id=\"link{id}\" Type=\"{RELATIONS}/hyperlink\" Target=\"{url}\" TargetMode=\"External\"/>");
    }
    for (index, picture) in body.pictures.iter().enumerate() {
        let id = index + 1;
        let _ = write!(relations, "<Relationship Id=\"picture{id}\" Type=\"{RELATIONS}/image\" Target=\"media/image{id}.{}\"/>", picture.extension);
    }

    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, content: String| files.push((name.into(), content.into_bytes()));
    add("[Content_Types].xml", types());
    add("_rels/.rels", relationships(&format!(
        "<Relationship Id=\"document\" Type=\"{RELATIONS}/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"core\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>"
    )));
    add("docProps/core.xml", format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{title}</dc:title></cp:coreProperties>"));
    add("word/document.xml", document);
    add("word/_rels/document.xml.rels", relationships(&relations));
    add("word/styles.xml", STYLES.into());
    add("word/numbering.xml", numbering(&body.lists));
    add("word/footnotes.xml", footnotes);
    let missing = body.missing;
    for (index, picture) in body.pictures.into_iter().enumerate() {
        files.push((format!("word/media/image{}.{}", index + 1, picture.extension), picture.bytes));
    }
    Ok(Document { bytes: zip::zip(&files)?, missing })
}

fn relationships(content: &str) -> String {
    format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{content}</Relationships>")
}

fn types() -> String {
    let mut out = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>");
    for kind in ["png", "jpeg", "gif", "bmp", "tiff"] {
        let _ = write!(out, "<Default Extension=\"{kind}\" ContentType=\"image/{kind}\"/>");
    }
    for (name, kind) in [("document", "document.main"), ("styles", "styles"), ("numbering", "numbering"), ("footnotes", "footnotes")] {
        let _ = write!(out, "<Override PartName=\"/word/{name}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml\"/>");
    }
    out.push_str("<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>");
    out
}

/// Two kinds of list, and one of either for each list in the note, so that each
/// starts at its own number.
fn numbering(lists: &[List]) -> String {
    let level = |level: usize, ordered: bool| {
        let (kind, text) = match (ordered, level % 3) {
            (true, 0) => ("decimal", format!("%{}.", level + 1)),
            (true, 1) => ("lowerLetter", format!("%{}.", level + 1)),
            (true, _) => ("lowerRoman", format!("%{}.", level + 1)),
            (false, 0) => ("bullet", "\u{2022}".into()),
            (false, 1) => ("bullet", "\u{25e6}".into()),
            (false, _) => ("bullet", "\u{25aa}".into()),
        };
        format!("<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{kind}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"340\"/></w:pPr></w:lvl>", (level + 1) * 420)
    };
    let kind = |id: usize| {
        let levels: String = (0..9).map(|at| level(at, id == 1)).collect();
        format!("<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{levels}</w:abstractNum>")
    };
    let mut out = format!("{HEAD}<w:numbering {NAMES}>{}{}", kind(0), kind(1));
    for (index, list) in lists.iter().enumerate() {
        let starts: String = (0..9).map(|at| format!("<w:lvlOverride w:ilvl=\"{at}\"><w:startOverride w:val=\"{}\"/></w:lvlOverride>", list.start)).collect();
        let starts = if list.ordered { starts } else { String::new() };
        let _ = write!(out, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/>{starts}</w:num>", index + 1, usize::from(list.ordered));
    }
    out.push_str("</w:numbering>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(markdown: &str) -> String {
        let arena = Arena::new();
        let root = parse_document(&arena, markdown, &MarkdownParser::default_options());
        let drawn = HashMap::new();
        let mut body = Body::new(None, &drawn);
        body.write(root);
        body.xml + &body.footnotes
    }

    #[test]
    fn writes_blocks() {
        assert!(body("# A & b").contains("<w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:rPr></w:rPr><w:t xml:space=\"preserve\">A &amp; b</w:t>"));
        assert!(body("1. a\n2. b").contains("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr>"));
        assert!(body("- [x] done").contains("\u{2611}"));
        assert!(body("```rs\na\n  b\n```").contains("<w:t xml:space=\"preserve\">a</w:t><w:br/><w:t xml:space=\"preserve\">  b</w:t>"));
        assert_eq!(body("|a|b|\n|-|-:|\n|c|d|").matches("<w:tc>").count(), 4);
        assert!(body("x[^1]\n\n[^1]: note").contains("<w:footnote w:id=\"2\">"));
        assert!(body("H<sub>2</sub>O").contains("<w:vertAlign w:val=\"subscript\"/></w:rPr><w:t xml:space=\"preserve\">2<"));
        assert!(body("<p>a <b>b</b></p>").contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">b<"));
        assert!(!body("<script>alert(1)</script>").contains("alert"));
        assert!(!body("a\u{b}b\u{1}").contains(['\u{b}', '\u{1}']));
        assert!(!body("[x](javascript:alert)").contains("hyperlink"));
    }

    #[test]
    fn counts_missing_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        std::fs::write(dir.path().join("b.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        let markdown = "![x](gone.png)\n\n![y](b.svg)\n\n```mermaid\nflowchart LR\nA --> B\n```";
        assert_eq!(document(markdown, Some(&note), Vec::new()).unwrap().missing, 1);
        let keys: Vec<String> = to_draw(markdown, Some(&note)).into_iter().map(|picture| picture.key).collect();
        assert_eq!(keys, ["b.svg", "flowchart LR\nA --> B\n"]);
    }

    /// To look at in Word: `WORD_IN=note.md WORD_OUT=note.docx cargo test`.
    #[test]
    fn converts_a_file() {
        let (Ok(from), Ok(to)) = (std::env::var("WORD_IN"), std::env::var("WORD_OUT")) else { return };
        let markdown = std::fs::read_to_string(&from).unwrap();
        std::fs::write(to, document(&markdown, Some(Path::new(&from)), Vec::new()).unwrap().bytes).unwrap();
    }
}
