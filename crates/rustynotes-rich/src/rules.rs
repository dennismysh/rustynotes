//! Markdown that turns into what it means as it is typed.

use std::rc::Rc;

use rustynotes_common::due;

use crate::editor::{EditKind, Pos, Rich, Selection};
use crate::inline::{Format, Inline, Link, LinkStyle, Marks, Raw, Run};
use crate::lists::ListKind;
use crate::node::{Kind, Node, RawBlock};
use crate::read::read;

/// What markdown reads `text` as, if it is one raw piece.
pub(crate) fn raw_kind(text: &str) -> Option<Raw> {
    let root = read(text, None).root;
    let [node] = root.children.as_slice() else { return None };
    if node.kind == Kind::Raw(RawBlock::Math) {
        return Some(Raw::Math);
    }
    let [run] = node.text.runs() else { return None };
    run.marks.raw.filter(|_| run.text == text)
}

/// Pieces that are no longer what they were, such as math without its last
/// `$`, become plain text. Only looks at blocks that have changed.
pub(crate) fn check_raw(node: &mut Node) {
    for child in &mut node.children {
        if child.src.is_none() {
            check_raw(Rc::make_mut(child));
        }
    }
    let is_broken = |run: &Run| {
        run.marks.raw.is_some_and(|raw| match raw {
            // Tags can be anything, and there can be several in a row.
            Raw::Html => !(run.text.starts_with('<') && run.text.ends_with('>')),
            Raw::Footnote => false,
            raw => raw_kind(&run.text) != Some(raw),
        })
    };
    if node.text.runs().iter().any(is_broken) {
        let runs = node.text.runs().iter().cloned().map(|mut run| {
            run.marks.raw = run.marks.raw.filter(|_| !is_broken(&run));
            run
        });
        node.text = Inline::new(runs.collect::<Vec<_>>());
    }
}

impl Rich {
    /// `c` was just typed before the cursor.
    pub(crate) fn run_shortcuts(&mut self, c: char) {
        let at = self.selection.head;
        let node = self.leaf(at.leaf).clone();
        let marks = node.text.slice(0..at.at).runs().last().map(|run| run.marks.clone()).unwrap_or_default();
        if !node.kind.has_format() || marks.code || marks.raw.is_some() {
            return;
        }
        if c == ' ' && self.date_shortcut() {
            self.shortcut = true;
            return;
        }
        let before = node.text.text()[..at.at].to_owned();
        if node.kind == Kind::Paragraph && self.block_shortcut(at, &before, c) || self.inline_shortcut(at, &before, c) {
            self.shortcut = true;
        }
    }

    fn block_shortcut(&mut self, at: Pos, before: &str, c: char) -> bool {
        let path = self.leaf_path(at.leaf);
        let (index, parent) = path.split_last().map(|(i, p)| (*i, p.to_vec())).expect("a leaf is in something");
        let start = Pos::new(at.leaf, 0);
        let in_item = index == 0 && matches!(self.root.at(&parent).kind, Kind::Item { .. });
        let clear = move |rich: &mut Self| {
            let text = rich.leaf(at.leaf).text.replace(0..at.at, &Inline::default());
            rich.set_text(at.leaf, text);
        };
        if c == '-' && before == "---" && !in_item && self.leaf(at.leaf).text.len() == 3 {
            return self.make(Pos::new(at.leaf + 1, 0), |rich| {
                let parent = rich.root.change(&parent);
                let lead = parent.children[index].lead.clone();
                parent.children[index] = Rc::new(Node { lead, ..Node::leaf(Kind::Rule, Inline::default()) });
                if parent.children.get(index + 1).is_none_or(|next| !next.is_blank()) {
                    parent.children.insert(index + 1, Rc::new(Node::paragraph(Inline::default())));
                }
            });
        }
        let Some(typed) = before.strip_suffix(' ') else { return false };
        let task = match typed {
            "[ ]" | "[]" => Some(false),
            "[x]" | "[X]" => Some(true),
            _ => None,
        };
        if let Some(done) = task {
            return self.make(start, |rich| {
                clear(rich);
                let item = if in_item {
                    parent
                } else {
                    rich.wrap_in_list(&parent, index..=index, ListKind::Tasks, 1);
                    let path = rich.leaf_path(at.leaf);
                    path[..path.len() - 1].to_vec()
                };
                if let Kind::Item { task, .. } = &mut rich.root.change(&item).kind {
                    *task = Some(done);
                }
            });
        }
        if in_item {
            return false;
        }
        if (1..=6).contains(&typed.len()) && typed.bytes().all(|b| b == b'#') {
            let level = typed.len() as u8;
            return self.make(start, |rich| {
                clear(rich);
                let node = rich.root.change(&path);
                node.kind = Kind::Heading(level);
                node.text = node.text.one_line();
            });
        }
        if typed == ">" {
            return self.make(start, |rich| {
                clear(rich);
                rich.wrap_in_quote(&parent, index..=index);
            });
        }
        if let Some(info) = typed.strip_prefix("```").filter(|info| is_word(info)) {
            return self.make_code(at, info);
        }
        let (kind, number) = match typed {
            "-" | "*" | "+" => (ListKind::Bullets, 1),
            _ => match typed.strip_suffix('.').and_then(|n| n.parse::<u64>().ok()).filter(|n| *n < 1_000_000_000) {
                Some(number) => (ListKind::Numbers, number),
                None => return false,
            },
        };
        self.make(start, |rich| {
            clear(rich);
            rich.wrap_in_list(&parent, index..=index, kind, number);
        })
    }

    /// Enter after three backticks, and maybe a language, starts code.
    pub(crate) fn code_shortcut(&mut self) -> bool {
        let at = self.selection.head;
        let node = self.leaf(at.leaf);
        let text = node.text.text();
        let info = text.strip_prefix("```").filter(|info| is_word(info) && at.at == text.len());
        match info.map(str::to_owned) {
            Some(info) if node.kind == Kind::Paragraph => self.make_code(at, &info),
            _ => false,
        }
    }

    fn make_code(&mut self, at: Pos, info: &str) -> bool {
        let path = self.leaf_path(at.leaf);
        self.make(Pos::new(at.leaf, 0), |rich| {
            let node = rich.root.change(&path);
            let text = node.text.text()[at.at..].to_owned();
            node.kind = Kind::code(info);
            node.text = Inline::plain(&text);
        })
    }

    /// A word like `due:friday` before the cursor becomes the date, in a task that
    /// isn't done. There can be a space after it.
    pub(crate) fn date_shortcut(&mut self) -> bool {
        let at = self.selection.head;
        let path = self.leaf_path(at.leaf);
        let in_task = path.len() > 1 && matches!(self.root.at(&path[..path.len() - 1]).kind, Kind::Item { task: Some(false), .. });
        let Some(today) = self.today.filter(|_| in_task) else { return false };
        let before = self.leaf(at.leaf).text.text()[..at.at].to_owned();
        let word = before.strip_suffix(' ').unwrap_or(&before);
        let Some((start, date)) = due::typed(word, today) else { return false };
        if self.plain_from(at, start).is_none() {
            return false;
        }
        let marks = self.leaf(at.leaf).text.marks_at(start);
        let text = Inline::styled(&(date + &before[word.len()..]), marks.clone());
        self.put_shortcut(at, start, text, marks)
    }

    fn inline_shortcut(&mut self, at: Pos, before: &str, c: char) -> bool {
        match c {
            '*' | '_' | '~' | '`' => self.format_shortcut(at, before, c),
            '$' | ']' => self.raw_shortcut(at, before, c),
            ')' => self.link_shortcut(at, before) || self.raw_shortcut(at, before, c),
            _ => false,
        }
    }

    /// The part of the text from `start` on, if nothing in it is raw or code.
    fn plain_from(&self, at: Pos, start: usize) -> Option<Inline> {
        let text = self.leaf(at.leaf).text.slice(start..at.at);
        let plain = text.runs().iter().all(|run| run.marks.raw.is_none() && !run.marks.code);
        plain.then_some(text)
    }

    fn format_shortcut(&mut self, at: Pos, before: &str, c: char) -> bool {
        let (mark, format) = match c {
            '*' if before.ends_with("**") => ("**", Format::Strong),
            '_' if before.ends_with("__") => ("__", Format::Strong),
            '~' if before.ends_with("~~") => ("~~", Format::Strike),
            '*' => ("*", Format::Emphasis),
            '_' => ("_", Format::Emphasis),
            '`' => ("`", Format::Code),
            _ => return false,
        };
        let end = before.len() - mark.len();
        let Some(start) = before[..end].rfind(mark) else { return false };
        let inside = &before[start + mark.len()..end];
        let opens = before[..start].chars().next_back().is_none_or(|p| p.is_whitespace() || p != c && !p.is_alphanumeric());
        let fits = !inside.is_empty() && !inside.starts_with(char::is_whitespace) && !inside.ends_with(char::is_whitespace);
        if !opens || !fits || inside.contains(c) {
            return false;
        }
        let Some(text) = self.plain_from(at, start) else { return false };
        let base = self.leaf(at.leaf).text.marks_at(start);
        let text = text.slice(mark.len()..text.len() - mark.len());
        let text = text.restyle(0..text.len(), |marks| {
            marks.set(format, true);
            match format {
                Format::Strong => marks.strong = Some(c),
                Format::Emphasis => marks.emphasis = Some(c),
                _ => {}
            }
        });
        self.put_shortcut(at, start, text, base)
    }

    /// Replace what was typed from `start` on. Typing goes on as `base`.
    fn put_shortcut(&mut self, at: Pos, start: usize, text: Inline, base: Marks) -> bool {
        let done = self.edit(EditKind::Other, |rich| {
            let end = start + text.len();
            let new = rich.leaf(at.leaf).text.replace(start..at.at, &text);
            rich.set_text(at.leaf, new);
            Some(Selection::cursor(Pos::new(at.leaf, end)))
        });
        self.stored = Some(base);
        done
    }

    fn link_shortcut(&mut self, at: Pos, before: &str) -> bool {
        let Some(middle) = before.rfind("](") else { return false };
        let Some(start) = before[..middle].rfind('[') else { return false };
        if before[..start].ends_with(['!', '\\', '[']) {
            return false;
        }
        let Some(text) = self.plain_from(at, start) else { return false };
        let root = read(&before[start..], None).root;
        let [node] = root.children.as_slice() else { return false };
        let Some(link) = node.text.runs().first().and_then(|run| run.marks.link.clone()) else { return false };
        if node.text.runs().iter().any(|run| run.marks.link.as_ref() != Some(&link)) {
            return false;
        }
        let base = self.leaf(at.leaf).text.marks_at(start);
        let link = Rc::new(Link { style: LinkStyle::Inline(None), ..Link::clone(&link) });
        let text = text.slice(1..middle - start);
        let text = text.restyle(0..text.len(), |marks| marks.link = Some(link.clone()));
        self.put_shortcut(at, start, text, base)
    }

    /// Math, wikilinks, images and footnotes stay as typed, but are marked as
    /// what they are, so that they are not escaped.
    /// Put a link to the note `name` at the cursor. A `[[` to replace starts at
    /// `from`.
    pub fn link_note(&mut self, from: usize, name: &str) -> bool {
        let at = self.selection.head;
        let text = &self.leaf(at.leaf).text;
        // Up to the end of the link that the cursor is in, if it is in one.
        let link = text.spans().find(|(span, run)| {
            run.marks.raw == Some(Raw::Wikilink) && span.start < at.at && at.at < span.end
        });
        let is_closed = text.text()[at.at..].starts_with("]]");
        let to = link.map_or(if is_closed { at.at + 2 } else { at.at }, |(span, _)| span.end);
        let marks = Marks { raw: Some(Raw::Wikilink), ..text.marks_at(from) };
        let link = Inline::styled(&format!("[[{name}]]"), marks);
        let new = text.replace(from..to, &link);
        self.edit(EditKind::Other, |rich| {
            rich.set_text(at.leaf, new);
            Some(Selection::cursor(Pos::new(at.leaf, from + link.len())))
        })
    }

    fn raw_shortcut(&mut self, at: Pos, before: &str, c: char) -> bool {
        let starts: Vec<usize> = match c {
            '$' if before.ends_with("$$") => before[..before.len() - 2].rfind("$$").into_iter().collect(),
            '$' => before[..before.len() - 1].rfind('$').into_iter().filter(|i| !before[..*i].ends_with(['$', '\\'])).collect(),
            ']' => [before.rfind("[["), before.rfind("[^")].into_iter().flatten().collect(),
            _ => before.rfind("![").into_iter().collect(),
        };
        for start in starts {
            let typed = &before[start..];
            let kind = if typed.starts_with("[^") {
                let label = &typed[2..typed.len() - 1];
                let fits = !label.is_empty() && !label.contains(|c: char| c.is_whitespace() || "[]^".contains(c));
                fits.then_some(Raw::Footnote)
            } else {
                raw_kind(typed)
            };
            let (Some(kind), Some(_)) = (kind, self.plain_from(at, start)) else { continue };
            let base = self.leaf(at.leaf).text.marks_at(start);
            let text = Inline::styled(typed, Marks { raw: Some(kind), ..base.clone() });
            return self.put_shortcut(at, start, text, base);
        }
        false
    }
}

fn is_word(text: &str) -> bool {
    text.chars().all(|c| c.is_alphanumeric() || "+-_#.".contains(c))
}
