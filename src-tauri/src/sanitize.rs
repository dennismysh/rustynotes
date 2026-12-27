//! Takes everything out of a note's HTML that could run, or cover the app.
//!
//! Notes come from anywhere, and the page that shows them can call the app's
//! own commands, which read and write files. The content security policy in
//! `tauri.conf.json` is the second line of defence for the app; exported pages
//! have only this one.

use std::borrow::Cow;

use ammonia::Builder;

/// Classes that comrak writes and `math.rs`, `markdown_parser.rs` or the
/// stylesheets look for. A note must not use the app's own.
const CLASSES: [&str; 5] = ["language-", "markdown-alert", "footnote", "anchor", "math-"];

const STYLES: [&str; 7] =
    ["background-color", "color", "font-style", "font-weight", "text-align", "text-decoration", "width"];

/// Clean `html`, as comrak wrote it. `image` gets the address of each image
/// and can return another one.
pub fn sanitize(html: &str, image: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> String {
    Builder::default()
        .add_tags(["input", "section", "video", "audio", "source"])
        .add_generic_attributes(["id", "class", "align", "style", "aria-hidden", "aria-label", "data-math-style"])
        .add_tag_attributes(
            "a",
            ["data-wikilink", "data-footnote-ref", "data-footnote-backref", "data-footnote-backref-idx"],
        )
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .set_tag_attribute_value("input", "type", "checkbox")
        .set_tag_attribute_value("input", "disabled", "")
        .add_tag_attributes("section", ["data-footnotes"])
        .add_tag_attributes("details", ["open"])
        .add_tag_attributes("video", ["src", "controls", "poster", "width", "height"])
        .add_tag_attributes("audio", ["src", "controls"])
        .add_tag_attributes("source", ["src", "type"])
        .filter_style_properties(STYLES.into())
        // Only for images, see below.
        .add_url_schemes(["data"])
        .link_rel(None)
        .attribute_filter(move |tag, name, value| match (tag, name) {
            ("img", "src") => match image(value) {
                Some(address) => Some(Cow::Owned(address)),
                None => (!is_data(value) || starts_with(value, "data:image/")).then_some(Cow::Borrowed(value)),
            },
            (_, "class") => {
                let keep = |class: &&str| CLASSES.iter().any(|known| class.starts_with(known));
                let classes: Vec<&str> = value.split_whitespace().filter(keep).collect();
                (!classes.is_empty()).then(|| Cow::Owned(classes.join(" ")))
            }
            (_, "href" | "src" | "poster" | "cite") if is_data(value) => None,
            _ => Some(Cow::Borrowed(value)),
        })
        .clean(html)
        .to_string()
}

fn starts_with(value: &str, start: &str) -> bool {
    value.trim_start().get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start))
}

fn is_data(value: &str) -> bool {
    starts_with(value, "data:")
}

#[cfg(test)]
mod tests {
    use crate::markdown_parser::MarkdownParser;

    #[test]
    fn nothing_in_a_note_can_run() {
        for note in [
            "<script>alert(1)</script>",
            "Hi <img src=x onerror=\"alert(1)\">",
            "<svg onload=alert(1)></svg>",
            "<details open ontoggle=alert(1)>x</details>",
            "[x](javascript:alert(1))",
            "<a href=\"&#106;avascript:alert(1)\">x</a>",
            "<a href=\"data:text/html,alert(1)\">x</a>",
            "<iframe srcdoc=\"alert(1)\"></iframe>",
            "<form action=\"https://example.com\"><button>alert(1)</button></form>",
            "<math><mtext><img src=x onerror=alert(1)></mtext></math>",
            "<meta http-equiv=refresh content=\"0;url=https://example.com\">",
            "<style>* { background: url(https://example.com) }</style>",
            "$\\text{<img src=x onerror=alert(1)>}$",
            "```\"><img/src=x/onerror=alert(1)>\ncode\n```",
        ] {
            let html = MarkdownParser::parse(note).to_lowercase();
            for bad in [
                "<script", "<svg", "<iframe", "<form", "<button", "<meta", "<style", "javascript:", "data:text", "<img/src",
            ] {
                assert!(!html.contains(bad), "{note} gave {html}");
            }
            // Text may say `onerror`, a tag may not.
            for tag in html.split('<').skip(1).filter_map(|rest| rest.split('>').next()) {
                assert!(!tag.contains("onerror=") && !tag.contains("onload") && !tag.contains("ontoggle"), "{note} gave {html}");
            }
        }
    }

    #[test]
    fn a_note_cannot_cover_the_app() {
        let html = MarkdownParser::parse("<div class=\"modal-overlay\" style=\"position: fixed; color: red\">x</div>");
        assert!(!html.contains("modal-overlay") && !html.contains("position"), "{html}");
        assert!(html.contains("color:red"), "{html}");
    }

    #[test]
    fn harmless_html_stays() {
        for html in [
            "<kbd>Cmd</kbd>",
            "<sub>2</sub>",
            "<mark>x</mark>",
            "<p align=\"center\">x</p>",
            "<img src=\"data:image/png;base64,AAAA\" width=\"20\">",
            "<img src=\"https://example.com/a.png\" alt=\"a b\">",
        ] {
            assert!(MarkdownParser::parse(html).contains(html), "{html} gave {}", MarkdownParser::parse(html));
        }
        let html = MarkdownParser::parse("<details open>\n<summary>More</summary>\n\nText\n\n</details>");
        assert!(html.contains("<details open=\"\">") && html.contains("<summary>More</summary>"), "{html}");
    }

    #[test]
    fn what_markdown_makes_stays() {
        let html = MarkdownParser::parse(
            "# One\n\n[[Two]] [one](#one)\n\n- [x] done\n\n> [!TIP]\n> Yes\n\nNote[^1]\n\n[^1]: Here.\n\n| a |\n|--:|\n| 1 |",
        );
        for part in [
            "id=\"one\"",
            "href=\"#one\"",
            "href=\"Two\" data-wikilink=\"true\"",
            "type=\"checkbox\"",
            "checked=\"\"",
            "disabled=\"\"",
            "markdown-alert-tip",
            "class=\"footnotes\"",
            "href=\"#fn-1\"",
            "id=\"fnref-1\"",
            "align=\"right\"",
        ] {
            assert!(html.contains(part), "no {part} in {html}");
        }
    }
}
