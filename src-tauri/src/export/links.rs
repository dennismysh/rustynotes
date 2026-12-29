//! Copying several notes at once, for an AI chat: a note along with the notes it
//! links to, or the ones in the context tray.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::note_links::{around, target};
use crate::{fs_ops, markdown_parser};

/// What was copied, to tell the user.
#[derive(Debug, Serialize, PartialEq)]
pub struct Copied {
    /// The names of the notes.
    pub notes: Vec<String>,
    /// About how much of an AI model's attention the text takes.
    pub tokens: usize,
    /// How many images are left out, because text can't hold them.
    pub images: usize,
}

impl Copied {
    pub fn new(text: &str, notes: Vec<String>, images: usize) -> Self {
        Self { notes, tokens: tokens(text), images }
    }
}

/// Whether `c` is Chinese, Japanese or Korean.
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

/// About how many tokens an AI model reads `text` as. Within 6% of a real
/// tokenizer on English notes. Where a character is a word or a syllable, each
/// one is about a token.
fn tokens(text: &str) -> usize {
    let (cjk, other) = text.chars().fold((0, 0usize), |(cjk, other), c| if is_cjk(c) { (cjk + 1, other) } else { (cjk, other + 1) });
    cjk + other.div_ceil(4)
}

/// A note in the context tray.
#[derive(Debug, Deserialize)]
pub struct Picked {
    pub path: PathBuf,
    /// What it says, if that isn't saved yet.
    pub text: Option<String>,
}

impl Picked {
    /// `None` if it can't be read, as when it was deleted.
    fn read(&self) -> Option<String> {
        self.text.clone().or_else(|| std::fs::read_to_string(&self.path).ok())
    }
}

/// How big the notes in the context tray are.
#[derive(Debug, Serialize, PartialEq)]
pub struct Sizes {
    /// The tokens in each note, or `None` if it can't be read.
    pub notes: Vec<Option<usize>>,
    /// The tokens in all of them as they are copied.
    pub tokens: usize,
    /// How many images are left out.
    pub images: usize,
}

/// `notes` as one text. The ones that can't be read are left out.
pub fn together(notes: &[Picked], folder: Option<&Path>) -> (String, Copied, Sizes) {
    let mut sizes = Vec::new();
    let mut images = 0;
    let mut documents = Vec::new();
    for note in notes {
        let text = note.read();
        sizes.push(text.as_deref().map(tokens));
        if let Some(text) = text {
            images += markdown_parser::references(&text).images;
            // Not the whole path of a note from elsewhere, which can have the
            // user's name in it.
            let inside = folder.and_then(|folder| note.path.strip_prefix(folder).ok());
            let name = inside.map(Path::as_os_str).or(note.path.file_name()).unwrap_or_default();
            documents.push((name.to_string_lossy().into_owned(), text));
        }
    }
    let names = documents.iter().map(|(name, _)| name.clone()).collect();
    let text = if let [(_, text)] = &mut documents[..] {
        std::mem::take(text)
    } else if documents.is_empty() {
        String::new()
    } else {
        bundle(&documents)
    };
    let copied = Copied::new(&text, names, images);
    let sizes = Sizes { notes: sizes, tokens: copied.tokens, images };
    (text, copied, sizes)
}

/// Which of `all` the links in the note at `note` lead to, `[[links]]` first.
fn linked(links: &[markdown_parser::Link], note: &Path, all: &[PathBuf]) -> Vec<PathBuf> {
    let (wiki, plain): (Vec<_>, Vec<_>) = links.iter().partition(|link| link.is_wikilink);
    wiki.into_iter().chain(plain).filter_map(|link| target(all, note, link)).collect()
}

/// The notes in `folder` that `notes` link to and that aren't among them.
pub fn linked_from(notes: &[Picked], folder: &Path) -> Vec<PathBuf> {
    let all = fs_ops::notes_in(folder, usize::MAX);
    let mut found: Vec<PathBuf> = Vec::new();
    for note in notes {
        let links = note.read().map(|text| markdown_parser::references(&text).links).unwrap_or_default();
        for path in linked(&links, &note.path, &all) {
            if !found.contains(&path) && !notes.iter().any(|note| note.path == path) {
                found.push(path);
            }
        }
    }
    found
}

/// The note at `note`, which now says `markdown`, and the notes it links to.
/// They have to be in `folder`, or next to the note if no folder is open.
pub fn with_linked_notes(markdown: &str, note: Option<&Path>, folder: Option<&Path>) -> (String, Copied) {
    let found = markdown_parser::references(markdown);
    let mut images = found.images;
    let (folder, depth) = around(note, folder);
    let name = |path: &Path| {
        let path = folder.and_then(|folder| path.strip_prefix(folder).ok()).unwrap_or(path);
        path.to_string_lossy().into_owned()
    };

    let mut documents = vec![(note.map_or_else(|| "Untitled.md".to_owned(), name), markdown.to_owned())];
    if let (Some(folder), Some(note)) = (folder, note) {
        let notes = if found.links.is_empty() { Vec::new() } else { fs_ops::notes_in(folder, depth) };
        let mut taken = vec![note.to_path_buf()];
        for path in linked(&found.links, note, &notes) {
            if taken.contains(&path) {
                continue;
            }
            // A note that can't be read is left out, and so not in the names.
            if let Ok(text) = std::fs::read_to_string(&path) {
                images += markdown_parser::references(&text).images;
                documents.push((name(&path), text));
                taken.push(path);
            }
        }
    }

    let names: Vec<String> = documents.iter().map(|(name, _)| name.clone()).collect();
    let text = if documents.len() == 1 { markdown.to_owned() } else { bundle(&documents) };
    let copied = Copied::new(&text, names, images);
    (text, copied)
}

/// Several notes as one text, in the form Anthropic suggests for prompts.
fn bundle(documents: &[(String, String)]) -> String {
    let mut out = String::from("<documents>\n");
    for (i, (name, text)) in documents.iter().enumerate() {
        out.push_str(&format!(
            "<document index=\"{}\">\n<source>{name}</source>\n<document_content>\n{}\n</document_content>\n</document>\n",
            i + 1,
            text.trim_end_matches(['\n', '\r']),
        ));
    }
    out.push_str("</documents>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn copied(dir: &tempfile::TempDir, note: &str, markdown: &str) -> (String, Copied) {
        with_linked_notes(markdown, Some(&dir.path().join(note)), Some(dir.path()))
    }

    #[test]
    fn brings_linked_notes_along() {
        let dir = folder(&[("a.md", "old"), ("sub/Method notes.md", "How\n"), ("b.md", "B ![x](x.png)"), ("c.md", "no")]);
        let (text, copied) = copied(&dir, "a.md", "See [[method notes#Part|how]] and [b](./b.md#top), [[a]], [[gone]].");
        assert_eq!(copied.notes, ["a.md", "sub/Method notes.md", "b.md"]);
        assert_eq!(copied.images, 1);
        assert!(text.starts_with("<documents>\n<document index=\"1\">\n<source>a.md</source>\n<document_content>\nSee [["));
        assert!(text.contains("<source>sub/Method notes.md</source>\n<document_content>\nHow\n</document_content>"));
        assert!(!text.contains("old"));
    }

    #[test]
    fn a_note_without_links_is_copied_as_it_is() {
        let dir = folder(&[("a.md", "")]);
        assert_eq!(copied(&dir, "a.md", "Text\n\n`[[b]]`\n").0, "Text\n\n`[[b]]`\n");
    }

    #[test]
    fn stays_in_the_folder_and_out_of_hidden_ones() {
        let dir = folder(&[("in/a.md", ""), ("secret.md", "S"), ("in/.git/hidden.md", "H"), ("in/node_modules/dep.md", "D")]);
        let root = dir.path().join("in");
        let markdown = "[[secret]] [s](../secret.md) [[hidden]] [h](.git/hidden.md) [[dep]]";
        let (_, copied) = with_linked_notes(markdown, Some(&root.join("a.md")), Some(&root));
        assert_eq!(copied.notes, ["a.md"]);
    }

    #[test]
    fn prefers_the_note_next_to_it() {
        let dir = folder(&[("b.md", "top"), ("x/a.md", ""), ("x/b.md", "beside"), ("x/y/c.md", "deep")]);
        assert_eq!(copied(&dir, "x/a.md", "[[b]] [[y/c]]").1.notes, ["x/a.md", "x/b.md", "x/y/c.md"]);
    }

    #[test]
    fn without_a_folder_looks_only_beside_the_note() {
        let dir = folder(&[("a.md", ""), ("b.md", "B"), ("sub/c.md", "C")]);
        let (_, copied) = with_linked_notes("[[b]] [[c]]", Some(&dir.path().join("a.md")), None);
        assert_eq!(copied.notes, ["a.md", "b.md"]);
    }

    #[test]
    fn counts_tokens() {
        assert_eq!(tokens("12345678"), 2);
        assert_eq!(tokens("日本語 한국어 ok"), 6 + 1);
    }

    fn picked(dir: &tempfile::TempDir, names: &[&str]) -> Vec<Picked> {
        names.iter().map(|name| Picked { path: dir.path().join(name), text: None }).collect()
    }

    #[test]
    fn puts_the_picked_notes_together() {
        let dir = folder(&[("in/a.md", "12345678 ![x](x.png)"), ("in/b/c.md", "old"), ("out.md", "Out\n")]);
        let root = dir.path().join("in");
        let mut notes = picked(&dir, &["in/b/c.md", "in/gone.md", "out.md", "in/a.md"]);
        notes[0].text = Some("new text".into());
        let (text, copied, sizes) = together(&notes, Some(&root));
        assert_eq!(copied.notes, ["b/c.md", "out.md", "a.md"]);
        assert_eq!(sizes.notes, [Some(2), None, Some(1), Some(5)]);
        assert_eq!((sizes.tokens, sizes.images), (tokens(&text), 1));
        assert!(text.contains("<source>b/c.md</source>\n<document_content>\nnew text\n"));
        assert!(!text.contains("old") && !text.contains("gone"));

        assert_eq!(together(&notes[2..3], Some(&root)).0, "Out\n");
        assert_eq!(together(&notes[1..2], Some(&root)).0, "");
    }

    #[test]
    fn finds_what_the_picked_notes_link_to() {
        let dir = folder(&[("a.md", "[[c]] [b](b.md) [[d]]"), ("b.md", "[[d]] [[a]] [[e]]"), ("c.md", "[[f]]"), ("d.md", ""), ("e.md", ""), ("f.md", "")]);
        let found = linked_from(&picked(&dir, &["a.md", "b.md"]), dir.path());
        assert_eq!(found, ["c.md", "d.md", "e.md"].map(|name| dir.path().join(name)));
    }
}
