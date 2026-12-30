//! Daily notes, one for each date, and the templates that notes can start from.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rustynotes_common::template::{self, DailyInfo, Moment, Template, Templates};
use rustynotes_common::AppConfig;
use tauri::{AppHandle, Manager};

use crate::commands::config::ConfigState;
use crate::markdown_parser::with_images_at;
use crate::{capture_note, fs_ops, history, images};

const DAILY_NAME: &str = "Daily";
const TEMPLATES_NAME: &str = "Templates";
/// The template of daily notes.
const DAILY_TEMPLATE: &str = "Daily.md";
const EXAMPLE_NAME: &str = "Meeting.md";

fn config(app: &AppHandle) -> AppConfig {
    app.state::<ConfigState>().config.lock().unwrap().clone()
}

/// The folder that was chosen, or else the one called `name` next to the inbox.
fn folder(config: &AppConfig, chosen: &str, name: &str) -> Option<PathBuf> {
    if !chosen.is_empty() {
        return Some(PathBuf::from(chosen));
    }
    Some(capture_note::note_named(&capture_note::home(config)?, name))
}

fn daily_folder(config: &AppConfig) -> Option<PathBuf> {
    folder(config, &config.daily_folder, DAILY_NAME)
}

pub fn templates_folder(config: &AppConfig) -> Option<PathBuf> {
    folder(config, &config.templates_folder, TEMPLATES_NAME)
}

/// Make a folder of ours. One that the person chose has to be there, as it can
/// be on a disk that isn't connected.
fn make_folder(folder: &Path, is_chosen: bool) -> Result<(), String> {
    if folder.is_dir() {
        return Ok(());
    }
    if is_chosen {
        return Err(format!("The folder {} isn't there", folder.display()));
    }
    fs::create_dir(folder).map_err(|e| format!("Could not make the folder {}: {e}", folder.display()))
}

fn title(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn moment(time: &str) -> Result<Moment, String> {
    Moment::parse(time).ok_or_else(|| format!("{time} is not a date and time"))
}

/// The daily note of `time`, which is as in `2026-12-29 15:06`.
pub fn path(config: &AppConfig, time: &str) -> Result<PathBuf, String> {
    let folder = daily_folder(config).ok_or("Open a folder for your notes first")?;
    Ok(capture_note::note_named(&folder, &format!("{}.md", moment(time)?.date())))
}

/// The same, once there is a folder for it, and what it starts with if it isn't
/// there yet.
pub fn prepare(config: &AppConfig, time: &str) -> Result<(PathBuf, Option<String>), String> {
    let path = path(config, time)?;
    if path.exists() {
        return Ok((path, None));
    }
    make_folder(path.parent().unwrap_or(Path::new("")), !config.daily_folder.is_empty())?;
    let own = templates_folder(config).map(|folder| capture_note::note_named(&folder, DAILY_TEMPLATE));
    let start = match own.filter(|template| template.is_file()) {
        Some(template) => filled(&template, Some(&path), moment(time)?)?,
        None => template::fill(template::DAILY, &title(&path), moment(time)?),
    };
    Ok((path, Some(start)))
}

/// What `template` says for `note`, or for one without a file.
fn filled(template: &Path, note: Option<&Path>, now: Moment) -> Result<String, String> {
    let text = fs::read_to_string(template).map_err(|e| format!("Could not read the template {}: {e}", title(template)))?;
    let folder = template.parent();
    let moves = note.filter(|note| note.parent() != folder);
    // Its pictures stay where they are.
    let text = match moves {
        Some(note) => with_images_at(&text, |address| {
            images::find(folder, address).filter(|_| !Path::new(address).is_absolute()).map(|path| images::address(note, &path))
        }),
        None => text,
    };
    Ok(template::fill(&text, &note.map_or("Untitled".into(), title), now))
}

fn templates(config: &AppConfig) -> Templates {
    let Some(folder) = templates_folder(config) else { return Templates::default() };
    let template = |path: PathBuf| {
        let name = path.strip_prefix(&folder).unwrap_or(&path).with_extension("");
        Template { name: name.to_string_lossy().into_owned(), path: path.display().to_string() }
    };
    let mut list: Vec<Template> = fs_ops::notes_in(&folder, usize::MAX).into_iter().map(template).collect();
    list.sort_by_cached_key(|template| template.name.to_lowercase());
    Templates { folder: Some(folder.display().to_string()), list }
}

/// Write a note, unless there is one.
fn create(path: &Path, content: &str) -> Result<bool, String> {
    match history::create(path, content) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(format!("Could not make {}: {e}", title(path))),
    }
}

fn open_daily(config: &AppConfig, time: &str) -> Result<PathBuf, String> {
    let (path, start) = prepare(config, time)?;
    if let Some(start) = start {
        create(&path, &start)?;
    }
    Ok(path)
}

/// The template for daily notes, or an example of one for others. It is made if
/// it isn't there.
fn own_template(config: &AppConfig, is_daily: bool) -> Result<PathBuf, String> {
    let folder = templates_folder(config).ok_or("Open a folder for your notes first")?;
    make_folder(&folder, !config.templates_folder.is_empty())?;
    let (name, content) = if is_daily { (DAILY_TEMPLATE, template::DAILY) } else { (EXAMPLE_NAME, template::EXAMPLE) };
    let path = capture_note::note_named(&folder, name);
    create(&path, content)?;
    Ok(path)
}

fn text(path: PathBuf) -> String {
    path.display().to_string()
}

// ---- Commands ----

/// The daily note of `time`. It is made if it isn't there yet.
#[tauri::command(async)]
pub fn open_daily_note(app: AppHandle, time: String) -> Result<String, String> {
    open_daily(&config(&app), &time).map(text)
}

#[tauri::command(async)]
pub fn daily_info(app: AppHandle) -> DailyInfo {
    let config = config(&app);
    let templates = templates_folder(&config);
    let template = templates.as_ref().map(|folder| capture_note::note_named(folder, DAILY_TEMPLATE)).filter(|path| path.is_file());
    DailyInfo { folder: daily_folder(&config).map(text), templates: templates.map(text), template: template.map(text) }
}

#[tauri::command(async)]
pub fn list_templates(app: AppHandle) -> Templates {
    templates(&config(&app))
}

#[tauri::command(async)]
pub fn make_template(app: AppHandle, is_daily: bool) -> Result<String, String> {
    own_template(&config(&app), is_daily).map(text)
}

/// What `template` says in the note at `note`, if that has a file.
#[tauri::command(async)]
pub fn fill_template(template: String, note: Option<String>, time: String) -> Result<String, String> {
    filled(Path::new(&template), note.as_deref().map(Path::new), moment(&time)?)
}

/// Make a new note at `path` from `template`.
#[tauri::command(async)]
pub fn new_from_template(template: String, path: String, time: String) -> Result<(), String> {
    let path = Path::new(&path);
    let content = filled(Path::new(&template), Some(path), moment(&time)?)?;
    if !create(path, &content)? {
        return Err(format!("There is a note called {} there already", title(path)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::OpenFolder;

    const TIME: &str = "2026-12-30 07:05";

    fn notes() -> (tempfile::TempDir, AppConfig) {
        let dir = tempfile::tempdir().unwrap();
        let folders = vec![OpenFolder::new(dir.path().to_str().unwrap())];
        (dir, AppConfig { folders, ..Default::default() })
    }

    #[test]
    fn makes_the_note_of_a_day_once() {
        let (dir, config) = notes();
        let path = open_daily(&config, TIME).unwrap();
        assert_eq!(path, dir.path().join("Daily/2026-12-30.md"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "# Wednesday, December 30, 2026\n");
        fs::write(&path, "mine").unwrap();
        assert_eq!(open_daily(&config, "2026-12-30 23:59").unwrap(), path);
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        assert!(open_daily(&config, "../../x").is_err());
        assert!(open_daily(&AppConfig::default(), TIME).is_err());
    }

    #[test]
    fn uses_the_folders_that_are_there() {
        let (dir, mut config) = notes();
        fs::create_dir(dir.path().join("daily")).unwrap();
        assert!(open_daily(&config, TIME).unwrap().starts_with(dir.path().join("daily")));
        config.daily_folder = dir.path().join("Journal").display().to_string();
        assert!(open_daily(&config, TIME).is_err());
        assert!(!dir.path().join("Journal").exists());
        fs::create_dir(dir.path().join("Journal")).unwrap();
        assert_eq!(open_daily(&config, TIME).unwrap(), dir.path().join("Journal/2026-12-30.md"));
    }

    #[test]
    fn starts_from_the_template_with_its_pictures() {
        let (dir, config) = notes();
        let template = own_template(&config, true).unwrap();
        assert_eq!(template, dir.path().join("Templates/Daily.md"));
        fs::write(dir.path().join("Templates/sun.png"), "x").unwrap();
        fs::write(&template, "# {{title}}\n\n![](sun.png) ![](gone.png) [[{{yesterday}}]]\n").unwrap();
        // It isn't made again.
        assert_eq!(own_template(&config, true).unwrap(), template);
        let path = open_daily(&config, TIME).unwrap();
        let expected = "# 2026-12-30\n\n![](../Templates/sun.png) ![](gone.png) [[2026-12-29]]\n";
        assert_eq!(fs::read_to_string(path).unwrap(), expected);
    }

    #[test]
    fn lists_templates_and_makes_notes_from_them() {
        let (dir, config) = notes();
        assert!(templates(&config).list.is_empty());
        let example = own_template(&config, false).unwrap();
        fs::create_dir(dir.path().join("Templates/Work")).unwrap();
        fs::write(dir.path().join("Templates/Work/call.md"), "").unwrap();
        fs::write(dir.path().join("Templates/a.md"), "").unwrap();
        let names: Vec<_> = templates(&config).list.into_iter().map(|template| template.name).collect();
        assert_eq!(names, ["a", "Meeting", "Work/call"]);

        let path = dir.path().join("Kick-off.md").display().to_string();
        let run = || new_from_template(example.display().to_string(), path.clone(), TIME.into());
        run().unwrap();
        assert!(fs::read_to_string(&path).unwrap().starts_with("# Kick-off\n\nWednesday, December 30 at 07:05\n"));
        assert_eq!(run().unwrap_err(), "There is a note called Kick-off there already");
    }
}
