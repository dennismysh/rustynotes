//! Links: what the one at the cursor is, and changing it.

use std::ops::Range;
use std::rc::Rc;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Inline, Link, LinkStyle};

/// Endings of addresses that are typed without `https://`. Others could be the
/// name of a file.
const SITES: [&str; 12] = ["com", "org", "net", "io", "dev", "app", "edu", "gov", "co", "ai", "me", "info"];

/// `address` as a link needs it.
pub fn complete_address(address: &str) -> String {
    let address = address.trim();
    let host = address.split(['/', '?', '#']).next().unwrap_or_default();
    let is_site = host.starts_with("www.") || host.rsplit_once('.').is_some_and(|(name, end)| !name.is_empty() && SITES.contains(&end.to_lowercase().as_str()));
    if address.contains(':') || address.contains(char::is_whitespace) || !is_site {
        address.to_owned()
    } else if host.contains('@') {
        format!("mailto:{address}")
    } else {
        format!("https://{address}")
    }
}

impl Rich {
    /// The link that the selection is in: its leaf, and which part of that it
    /// is.
    fn link_range(&self) -> Option<(usize, Range<usize>, Rc<Link>)> {
        let (from, to) = (self.selection.from(), self.selection.to());
        let text = &self.leaf(from.leaf).text;
        let mut links: Vec<(Range<usize>, &Rc<Link>)> = Vec::new();
        for (span, run) in text.spans() {
            let Some(link) = &run.marks.link else { continue };
            match links.last_mut().filter(|(range, last)| range.end == span.start && *last == link) {
                Some((range, _)) => range.end = span.end,
                None => links.push((span, link)),
            }
        }
        let (range, link) = links.into_iter().find(|(range, _)| from.leaf == to.leaf && range.start <= from.at && to.at <= range.end)?;
        Some((from.leaf, range, link.clone()))
    }

    /// The text and address of the link that the selection is in.
    pub fn link_here(&self) -> Option<(String, String)> {
        let (leaf, range, link) = self.link_range()?;
        Some((self.leaf(leaf).text.slice(range).text(), link.url.clone()))
    }

    /// Change the link at the cursor, link what is selected, or else add a
    /// link. `text` is only used if there is one or nothing is selected.
    pub fn set_link(&mut self, text: &str, address: &str) -> bool {
        let url = complete_address(address);
        if url.is_empty() {
            return self.remove_link();
        }
        let text = if text.trim().is_empty() { address.trim() } else { text };
        let Some((leaf, range, old)) = self.link_range() else {
            if !self.selection.is_empty() {
                return self.link(&url);
            }
            let at = self.selection.head;
            if !self.leaf(at.leaf).kind.has_format() {
                return false;
            }
            return self.edit(EditKind::Other, |rich| {
                let mut marks = rich.leaf(at.leaf).text.marks_at(at.at);
                (marks.link, marks.raw) = (Some(Link::to(&url)), None);
                let new = rich.leaf(at.leaf).text.replace(at.at..at.at, &Inline::styled(text, marks));
                rich.set_text(at.leaf, new);
                Some(Selection::cursor(Pos::new(at.leaf, at.at + text.len())))
            });
        };
        let here = self.leaf(leaf).text.slice(range.clone());
        if here.text() == text && old.url == url {
            return false;
        }
        self.edit(EditKind::Other, |rich| {
            let mut new = if here.text() == text { here } else { Inline::styled(text, here.runs()[0].marks.clone()) };
            if old.url != url {
                let link = Rc::new(Link { url: url.clone(), title: old.title.clone(), style: LinkStyle::Inline(None) });
                new = new.restyle(0..new.len(), |marks| marks.link = Some(link.clone()));
            }
            let end = range.start + new.len();
            let whole = rich.leaf(leaf).text.replace(range, &new);
            rich.set_text(leaf, whole);
            Some(Selection::cursor(Pos::new(leaf, end)))
        })
    }

    /// Leave only the text of the link at the cursor.
    pub fn remove_link(&mut self) -> bool {
        let Some((leaf, range, _)) = self.link_range() else { return false };
        self.edit(EditKind::Other, |rich| {
            let text = rich.leaf(leaf).text.restyle(range, |marks| marks.link = None);
            rich.set_text(leaf, text);
            rich.keep()
        })
    }
}
