//! What quick capture takes from other apps: selected text, pages and pictures.

use serde::{Deserialize, Serialize};

/// The address of a page. The title can be blank.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Link {
    pub address: String,
    pub title: String,
}

/// A picture that waits in a file of the app's own until it is saved.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Picture {
    pub path: String,
    /// The name of the file it was, without the ending. Blank if it had none.
    pub name: String,
}

/// One thing from another app.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Clip {
    pub text: String,
    pub picture: Option<Picture>,
    /// The page that it is from, or all of it if the rest is blank.
    pub link: Option<Link>,
    /// The person put it there. The rest is what was selected.
    #[serde(default)]
    pub added: bool,
}

/// What was found in the app in front.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Grabbed {
    pub clips: Vec<Clip>,
    /// The page that is open there, if nothing on it is selected.
    pub page: Option<Link>,
}

/// What other apps shared with the one on a phone.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Shared {
    pub text: String,
    pub clips: Vec<Clip>,
    /// How many files could not be read.
    pub missed: usize,
}

impl Link {
    pub fn is_web(address: &str) -> bool {
        ["https://", "http://"].iter().any(|start| address.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start)))
    }

    /// The name of the site.
    pub fn site(&self) -> &str {
        let rest = self.address.split_once("://").map_or(self.address.as_str(), |(_, rest)| rest);
        let site = rest.split(['/', '?', '#']).next().unwrap_or_default();
        site.strip_prefix("www.").unwrap_or(site)
    }

    pub fn markdown(&self) -> String {
        let title = self.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || title == self.address {
            return self.address.clone();
        }
        let title: String = title.chars().flat_map(|c| "\\[]`*<$".contains(c).then_some('\\').into_iter().chain([c])).collect();
        let mut address = String::new();
        for c in self.address.chars() {
            match c {
                '(' => address.push_str("%28"),
                ')' => address.push_str("%29"),
                '<' => address.push_str("%3C"),
                '>' => address.push_str("%3E"),
                '\\' => address.push_str("%5C"),
                c if c.is_whitespace() => address.push_str("%20"),
                c => address.push(c),
            }
        }
        format!("[{title}]({address})")
    }
}

/// `text` if it is the address of a page and nothing else.
pub fn as_address(text: &str) -> Option<&str> {
    let text = text.trim();
    (Link::is_web(text) && !text.contains(char::is_whitespace)).then_some(text)
}

/// The note for what was `typed`, with the clips after it. `picture` gives the
/// markdown for a picture.
pub fn compose<E>(typed: &str, clips: &[Clip], mut picture: impl FnMut(&Picture) -> Result<String, E>) -> Result<String, E> {
    let typed = crate::inbox::without_empty_lines(typed);
    let mut parts = Vec::new();
    if !typed.trim().is_empty() {
        parts.push(typed.to_owned());
    }
    for (at, clip) in clips.iter().enumerate() {
        if let Some(file) = &clip.picture {
            parts.push(picture(file)?);
        }
        let text = crate::inbox::without_empty_lines(&clip.text);
        let is_address = clip.link.as_ref().is_some_and(|link| text.trim() == link.address);
        if !text.trim().is_empty() && !is_address {
            // Next to the person's own words, it has to be clear whose it is.
            parts.push(if typed.trim().is_empty() { text.to_owned() } else { quoted(text) });
        }
        if let Some(link) = clip.link.as_ref().filter(|_| clips.get(at + 1).is_none_or(|next| next.link != clip.link)) {
            parts.push(link.markdown());
        }
    }
    Ok(parts.join("\n\n"))
}

fn quoted(text: &str) -> String {
    let line = |line: &str| if line.trim().is_empty() { ">".to_owned() } else { format!("> {line}") };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// Whether a copy that has a picture in it is that picture and nothing else.
/// Word and spreadsheets add a picture of the text that was copied.
pub fn is_picture(text: &str, html: &str, file_name: &str) -> bool {
    let text = text.trim();
    // Finder gives the name of the file as text, and browsers the address of
    // the picture.
    let is_name = text == file_name || text.starts_with("http") && !text.contains(char::is_whitespace);
    (text.is_empty() || is_name) && !has_text(html)
}

/// Whether there is any text between the tags of `html`.
fn has_text(html: &str) -> bool {
    let mut parts = html.split('<');
    let before = parts.next().unwrap_or_default();
    let after = parts.filter_map(|part| part.split_once('>'));
    let mut skipped = false;
    let mut found = !before.trim().is_empty();
    for (tag, text) in after {
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric() && c != '/').next().unwrap_or_default();
        match name.to_ascii_lowercase().as_str() {
            "style" | "title" | "script" => skipped = true,
            "/style" | "/title" | "/script" => skipped = false,
            _ => {}
        }
        found |= !skipped && !text.trim().is_empty();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(address: &str, title: &str) -> Option<Link> {
        Some(Link { address: address.into(), title: title.into() })
    }

    fn text(text: &str) -> Clip {
        Clip { text: text.into(), ..Default::default() }
    }

    fn note(typed: &str, clips: &[Clip]) -> String {
        compose(typed, clips, |picture| Ok::<_, ()>(format!("![]({})", picture.path))).unwrap()
    }

    #[test]
    fn a_selection_is_quoted_only_next_to_own_words() {
        let clips = [Clip { link: link("https://x.org/a", "A page"), ..text("\nOne\n\ntwo\n") }];
        assert_eq!(note("", &clips), "One\n\ntwo\n\n[A page](https://x.org/a)");
        assert_eq!(note(" \nMine\n", &clips), "Mine\n\n> One\n>\n> two\n\n[A page](https://x.org/a)");
        assert_eq!(note("Mine", &[]), "Mine");
    }

    #[test]
    fn a_page_is_named_once() {
        let page = link("https://x.org/a", "A");
        let picture = Some(Picture { path: "p.png".into(), name: String::new() });
        let clips = [Clip { link: page.clone(), ..text("One") }, Clip { picture, link: page.clone(), ..Default::default() }];
        assert_eq!(note("", &clips), "One\n\n![](p.png)\n\n[A](https://x.org/a)");
        assert_eq!(note("", &[Clip { link: link("https://x.org", ""), ..text("https://x.org") }]), "https://x.org");
    }

    #[test]
    fn links_are_safe_in_markdown() {
        let markdown = |address, title| link(address, title).unwrap().markdown();
        assert_eq!(markdown("https://x.org/a_(b)", " [1]\n $5 *a*"), "[\\[1\\] \\$5 \\*a\\*](https://x.org/a_%28b%29)");
        assert_eq!(link("https://www.x.org/a", "").unwrap().site(), "x.org");
        assert_eq!(as_address(" https://x.org/a\n"), Some("https://x.org/a"));
        assert_eq!(as_address("https://x.org and more"), None);
        assert_eq!(as_address("héé"), None);
    }

    #[test]
    fn tells_a_picture_from_text_with_one() {
        assert!(is_picture("", "", "image.png"));
        assert!(is_picture("cat.png", "", "cat.png"));
        assert!(is_picture("https://x.org/a.png", "<meta charset=utf-8><img src=\"https://x.org/a.png\">", "image.png"));
        assert!(!is_picture("A\tB", "<style>td {}</style><table><tr><td>A</td></tr></table>", "image.png"));
        assert!(!is_picture("", "<style>a {}</style><p>Hi <img src=x></p>", "image.png"));
        assert!(!has_text("<html><style>a {}</style>\n<img src=x></html>"));
    }
}
