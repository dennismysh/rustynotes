//! Earlier copies of every note, so that the person can go back to one.
//!
//! Each note has a folder in the app's data folder, with a text file for each
//! copy that is named after its time and who made the change. The files don't
//! end in `.md`, or they would be notes themselves to someone who opens their
//! whole home folder. The newest copy is what the note says now.
//!
//! A copy is made when the app saves a note, and when it finds that another
//! program changed one. For the latter there has to be a copy from before, so
//! the notes in the open folders are all copied once.
//!
//! What another program changed is up for review until the person has gone
//! through it. `UNREVIEWED` holds the note without those changes meanwhile.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustynotes_common::{append_entry, ChangedBy, OpenedNote, Version, WriteOutcome};

use crate::fs_ops::{self, FsError};

/// Holds the path of the note.
const PATH: &str = "path";
const UNREVIEWED: &str = "unreviewed.txt";

/// Longer notes than this have no history.
const MAX_SIZE: u64 = 4_000_000;

const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Copies are thinned out as they get older: up to an age there is one for each
/// span of time. Each span is a multiple of the one before.
const SPANS: [(u64, u64); 5] =
    [(HOUR, MINUTE), (DAY, 10 * MINUTE), (7 * DAY, HOUR), (365 * DAY, DAY), (u64::MAX, 7 * DAY)];

/// The first copy, and the last one before someone else took over, are kept at
/// least this long.
const KEEP_TURNS: u64 = 30 * DAY;

/// Reading a note and copying it, or writing both, is one step. Otherwise a
/// save by the app could pass for a change by another program.
static LOCK: Mutex<()> = Mutex::new(());

/// The same for the processes that Claude starts (see `claude.rs`), which add to
/// the inbox. The system lets go of it when a process ends.
static SHARED: OnceLock<Option<fs::File>> = OnceLock::new();

struct Lock {
    _here: MutexGuard<'static, ()>,
    shared: Option<&'static fs::File>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(file) = self.shared {
            let _ = file.unlock();
        }
    }
}

fn lock() -> Lock {
    let here = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let open = || {
        let root = store()?.root;
        fs::create_dir_all(root.parent()?).ok()?;
        fs::File::create(root.with_extension("lock")).ok()
    };
    // Without the file, notes are saved all the same.
    let shared = SHARED.get_or_init(open).as_ref().filter(|file| file.lock().is_ok());
    Lock { _here: here, shared }
}

struct Store {
    root: PathBuf,
}

fn store() -> Option<Store> {
    // The tests of other modules have no place among the person's own notes.
    let data = if cfg!(test) { std::env::temp_dir().join("rustynotes-tests") } else { crate::paths::data_dir()? };
    Some(Store { root: data.join("rustynotes/history") })
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

fn now() -> u64 {
    millis(SystemTime::now())
}

/// The path without links in it, as the watcher gives it.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| match (path.parent().map(Path::canonicalize), path.file_name()) {
        (Some(Ok(folder)), Some(name)) => folder.join(name),
        _ => path.to_owned(),
    })
}

/// FNV-1a. The names of the folders must stay the same between versions of the
/// app, which the standard library's hash doesn't promise.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

fn by_name(by: ChangedBy) -> &'static str {
    match by {
        ChangedBy::Here => "here",
        ChangedBy::Elsewhere => "elsewhere",
        ChangedBy::Restored => "restored",
    }
}

fn file_name(version: Version) -> String {
    format!("{}-{}.txt", version.time, by_name(version.by))
}

fn parse(name: &str) -> Option<Version> {
    let (time, by) = name.strip_suffix(".txt")?.split_once('-')?;
    let by = [ChangedBy::Here, ChangedBy::Elsewhere, ChangedBy::Restored].into_iter().find(|kind| by_name(*kind) == by)?;
    Some(Version { time: time.parse().ok()?, by })
}

/// The copies in a note's folder, the oldest first.
fn versions(folder: &Path) -> Vec<Version> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut versions: Vec<_> = entries.filter_map(|entry| parse(entry.file_name().to_str()?)).collect();
    versions.sort_by_key(|version| version.time);
    versions
}

/// Never leaves half a file behind.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let half = path.with_extension("half");
    fs::write(&half, text)?;
    fs::rename(half, path)
}

/// The copies that aren't needed any more, of `versions` from old to new.
fn superfluous(versions: &[Version], now: u64) -> Vec<Version> {
    let slot = |version: &Version| {
        let age = now.saturating_sub(version.time);
        let span = SPANS.iter().find(|(limit, _)| age < *limit).map_or(7 * DAY, |(_, span)| *span);
        (span, version.time / span)
    };
    let pairs = versions.iter().zip(versions.iter().skip(1)).enumerate();
    let goes = pairs.filter(|(index, (version, next))| {
        let is_turn = (*index == 0 || version.by != next.by) && now.saturating_sub(version.time) < KEEP_TURNS;
        slot(version) == slot(next) && !is_turn
    });
    goes.map(|(_, (version, _))| *version).collect()
}

impl Store {
    fn folder(&self, path: &Path) -> PathBuf {
        self.root.join(format!("{:016x}", hash(&path.to_string_lossy())))
    }

    fn create(&self, path: &Path) -> io::Result<PathBuf> {
        let folder = self.folder(path);
        if !folder.is_dir() {
            fs::create_dir_all(&folder)?;
            #[cfg(unix)]
            {
                // Notes may be in a folder that others can't read.
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))?;
            }
            write(&folder.join(PATH), &path.to_string_lossy())?;
        }
        Ok(folder)
    }

    /// Keep a copy of `text`, which the note at `path` says from `time` on.
    fn add(&self, path: &Path, text: &str, by: ChangedBy, time: u64) -> io::Result<()> {
        // Another program may be about to write the rest.
        if text.len() as u64 > MAX_SIZE || by == ChangedBy::Elsewhere && text.is_empty() {
            return Ok(());
        }
        let folder = self.folder(path);
        let mut all = versions(&folder);
        if let Some(last) = all.last() {
            let file = folder.join(file_name(*last));
            if fs::read_to_string(&file).is_ok_and(|last| last == text) {
                // For `is_behind`.
                return fs::File::options().append(true).open(file)?.set_modified(SystemTime::now());
            }
        }
        self.create(path)?;
        let after = all.last().map_or(0, |last| last.time + 1);
        let version = Version { time: time.min(now()).max(after), by };
        write(&folder.join(file_name(version)), text)?;
        all.push(version);
        for old in superfluous(&all, now()) {
            fs::remove_file(folder.join(file_name(old)))?;
        }
        Ok(())
    }

    /// What the note says, after another program may have changed it. The change
    /// is then up for review.
    fn found(&self, path: &Path, text: &str) -> io::Result<()> {
        let folder = self.folder(path);
        let last = versions(&folder).last().and_then(|last| fs::read_to_string(folder.join(file_name(*last))).ok());
        let changed = fs::metadata(path).and_then(|data| data.modified()).map_or_else(|_| now(), millis);
        if last.as_deref() == Some(text) || text.is_empty() {
            return self.add(path, text, ChangedBy::Elsewhere, changed);
        }
        match (self.unreviewed(path), last) {
            // The other program took its changes back.
            (Some(before), _) if before == text => self.set_unreviewed(path, None)?,
            (None, Some(last)) => write(&folder.join(UNREVIEWED), &last)?,
            _ => {}
        }
        self.add(path, text, ChangedBy::Elsewhere, changed)
    }

    fn unreviewed(&self, path: &Path) -> Option<String> {
        fs::read_to_string(self.folder(path).join(UNREVIEWED)).ok()
    }

    fn set_unreviewed(&self, path: &Path, before: Option<&str>) -> io::Result<()> {
        let folder = self.folder(path);
        match before {
            Some(before) if folder.is_dir() => write(&folder.join(UNREVIEWED), before),
            _ => match fs::remove_file(folder.join(UNREVIEWED)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }

    /// Whether the note was changed after its last copy, going by the file's
    /// time and size, or has none.
    fn is_behind(&self, path: &Path) -> bool {
        let Ok(note) = fs::metadata(path) else { return false };
        if note.len() == 0 || note.len() > MAX_SIZE {
            return false;
        }
        let folder = self.folder(path);
        let last = versions(&folder).last().and_then(|last| fs::metadata(folder.join(file_name(*last))).ok());
        !last.is_some_and(|last| last.len() == note.len() && last.modified().ok() >= note.modified().ok())
    }

    /// Whether the history of the note began just now, if it has one.
    fn is_new(&self, path: &Path) -> bool {
        let folder = self.folder(path);
        let all = versions(&folder);
        let age = |version: &Version| fs::metadata(folder.join(file_name(*version))).ok()?.modified().ok()?.elapsed().ok();
        all.is_empty() || all.len() == 1 && age(&all[0]).is_some_and(|age| age < Duration::from_secs(60))
    }

    /// The histories of notes in `roots` that aren't there any more, with the
    /// last copy of each.
    fn orphans(&self, roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
        let folders = fs::read_dir(&self.root).into_iter().flatten().flatten().map(|entry| entry.path());
        let orphan = |folder: PathBuf| {
            let path = PathBuf::from(fs::read_to_string(folder.join(PATH)).ok()?);
            // One that is elsewhere may just be on a disk that isn't connected.
            if !roots.iter().any(|root| path.starts_with(root)) || path.exists() {
                return None;
            }
            let last = *versions(&folder).last()?;
            Some((folder.clone(), fs::read_to_string(folder.join(file_name(last))).ok()?))
        };
        folders.filter_map(orphan).collect()
    }

    /// Copy what changed in the folders at `roots`. A note that is new and says
    /// the same as one that has gone was renamed or moved, and keeps its history.
    fn scan(&self, roots: &[PathBuf]) {
        // Notes haven't gone just because their disk isn't connected.
        let roots: Vec<PathBuf> = roots.iter().filter(|root| root.is_dir()).cloned().collect();
        let mut orphans = None;
        for path in roots.iter().flat_map(|root| fs_ops::notes_in(root, usize::MAX)) {
            let is_behind = self.is_behind(&path);
            let is_new = fs::metadata(&path).is_ok_and(|note| (1..=MAX_SIZE).contains(&note.len())) && self.is_new(&path);
            if !is_behind && !is_new {
                continue;
            }
            let _lock = lock();
            let Ok(text) = fs::read_to_string(&path) else { continue };
            let result = (|| {
                if is_new {
                    let orphans = orphans.get_or_insert_with(|| self.orphans(&roots));
                    if let Some(at) = orphans.iter().position(|(_, last)| *last == text) {
                        self.adopt(&path, &orphans.swap_remove(at).0)?;
                    }
                }
                self.found(&path, &text)
            })();
            report(result);
        }
    }

    fn adopt(&self, path: &Path, orphan: &Path) -> io::Result<()> {
        let folder = self.folder(path);
        if folder.is_dir() {
            fs::remove_dir_all(&folder)?;
        }
        fs::rename(orphan, &folder)?;
        write(&folder.join(PATH), &path.to_string_lossy())
    }
}

/// A note is never kept from being read or saved because of its history.
fn report(result: io::Result<()>) {
    if let Err(e) = result {
        eprintln!("version history: {e}");
    }
}

// ---- For the commands ----

/// Read a note.
pub fn open(path: &Path) -> Result<OpenedNote, FsError> {
    let _lock = lock();
    let content = fs_ops::read_file_content(path)?;
    let Some(store) = store() else { return Ok(OpenedNote { content, before: None }) };
    let path = real(path);
    report(store.found(&path, &content));
    Ok(OpenedNote { before: store.unreviewed(&path), content })
}

/// Save a note, unless it isn't as `expected`. `before` is the note without the
/// changes that are still to be reviewed.
pub fn save(
    path: &Path,
    content: &str,
    expected: Option<&str>,
    before: Option<&str>,
    by: ChangedBy,
) -> Result<WriteOutcome, FsError> {
    let _lock = lock();
    let old = fs::read_to_string(path);
    let outcome = fs_ops::write_file_content(path, content, expected)?;
    if let (WriteOutcome::Saved, Some(store)) = (outcome, store()) {
        let path = real(path);
        // It can be from another program, and is gone now.
        if let Ok(old) = old {
            report(store.add(&path, &old, ChangedBy::Elsewhere, now()));
        }
        report(store.add(&path, content, by, now()));
        report(store.set_unreviewed(&path, before));
    }
    Ok(outcome)
}

/// Add `entry` to the end of a note, which begins as `new` if there is none.
/// Returns what it says now. What another program changed stays up for review.
pub fn append(path: &Path, entry: &str, new: &str, by: ChangedBy) -> Result<String, FsError> {
    let _lock = lock();
    let old = match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        read => Some(read?),
    };
    let content = append_entry(old.as_deref().unwrap_or(new), entry);
    fs::write(path, &content)?;
    if let Some(store) = store() {
        let path = real(path);
        if let Some(old) = old {
            report(store.found(&path, &old));
        }
        report(store.add(&path, &content, by, now()));
        if let Some(before) = store.unreviewed(&path) {
            report(store.set_unreviewed(&path, Some(&append_entry(&before, entry))));
        }
    }
    Ok(content)
}

/// Write a note that isn't there yet.
pub fn create(path: &Path, content: &str) -> io::Result<()> {
    let _lock = lock();
    fs::File::create_new(path)?.write_all(content.as_bytes())?;
    if let Some(store) = store() {
        report(store.add(&real(path), content, ChangedBy::Here, now()));
    }
    Ok(())
}

/// Give a note another path. Its history goes along.
pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let _lock = lock();
    // Without a difference in capitals, some disks have both for the same note.
    let is_same = matches!((fs::canonicalize(old), fs::canonicalize(new)), (Ok(old), Ok(new)) if old == new || same_but_capitals(&old, &new));
    if new.exists() && !is_same {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let from = real(old);
    fs::rename(old, new)?;
    if let Some(store) = store() {
        let (to, orphan) = (real(new), store.folder(&from));
        if from != to && orphan.is_dir() {
            report(store.adopt(&to, &orphan));
        }
    }
    Ok(())
}

/// Whether these are two names for one file that differ in capitals only.
fn same_but_capitals(one: &Path, other: &Path) -> bool {
    if one.to_string_lossy().to_lowercase() != other.to_string_lossy().to_lowercase() {
        return false;
    }
    let names = one.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten().map(|file| file.path());
    names.filter(|path| path == one || path == other).count() < 2
}

/// Save a note as `change` makes it. It gets what the note says, and nothing
/// happens if it returns `None`. Returns what it did. What another program
/// changed stays up for review.
pub fn edit<T>(path: &Path, change: impl Fn(&str) -> Option<(String, T)>) -> Result<Option<(String, T)>, FsError> {
    let _lock = lock();
    let old = fs_ops::read_file_content(path)?;
    let Some((content, more)) = change(&old) else { return Ok(None) };
    fs::write(path, &content)?;
    if let Some(store) = store() {
        let path = real(path);
        report(store.found(&path, &old));
        report(store.add(&path, &content, ChangedBy::Here, now()));
        if let Some((before, _)) = store.unreviewed(&path).and_then(|before| change(&before)) {
            report(store.set_unreviewed(&path, Some(&before)));
        }
    }
    Ok(Some((content, more)))
}

pub fn set_unreviewed(path: &Path, before: Option<&str>) {
    let _lock = lock();
    if let Some(store) = store() {
        report(store.set_unreviewed(&real(path), before));
    }
}

/// The copies of a note, the newest first.
pub fn list(path: &Path) -> Vec<Version> {
    let Some(store) = store() else { return Vec::new() };
    let mut all = versions(&store.folder(&real(path)));
    all.reverse();
    all
}

pub fn read(path: &Path, version: Version) -> Result<String, FsError> {
    let folder = store().map(|store| store.folder(&real(path))).unwrap_or_default();
    fs_ops::read_file_content(&folder.join(file_name(version)))
}

// ---- Keeping up with other programs ----

enum News {
    /// These folders are open now.
    Folders(Vec<PathBuf>),
    /// Notes were added, removed or renamed in them.
    Tree,
    Changed(PathBuf),
}

/// How long nothing may have happened before copies are made, so that another
/// program can finish writing.
const QUIET: Duration = Duration::from_millis(500);
/// But no later than this.
const MAX_WAIT: Duration = Duration::from_secs(5);
/// Leaves the start of the app to what is on screen.
const START: Duration = Duration::from_secs(2);

fn tell(news: News) {
    static WORKER: OnceLock<Mutex<Sender<News>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (sender, news) = mpsc::channel();
        std::thread::spawn(move || {
            if let Some(store) = store() {
                work(&store, &news);
            }
        });
        Mutex::new(sender)
    });
    if let Ok(worker) = worker.lock() {
        let _ = worker.send(news);
    }
}

pub fn folders_opened(folders: &[String]) {
    tell(News::Folders(folders.iter().map(PathBuf::from).collect()));
}

pub fn tree_changed() {
    tell(News::Tree);
}

pub fn note_changed(path: &Path) {
    tell(News::Changed(path.to_owned()));
}

fn work(store: &Store, news: &mpsc::Receiver<News>) {
    let mut roots: Vec<PathBuf> = Vec::new();
    while let Ok(first) = news.recv() {
        let mut next = Some(first);
        let due = Instant::now() + MAX_WAIT;
        let (mut scan, mut changed) = (false, HashSet::new());
        while let Some(event) = next {
            match event {
                News::Folders(folders) => {
                    std::thread::sleep(START);
                    (roots, scan) = (folders.iter().map(|folder| real(folder)).collect(), true);
                }
                News::Tree => scan = true,
                News::Changed(path) => {
                    changed.insert(path);
                }
            }
            let wait = QUIET.min(due.saturating_duration_since(Instant::now()));
            next = match news.recv_timeout(wait) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if Instant::now() >= due && next.is_none() {
                break;
            }
        }
        for path in changed {
            let path = real(&path);
            // The scan finds new ones, and knows which aren't in the list.
            if !store.folder(&path).is_dir() {
                continue;
            }
            let _lock = lock();
            if let Ok(text) = fs::read_to_string(&path) {
                report(store.found(&path, &text));
            }
        }
        if scan {
            store.scan(&roots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ChangedBy::*;

    struct Setup {
        _dir: tempfile::TempDir,
        store: Store,
        notes: PathBuf,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let notes = root.join("notes");
        fs::create_dir(&notes).unwrap();
        Setup { _dir: dir, store: Store { root: root.join("history") }, notes }
    }

    impl Setup {
        fn texts(&self, path: &Path) -> Vec<(String, ChangedBy)> {
            let folder = self.store.folder(path);
            let text = |version: Version| (fs::read_to_string(folder.join(file_name(version))).unwrap(), version.by);
            versions(&folder).into_iter().map(text).collect()
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.notes.join(name);
            fs::write(&path, text).unwrap();
            path
        }
    }

    #[test]
    fn a_change_by_another_program_is_up_for_review() {
        let s = setup();
        let path = s.write("a.md", "one");
        s.store.scan(std::slice::from_ref(&s.notes));
        assert_eq!((s.texts(&path), s.store.unreviewed(&path)), (vec![("one".into(), Elsewhere)], None));

        // It isn't when the app saved it.
        s.write("a.md", "mine");
        s.store.add(&path, "mine", Here, now()).unwrap();
        s.store.scan(std::slice::from_ref(&s.notes));
        assert_eq!((s.texts(&path).len(), s.store.unreviewed(&path)), (2, None));

        // Until it is reviewed, it is compared with what was there first.
        for text in ["theirs", "theirs 2"] {
            s.write("a.md", text);
            s.store.scan(std::slice::from_ref(&s.notes));
            assert_eq!(s.store.unreviewed(&path).as_deref(), Some("mine"));
        }
        assert_eq!(s.texts(&path).last().unwrap(), &("theirs 2".to_owned(), Elsewhere));
        assert!(s.texts(&path).contains(&("mine".into(), Here)));
        s.store.set_unreviewed(&path, None).unwrap();
        s.store.set_unreviewed(&path, None).unwrap();
        s.store.scan(std::slice::from_ref(&s.notes));
        assert_eq!(s.store.unreviewed(&path), None);
    }

    #[test]
    fn unchanged_notes_are_not_copied_again() {
        let s = setup();
        let path = s.write("a.md", "one");
        assert!(s.store.is_behind(&path));
        s.store.scan(std::slice::from_ref(&s.notes));
        assert!(!s.store.is_behind(&path));
        s.write("a.md", "one");
        s.store.scan(std::slice::from_ref(&s.notes));
        assert!(!s.store.is_behind(&path));
        assert_eq!(s.texts(&path).len(), 1);
        // One that is empty for now can't be told from one being written.
        s.write("a.md", "");
        s.store.found(&path, "").unwrap();
        assert_eq!((s.texts(&path).len(), s.store.unreviewed(&path)), (1, None));
    }

    #[test]
    fn a_note_moved_to_another_open_folder_keeps_its_history() {
        let s = setup();
        let path = s.write("a.md", "one");
        let other = s.notes.with_file_name("other");
        fs::create_dir(&other).unwrap();
        let roots = [s.notes.clone(), other.clone(), "/gone".into()];
        s.store.scan(&roots);
        s.store.add(&path, "two", Here, now()).unwrap();
        fs::write(&path, "two").unwrap();
        let new = other.join("a.md");
        fs::rename(&path, &new).unwrap();
        s.store.scan(&roots);
        assert_eq!(s.texts(&new).len(), 2);
    }

    #[test]
    fn a_renamed_note_keeps_its_history() {
        let s = setup();
        let path = s.write("a.md", "one");
        s.store.scan(std::slice::from_ref(&s.notes));
        s.write("a.md", "two");
        s.store.add(&path, "two", Here, now()).unwrap();
        let new = s.notes.join("b.md");
        fs::rename(&path, &new).unwrap();
        // It may have been opened before the scan.
        s.store.found(&new, "two").unwrap();
        s.store.scan(std::slice::from_ref(&s.notes));
        assert_eq!(s.texts(&new), [("one".into(), Elsewhere), ("two".into(), Here)]);
        assert!(s.texts(&path).is_empty());
        assert_eq!(s.store.unreviewed(&new), None);

        // A copy starts anew.
        let copy = s.write("c.md", "two");
        s.store.scan(std::slice::from_ref(&s.notes));
        assert_eq!((s.texts(&copy).len(), s.texts(&new).len()), (1, 2));
    }

    #[test]
    fn copies_thin_out_with_age() {
        let now = 1_000 * 7 * DAY;
        let every = |span: u64, from: u64, to: u64| {
            let mut all: Vec<_> = (0..).map(|n| from + n * span).take_while(|age| *age < to).map(|age| Version { time: now - age, by: Here }).collect();
            all.reverse();
            all
        };
        let left = |all: &[Version]| all.len() - superfluous(all, now).len();
        assert_eq!(left(&every(10 * SECOND, SECOND, 10 * MINUTE)), 11);
        assert_eq!(left(&every(MINUTE, 2 * HOUR + MINUTE, 3 * HOUR)), 7);
        assert_eq!(left(&every(10 * MINUTE, 2 * DAY + MINUTE, 3 * DAY)), 25);
        assert_eq!(left(&every(HOUR, 10 * DAY + MINUTE, 20 * DAY)), 11);
        assert_eq!(left(&every(DAY, 371 * DAY + MINUTE, 413 * DAY)), 6);

        // The first and newest ones always stay, and what someone else then changed.
        let version = |age: u64, by| Version { time: now - age, by };
        let all = [version(50, Here), version(40, Here), version(30, Here), version(20, Elsewhere), version(10, Elsewhere), version(5, Restored)];
        assert_eq!(superfluous(&all, now), [all[1], all[3]]);
    }

    #[test]
    fn file_names_say_when_and_who() {
        for by in [Here, Elsewhere, Restored] {
            let version = Version { time: 1_735_481_903_123, by };
            assert_eq!(parse(&file_name(version)), Some(version));
        }
        for other in [PATH, UNREVIEWED, "1-here.half", "x-here.txt", "1-who.txt"] {
            assert_eq!(parse(other), None);
        }
    }
}
