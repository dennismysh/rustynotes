//! A note as a web page that needs nothing else, and as formatted text for
//! other apps.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::diagrams::Colors;
use crate::images;
use crate::markdown_parser::{self, MarkdownParser};

const STYLES: &str = concat!(
    include_str!("../../../styles/math.css"),
    include_str!("../../../styles/code.css"),
    include_str!("../../../styles/diagrams.css"),
    include_str!("../../../styles/export.css"),
);

pub struct Page {
    pub html: String,
    /// Images on this computer that were not found.
    pub missing: usize,
}

/// What to do with each image: build it in, and count the ones that are gone.
fn embed(note: Option<&Path>) -> (impl Fn(&str) -> Option<String> + Send + Sync + 'static, Arc<AtomicUsize>) {
    let folder = note.and_then(Path::parent).map(Path::to_path_buf);
    let missing = Arc::new(AtomicUsize::new(0));
    let count = missing.clone();
    let image = move |src: &str| {
        let data = images::find(folder.as_deref(), src).and_then(|path| images::data_url(&path));
        if data.is_none() && images::is_local(src) {
            count.fetch_add(1, Ordering::Relaxed);
        }
        data
    };
    (image, missing)
}

/// The note at `note` as a page. A note that was never saved has no path.
pub fn page(markdown: &str, note: Option<&Path>) -> Page {
    let (image, missing) = embed(note);
    let body = markdown_parser::unlink_wikilinks(&MarkdownParser::parse_with_images(markdown, &Colors::new(), image));
    let title = title(markdown, note);
    let title = html_escape::encode_text(&title);
    let html = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"UTF-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
         <title>{title}</title>\n<style>{STYLES}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n"
    );
    Page { html, missing: missing.load(Ordering::Relaxed) }
}

/// The note for pasting into Mail, Word or Google Docs.
pub fn formatted(markdown: &str, note: Option<&Path>) -> String {
    MarkdownParser::parse_for_pasting(markdown, embed(note).0)
}

/// What the note calls itself, or else its file name.
pub fn title(markdown: &str, note: Option<&Path>) -> String {
    markdown_parser::title(markdown)
        .or_else(|| Some(note?.file_stem()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Untitled".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(markdown: &str) -> String {
        page(markdown, None).html
    }

    #[test]
    fn page_has_the_note_and_styles() {
        let html = html("# Hello\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n$x^2$\n\n```rust\nfn main() {}\n```");
        assert!(html.starts_with("<!DOCTYPE html>"));
        for part in ["Hello</h1>", "<table>", "<msup>", ".math-display", "class=\"syn-", ".syn-storage", "@media print"] {
            assert!(html.contains(part), "no {part}");
        }
    }

    #[test]
    fn title_is_what_the_note_says() {
        let path = Some(Path::new("/notes/Tide pools.md"));
        assert_eq!(title("---\ntitle: \"A & B\"\ntags: x\n---\n\n# Other", path), "A & B");
        assert_eq!(title("Text\n\n# The *real* `title`\n\n# Other", path), "The real title");
        assert_eq!(title("## Smaller\n\nText", path), "Tide pools");
        assert_eq!(title("", None), "Untitled");
        assert!(html("# A < B").contains("<title>A &lt; B</title>"));
    }

    #[test]
    fn images_are_built_in() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.png"), "x").unwrap();
        let page = page(
            "![a](a.png) ![gone](gone.png) ![web](https://example.com/a.png)",
            Some(&dir.path().join("note.md")),
        );
        assert!(page.html.contains("<img src=\"data:image/png;base64,eA==\" alt=\"a\">"), "{}", page.html);
        assert!(page.html.contains("src=\"https://example.com/a.png\""));
        assert_eq!(page.missing, 1);
    }

    #[test]
    fn diagrams_are_built_in() {
        let html = html("```mermaid\nflowchart LR\nA --> B\n```");
        assert!(html.contains("<img class=\"diagram\"") && html.contains(".diagram {"), "{html}");
    }

    #[test]
    fn wikilinks_do_not_lead_nowhere() {
        let html = html("See [[Method notes]] and [site](https://example.com).");
        assert!(html.contains("<a class=\"wikilink\">Method notes</a>"), "{html}");
        assert!(html.contains("<a href=\"https://example.com\">"));
    }

    #[test]
    fn formatted_text_suits_other_apps() {
        let html = formatted("# A\n\n- [x] one\n- [ ] two\n\n$a_1 < b_2$\n\n```rust\nlet a = 1;\n```\n\n|a|\n|-|\n|1|\n\n[[Two]]", None);
        for part in ["<h1>A</h1>", "\u{2611} one", "\u{2610} two", "$a_1 &lt; b_2$", "let a = 1;", "<td style=", "Two"] {
            assert!(html.contains(part), "no {part} in {html}");
        }
        for part in ["<input", "<math", "syn-", "href=\"Two\""] {
            assert!(!html.contains(part), "{part} in {html}");
        }
    }
}
