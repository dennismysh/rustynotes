//! The unticked tasks in the notes of the open folders, and ticking one.

use std::path::Path;

use rustynotes_common::{NoteTasks, TaskList};
use rustynotes_rich::tasks;

use crate::fs_ops::{self, FsError};
use crate::history;

/// Listed in all.
const MAX_TASKS: usize = 5000;

/// Those in the folder of `templates` are for other notes.
pub fn list(folders: &[String], templates: Option<&Path>) -> TaskList {
    let templates = templates.filter(|templates| !folders.iter().any(|folder| Path::new(folder).starts_with(templates)));
    let mut list = TaskList::default();
    let mut left = MAX_TASKS;
    for path in fs_ops::notes_in_all(folders) {
        if templates.is_some_and(|templates| path.starts_with(templates)) {
            continue;
        }
        // A note that can't be read is left out.
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let mut tasks = tasks::to_do(&text);
        list.more += tasks.len().saturating_sub(left);
        tasks.truncate(left);
        left -= tasks.len();
        if !tasks.is_empty() {
            list.notes.push(NoteTasks { path: path.display().to_string(), tasks });
        }
    }
    list
}

/// Tick a task, or untick it. Returns the note and the line of the task, or
/// `None` if it isn't there any more.
pub fn set_done(path: &Path, line: usize, source: &str, done: bool) -> Result<Option<(String, usize)>, FsError> {
    history::edit(path, |note| tasks::set_done(note, line, source, done))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_tasks_of_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("sub/a.md", "- [ ] one\n- [x] two\n");
        write("b.md", "text\n\n- [ ] three\n");
        write("none.md", "- [x] four\n");
        write(".hidden/c.md", "- [ ] five\n");
        write("Templates/d.md", "- [ ] six\n");
        let folders = [dir.path().display().to_string()];
        let templates = dir.path().join("Templates");
        let found = list(&folders, Some(&templates));
        let names: Vec<_> = found
            .notes
            .iter()
            .map(|note| (note.path.rsplit('/').next().unwrap(), note.tasks.iter().map(|t| (t.line, t.label.as_str())).collect::<Vec<_>>()))
            .collect();
        assert_eq!(names, [("b.md", vec![(2, "three")]), ("a.md", vec![(0, "one")])]);
        assert_eq!(found.more, 0);

        write("0.md", &"- [ ] x\n".repeat(MAX_TASKS - 1));
        let found = list(&folders, Some(&templates));
        assert_eq!((found.notes.len(), found.more), (2, 1));
        // The folder with all the notes doesn't count.
        assert_eq!(list(&folders, Some(dir.path())).more, 2);
    }
}
