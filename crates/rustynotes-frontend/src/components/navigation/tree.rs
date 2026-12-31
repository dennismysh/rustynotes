//! Working with the tree of notes: finding a note in it, listing it as rows
//! and searching it. No screen here.

use std::collections::HashSet;

use rustynotes_common::FileNode;

use super::found::Found;

/// One line of a file list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    /// Whether the folder's contents follow it in the list.
    pub open: bool,
    pub depth: usize,
    /// Where a search result is, when that isn't the folder being searched.
    pub location: String,
    /// Set for the rows that a search inside the notes adds. Their `path` only
    /// tells them apart.
    pub found: Option<Found>,
}

impl Row {
    /// The path of the note or folder, also for a row that a search inside the
    /// notes adds.
    pub fn real_path(&self) -> Option<&str> {
        match &self.found {
            None => Some(&self.path),
            Some(Found::Note(place) | Found::Line(place)) => Some(&place.path),
            Some(Found::Label | Found::Command(_)) => None,
        }
    }

    fn new(entry: &FileNode, depth: usize, open: bool) -> Self {
        Self {
            name: entry.name.clone(),
            path: entry.path.clone(),
            is_dir: entry.is_dir,
            open,
            depth,
            location: String::new(),
            found: None,
        }
    }
}

/// The name of a note as people see it. Nearly every one ends in ".md".
pub fn without_ending(name: &str) -> &str {
    name.strip_suffix(".md").filter(|name| !name.is_empty()).unwrap_or(name)
}

fn children(entry: &FileNode) -> &[FileNode] {
    entry.children.as_deref().unwrap_or_default()
}

/// The paths of the folders that lead to `file`, outermost first.
/// `None` when the file is not in the tree.
pub fn folders_to(tree: &[FileNode], file: &str) -> Option<Vec<String>> {
    tree.iter().find_map(|entry| {
        if !entry.is_dir {
            return (entry.path == file).then(Vec::new);
        }
        let mut folders = folders_to(children(entry), file)?;
        folders.insert(0, entry.path.clone());
        Some(folders)
    })
}

/// The contents of `folder`, which is somewhere in the tree. Empty when it
/// isn't.
pub fn contents<'a>(tree: &'a [FileNode], folder: &str) -> &'a [FileNode] {
    let inside = |entry: &&FileNode| {
        entry.is_dir
            && folder
                .strip_prefix(entry.path.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    match tree.iter().find(inside) {
        Some(entry) if entry.path == folder => children(entry),
        Some(entry) => contents(children(entry), folder),
        None => &[],
    }
}

/// The paths of the notes at `path`: the note there, or all the ones in that
/// folder.
pub fn notes_at(tree: &[FileNode], path: &str) -> Vec<String> {
    fn add(notes: &mut Vec<String>, entry: &FileNode) {
        if entry.is_dir {
            children(entry).iter().for_each(|entry| add(notes, entry));
        } else {
            notes.push(entry.path.clone());
        }
    }
    let mut notes = Vec::new();
    let mut entries = tree;
    while let Some(entry) = entries.iter().find(|entry| {
        path.strip_prefix(entry.path.as_str()).is_some_and(|rest| rest.is_empty() || entry.is_dir && rest.starts_with('/'))
    }) {
        if entry.path == path {
            add(&mut notes, entry);
            break;
        }
        entries = children(entry);
    }
    notes
}

/// `entries` as rows, without what is inside the folders.
pub fn flat_rows(entries: &[FileNode]) -> Vec<Row> {
    entries.iter().map(|e| Row::new(e, 0, false)).collect()
}

/// The tree as rows, with the contents of the `expanded` folders.
pub fn tree_rows(tree: &[FileNode], expanded: &HashSet<String>) -> Vec<Row> {
    fn add(rows: &mut Vec<Row>, entries: &[FileNode], expanded: &HashSet<String>, depth: usize) {
        for entry in entries {
            let open = entry.is_dir && expanded.contains(&entry.path);
            rows.push(Row::new(entry, depth, open));
            if open {
                add(rows, children(entry), expanded, depth + 1);
            }
        }
    }
    let mut rows = Vec::new();
    add(&mut rows, tree, expanded, 0);
    rows
}

/// What the user typed to find a note: words that must all be in its path
/// below the searched folder, in any order and in either case.
pub struct Query(Vec<String>);

impl Query {
    pub fn new(text: &str) -> Self {
        Self(text.split_whitespace().map(str::to_lowercase).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How well a note fits, lower being better, or `None` if it doesn't.
    /// `folder` is where it is, ending in "/", or empty. Both are lowercase.
    fn rank(&self, folder: &str, name: &str) -> Option<u8> {
        if !self.0.iter().all(|w| name.contains(w) || folder.contains(w)) {
            return None;
        }
        Some(if self.0.first().is_some_and(|w| name.starts_with(w)) {
            0
        } else if self.0.iter().all(|w| name.contains(w)) {
            1
        } else {
            2
        })
    }
}

/// The tree as rows, with only the notes that match and the folders they are
/// in, all open.
pub fn matching_rows(tree: &[FileNode], query: &Query) -> Vec<Row> {
    fn add(rows: &mut Vec<Row>, entries: &[FileNode], query: &Query, folder: &str, depth: usize) {
        for entry in entries {
            let name = entry.name.to_lowercase();
            if entry.is_dir {
                let start = rows.len();
                rows.push(Row::new(entry, depth, true));
                add(rows, children(entry), query, &format!("{folder}{name}/"), depth + 1);
                if rows.len() == start + 1 {
                    rows.pop();
                }
            } else if query.rank(folder, &name).is_some() {
                rows.push(Row::new(entry, depth, false));
            }
        }
    }
    let mut rows = Vec::new();
    add(&mut rows, tree, query, "", 0);
    rows
}

/// The notes in `entries`, at any depth, that match. The best ones are first.
pub fn search(entries: &[FileNode], query: &Query) -> Vec<Row> {
    fn add(found: &mut Vec<(u8, Row)>, entries: &[FileNode], query: &Query, folder: &str) {
        let folder_lower = folder.to_lowercase();
        for entry in entries {
            if entry.is_dir {
                add(found, children(entry), query, &format!("{folder}{}/", entry.name));
            } else if let Some(rank) = query.rank(&folder_lower, &entry.name.to_lowercase()) {
                let location = folder.trim_end_matches('/').to_string();
                found.push((rank, Row { location, ..Row::new(entry, 0, false) }));
            }
        }
    }
    let mut found = Vec::new();
    add(&mut found, entries, query, "");
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, row)| row).collect()
}

/// The steps from an open folder to a file: the name of each, and the folder
/// it stands for, which for the file is the one it is in. Only the file itself,
/// in the open folder, when it is somewhere else or `root` is empty.
pub fn path_steps(root: &str, file: &str) -> Vec<(String, String)> {
    let inside = file.strip_prefix(root).filter(|_| !root.is_empty()).and_then(|rest| rest.strip_prefix('/'));
    let Some(inside) = inside else {
        let name = file.rsplit('/').next().unwrap_or(file);
        return vec![(name.to_string(), root.to_string())];
    };
    let mut folder = root.to_string();
    let mut names = inside.split('/').peekable();
    let mut steps = Vec::new();
    while let Some(name) = names.next() {
        if names.peek().is_some() {
            folder = format!("{folder}/{name}");
        }
        steps.push((name.to_string(), folder.clone()));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> FileNode {
        let name = path.rsplit('/').next().unwrap().into();
        FileNode { name, path: path.into(), is_dir: false, children: None }
    }

    fn folder(path: &str, children: Vec<FileNode>) -> FileNode {
        FileNode { is_dir: true, children: Some(children), ..file(path) }
    }

    fn tree() -> Vec<FileNode> {
        vec![
            folder(
                "/n/Papers",
                vec![folder("/n/Papers/2026", vec![file("/n/Papers/2026/Reading.md")]), file("/n/Papers/index.md")],
            ),
            folder("/n/Papers 2", vec![file("/n/Papers 2/Old reading.md")]),
            file("/n/log.md"),
        ]
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn finds_the_folders_that_lead_to_a_file() {
        let to = |f| folders_to(&tree(), f);
        assert_eq!(to("/n/Papers/2026/Reading.md").unwrap(), ["/n/Papers", "/n/Papers/2026"]);
        assert!(to("/n/log.md").unwrap().is_empty());
        assert_eq!(to("/n/missing.md"), None);
    }

    #[test]
    fn lists_a_folder_anywhere_in_the_tree() {
        let list = |f| names(&flat_rows(contents(&tree(), f))).join(" ");
        assert_eq!(list("/n/Papers"), "2026 index.md");
        assert_eq!(list("/n/Papers/2026"), "Reading.md");
        assert_eq!(list("/n/Papers 2"), "Old reading.md");
        assert_eq!(list("/n/gone"), "");
    }

    #[test]
    fn finds_the_notes_at_a_path() {
        let at = |path| notes_at(&tree(), path);
        assert_eq!(at("/n/Papers"), ["/n/Papers/2026/Reading.md", "/n/Papers/index.md"]);
        assert_eq!(at("/n/Papers 2/Old reading.md"), ["/n/Papers 2/Old reading.md"]);
        assert!(at("/n/Papers/gone.md").is_empty() && at("/n").is_empty());
    }

    #[test]
    fn shows_the_contents_of_expanded_folders() {
        let expanded = HashSet::from(["/n/Papers".to_string()]);
        let rows = tree_rows(&tree(), &expanded);
        assert_eq!(names(&rows), ["Papers", "2026", "index.md", "Papers 2", "log.md"]);
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 1, 1, 0, 0]);
        assert!(rows[0].open && !rows[1].open);
    }

    #[test]
    fn filter_keeps_folders_with_a_match_inside() {
        let filter = |q: &str| names(&matching_rows(&tree(), &Query::new(q))).join(" ");
        assert_eq!(filter("old"), "Papers 2 Old reading.md");
        assert_eq!(filter("LOG"), "log.md");
        assert_eq!(filter("2026"), "Papers 2026 Reading.md");
        assert_eq!(filter("nothing"), "");
    }

    #[test]
    fn search_puts_the_best_match_first() {
        let find = |q: &str| search(&tree(), &Query::new(q));
        let rows = find("reading");
        assert_eq!(names(&rows), ["Reading.md", "Old reading.md"]);
        assert_eq!(rows[0].location, "Papers/2026");
        assert_eq!(names(&find("reading papers old")), ["Old reading.md"]);
        assert_eq!(names(&find("papers ind")).first(), Some(&"index.md"));
    }

    #[test]
    fn leaves_out_the_usual_ending() {
        assert_eq!(["a.md", "a.markdown", ".md", "a.md.md"].map(without_ending), ["a", "a.markdown", ".md", "a.md"]);
    }

    #[test]
    fn splits_a_path_into_steps() {
        let steps = |file| path_steps("/n", file);
        let step = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(steps("/n/b.md"), [step("b.md", "/n")]);
        assert_eq!(
            steps("/n/a/b/c.md"),
            [step("a", "/n/a"), step("b", "/n/a/b"), step("c.md", "/n/a/b")]
        );
        assert_eq!(path_steps("", "/n/a/b.md"), [step("b.md", "")]);
        assert_eq!(steps("/n2/a/b.md"), [step("b.md", "/n")]);
    }
}
