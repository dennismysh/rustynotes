//! Draws the ```` ```mermaid ```` blocks of a note.
//!
//! A drawing goes into the page as an image. A web view doesn't run or load
//! anything from inside an image, whatever the note made the drawing contain.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use merman::svg::SvgPipeline;
use merman::theme::{Appearance, Color, ResolvedTheme, ThemeCompiler, ThemeSelection};
use merman::{OperationControl, RenderError, RenderOutput, RenderRequest, Renderer, SvgRequest};
use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use rustynotes_common::ThemeData;
use serde_json::json;

/// The colours of a theme, as in `styles/themes`.
pub type Colors = HashMap<String, String>;

/// How long the diagrams of one note may take together. The page waits for it.
const TIME: Duration = Duration::from_millis(1_500);
/// Diagrams nest, and the library recurses.
const STACK_SIZE: usize = 64 * 1024 * 1024;
/// How many drawings to keep. Typing next to a diagram should not redraw it.
const KEPT: usize = 64;

const TOO_LARGE: &str = "This diagram is too large to draw";

static BLOCK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"<pre><code class="language-mermaid">([^<]*)</code></pre>"#).unwrap());
static TITLE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?m)^\s*(?:accTitle\s*:|title\b:?|pie\s+title\b)\s*(\S.*?)\s*$").unwrap());
static SIZE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"^<svg[^>]*? viewBox="\S+ \S+ ([\d.]+) ([\d.]+)""#).unwrap());

/// What the exported and printed page uses, and what is missing in a theme.
static LIGHT: Lazy<Colors> = Lazy::new(|| {
    let theme: ThemeData = serde_json::from_str(include_str!("../../styles/themes/default-light.json")).unwrap();
    theme.colors
});

/// A drawing, or why there is none, for each source and set of colours.
type Drawings = HashMap<(String, String), Result<String, String>>;
static DRAWN: Lazy<Mutex<Drawings>> = Lazy::new(Mutex::default);

/// Replace every diagram in `html` with an image, in `colors`, or in those of
/// the light theme where one is missing. A diagram that can't be drawn stays
/// visible as its source, with the reason.
pub fn render_diagrams<'a>(html: &'a str, colors: &Colors) -> Cow<'a, str> {
    if !BLOCK.is_match(html) {
        return Cow::Borrowed(html);
    }
    let theme = theme_document(colors);
    let until = Instant::now() + TIME;
    BLOCK.replace_all(html, |caps: &Captures| {
        let source = html_escape::decode_html_entities(&caps[1]);
        match drawing(&source, &theme, until) {
            Ok(svg) => image(&source, &svg),
            Err(reason) => format!(
                "<div class=\"diagram-error\"><p>{}</p><pre><code>{}</code></pre></div>",
                html_escape::encode_text(&reason),
                &caps[1],
            ),
        }
    })
}

/// The diagram as the address of a picture, in the colours for paper. `None` if
/// it has an error.
pub fn address(source: &str) -> Option<String> {
    let theme = theme_document(&Colors::new());
    drawing(source, &theme, Instant::now() + TIME).ok().map(|svg| data_url(&svg))
}

fn data_url(svg: &str) -> String {
    format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

fn image(source: &str, svg: &str) -> String {
    let title = TITLE.captures(source).map_or(String::new(), |caps| format!(": {}", &caps[1]));
    let size = SIZE.captures(svg).map_or(String::new(), |caps| {
        let round = |text: &str| text.parse::<f64>().unwrap_or_default().ceil();
        format!(" width=\"{}\" height=\"{}\"", round(&caps[1]), round(&caps[2]))
    });
    format!(
        "<img class=\"diagram\" alt=\"Diagram{}\"{size} src=\"{}\">",
        html_escape::encode_double_quoted_attribute(&title),
        data_url(svg),
    )
}

/// The diagram as SVG, from the last time if possible.
fn drawing(source: &str, theme: &str, until: Instant) -> Result<String, String> {
    let key = (source.to_owned(), theme.to_owned());
    if let Some(drawn) = DRAWN.lock().ok().and_then(|drawn| drawn.get(&key).cloned()) {
        return drawn;
    }
    let draw = || {
        // Its own thread, for the stack, and because the library might panic.
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new().stack_size(STACK_SIZE);
            thread.spawn_scoped(scope, || draw(source, theme, until)).ok()?.join().ok()
        })
    };
    let drawn = draw().unwrap_or_else(|| Err("This diagram could not be drawn".into()));
    // Out of time may be the fault of the diagrams before it.
    if drawn.as_ref().err().is_none_or(|reason| reason != TOO_LARGE) {
        if let Ok(mut kept) = DRAWN.lock() {
            if kept.len() >= KEPT {
                kept.clear();
            }
            kept.insert(key, drawn.clone());
        }
    }
    drawn
}

fn draw(source: &str, theme: &str, until: Instant) -> Result<String, String> {
    let theme = compile(theme).ok_or("The theme's colours could not be used")?;
    let render = |pipeline: Option<SvgPipeline>| {
        let mut request = SvgRequest::default()
            .with_auto_output_profile()
            .with_native_theme(ThemeSelection::compiled(theme.clone()));
        request.pipeline = pipeline;
        let control = OperationControl::new().with_deadline(until.saturating_duration_since(Instant::now()));
        match Renderer::new().render(RenderRequest::svg(source, control, request))? {
            RenderOutput::Svg(Some(svg)) => Ok(svg.into_parts().0),
            _ => Err(RenderError::NoDiagram),
        }
    };
    // On its own, the library writes most diagrams in a compact form that is
    // ten times faster. The rest, such as those with formatted labels, come
    // with a stylesheet and HTML, which not everything that opens an exported
    // page can draw. The pipeline makes that plain SVG, and also adapts text to
    // a box's own colour.
    let compact = if source.contains("fill:") { None } else { Some(render(None)) };
    match compact {
        Some(Ok(svg)) if !svg.contains("<style") => Ok(svg),
        Some(Err(error)) => Err(reason(&error, source)),
        _ => render(Some(SvgPipeline::resvg_safe())).map_err(|error| reason(&error, source)),
    }
}

fn reason(error: &RenderError, source: &str) -> String {
    const UNKNOWN: &str = "This is not a kind of diagram that RustyNotes knows";
    match error {
        RenderError::NoDiagram => UNKNOWN.into(),
        RenderError::Cancelled(_) | RenderError::ResourceLimitExceeded(_) => TOO_LARGE.into(),
        RenderError::Parse(error) => {
            let details = error.terminal_diagnostic_details();
            if details.diagram_type.is_none() {
                return UNKNOWN.into();
            }
            // What was expected instead is a list of the parser's own names.
            match details.span.and_then(|span| source.get(..span.start)) {
                Some(before) => format!("This diagram has a mistake in line {}", before.split('\n').count()),
                None => "This diagram has a mistake in it".into(),
            }
        }
        _ => "This diagram uses something that RustyNotes can't draw yet".into(),
    }
}

/// `colors` as a theme for the library.
fn theme_document(colors: &Colors) -> String {
    let color = |key: &str| {
        let read = |colors: &Colors| Color::parse(colors.get(key)?).ok();
        read(colors).or_else(|| read(&LIGHT)).unwrap_or(Color::TRANSPARENT)
    };
    let (canvas, text) = (color("bg-primary"), color("text-primary"));
    let inks = ["accent", "alert-tip", "alert-important", "alert-warning", "alert-caution"].map(color);
    let look = json!({
        "seed": { "canvas": canvas, "surface": color("surface"), "ink": text, "accent": color("accent") },
        "roles": {
            "surface.container": color("bg-secondary"),
            "stroke.border": color("text-muted"),
            "stroke.connector": color("text-muted"),
            "stroke.guide": color("border"),
            "text.muted": color("text-secondary"),
            "text.title": text,
        },
        "data": { "ink": inks, "fill": inks.map(|ink| ink.composite(canvas, 0.3)), "fill_ink": text },
    });
    json!({
        "schema_version": 2,
        "id": "rustynotes",
        "name": "RustyNotes",
        "typography": {
            "sans": ["-apple-system", "BlinkMacSystemFont", "Helvetica Neue", "Arial", "sans-serif"],
            "mono": ["SF Mono", "Menlo", "monospace"],
            "base_size_px": 14,
            "title_weight": 600,
            "label_weight": 400,
        },
        "form": { "radius": 6, "container_radius": 8, "elevation": "flat" },
        // The look is the same for both, and `compile` picks one.
        "appearances": { "light": look, "dark": look },
    })
    .to_string()
}

fn compile(document: &str) -> Option<Arc<ResolvedTheme>> {
    ThemeCompiler::new().compile_json(document.as_bytes(), Some(Appearance::Light)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown_parser::MarkdownParser;

    fn parse(source: &str) -> String {
        MarkdownParser::parse(&format!("```mermaid\n{source}\n```"))
    }

    /// The SVG inside the image in `html`.
    fn svg(html: &str) -> String {
        let data = html.split_once("base64,").unwrap_or_else(|| panic!("no drawing in {html}")).1;
        let data = data.split('"').next().unwrap();
        String::from_utf8(base64::engine::general_purpose::STANDARD.decode(data).unwrap()).unwrap()
    }

    #[test]
    fn draws_every_kind() {
        for source in [
            "flowchart LR\nA[One] --> B{Two}",
            "sequenceDiagram\nA->>B: One\nNote over A,B: Two",
            "classDiagram\nOne <|-- Two\nOne : +int age",
            "stateDiagram-v2\n[*] --> One\nOne --> Two: go",
            "erDiagram\nBigOne ||--o{ Two : has",
            "gantt\ndateFormat YYYY-MM-DD\nsection One\nTwo :2026-01-01, 3d",
            "pie title One\n\"Two\" : 60\n\"Three\" : 40",
            "mindmap\n  root((One))\n    Two",
            "gitGraph\ncommit id: \"One\"\nbranch Two\ncommit",
            "timeline\ntitle One\n2026 : Two",
            "quadrantChart\ntitle One\nTwo: [0.4, 0.8]",
            "journey\ntitle One\nsection Two\nWrite: 5: Me",
            "xychart-beta\ntitle \"One\"\nx-axis [Two, b]\nbar [5, 6]",
            "kanban\n  One\n    [Two]",
            "block-beta\ncolumns 2\na[\"One\"] b[\"Two\"]",
            "C4Context\nPerson(a, \"One\")\nSystem(b, \"Two\")\nRel(a, b, \"Uses\")",
            "requirementDiagram\nrequirement One {\nid: 1\ntext: Two\nrisk: high\nverifymethod: test\n}",
            "packet-beta\n0-15: \"One\"\n16-31: \"Two\"",
            "sankey-beta\nOne,Two,10",
            "radar-beta\naxis a[\"One\"], b[\"Two\"], c[\"C\"]\ncurve x{1,2,3}",
            "treemap-beta\n\"One\"\n    \"Two\": 10",
            "architecture-beta\nservice a(server)[One]\nservice b(server)[Two]\na:R -- L:b",
        ] {
            let svg = svg(&parse(source));
            assert!(svg.contains("One") && svg.contains("Two"), "{source} gave {svg}");
            assert!(!svg.contains("<foreignObject"), "{source} gave {svg}");
        }
    }

    #[test]
    fn draws_every_arrow_and_label() {
        for (line, shown) in [
            ("A --> A", "A"),
            ("A <--> B", "B"),
            ("A --o B\nA --x C\nA -.-> D\nA ==>|thick| E", "thick"),
            ("A[\"one<br/>two\"] --> B", "two"),
            ("A[\"<b>Bold</b> text\"] --> B", "Bold"),
            ("A[\"`**Bold** text`\"] --> B", "Bold"),
            ("A[x &amp; y] --> B", "&amp;"),
            ("A[日本語 é] --> B", "日本語"),
            ("A --> B\nclick A \"https://example.com\" \"tip\"", "B"),
            ("A --> B\nstyle A fill:#f96", "B"),
        ] {
            let svg = svg(&parse(&format!("flowchart LR\n{line}")));
            assert!(svg.contains(shown), "{line} gave {svg}");
            // Only a browser draws HTML inside SVG.
            assert!(!svg.contains("<foreignObject"), "{line} gave {svg}");
        }
    }

    #[test]
    fn follows_the_theme() {
        let draw = |colors: &Colors| {
            let html = MarkdownParser::parse_with_images("```mermaid\npie\n\"a\" : 1\n\"b\" : 2\n```", colors, |_| None);
            svg(&html).to_lowercase()
        };
        let dark: ThemeData = serde_json::from_str(include_str!("../../styles/themes/default-dark.json")).unwrap();
        let light = draw(&Colors::new());
        assert!(light.contains("#ffffff") && light.contains(&LIGHT["text-primary"]), "{light}");
        let drawn = draw(&dark.colors);
        assert!(drawn.contains("#1d1b1a") && drawn.contains("#e6e4e1") && !drawn.contains("#ffffff"), "{drawn}");
        // A colour that can't be read is that of the light theme.
        assert_eq!(draw(&Colors::from([("text-primary".into(), "papaya".into())])), light);
    }

    #[test]
    fn says_what_it_shows() {
        let html = parse("pie title \"Time\" <spent>\n\"a\" : 1");
        assert!(html.contains("alt=\"Diagram: &quot;Time&quot; "), "{html}");
        let html = parse("flowchart LR\nA --> B");
        assert!(html.contains("alt=\"Diagram\" width=\""), "{html}");
    }

    #[test]
    fn broken_diagrams_show_their_source() {
        for (source, reason) in [
            ("flowchart LR\nA --> B\nA -->|x B\nB --> C", "mistake in line 3"),
            ("sequenceDiagram\nA->>B: x\nend\n", "mistake in"),
            ("hello <b>world</b>", "not a kind"),
            ("", "not a kind"),
            ("---\nconfig:\n  look: handDrawn\n---\nflowchart LR\nA --> B", "can't draw yet"),
        ] {
            let html = parse(source);
            assert!(html.contains("diagram-error") && html.contains(reason), "{source} gave {html}");
            assert!(html.contains(&*html_escape::encode_text(source.trim_end())), "{source} gave {html}");
            assert!(!html.contains("<b>"), "{html}");
        }
    }

    #[test]
    fn only_mermaid_blocks_are_drawn() {
        let html = MarkdownParser::parse("```\nflowchart LR\nA --> B\n```\n\n`mermaid`\n\n```rust\nlet a = 1;\n```");
        assert!(!html.contains("class=\"diagram"), "{html}");
        assert!(MarkdownParser::parse_for_pasting("```mermaid\npie\n```", |_| None).contains("pie"));
    }

    /// An image can't run or load anything, but an exported page can be taken
    /// apart, so it shouldn't be there to begin with.
    #[test]
    fn diagrams_have_nothing_that_runs_or_loads() {
        for source in [
            "flowchart LR\nA[\"<img src=x onerror=alert(1)>\"] --> B",
            "flowchart LR\nA[\"<script>alert(1)</script>\"] --> B",
            "flowchart LR\nA --> B\nclick A \"javascript:alert(1)\"",
            "flowchart LR\nA --> B\nclick A call alert(1)",
            "flowchart LR\nA@{ img: \"https://evil.example/x.png\", label: \"x\" } --> B",
            "%%{init: {\"securityLevel\": \"loose\", \"themeCSS\": \"* { background: url(https://evil.example/x) }\"}}%%\nflowchart LR\nA --> B",
            "flowchart LR\nA --> B\nstyle A fill:url(https://evil.example/x)",
            "sequenceDiagram\nA->>B: <img src=x onerror=alert(1)>\nlink A: x @ javascript:alert(1)",
        ] {
            let html = parse(source);
            assert!(!html.contains("<img src=x") && !html.contains("<script"), "{source} gave {html}");
            if html.contains("diagram-error") {
                continue;
            }
            let svg = svg(&html);
            assert!(!svg.contains("evil.example") && !svg.contains("javascript:"), "{source} gave {svg}");
            for tag in svg.split('<').skip(1).filter_map(|rest| rest.split('>').next()) {
                assert!(!tag.starts_with("script") && !tag.contains(" onerror="), "{source} gave {svg}");
            }
        }
    }

    /// The page waits for the diagrams, and an overflow would take the app down.
    #[test]
    fn huge_diagrams_do_not_hang_or_crash() {
        let edges = |n: usize| (0..n).map(|i| format!("n{i} --> n{}\n", (i * 7 + 3) % n)).collect::<String>();
        for source in [
            format!("flowchart LR\n{}", edges(5_000)),
            format!("flowchart LR\n{}{}", "subgraph a\n".repeat(5_000), "end\n".repeat(5_000)),
            format!("flowchart LR\nA{}x", "[".repeat(100_000)),
            format!("mindmap\n{}", (1..3_000).map(|i| format!("{}n{i}\n", " ".repeat(i))).collect::<String>()),
            format!("stateDiagram-v2\n{}{}", "state a {\n".repeat(5_000), "}\n".repeat(5_000)),
            format!("sequenceDiagram\n{}{}", "loop a\n".repeat(5_000), "end\n".repeat(5_000)),
        ] {
            let start = Instant::now();
            let html = parse(&source);
            assert!(html.contains("diagram"), "{}", &source[..60]);
            // Tests run unoptimised, and next to each other.
            assert!(start.elapsed() < TIME * 10, "{} took {:?}", &source[..60], start.elapsed());
        }
    }
}
