//! Connecting Claude to the notes: which folders it may read, and having the
//! Claude app start this program (see `claude.rs`).

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use rustynotes_common::folders::is_inside;
use rustynotes_common::{AppConfig, ClaudeApp, ClaudeInfo};
use serde_json::{json, Map, Value};

use crate::claude::ARGUMENT;
use crate::commands::config::ConfigState;
use crate::{capture_note, config};

/// What the Claude apps call this program. Claude Code allows no spaces.
const NAME: &str = "rustynotes";
const SERVERS: &str = "mcpServers";

/// The folder of the Claude app, which has the list of programs it starts.
/// The app's Chat, Cowork and Code all use that list, but Claude Code in a
/// terminal has its own.
fn app_folder() -> Option<PathBuf> {
    let folder = dirs::config_dir()?.join("Claude");
    let is_installed = cfg!(target_os = "macos") && {
        let own = dirs::home_dir().map(|home| home.join("Applications/Claude.app"));
        [Some(PathBuf::from("/Applications/Claude.app")), own].into_iter().flatten().any(|app| app.exists())
    };
    (is_installed || folder.is_dir()).then_some(folder)
}

fn list_in(folder: &Path) -> PathBuf {
    folder.join("claude_desktop_config.json")
}

/// This program, where it can be found again later.
fn program() -> Result<String, String> {
    let path = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = path.to_str().ok_or("The path of RustyNotes can't be written down")?;
    lasting(path).map(str::to_owned)
}

fn lasting(program: &str) -> Result<&str, String> {
    // A disk image, or the place where macOS runs an app that wasn't moved out of
    // its download.
    if program.contains("/AppTranslocation/") || program.starts_with("/Volumes/") && program.contains(".app/") {
        return Err("Move RustyNotes to your Applications folder and open it from there first".into());
    }
    Ok(program)
}

/// The settings of the Claude app. Empty if it has none yet.
fn read(list: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(list) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Map::new()),
        read => read.map_err(|e| format!("Could not read Claude's settings: {e}"))?,
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let settings = serde_json::from_str(&text);
    settings.map_err(|e| format!("Claude's settings have a mistake in them, so they were left alone. {}: {e}", list.display()))
}

fn state(list: &Path, program: &str) -> Result<ClaudeApp, String> {
    let settings = read(list)?;
    let Some(entry) = settings.get(SERVERS).and_then(|servers| servers.get(NAME)) else { return Ok(ClaudeApp::Off) };
    let is_this = entry["command"] == program && entry["args"] == json!([ARGUMENT]);
    Ok(if is_this { ClaudeApp::On } else { ClaudeApp::Elsewhere })
}

/// Add `program` to the list, or take it off if there is none. All else in the
/// file stays as it is.
fn change(list: &Path, program: Option<&str>) -> Result<(), String> {
    let mut settings = read(list)?;
    let servers = settings.entry(SERVERS).or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or("Claude's settings aren't as expected, so they were left alone")?;
    match program {
        Some(program) => {
            servers.insert(NAME.into(), json!({ "command": program, "args": [ARGUMENT] }));
        }
        None if servers.shift_remove(NAME).is_none() => return Ok(()),
        None => {}
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    write(list, &format!("{text}\n")).map_err(|e| format!("Could not change Claude's settings: {e}"))
}

/// Never leaves half a file behind. The file can hold passwords, so nobody else
/// gets to read it on the way.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    // It may be a link to where the person keeps their settings.
    let path = path.canonicalize().unwrap_or(path.to_owned());
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let half = folder.join(format!(".rustynotes-{}", uuid::Uuid::new_v4()));
    let run = || {
        let mut options = fs::File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&half)?;
        file.write_all(text.as_bytes())?;
        if let Ok(old) = path.metadata() {
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        fs::rename(&half, &path)
    };
    run().inspect_err(|_| drop(fs::remove_file(&half)))
}

fn quoted(text: &str) -> String {
    let is_plain = text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    if is_plain { text.to_owned() } else { format!("'{}'", text.replace('\'', r"'\''")) }
}

/// The open folders and the shared ones, and whether each is shared.
fn folders(config: &AppConfig) -> Vec<(String, bool)> {
    let shared = &config.claude_folders;
    // One inside a shared folder goes with that.
    let open = config.open_folders().into_iter().map(|folder| folder.path);
    let open = open.filter(|path| !shared.iter().any(|folder| folder != path && is_inside(path, folder)));
    let mut all: Vec<(String, bool)> = open.map(|path| (path.clone(), shared.contains(&path))).collect();
    for folder in shared {
        if !all.iter().any(|(path, _)| path == folder) {
            all.push((folder.clone(), true));
        }
    }
    all
}

/// `shared` with `folder`, or without it.
fn allowed(shared: &[String], folder: &str, on: bool) -> Vec<String> {
    if on && shared.iter().any(|other| is_inside(folder, other)) {
        return shared.to_vec();
    }
    let others = shared.iter().filter(|other| if on { !is_inside(other, folder) } else { *other != folder });
    others.cloned().chain(on.then(|| folder.to_owned())).collect()
}

// ---- Commands ----

#[tauri::command(async)]
pub fn claude_info(state: tauri::State<ConfigState>) -> Result<ClaudeInfo, String> {
    let config = state.config.lock().unwrap().clone();
    let program = std::env::current_exe().map_err(|e| e.to_string())?.display().to_string();
    let app = app_folder().map_or(Ok(ClaudeApp::Missing), |folder| self::state(&list_in(&folder), &program));
    Ok(ClaudeInfo {
        folders: folders(&config),
        problem: app.as_ref().err().cloned(),
        app: app.unwrap_or(ClaudeApp::Off),
        command: format!("claude mcp add --scope user {NAME} -- {} {ARGUMENT}", quoted(&program)),
        inbox: capture_note::note(&config).map(|path| path.display().to_string()),
    })
}

#[tauri::command(async)]
pub fn allow_claude(folder: String, on: bool, state: tauri::State<ConfigState>) -> Result<(), String> {
    let mut config = state.config.lock().unwrap();
    let mut new = config.clone();
    new.claude_folders = allowed(&config.claude_folders, &folder, on);
    config::save_config(&new)?;
    *config = new;
    Ok(())
}

#[tauri::command(async)]
pub fn connect_claude(on: bool) -> Result<(), String> {
    let folder = app_folder().ok_or("The Claude app isn't on this computer")?;
    let program = if on { Some(program()?) } else { None };
    change(&list_in(&folder), program.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustynotes_common::OpenFolder;

    #[test]
    fn connects_and_leaves_everything_else_alone() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("Claude/claude_desktop_config.json");
        assert_eq!(state(&list, "/a"), Ok(ClaudeApp::Off));
        change(&list, Some("/a")).unwrap();
        assert_eq!((state(&list, "/a"), state(&list, "/b")), (Ok(ClaudeApp::On), Ok(ClaudeApp::Elsewhere)));

        let old = "{\n  \"z\": 1,\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\"\n    }\n  },\n  \"a\": [\n    \"é\"\n  ]\n}\n";
        fs::write(&list, old).unwrap();
        change(&list, Some("/a")).unwrap();
        assert_eq!(state(&list, "/a"), Ok(ClaudeApp::On));
        change(&list, None).unwrap();
        change(&list, None).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), old);
        assert_eq!(fs::read_dir(list.parent().unwrap()).unwrap().count(), 1);

        for broken in ["{ \"mcpServers\": {} // mine\n}", "[]", "{\"mcpServers\": []}"] {
            fs::write(&list, broken).unwrap();
            assert!(change(&list, Some("/a")).is_err());
            assert_eq!(fs::read_to_string(&list).unwrap(), broken);
        }
    }

    #[cfg(unix)]
    #[test]
    fn keeps_links_and_who_may_read_it() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let (real, list) = (dir.path().join("real.json"), dir.path().join("list.json"));
        fs::write(&real, "{}").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&real, &list).unwrap();
        change(&list, Some("/a")).unwrap();
        assert!(list.is_symlink() && fs::read_to_string(&real).unwrap().contains("/a"));
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
    }

    #[test]
    fn only_a_place_that_lasts_will_do() {
        assert!(lasting("/Applications/rustynotes.app/Contents/MacOS/rustynotes").is_ok());
        assert!(lasting("/Volumes/rustynotes/rustynotes.app/Contents/MacOS/rustynotes").is_err());
        assert!(lasting("/private/var/folders/x/AppTranslocation/y/d/rustynotes.app/Contents/MacOS/rustynotes").is_err());
        assert_eq!((quoted("/a/b.app"), quoted("/a b/it's")), ("/a/b.app".into(), r"'/a b/it'\''s'".into()));
    }

    #[test]
    fn a_folder_goes_with_the_one_around_it() {
        let list = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect::<Vec<_>>();
        assert_eq!(allowed(&list(&["/w/a", "/h"]), "/w", true), list(&["/h", "/w"]));
        assert_eq!(allowed(&list(&["/w"]), "/w/a", true), list(&["/w"]));
        assert_eq!(allowed(&list(&["/w", "/h"]), "/w", false), list(&["/h"]));

        let open = ["/w/a", "/h"].map(OpenFolder::new).to_vec();
        let mut config = AppConfig { folders: open, claude_folders: list(&["/h"]), ..Default::default() };
        assert_eq!(folders(&config), [("/w/a".into(), false), ("/h".into(), true)]);
        config.claude_folders = list(&["/w", "/h/b"]);
        assert_eq!(folders(&config), [("/h".into(), false), ("/w".into(), true), ("/h/b".into(), true)]);
    }
}
