use notify::event::{EventKind, ModifyKind};
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use tauri::Emitter;

/// The list of notes is reported as changed once nothing has been added or
/// removed for this long, so that a copy or a checkout counts as one change.
const TREE_QUIET: Duration = Duration::from_millis(200);
/// But no later than this after the first change.
const TREE_MAX_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, serde::Serialize)]
pub struct FileChangeEvent {
    pub paths: Vec<String>,
    pub kind: String,
}

/// Watch the folders that are there. Emits `file-changed` for every change to a note, and
/// `tree-changed` when notes or folders were added, removed or renamed.
pub fn start_watcher(
    app_handle: tauri::AppHandle,
    folders: &[String],
) -> Result<RecommendedWatcher, notify::Error> {
    let (tx, rx) = mpsc::channel::<Result<Event, notify::Error>>();

    let mut watcher = RecommendedWatcher::new(tx, Config::default())?;
    let mut roots = Vec::new();
    for folder in folders.iter().map(Path::new) {
        if let Err(e) = watcher.watch(folder, RecursiveMode::Recursive) {
            eprintln!("watch {}: {e}", folder.display());
            continue;
        }
        // Events carry real paths, and the folder may have been opened by a link.
        roots.extend(folder.canonicalize());
        roots.push(folder.to_path_buf());
    }
    std::thread::spawn(move || {
        // When the first unreported change to the tree happened, and the last.
        let mut pending: Option<(Instant, Instant)> = None;
        loop {
            let event = match pending {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some((first, last)) => {
                    let due = (last + TREE_QUIET).min(first + TREE_MAX_WAIT);
                    match due.checked_duration_since(Instant::now()) {
                        Some(wait) => rx.recv_timeout(wait),
                        None => Err(RecvTimeoutError::Timeout),
                    }
                }
            };
            match event {
                Ok(Ok(event)) => {
                    if changes_tree(&event, &roots) {
                        let now = Instant::now();
                        pending = Some((pending.map_or(now, |(first, _)| first), now));
                    }
                    report_notes(&app_handle, &event);
                }
                Ok(Err(_)) => {}
                Err(RecvTimeoutError::Timeout) => {
                    pending = None;
                    let _ = app_handle.emit("tree-changed", ());
                    crate::history::tree_changed();
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(watcher)
}

fn report_notes(app_handle: &tauri::AppHandle, event: &Event) {
    // Opening one is reported too, on Linux. The window reads what changed, so
    // passing that on would never end.
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    event.paths.iter().filter(|p| is_note(p)).for_each(|p| crate::history::note_changed(p));
    let paths: Vec<String> = event
        .paths
        .iter()
        .filter(|p| is_note(p))
        .map(|p| p.display().to_string())
        .collect();
    if !paths.is_empty() {
        let kind = format!("{:?}", event.kind);
        let _ = app_handle.emit("file-changed", FileChangeEvent { paths, kind });
    }
}

fn is_note(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "md")
}

/// Whether the event may have added, removed or renamed something in the list
/// of notes.
fn changes_tree(event: &Event, roots: &[PathBuf]) -> bool {
    if event.need_rescan() {
        return true;
    }
    let structural = !matches!(
        event.kind,
        EventKind::Access(_)
            | EventKind::Modify(ModifyKind::Data(_))
            | EventKind::Modify(ModifyKind::Metadata(_))
    );
    structural
        && event.paths.iter().any(|path| {
            let inside = roots
                .iter()
                .find_map(|root| path.strip_prefix(root).ok())
                .unwrap_or(path);
            let ignored = inside
                .iter()
                .any(|part| crate::fs_ops::is_ignored(&part.to_string_lossy()));
            // Anything but another kind of file: a folder counts too, also one
            // that is gone.
            !ignored && (is_note(path) || !path.is_file())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, DataChange, RemoveKind, RenameMode};

    #[test]
    fn only_changes_to_the_list_of_notes_count() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.md"), "").unwrap();
        std::fs::write(root.join("a.png"), "").unwrap();
        std::fs::create_dir(root.join("folder")).unwrap();
        let roots = [root.to_path_buf()];
        let changes = |kind: EventKind, path: &str| {
            changes_tree(&Event::new(kind).add_path(root.join(path)), &roots)
        };
        let create = EventKind::Create(CreateKind::Any);
        let rename = EventKind::Modify(ModifyKind::Name(RenameMode::Any));
        let edit = EventKind::Modify(ModifyKind::Data(DataChange::Content));

        assert!(changes(create, "a.md"));
        assert!(changes(rename, "folder"));
        assert!(changes(EventKind::Remove(RemoveKind::Any), "gone"));
        assert!(!changes(edit, "a.md"));
        assert!(!changes(create, "a.png"));
        assert!(!changes(create, ".git/index.lock"));
        assert!(!changes(create, "node_modules/pkg/README.md"));
    }
}
