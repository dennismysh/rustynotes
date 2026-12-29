//! Equations for Word: its own format, from the MathML that the app shows.

use super::escape;

/// A piece of MathML.
#[derive(Debug, Default)]
struct Element {
    name: String,
    attributes: String,
    text: String,
    children: Vec<Element>,
}

/// Read MathML as `math.rs` writes it, which is always complete.
fn read(xml: &str) -> Element {
    let mut stack = vec![Element::default()];
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        if let Some(top) = stack.last_mut() {
            top.text.push_str(&html_escape::decode_html_entities(&rest[..start]));
        }
        let Some(end) = rest[start..].find('>') else { break };
        let tag = &rest[start + 1..start + end];
        rest = &rest[start + end + 1..];
        let closes = tag.starts_with('/');
        if !closes {
            let open = tag.trim_end_matches('/');
            let (name, attributes) = open.split_once(' ').unwrap_or((open, ""));
            stack.push(Element { name: name.into(), attributes: attributes.into(), ..Element::default() });
        }
        if (closes || tag.ends_with('/')) && stack.len() > 1 {
            let done = stack.pop().unwrap_or_default();
            if let Some(top) = stack.last_mut() {
                top.children.push(done);
            }
        }
    }
    stack.swap_remove(0)
}

impl Element {
    fn is(&self, name: &str) -> bool {
        self.name == name
    }

    /// The operator that this is, also inside groups of one.
    fn operator(&self) -> Option<&str> {
        match (self.name.as_str(), self.children.as_slice()) {
            ("mo" | "mi", _) => Some(self.text.trim()),
            ("mrow" | "mstyle", [only]) => only.operator(),
            _ => None,
        }
    }

    fn is_fence(&self) -> bool {
        self.is("mo") && self.attributes.contains("stretchy=\"true\"")
    }
}

/// `latex` as an equation in Word, or `None` if it has an error.
pub fn equation(latex: &str, display: bool) -> Option<String> {
    let mathml = crate::math::to_mathml(latex, display).ok()?;
    let root = read(&mathml);
    let math = root.children.first()?;
    Some(format!("<m:oMath>{}</m:oMath>", row(&math.children)))
}

fn text(text: &str, style: &str) -> String {
    let text = text.replace('\u{2061}', "");
    if text.is_empty() {
        return text;
    }
    format!(
        "<m:r>{style}<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr><m:t xml:space=\"preserve\">{}</m:t></m:r>",
        escape(&text)
    )
}

fn part(name: &str, content: &str) -> String {
    format!("<m:{name}>{content}</m:{name}>")
}

fn value(name: &str, value: &str) -> String {
    format!("<m:{name} m:val=\"{}\"/>", escape(value))
}

/// Things next to each other.
fn row(items: &[Element]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(item) = items.get(at) {
        at += 1;
        if let Some((sign, low, high, beside)) = big_operator(item) {
            // What it is over goes up to the next sign that ends it.
            let ends = |item: &&Element| {
                item.operator().is_some_and(|sign| item.is("mo") && "=<>≤≥≠≈≡∼→⇒,;.".contains(sign) && !sign.is_empty())
            };
            let over = items[at..].iter().take_while(|item| !ends(item)).count();
            let hide = |name: &str, limit: &str| if limit.is_empty() { value(name, "1") } else { String::new() };
            out.push_str(&part(
                "nary",
                &format!(
                    "<m:naryPr>{}{}{}{}</m:naryPr>{}{}{}",
                    value("chr", sign),
                    value("limLoc", if beside { "subSup" } else { "undOvr" }),
                    hide("subHide", &low),
                    hide("supHide", &high),
                    part("sub", &low),
                    part("sup", &high),
                    part("e", &row(&items[at..at + over])),
                ),
            ));
            at += over;
            continue;
        }
        if item.is_fence() && at == 1 {
            // `\left` and `\right` have a group of their own.
            let last = items.last().filter(|last| last.is_fence() && items.len() > 1);
            let inner = &items[1..items.len() - usize::from(last.is_some())];
            let end = last.map_or("", |last| last.text.trim());
            return part(
                "d",
                &format!(
                    "<m:dPr>{}{}</m:dPr>{}",
                    value("begChr", item.text.trim()),
                    value("endChr", end),
                    part("e", &row(inner))
                ),
            );
        }
        out.push_str(&one(item));
    }
    out
}

/// A sum, an integral and so on: its sign, its limits, and whether those go
/// beside it.
fn big_operator(item: &Element) -> Option<(&str, String, String, bool)> {
    const SIGNS: [&str; 15] = ["∑", "∏", "∐", "∫", "∬", "∭", "∮", "⋃", "⋂", "⋁", "⋀", "⨁", "⨂", "⨀", "⨄"];
    let is_sign = |item: &Element| item.is("mo") && SIGNS.contains(&item.text.trim());
    let limit = |item: &Element| row(std::slice::from_ref(item));
    let base = item.children.first();
    let (low, high) = match (item.name.as_str(), item.children.as_slice()) {
        ("mo", _) if is_sign(item) => return Some((item.text.trim(), String::new(), String::new(), true)),
        ("munder" | "msub", [_, low]) => (limit(low), String::new()),
        ("mover" | "msup", [_, high]) => (String::new(), limit(high)),
        ("munderover" | "msubsup", [_, low, high]) => (limit(low), limit(high)),
        _ => return None,
    };
    let base = base.filter(|base| is_sign(base))?;
    Some((base.text.trim(), low, high, item.name.starts_with("ms")))
}

/// The mark that Word puts over a letter for the one in MathML.
fn accent(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "^" | "ˆ" | "\u{302}" => "\u{302}",
        "~" | "˜" | "\u{303}" => "\u{303}",
        "¯" | "ˉ" | "\u{304}" => "\u{304}",
        "→" | "⃗" => "\u{20d7}",
        "˙" | "." => "\u{307}",
        "¨" => "\u{308}",
        "ˇ" => "\u{30c}",
        "˘" => "\u{306}",
        "´" => "\u{301}",
        "`" => "\u{300}",
        _ => return None,
    })
}

fn one(item: &Element) -> String {
    let child = |index: usize| item.children.get(index).map_or(String::new(), |child| row(std::slice::from_ref(child)));
    let sign = |index: usize| item.children.get(index).and_then(Element::operator).unwrap_or_default();
    match item.name.as_str() {
        "mi" => {
            let is_word = item.text.chars().count() > 1 || item.attributes.contains("normal");
            text(&item.text, if is_word { "<m:rPr><m:sty m:val=\"p\"/></m:rPr>" } else { "" })
        }
        "mn" | "mo" => text(&item.text, ""),
        "mtext" | "ms" => text(&item.text, "<m:rPr><m:nor/></m:rPr>"),
        "mspace" => match item.attributes.split('"').nth(1).and_then(|width| width.trim_end_matches("em").parse::<f64>().ok()) {
            Some(width) if width >= 0.9 => text("\u{2003}", ""),
            Some(width) if width > 0.0 => text("\u{2009}", ""),
            _ => String::new(),
        },
        "msup" => part("sSup", &format!("{}{}", part("e", &child(0)), part("sup", &child(1)))),
        "msub" => part("sSub", &format!("{}{}", part("e", &child(0)), part("sub", &child(1)))),
        "msubsup" => {
            part("sSubSup", &format!("{}{}{}", part("e", &child(0)), part("sub", &child(1)), part("sup", &child(2))))
        }
        "mfrac" => {
            let bare = item.attributes.contains("linethickness=\"0");
            let kind = if bare { "<m:fPr><m:type m:val=\"noBar\"/></m:fPr>" } else { "" };
            part("f", &format!("{kind}{}{}", part("num", &child(0)), part("den", &child(1))))
        }
        "msqrt" => part("rad", &format!("<m:radPr>{}</m:radPr><m:deg/>{}", value("degHide", "1"), part("e", &row(&item.children)))),
        "mroot" => part("rad", &format!("{}{}", part("deg", &child(1)), part("e", &child(0)))),
        "mover" => match sign(1) {
            "‾" => part("bar", &format!("<m:barPr>{}</m:barPr>{}", value("pos", "top"), part("e", &child(0)))),
            "⏞" => group("⏞", "top", &child(0)),
            over => match accent(over) {
                Some(mark) => part("acc", &format!("<m:accPr>{}</m:accPr>{}", value("chr", mark), part("e", &child(0)))),
                None => limit("limUpp", &child(0), &child(1)),
            },
        },
        "munder" => match sign(1) {
            "⏟" => group("⏟", "bot", &child(0)),
            "_" | "‾" => part("bar", &format!("<m:barPr>{}</m:barPr>{}", value("pos", "bot"), part("e", &child(0)))),
            _ => limit("limLow", &child(0), &child(1)),
        },
        "munderover" => limit("limUpp", &limit("limLow", &child(0), &child(1)), &child(2)),
        "mtable" => {
            let rows = item.children.iter().map(|line| {
                let cells = line.children.iter().map(|cell| part("e", &row(&cell.children)));
                part("mr", &cells.collect::<String>())
            });
            part("m", &rows.collect::<String>())
        }
        _ => row(&item.children),
    }
}

fn limit(name: &str, base: &str, limit: &str) -> String {
    part(name, &format!("{}{}", part("e", base), part("lim", limit)))
}

fn group(sign: &str, side: &str, base: &str) -> String {
    let to = if side == "top" { "bot" } else { "top" };
    let properties = format!("{}{}{}", value("chr", sign), value("pos", side), value("vertJc", to));
    part("groupChr", &format!("<m:groupChrPr>{properties}</m:groupChrPr>{}", part("e", base)))
}

#[cfg(test)]
mod tests {
    use super::equation;

    /// Without what every run has.
    fn short(latex: &str) -> String {
        let xml = equation(latex, true).unwrap();
        let xml = xml.replace("<w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/></w:rPr>", "");
        let xml = xml.replace("<m:t xml:space=\"preserve\">", "").replace("</m:t>", "");
        xml.replace("<m:r>", "").replace("</m:r>", "").replace("m:", "")
    }

    #[test]
    fn writes_equations_for_word() {
        assert_eq!(short("x^2"), "<oMath><sSup><e>x</e><sup>2</sup></sSup></oMath>");
        assert_eq!(
            short(r"\sum_{i=1}^n i = 3"),
            "<oMath><nary><naryPr><chr val=\"∑\"/><limLoc val=\"undOvr\"/></naryPr><sub>i=1</sub><sup>n</sup><e>i</e></nary>=3</oMath>"
        );
        assert_eq!(
            short(r"\left( \frac{a}{b} \right)"),
            "<oMath><d><dPr><begChr val=\"(\"/><endChr val=\")\"/></dPr><e><f><num>a</num><den>b</den></f></e></d></oMath>"
        );
        assert_eq!(short(r"\hat x < 1"), "<oMath><acc><accPr><chr val=\"\u{302}\"/></accPr><e>x</e></acc>&lt;1</oMath>");
        assert!(short(r"\begin{cases}1&x\\2&y\end{cases}").contains("<begChr val=\"{\"/><endChr val=\"\"/>"));
        assert!(equation(r"\frac{", true).is_none());
    }
}
