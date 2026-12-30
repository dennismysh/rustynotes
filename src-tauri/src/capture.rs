//! Quick capture: a shortcut that works in every app opens a small window, and
//! what is typed there goes at the end of a note.
//!
//! The window is made ahead of time, and only hidden after that, so it opens at
//! once and keeps what wasn't saved. Making it brings the app to the front on a
//! Mac, so that is done while the app is there already. On a Mac the page is shown
//! in a panel instead (see `capture_panel.rs`), and the app keeps running
//! without windows so that the shortcut goes on working.
//!
//! What is selected in the app in front comes along (see `selection.rs`), and
//! so does what that app hands over through the Services menu.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use rustynotes_common::clip::{compose, Clip, Grabbed, Picture};
use rustynotes_common::inbox::{without_empty_lines, Target};
use rustynotes_common::template::Moment;
use rustynotes_common::{Access, AppConfig, CaptureInfo, ChangedBy};
use tauri::{AppHandle, Emitter, EventTarget, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::commands::config::ConfigState;
use crate::{capture_files, config, daily, history, images, inbox};

pub const LABEL: &str = "capture";
const NOTE_NAME: &str = "Inbox.md";
pub const WIDTH: f64 = 560.0;
pub const HEIGHT: f64 = 250.0;

#[derive(Default)]
pub struct Capture {
    /// Why the shortcut doesn't work, if it doesn't.
    problem: Mutex<Option<String>>,
    page: Mutex<Page>,
    /// What to show with the window, once it is there.
    grabbed: Mutex<Option<Grabbed>>,
    /// Reading what is selected.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    is_grabbing: AtomicBool,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Loading,
    /// To be shown once it has loaded.
    Wanted,
    Ready,
}

/// How long after the app came to the front to make the window, so that a
/// start isn't slower for it.
const AHEAD: Duration = Duration::from_secs(1);

fn config(app: &AppHandle) -> AppConfig {
    app.state::<ConfigState>().config.lock().unwrap().clone()
}

// ---- The shortcut ----

/// Call once, when the app starts.
pub fn start(app: &AppHandle) {
    let problem = register(app, &config(app).capture_shortcut).err();
    if let Some(problem) = &problem {
        eprintln!("quick capture: {problem}");
    }
    *app.state::<Capture>().problem.lock().unwrap() = problem;
}

/// Have this shortcut open the window, and no other one.
fn register(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| e.to_string())?;
    if shortcut.is_empty() {
        return Ok(());
    }
    let keys: Shortcut = shortcut.parse().map_err(|_| "This key can't be used".to_string())?;
    let pressed = |app: &AppHandle, _: &Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent| {
        if event.state == ShortcutState::Pressed {
            toggle(app);
        }
    };
    shortcuts.on_shortcut(keys, pressed).map_err(|e| {
        eprintln!("quick capture: {e}");
        "Another app uses this shortcut".to_string()
    })
}

/// Use another shortcut from now on, or none if it is blank. If that doesn't
/// work, the old one stays.
#[tauri::command]
pub fn set_capture_shortcut(app: AppHandle, shortcut: String) -> Result<(), String> {
    let mut config = config(&app);
    if let Err(e) = register(&app, &shortcut) {
        let _ = register(&app, &config.capture_shortcut);
        return Err(e);
    }
    *app.state::<Capture>().problem.lock().unwrap() = None;
    config.capture_shortcut = shortcut;
    config::save_config(&config)?;
    *app.state::<ConfigState>().config.lock().unwrap() = config.clone();
    let _ = app.emit("config-changed", config);
    Ok(())
}

/// Whether the app stays when its last window is closed. Mac apps can, as
/// their icon in the Dock brings them back.
pub fn keeps_running(app: &AppHandle) -> bool {
    cfg!(target_os = "macos") && !config(app).capture_shortcut.is_empty()
}

/// The hidden window doesn't keep the app running on its own.
pub fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let app = window.app_handle();
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } if window.label() == LABEL => {
            api.prevent_close();
            dismiss(app);
        }
        tauri::WindowEvent::Focused(true) if window.label() != LABEL && app.get_webview_window(LABEL).is_none() => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(AHEAD);
                let _ = app.clone().run_on_main_thread(move || create_ahead(&app));
            });
        }
        tauri::WindowEvent::Destroyed => {
            let others = app.webview_windows();
            let is_last = others.keys().all(|label| label == LABEL || label == window.label());
            if is_last && others.contains_key(LABEL) && !keeps_running(app) {
                app.exit(0);
            }
        }
        _ => {}
    }
}

// ---- The window ----

fn toggle(app: &AppHandle) {
    if is_focused(app) {
        dismiss(app);
    } else {
        grab_and_show(app);
    }
}

/// Open the window with what is selected in the app in front. That has to be
/// read before, as the window takes the keyboard.
#[cfg(target_os = "macos")]
fn grab_and_show(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    let is_grabbing = &app.state::<Capture>().is_grabbing;
    if !config(app).capture_selection || !crate::selection::is_allowed() {
        return show(app);
    }
    if is_grabbing.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let grabbed = crate::selection::grab(&app);
        app.state::<Capture>().is_grabbing.store(false, Ordering::Release);
        let _ = app.clone().run_on_main_thread(move || show_with(&app, grabbed));
    });
}

#[cfg(not(target_os = "macos"))]
fn grab_and_show(app: &AppHandle) {
    show(app);
}

/// Call on the main thread.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn show_with(app: &AppHandle, new: Grabbed) {
    {
        let capture = app.state::<Capture>();
        let mut grabbed = capture.grabbed.lock().unwrap();
        let grabbed = grabbed.get_or_insert_default();
        grabbed.clips.extend(new.clips);
        grabbed.page = new.page;
    }
    show(app);
}

/// Call on the main thread, as for the ones below.
pub fn show(app: &AppHandle) {
    let window = app.get_webview_window(LABEL).or_else(|| create(app));
    let Some(window) = window else { return };
    {
        let capture = app.state::<Capture>();
        let mut page = capture.page.lock().unwrap();
        if *page != Page::Ready {
            *page = Page::Wanted;
            return;
        }
    }
    #[cfg(target_os = "macos")]
    crate::capture_panel::show(&window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window.show();
        let _ = window.set_focus();
    }
    let grabbed = app.state::<Capture>().grabbed.lock().unwrap().take().unwrap_or_default();
    let _ = window.emit_to(EventTarget::webview_window(LABEL), "capture-shown", grabbed);
}

fn create_ahead(app: &AppHandle) {
    let windows = app.webview_windows();
    let is_in_front = windows.values().any(|window| window.is_focused().unwrap_or(false));
    if is_in_front && !windows.contains_key(LABEL) && !config(app).capture_shortcut.is_empty() {
        create(app);
    }
}

/// The app has just started without windows of its own. This way the window
/// isn't in the way when it is first needed.
pub fn create_in_background(app: &AppHandle) {
    create(app);
    #[cfg(target_os = "macos")]
    crate::capture_panel::give_way();
}

fn create(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(drafts) = capture_files::drafts() {
        // The page shows the pictures in there.
        let _ = app.asset_protocol_scope().allow_directory(drafts, false);
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("/capture".into()))
        .title("Quick Capture")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .center()
        .visible(false)
        .focused(false)
        .build();
    let window = window.inspect_err(|e| eprintln!("quick capture: {e}")).ok()?;
    crate::attach_drop_handler(&window);
    Some(window)
}

/// Files were dropped on the window.
pub fn dropped(app: &AppHandle, paths: &[PathBuf]) {
    let clips = paths.iter().filter_map(|path| picture_clip(path)).map(|clip| Clip { added: true, ..clip });
    let grabbed = Grabbed { clips: clips.collect(), page: None };
    let _ = app.emit_to(EventTarget::webview_window(LABEL), "capture-added", grabbed);
}

/// The picture in the file at `path`, if it is one.
pub fn picture_clip(path: &Path) -> Option<Clip> {
    if !images::is_image(path) {
        return None;
    }
    let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let bytes = fs::read(path).ok()?;
    let picture = capture_files::draft(&part(path.file_stem()), &part(path.extension()).to_lowercase(), &bytes);
    Some(Clip { picture: Some(picture.inspect_err(|e| eprintln!("quick capture: {e}")).ok()?), ..Default::default() })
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

/// The person closed the window without its page knowing.
pub fn dismiss(app: &AppHandle) {
    hide(app);
    let _ = app.emit_to(EventTarget::webview_window(LABEL), "capture-dismissed", ());
}

/// The app that was in front gets the keyboard back.
pub fn hide(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::capture_panel::hide();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

pub fn is_focused(app: &AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        crate::capture_panel::is_focused()
    }
    #[cfg(not(target_os = "macos"))]
    app.get_webview_window(LABEL).is_some_and(|window| window.is_focused().unwrap_or(false))
}

/// `pictures` are the ones that the page still has from last time.
#[tauri::command]
pub fn capture_ready(app: AppHandle, mut pictures: Vec<String>) {
    if let Some(grabbed) = &*app.state::<Capture>().grabbed.lock().unwrap() {
        pictures.extend(grabbed.clips.iter().filter_map(|clip| Some(clip.picture.as_ref()?.path.clone())));
    }
    capture_files::keep_only(&pictures);
    let page = std::mem::replace(&mut *app.state::<Capture>().page.lock().unwrap(), Page::Ready);
    if page == Page::Wanted {
        show(&app);
    }
}

#[tauri::command]
pub fn hide_capture(app: AppHandle) {
    hide(&app);
}

// ---- The note ----

#[tauri::command(async)]
pub fn capture_info(app: AppHandle, time: String) -> CaptureInfo {
    let config = config(&app);
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let (note, today) = (note(&config).map(text), daily::path(&config, &time).ok().map(text));
    CaptureInfo { note, today, to_today: config.capture_to_daily, problem: app.state::<Capture>().problem.lock().unwrap().clone(), selection: selection(&app) }
}

/// Whether the window starts with what is selected.
fn selection(app: &AppHandle) -> Access {
    #[cfg(target_os = "macos")]
    return match (config(app).capture_selection, crate::selection::is_allowed()) {
        (false, _) => Access::Off,
        (true, false) => Access::Blocked,
        (true, true) => Access::On,
    };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Access::Unavailable
    }
}

/// Have macOS ask to let the app read what is selected.
#[tauri::command]
pub fn allow_selection() {
    #[cfg(target_os = "macos")]
    crate::selection::ask();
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
    for label in app.webview_windows().into_keys().filter(|label| label != LABEL) {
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

    #[test]
    fn a_shortcut_is_read_as_the_settings_write_it() {
        for keys in [rustynotes_common::default_capture_shortcut().as_str(), "Alt+Space", "Ctrl+Shift+F5"] {
            assert!(keys.parse::<Shortcut>().is_ok(), "{keys}");
        }
    }
}
