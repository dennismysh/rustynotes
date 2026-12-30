//! What quick capture saves, and where to.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use rustynotes_common::clip::{compose, Clip, Picture};
use rustynotes_common::inbox::{without_empty_lines, Target};
use rustynotes_common::template::Moment;
#[cfg(mobile)]
use rustynotes_common::Access;
use rustynotes_common::{AppConfig, CaptureInfo, ChangedBy};
use tauri::{AppHandle, Emitter, EventTarget, Manager};

use crate::commands::config::ConfigState;
use crate::{capture_files, daily, history, images, inbox};

/// The label of the window that quick capture has on a computer.
pub const CAPTURE_WINDOW: &str = "capture";
const NOTE_NAME: &str = "Inbox.md";

fn config(app: &AppHandle) -> AppConfig {
    app.state::<ConfigState>().config.lock().unwrap().clone()
}

#[tauri::command(async)]
pub fn capture_info(app: AppHandle, time: String) -> CaptureInfo {
    let config = config(&app);
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let (note, today) = (note(&config).map(text), daily::path(&config, &time).ok().map(text));
    #[cfg(desktop)]
    let (problem, selection) = (crate::capture::problem(&app), crate::capture::selection(&app));
    #[cfg(mobile)]
    let (problem, selection) = (None, Access::Unavailable);
    CaptureInfo { note, today, to_today: config.capture_to_daily, problem, selection }
}

/// Take a picture that was pasted. `data` is in base64.
#[tauri::command(async)]
pub fn add_capture_picture(extension: String, data: String) -> Result<Picture, String> {
    if !images::is_image(Path::new(&format!("x.{extension}"))) {
        return Err("This kind of picture is not supported".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    capture_files::draft("", &extension, &bytes)
}

/// The picture isn't needed any more.
#[tauri::command(async)]
pub fn forget_capture_picture(path: String) {
    capture_files::forget(Path::new(&path));
}

/// Save what was typed, and the `clips` with it, at the `time` it was written.
/// It goes to the inbox or today's note, as set, unless `to` says otherwise.
#[tauri::command(async)]
pub fn save_capture(app: AppHandle, text: String, clips: Vec<Clip>, time: String, to: Option<Target>) -> Result<(), String> {
    let config = config(&app);
    let (path, content) = save(&config, &text, &clips, &time, to)?;
    clips.iter().filter_map(|clip| clip.picture.as_ref()).for_each(|picture| capture_files::forget(Path::new(&picture.path)));
    let path = path.to_string_lossy().into_owned();
    // Or they would take it for a change by another program.
    for label in app.webview_windows().into_keys().filter(|label| label != CAPTURE_WINDOW) {
        let _ = app.emit_to(EventTarget::webview_window(label), "note-saved", (&path, &content));
    }
    Ok(())
}

/// Returns the note that it was added to, and what that says now.
fn save(config: &AppConfig, text: &str, clips: &[Clip], time: &str, to: Option<Target>) -> Result<(PathBuf, String), String> {
    let to = to.unwrap_or_else(|| if config.capture_to_daily { Target::Daily(time.to_owned()) } else { Target::Inbox });
    let inbox = note(config);
    let place = match &to {
        Target::Inbox => None,
        to => Some(inbox::Place::new(to, config)?.ok_or("There is no note to save to")?),
    };
    let note = match &place {
        Some(place) => place.path.as_path(),
        None => inbox.as_deref().ok_or("Choose a note to save to in Settings first")?,
    };
    if !note.parent().is_some_and(Path::is_dir) {
        return Err(format!("The folder of {} isn't there", note.display()));
    }
    let mut pictures = Vec::new();
    let mut run = || {
        let text = compose(text, clips, |picture| {
            let path = Path::new(&picture.path);
            if !capture_files::is_draft(path) {
                return Err("The picture isn't there any more".to_owned());
            }
            let bytes = fs::read(path).map_err(|e| format!("Could not read the picture: {e}"))?;
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            // The date tells the ones that go along when their capture is filed.
            let placed = images::place(note, place.is_none().then_some(time), &extension, &bytes)?;
            let name = placed.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            pictures.push(placed);
            Ok(images::markdown(&picture.name, &name))
        })?;
        match &place {
            // The note has the date already.
            Some(place) if matches!(to, Target::Daily(_)) => {
                let clock = Moment::parse(time).map(Moment::time).unwrap_or_default();
                let text = format!("## {clock}\n\n{}", without_empty_lines(&text));
                inbox::add(place, &text, time).map(|added| added.note.content)
            }
            Some(place) => inbox::add(place, &text, time).map(|added| added.note.content),
            None => add(note, &format!("## {time}\n\n{}\n", without_empty_lines(&text)), ChangedBy::Here),
        }
    };
    let result = run();
    if result.is_err() {
        for picture in pictures.iter().filter(|picture| picture.is_new) {
            let _ = fs::remove_file(&picture.path);
        }
    }
    Ok((note.to_owned(), result?))
}

pub fn note(config: &AppConfig) -> Option<PathBuf> {
    if !config.capture_note.is_empty() {
        return Some(PathBuf::from(&config.capture_note));
    }
    Some(note_named(&home(config)?, NOTE_NAME))
}

/// The folder that has what the app itself adds to: the first one that is there.
pub fn home(config: &AppConfig) -> Option<PathBuf> {
    let open = config.open_folders();
    let mut folders = open.iter().map(|folder| &folder.path).chain(&config.recent_folders).map(PathBuf::from);
    folders.find(|folder| folder.is_dir())
}

/// The note or folder with this name in `folder`, by the name that it has in the list of
/// notes, as a Mac takes `inbox.md` for the same file.
pub fn note_named(folder: &Path, wanted: &str) -> PathBuf {
    let names = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name());
    let names: Vec<_> = names.filter(|name| name.eq_ignore_ascii_case(wanted)).collect();
    let name = names.iter().find(|name| *name == wanted).or(names.first());
    folder.join(name.map_or(wanted.as_ref(), |name| name.as_os_str()))
}

/// Add an `entry` to the inbox at `path`. Returns what that says now.
pub fn add(path: &Path, entry: &str, by: ChangedBy) -> Result<String, String> {
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    history::append(path, entry, &format!("# {title}\n"), by).map_err(|e| format!("Could not save: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::OpenFolder;

    #[test]
    fn saves_to_the_inbox_of_the_first_folder_unless_told_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_str().unwrap().to_owned();
        let mut config = AppConfig::default();
        assert_eq!(note(&config), None);
        config.recent_folders = vec![format!("{folder}/gone"), folder];
        assert_eq!(note(&config), Some(dir.path().join("Inbox.md")));
        fs::write(dir.path().join("inbox.md"), "").unwrap();
        assert_eq!(note(&config), Some(dir.path().join("inbox.md")));
        // Adding a folder doesn't move the inbox.
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        config.folders = [dir.path(), &other].map(|path| OpenFolder::new(path.to_str().unwrap())).into();
        config.recent_folders = vec![other.to_str().unwrap().to_owned()];
        assert_eq!(note(&config), Some(dir.path().join("inbox.md")));
        config.capture_note = "/notes/Ideas.md".into();
        assert_eq!(note(&config), Some(PathBuf::from("/notes/Ideas.md")));
    }

    #[test]
    fn saves_pictures_next_to_the_note() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = dir.path().join("Inbox.md");
        fs::write(dir.path().join("Trip.md"), "Trip\n").unwrap();
        let picture = || Clip { picture: Some(capture_files::draft("a [cat]", "png", b"x").unwrap()), ..Default::default() };
        let config = AppConfig { folders: vec![OpenFolder::new(dir.path().to_str().unwrap())], ..Default::default() };
        let run = |text: &str, clips: &[Clip], to| save(&config, text, clips, "2026-12-29 15:06", to);
        let trip = || dir.path().join("Trip.md").display().to_string();
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap_or_default();

        assert_eq!(run("Look", &[picture()], None).unwrap().0, inbox);
        assert_eq!(read("Inbox.md"), "# Inbox\n\n## 2026-12-29 15:06\n\nLook\n\n![a \\[cat\\]](Inbox-2026-12-29-1506.png)\n");
        assert_eq!(read("Inbox-2026-12-29-1506.png"), "x");
        run("", &[picture()], Some(Target::Note(trip()))).unwrap();
        assert_eq!(read("Trip.md"), "Trip\n\n![a \\[cat\\]](Trip-1.png)\n");
        run("Call", &[], Some(Target::Tasks)).unwrap();
        assert_eq!(read("Tasks.md"), "# Tasks\n\n- [ ] Call\n");

        // Nothing is left behind if it doesn't work.
        let gone = dir.path().join("Gone.md").display().to_string();
        assert!(run("a", &[picture()], Some(Target::Note(gone))).is_err());
        assert!(run("a", &[picture()], Some(Target::New(trip()))).is_err());
        assert!(!dir.path().join("Gone-1.png").exists() && !dir.path().join("Trip-2.png").exists());
        let other = Clip { picture: Some(Picture { path: trip(), name: String::new() }), ..Default::default() };
        assert!(run("a", &[other], None).is_err());
    }

    #[test]
    fn saves_to_the_note_of_the_day() {
        let dir = tempfile::tempdir().unwrap();
        let folders = vec![OpenFolder::new(dir.path().to_str().unwrap())];
        let config = AppConfig { folders, capture_to_daily: true, ..Default::default() };
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap_or_default();
        save(&config, "\nCall Ann\n", &[], "2026-12-29 23:59", None).unwrap();
        save(&config, "Milk", &[], "2026-12-30 00:01", None).unwrap();
        save(&config, "Eggs", &[], "2026-12-30 08:15", Some(Target::Daily("2026-12-30 08:15".into()))).unwrap();
        assert_eq!(read("Daily/2026-12-29.md"), "# Tuesday, December 29, 2026\n\n## 23:59\n\nCall Ann\n");
        assert_eq!(read("Daily/2026-12-30.md"), "# Wednesday, December 30, 2026\n\n## 00:01\n\nMilk\n\n## 08:15\n\nEggs\n");
        let picture = Clip { picture: Some(capture_files::draft("", "png", b"x").unwrap()), ..Default::default() };
        save(&config, "", &[picture], "2026-12-30 09:00", None).unwrap();
        assert!(read("Daily/2026-12-30.md").ends_with("## 09:00\n\n![](2026-12-30-1.png)\n"));
        assert_eq!(read("Daily/2026-12-30-1.png"), "x");
        assert!(!dir.path().join("Inbox.md").exists());
        save(&config, "Later", &[], "2026-12-30 09:01", Some(Target::Inbox)).unwrap();
        assert_eq!(read("Inbox.md"), "# Inbox\n\n## 2026-12-30 09:01\n\nLater\n");
    }
}
