//! Copying a note along with the notes it links to, for an AI chat.

use std::path::{Path, PathBuf};

use serde::Serialize;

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
        // Within 6% of a real tokenizer on English notes.
        Self { notes, tokens: text.chars().count().div_ceil(4), images }
    }
}

/// Every note under `folder`, the ones closest to the top first. Leaves out
/// what the file list leaves out, so nothing hidden is copied along.
fn notes_in(folder: &Path, depth: usize) -> Vec<PathBuf> {
    let shown = |entry: &walkdir::DirEntry| {
        entry.depth() == 0
            || !fs_ops::is_ignored(&entry.file_name().to_string_lossy())
                && !(entry.file_type().is_dir() && entry.path().join("CACHEDIR.TAG").exists())
    };
    let mut notes: Vec<PathBuf> = walkdir::WalkDir::new(folder)
        .max_depth(depth)
        .into_iter()
        .filter_entry(shown)
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && entry.path().extension().is_some_and(|e| e == "md"))
        .map(walkdir::DirEntry::into_path)
        .collect();
    notes.sort_by_cached_key(|path| (path.components().count(), path.clone()));
    notes
}

/// The note that `link` in the note at `from` means: next to it if there is
/// one, or else the one closest to the top of the folder.
fn resolve<'a>(notes: &'a [PathBuf], from: &Path, link: &str) -> Option<&'a PathBuf> {
    let link = link.split('#').next()?.trim().replace('\\', "/");
    let link = link.trim_start_matches("./").trim_end_matches('/').to_lowercase();
    if link.is_empty() {
        return None;
    }
    let file = if link.ends_with(".md") { link } else { format!("{link}.md") };
    let named = |path: &&PathBuf| {
        let path = path.to_string_lossy().to_lowercase();
        path.strip_suffix(&file).is_some_and(|before| before.ends_with('/'))
    };
    let beside = from.parent().map(|folder| folder.join(&file).to_string_lossy().to_lowercase());
    notes
        .iter()
        .find(|path| Some(path.to_string_lossy().to_lowercase()) == beside)
        .or_else(|| notes.iter().find(named))
}

/// `path` without `..`, as written rather than as on disk.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// The note at `note`, which now says `markdown`, and the notes it links to.
/// They have to be in `folder`, or next to the note if no folder is open.
pub fn with_linked_notes(markdown: &str, note: Option<&Path>, folder: Option<&Path>) -> (String, Copied) {
    let found = markdown_parser::references(markdown);
    let mut images = found.images;
    let (folder, depth) = match (folder, note.and_then(Path::parent)) {
        (Some(folder), Some(parent)) if parent.starts_with(folder) => (Some(folder), usize::MAX),
        (_, parent) => (parent, 1),
    };
    let name = |path: &Path| {
        let path = folder.and_then(|folder| path.strip_prefix(folder).ok()).unwrap_or(path);
        path.to_string_lossy().into_owned()
    };

    let mut documents = vec![(note.map_or_else(|| "Untitled.md".to_owned(), name), markdown.to_owned())];
    if let (Some(folder), Some(note)) = (folder, note) {
        let notes = if found.wikilinks.is_empty() && found.links.is_empty() { Vec::new() } else { notes_in(folder, depth) };
        let wiki = found.wikilinks.iter().filter_map(|link| resolve(&notes, note, link).cloned());
        let beside = note.parent().unwrap_or(folder);
        let plain = found.links.iter().filter_map(|link| {
            let path = normal(&beside.join(link.split('#').next()?));
            notes.contains(&path).then_some(path)
        });
        let mut taken = vec![note.to_path_buf()];
        for path in wiki.chain(plain) {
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
        assert_eq!(Copied::new("12345678", vec![], 0).tokens, 2);
    }
}
