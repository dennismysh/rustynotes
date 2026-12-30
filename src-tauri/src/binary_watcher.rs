//! Watch the running binary for external changes (e.g., user drags new .app
//! to /Applications). On change, debounce 500ms then relaunch.

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

const DEBOUNCE_MS: u64 = 500;

pub struct BinaryWatcher {
    _watcher: RecommendedWatcher,
    rx: mpsc::Receiver<PathBuf>,
    exe_path: PathBuf,
    changed_at: Option<Instant>,
    stamp: Option<Stamp>,
}

/// Tells one build of the app from another.
type Stamp = (u64, SystemTime);

fn stamp(path: &Path) -> Option<Stamp> {
    let data = path.metadata().ok()?;
    Some((data.len(), data.modified().ok()?))
}

impl BinaryWatcher {
    pub fn start() -> Option<Self> {
        let exe_path = std::env::current_exe().ok()?.canonicalize().ok()?;
        let parent = exe_path.parent()?.to_path_buf();

        let (tx, rx) = mpsc::channel();

        let mut watcher = notify::recommended_watcher(move |res: Result<Event, _>| {
            if let Ok(event) = res {
                for path in event.paths {
                    let _ = tx.send(path);
                }
            }
        })
        .ok()?;

        watcher.watch(&parent, RecursiveMode::NonRecursive).ok()?;

        Some(Self {
            stamp: stamp(&exe_path),
            _watcher: watcher,
            rx,
            exe_path,
            changed_at: None,
        })
    }

    pub fn poll(&mut self) -> bool {
        while let Ok(path) = self.rx.try_recv() {
            if path == self.exe_path {
                self.changed_at = Some(Instant::now());
            }
        }

        if let Some(changed_at) = self.changed_at {
            if changed_at.elapsed() >= Duration::from_millis(DEBOUNCE_MS) {
                self.changed_at = None;
                // Starting it again, as Claude does, can count as an event too.
                // While it is being replaced there may be none.
                let now = stamp(&self.exe_path);
                if now.is_some() && now != self.stamp {
                    self.stamp = now;
                    return true;
                }
            }
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_build_counts() {
        let dir = tempfile::tempdir().unwrap();
        let exe_path = dir.path().canonicalize().unwrap().join("app");
        std::fs::write(&exe_path, "one").unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = notify::recommended_watcher(|_: Result<Event, _>| {}).unwrap();
        let mut watcher = BinaryWatcher { _watcher: watcher, rx, stamp: stamp(&exe_path), exe_path: exe_path.clone(), changed_at: None };
        let mut is_new = || {
            tx.send(exe_path.clone()).unwrap();
            watcher.poll();
            std::thread::sleep(Duration::from_millis(DEBOUNCE_MS + 20));
            watcher.poll()
        };
        assert!(!is_new());
        std::fs::write(&exe_path, "another").unwrap();
        assert!(is_new());
        assert!(!is_new());
        std::fs::remove_file(&exe_path).unwrap();
        assert!(!is_new());
    }
}
