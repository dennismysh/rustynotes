//! Turns the LaTeX that comrak leaves in its HTML into MathML, which the web
//! view draws by itself.

use std::borrow::Cow;

use once_cell::sync::Lazy;
use pulldown_latex::{config::DisplayMode, push_mathml, Event, Parser, ParserError};
use pulldown_latex::{RenderConfig, Storage};
use regex::{Captures, Regex};

/// Nesting is limited only by the length of the source, and the converter
/// recurses. This length and `STACK_SIZE` were chosen together so that no input
/// can overflow the stack, which would take the whole app down.
const MAX_LATEX_LEN: usize = 5_000;
pub const STACK_SIZE: usize = 64 * 1024 * 1024;

/// Macros can expand without limit, and the converter can panic on them.
const MACRO_COMMANDS: [&str; 6] = [
    r"\def",
    r"\let",
    r"\futurelet",
    r"\newcommand",
    r"\renewcommand",
    r"\providecommand",
];

/// `$…$` and `$$…$$`, or a fenced ```` ```math ```` block, as comrak writes them.
static MATH: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r#"<span data-math-style="(?P<style>inline|display)">(?P<span>[^<]*)</span>"#,
        r#"|<pre><code class="language-math" data-math-style="display">(?P<fence>[^<]*)</code></pre>"#,
    ))
    .unwrap()
});

static CELL: Lazy<Regex> = Lazy::new(|| Regex::new("<mtd[^>]*>").unwrap());

/// Replace every equation in `html` with MathML. An equation that cannot be
/// converted stays visible as its source.
pub fn render_math(html: &str) -> Cow<'_, str> {
    if !MATH.is_match(html) {
        return Cow::Borrowed(html);
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK_SIZE)
            .spawn_scoped(scope, || MATH.replace_all(html, render_equation))
            .ok()
            .and_then(|thread| thread.join().ok())
            .unwrap_or(Cow::Borrowed(html))
    })
}

/// Replace every equation in `html` with its source.
pub fn math_as_source(html: &str) -> Cow<'_, str> {
    MATH.replace_all(html, |caps: &Captures| {
        let source = caps.name("span").or(caps.name("fence")).unwrap().as_str().trim();
        match caps.name("style").map(|style| style.as_str()) {
            Some("inline") => format!("${source}$"),
            _ => format!("$${source}$$"),
        }
    })
}

fn render_equation(caps: &Captures) -> String {
    let source = caps.name("span").or(caps.name("fence")).unwrap().as_str();
    let display = caps.name("style").is_none_or(|style| style.as_str() == "display");
    let latex = html_escape::decode_html_entities(source);

    match (to_mathml(latex.trim(), display), display) {
        // A span, because comrak puts `$$…$$` inside a paragraph.
        (Ok(mathml), true) => format!(r#"<span class="math-display">{mathml}</span>"#),
        (Ok(mathml), false) => mathml,
        (Err(reason), _) => {
            let class = if display { "math-error math-display" } else { "math-error" };
            let title = html_escape::encode_double_quoted_attribute(&reason);
            format!(r#"<code class="{class}" title="{title}">{source}</code>"#)
        }
    }
}

/// Needs a stack of `STACK_SIZE`.
pub fn to_mathml(latex: &str, display: bool) -> Result<String, String> {
    if latex.len() > MAX_LATEX_LEN {
        return Err("This equation is too long to display".into());
    }
    if MACRO_COMMANDS.iter().any(|command| latex.contains(command)) {
        return Err("Custom commands are not supported in equations".into());
    }

    let storage = Storage::new();
    // Collect first: `push_mathml` would write errors into the output.
    let events: Vec<Event> = Parser::new(latex, &storage)
        .collect::<Result<_, _>>()
        .map_err(|_| "This equation has an error or uses an unsupported command")?;
    let config = RenderConfig {
        display_mode: if display { DisplayMode::Block } else { DisplayMode::Inline },
        ..Default::default()
    };
    let mut mathml = String::new();
    push_mathml(&mut mathml, events.into_iter().map(Ok::<_, ParserError>), config)
        .map_err(|e| e.to_string())?;
    // The only text the converter leaves unescaped.
    let mathml = mathml.replace("<mo><</mo>", "<mo>&lt;</mo>");
    // `\overline` comes out as a letter, which does not stretch over its base.
    let mathml = mathml.replace("<mi>‾</mi>", r#"<mo stretchy="true">‾</mo>"#);
    // WebKit lays out a cell's contents as loose text unless they are grouped.
    Ok(CELL
        .replace_all(&mathml, "$0<mrow>")
        .replace("</mtd>", "</mrow></mtd>")
        .replace("<mrow></mrow></mtd>", "</mtd>"))
}

#[cfg(test)]
mod tests {
    use crate::markdown_parser::MarkdownParser;

    fn parse(markdown: &str) -> String {
        MarkdownParser::parse(markdown)
    }

    #[test]
    fn renders_inline_and_display_math() {
        let html = parse("Inline $x^2$ and:\n\n$$\nE = mc^2\n$$");
        assert!(html.contains("<msup><mi>x</mi><mn>2</mn></msup>"), "{html}");
        assert!(html.contains(r#"<span class="math-display"><math display="block">"#), "{html}");
        assert!(!html.contains('$') && !html.contains("data-math-style"), "{html}");
    }

    #[test]
    fn renders_fenced_math() {
        let html = parse("```math\n\\frac{a}{b}\n```");
        assert!(html.contains("<mfrac>") && !html.contains("<pre>"), "{html}");
    }

    #[test]
    fn renders_common_equations() {
        for latex in [
            r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
            r"\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}",
            r"\sum_{\substack{i<n \\ j<m}} a_{ij}",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"f(x) = \begin{cases} x^2 & \text{if } x > 0 \\ 0 & \text{otherwise} \end{cases}",
            r"\begin{aligned} a &= b + c \\ &= d \end{aligned}",
            r"\forall x \in \mathbb{R}, \hat{\beta} \neq \operatorname*{argmin}_\theta L(\theta)",
        ] {
            let html = parse(&format!("$$\n{latex}\n$$"));
            assert!(html.contains("<math"), "{latex}: {html}");
            assert!(!html.contains("math-error"), "{latex}: {html}");
        }
    }

    #[test]
    fn table_cells_are_grouped() {
        let html = parse(r"$$\begin{matrix} (a+b)^2 & \begin{matrix} c \end{matrix} \end{matrix}$$");
        assert_eq!(html.matches("<mtd").count(), 3, "{html}");
        assert_eq!(html.matches("<mrow>").count(), html.matches("</mrow>").count(), "{html}");
        assert!(html.contains("<mtd><mrow><mo"), "{html}");
    }

    #[test]
    fn overline_stretches() {
        let html = parse(r"$\overline{x+y}$");
        assert!(html.contains(r#"<mo stretchy="true">‾</mo></mover>"#), "{html}");
    }

    #[test]
    fn dollars_in_text_and_code_are_not_math() {
        let html = parse("It costs $5 and $10.\n\n`$x$`\n\n```\n$$y$$\n```");
        assert!(!html.contains("<math"), "{html}");
        assert!(html.contains("$5 and $10") && html.contains("$x$") && html.contains("$$y$$"));
    }

    #[test]
    fn broken_equations_show_their_source() {
        for latex in [r"\frac{a}{", r"\notacommand{x}", r"\def\a{\a\a}\a"] {
            let html = parse(&format!("before ${latex}$ after"));
            assert!(html.contains("math-error") && html.contains(latex), "{html}");
            assert!(html.contains("before ") && html.contains(" after"), "{html}");
        }
    }

    #[test]
    fn equations_cannot_inject_html() {
        let html = parse(r#"$\text{<img src=x onerror=alert(1)>}$ $a <script> b$ $\nope{"><img src=x>}$"#);
        assert!(!html.contains("<img") && !html.contains("<script"), "{html}");
    }

    /// Without the limits these overflow the stack, which aborts the process.
    #[test]
    fn deeply_nested_equations_do_not_crash() {
        for (open, close) in [("{", "}"), ("{", ""), (r"\sqrt", ""), (r"\frac1", ""), ("[", ""), (r"\left(", "")] {
            for len in [super::MAX_LATEX_LEN, 200_000] {
                let n = (len - 1) / (open.len() + close.len());
                let latex = format!("{}x{}", open.repeat(n), close.repeat(n));
                let html = super::render_math(&format!(
                    r#"<span data-math-style="inline">{latex}</span>"#
                ))
                .into_owned();
                assert!(html.contains("<math") || html.contains("math-error"), "{open}");
            }
        }
    }
}
