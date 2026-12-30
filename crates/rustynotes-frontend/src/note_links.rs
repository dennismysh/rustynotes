//! Following links, and suggesting notes to link to.

use leptos::prelude::*;
use leptos::task::spawn_local;
use rustynotes_common::FileNode;
use rustynotes_rich::outline::{headings, Heading};

use crate::state::{AppState, Notice, Place};
use crate::{save, tauri_ipc};

fn say(state: &AppState, text: String, detail: &str) {
    state.notice.set(Some(Notice { text, detail: detail.into() }));
}

/// Whether a link has a scheme, such as `https:`.
fn is_address(href: &str) -> bool {
    let scheme = href.split([':', '/', '?', '#']).next().unwrap_or_default();
    scheme.len() > 1 && href[scheme.len()..].starts_with(':')
}

fn decoded(text: &str) -> String {
    js_sys::decode_uri_component(text).ok().and_then(|text| text.as_string()).unwrap_or_else(|| text.to_owned())
}

/// `text` as it is in a link to a heading.
fn anchor(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join("-")
}

/// The place in `note` of the heading that a link names.
fn heading_place(path: &str, note: &str, name: &str) -> Option<Place> {
    let name = anchor(name);
    let (index, Heading { text, line, .. }) =
        headings(note).into_iter().enumerate().find(|(_, heading)| !name.is_empty() && anchor(&heading.text) == name)?;
    let source = note.lines().nth(line).unwrap_or_default().to_owned();
    Some(Place { path: path.to_owned(), line, text: source, query: String::new(), heading: Some((index, text)) })
}

/// Open what a link in the open note leads to.
pub fn follow(state: &AppState, href: String, is_wikilink: bool) {
    let state = *state;
    spawn_local(async move {
        if !is_wikilink && is_address(&href) {
            if let Err(error) = tauri_ipc::open_url(&href).await {
                web_sys::console::error_1(&error.into());
            }
            return;
        }
        let (target, heading) = href.split_once('#').unwrap_or((&href, ""));
        let (target, heading) = (decoded(target), decoded(heading));
        let from = state.active_file_path.get_untracked();
        if target.is_empty() {
            let note = state.active_file_content.get_untracked();
            state.place.set(heading_place(&from.unwrap_or_default(), &note, &heading));
            return;
        }
        let folders = untrack(|| state.link_folders());
        match tauri_ipc::find_linked_note(from.as_deref(), &folders, &target, is_wikilink).await {
            Ok(Some(path)) => {
                let is_open = from.as_deref() == Some(&path);
                let note = match () {
                    () if heading.is_empty() => None,
                    () if is_open => Some(state.active_file_content.get_untracked()),
                    () => tauri_ipc::read_file(&path).await.ok(),
                };
                match note.and_then(|note| heading_place(&path, &note, &heading)) {
                    Some(place) => save::open_at(&state, place),
                    None => save::guard_file_switch(&state, path),
                }
            }
            Ok(None) if is_wikilink => say(&state, format!("There is no note called \u{201c}{target}\u{201d}"), ""),
            Ok(None) => say(&state, "The link doesn\u{2019}t lead to a note".into(), &target),
            Err(e) => say(&state, "Could not follow the link".into(), &e),
        }
    });
}

// ---- Suggestions ----

/// Where the name starts of a `[[link` that is being typed at the end of `text`.
pub fn typed_from(text: &str) -> Option<usize> {
    let from = text.rfind("[[")? + 2;
    (!text[from..].contains(['[', ']', '|', '#', '\n'])).then_some(from)
}

/// The names to link to the notes in `tree` by, but for the open one. Two notes
/// with the same name go by their folders too.
fn names(tree: &[FileNode], open: Option<&str>) -> Vec<String> {
    fn walk(tree: &[FileNode], folder: &str, found: &mut Vec<(String, String, String)>) {
        for entry in tree {
            match &entry.children {
                Some(children) => walk(children, &format!("{folder}{}/", entry.name), found),
                None => {
                    let name = entry.name.trim_end_matches(".md").to_owned();
                    found.push((format!("{folder}{name}"), name, entry.path.clone()));
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(tree, "", &mut found);
    let mut seen = std::collections::HashMap::new();
    for (_, name, _) in &found {
        *seen.entry(name.to_lowercase()).or_insert(0) += 1;
    }
    let fits = |label: &String| !label.contains(['[', ']', '|', '#']);
    let others = found.into_iter().filter(|(_, _, path)| Some(path.as_str()) != open);
    others.map(|(long, name, _)| if seen[&name.to_lowercase()] > 1 { long } else { name }).filter(fits).collect()
}

/// Notes that fit `typed`, best first.
pub fn suggestions(state: &AppState, typed: &str) -> Vec<String> {
    let open = state.active_file_path.get_untracked();
    let names = state.file_tree.with_untracked(|tree| names(tree, open.as_deref()));
    ranked(names, typed)
}

fn ranked(names: Vec<String>, typed: &str) -> Vec<String> {
    let typed = typed.trim_start().to_lowercase();
    let rank = |name: &String| {
        let name = name.to_lowercase();
        let short = name.rsplit('/').next().unwrap_or_default();
        let starts_word = || short.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(&typed));
        match () {
            () if short.starts_with(&typed) || name.starts_with(&typed) => Some(0),
            () if starts_word() => Some(1),
            () if name.contains(&typed) => Some(2),
            () => None,
        }
    };
    let mut fitting: Vec<(u8, String)> = names.into_iter().filter_map(|name| Some((rank(&name)?, name))).collect();
    fitting.sort_by_key(|(rank, name)| (*rank, name.to_lowercase()));
    fitting.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_link_being_typed() {
        assert_eq!(typed_from("see [["), Some(6));
        assert_eq!(typed_from("[[a]] [[My n"), Some(8));
        for text in ["see [", "[[a]]", "[[a|b", "[[a#b", "[[a\nb"] {
            assert_eq!(typed_from(text), None, "{text}");
        }
    }

    #[test]
    fn suggests_notes() {
        let note = |path: &str| FileNode {
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            is_dir: false,
            children: None,
        };
        let folder = FileNode {
            name: "x".into(),
            path: "/x".into(),
            is_dir: true,
            children: Some(vec![note("/x/Index.md"), note("/x/Big plan.md")]),
        };
        let names = names(&[folder, note("/Index.md"), note("/Open.md"), note("/a|b.md"), note("/Plan.md")], Some("/Open.md"));
        assert_eq!(names, ["x/Index", "Big plan", "Index", "Plan"]);
        assert_eq!(ranked(names.clone(), "pl"), ["Plan", "Big plan"]);
        assert_eq!(ranked(names, "ind"), ["Index", "x/Index"]);
    }

    #[test]
    fn suggests_names_that_tell_folders_apart() {
        let root = |name: &str| FileNode {
            name: name.into(),
            path: format!("/{name}"),
            is_dir: true,
            children: Some(vec![FileNode { name: "Index.md".into(), path: format!("/{name}/Index.md"), is_dir: false, children: None }]),
        };
        assert_eq!(names(&[root("Work"), root("Home")], None), ["Work/Index", "Home/Index"]);
    }

    #[test]
    fn finds_a_heading() {
        let note = "# One\n\n## The `second` part!\n";
        let place = heading_place("/a.md", note, "the-second-part").unwrap();
        assert_eq!((place.line, place.heading), (2, Some((1, "The second part!".into()))));
        assert_eq!(heading_place("/a.md", note, "third"), None);
    }

    #[test]
    fn knows_an_address() {
        assert!(is_address("https://x.org") && is_address("mailto:a@b.c"));
        assert!(!is_address("a/b:c.md") && !is_address("#a:b") && !is_address("note.md"));
    }
}
