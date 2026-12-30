//! The app on a phone: one window, and one folder of notes, which is its own.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use rustynotes_common::{AppConfig, OpenFolder, SaveMode};
#[cfg(mobile)]
use tauri::Manager;

const FOLDER_NAME: &str = "Notes";
const WELCOME_NAME: &str = "Welcome.md";
const WELCOME: &str = include_str!("welcome-phone.md");

/// Have `config` open the folder of notes in `home`, which is made if it isn't there.
fn prepare(config: &mut AppConfig, home: &Path, is_first_start: bool) -> io::Result<()> {
    let notes = home.join(FOLDER_NAME);
    if !notes.is_dir() {
        fs::create_dir_all(&notes)?;
        fs::write(notes.join(WELCOME_NAME), WELCOME)?;
    }
    // Always the same one: the system can move the app, and its folder with it.
    config.folders = vec![OpenFolder::new(notes.to_string_lossy())];
    if is_first_start {
        // The system ends apps without asking, so nothing waits to be saved.
        config.save_mode = SaveMode::AfterDelay;
    }
    Ok(())
}

#[cfg(mobile)]
pub fn setup(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    crate::paths::init(app)?;
    let is_first_start = !crate::config::exists();
    let mut config = crate::config::load_config();
    // Where a computer sees it, when the phone is plugged in.
    let home = app.path().document_dir().or_else(|_| app.path().app_data_dir())?;
    prepare(&mut config, &home, is_first_start)?;
    crate::config::save_config(&config)?;
    app.manage(crate::commands::config::ConfigState { config: Mutex::new(config) });
    if let Some(drafts) = crate::capture_files::drafts() {
        // The page shows the pictures that other apps share.
        let _ = app.asset_protocol_scope().allow_directory(drafts, false);
    }
    crate::commands::window_mgmt::create_main_window(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_have_a_folder_from_the_start() {
        let home = tempfile::tempdir().unwrap();
        let notes = home.path().join("Notes");
        let mut config = AppConfig::default();
        prepare(&mut config, home.path(), true).unwrap();
        assert_eq!(config.save_mode, SaveMode::AfterDelay);
        assert_eq!(config.folders, [OpenFolder::new(notes.to_str().unwrap())]);
        assert!(notes.join("Welcome.md").is_file());

        // Later starts leave the notes and the settings alone.
        fs::remove_file(notes.join("Welcome.md")).unwrap();
        config.save_mode = SaveMode::Manual;
        config.folders = vec![OpenFolder::new("/old/place/Notes")];
        prepare(&mut config, home.path(), false).unwrap();
        assert_eq!(config.save_mode, SaveMode::Manual);
        assert_eq!(config.folders, [OpenFolder::new(notes.to_str().unwrap())]);
        assert!(!notes.join("Welcome.md").exists());
    }
}
