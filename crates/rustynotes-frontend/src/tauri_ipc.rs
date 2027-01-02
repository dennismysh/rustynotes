//! Tauri IPC bindings for the WASM frontend.
//!
//! Uses `js_sys::Reflect` to traverse `window.__TAURI__` and `JsFuture` to
//! await promises. No `async fn` in `wasm_bindgen` extern blocks — everything
//! is done through reflection on the JS runtime objects.

use std::collections::HashMap;

use rustynotes_common::clip::{Clip, Grabbed, Picture, Shared};
use rustynotes_common::inbox::{Capture, Filed, Inbox, Target, Unfiled};
use rustynotes_common::template::{DailyInfo, Templates};
use rustynotes_common::workspaces::Workspaces;
use rustynotes_common::{DeletedNote, Renamed};
use rustynotes_common::{
    Access,
    AppConfig, CaptureInfo, ClaudeInfo, EditorMode, FolderNotes, NavMode, NoteMatches, OpenFolder, OpenedNote, SearchResults, TaskChange, TaskList, StartNote, TabStack, Version, WriteOutcome,
};
use serde::Serialize;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Get a JS property from an object, returning a human-readable error.
fn reflect_get(target: &JsValue, key: &str) -> Result<JsValue, String> {
    js_sys::Reflect::get(target, &JsValue::from_str(key))
        .map_err(|e| format!("Reflect::get('{key}'): {e:?}"))
}

/// Call `window.__TAURI__.core.invoke(cmd, args)` and await the returned
/// `Promise`.
async fn tauri_invoke(cmd: &str, args: &impl Serialize) -> Result<JsValue, String> {
    let window = web_sys::window().ok_or("no global `window`")?;
    let tauri = reflect_get(&window, "__TAURI__")?;
    let core = reflect_get(&tauri, "core")?;
    let invoke_fn = js_sys::Function::from(reflect_get(&core, "invoke")?);
    let args_js = serde_wasm_bindgen::to_value(args).map_err(|e| e.to_string())?;
    let promise = invoke_fn
        .call2(&core, &JsValue::from_str(cmd), &args_js)
        .map_err(|e| format!("invoke('{cmd}'): {e:?}"))?;
    JsFuture::from(js_sys::Promise::from(promise))
        .await
        // Our commands reject with a plain message; show that as is.
        .map_err(|e| {
            e.as_string()
                .unwrap_or_else(|| format!("invoke('{cmd}') rejected: {e:?}"))
        })
}

/// Shorthand for `tauri_invoke` with no arguments.
async fn tauri_invoke_no_args(cmd: &str) -> Result<JsValue, String> {
    #[derive(Serialize)]
    struct Empty {}
    tauri_invoke(cmd, &Empty {}).await
}

// ---------------------------------------------------------------------------
// File system commands
// ---------------------------------------------------------------------------

pub async fn read_file(path: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    let val = tauri_invoke("read_file", &Args { path }).await?;
    val.as_string()
        .ok_or_else(|| "read_file: expected string result".to_string())
}

/// Read a note to show it.
pub async fn open_note(path: &str) -> Result<OpenedNote, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    let val = tauri_invoke("open_note", &Args { path }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("open_note deser: {e}"))
}

/// Remember the note without the changes that are still to be reviewed.
pub async fn set_unreviewed(path: &str, before: Option<&str>) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        before: Option<&'a str>,
    }
    tauri_invoke("set_unreviewed", &Args { path, before }).await?;
    Ok(())
}

/// The copies of a note, the newest first.
pub async fn note_versions(path: &str) -> Result<Vec<Version>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    let val = tauri_invoke("note_versions", &Args { path }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("note_versions deser: {e}"))
}

/// Make a folder in `parent`. Returns its path.
pub async fn new_folder(parent: &str, name: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        parent: &'a str,
        name: &'a str,
    }
    let val = tauri_invoke("new_folder", &Args { parent, name }).await?;
    val.as_string().ok_or_else(|| "new_folder: expected string result".to_string())
}

/// Delete an empty folder.
pub async fn delete_folder(path: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    tauri_invoke("delete_folder", &Args { path }).await?;
    Ok(())
}

/// Give a note another name and folder, and change the links to it under
/// `folders`.
pub async fn rename_note(path: &str, name: &str, folder: &str, folders: &[String]) -> Result<Renamed, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        name: &'a str,
        folder: &'a str,
        folders: &'a [String],
    }
    let val = tauri_invoke("rename_note", &Args { path, name, folder, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("rename_note deser: {e}"))
}

pub async fn delete_note(path: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    tauri_invoke("delete_note", &Args { path }).await?;
    Ok(())
}

/// The ones that can still be put back, the newest first.
pub async fn deleted_notes() -> Result<Vec<DeletedNote>, String> {
    let val = tauri_invoke_no_args("deleted_notes").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("deleted_notes deser: {e}"))
}

/// Returns the path that it has now.
pub async fn put_back_note(time: u64, folders: &[String]) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        time: u64,
        folders: &'a [String],
    }
    let val = tauri_invoke("put_back_note", &Args { time, folders }).await?;
    val.as_string().ok_or_else(|| "put_back_note: expected string result".to_string())
}

/// Make a note in `folder`. Returns its path. A blank name becomes one that isn't
/// taken yet.
pub async fn new_note(folder: &str, name: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        folder: &'a str,
        name: &'a str,
    }
    let val = tauri_invoke("new_note", &Args { folder, name }).await?;
    val.as_string().ok_or_else(|| "new_note: expected string result".to_string())
}

pub async fn read_version(path: &str, version: Version) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        version: Version,
    }
    let val = tauri_invoke("read_version", &Args { path, version }).await?;
    val.as_string().ok_or_else(|| "read_version: expected string result".to_string())
}

/// Write a file. `before` is the note without the changes that are still to be
/// reviewed, and `restored` says that it goes back to an earlier copy. With `expected`, the write is refused (`Conflict`) if the
/// file on disk holds anything else.
pub async fn write_file(
    path: &str,
    content: &str,
    expected: Option<&str>,
    before: Option<&str>,
    restored: bool,
) -> Result<WriteOutcome, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        content: &'a str,
        expected: Option<&'a str>,
        before: Option<&'a str>,
        restored: bool,
    }
    let val = tauri_invoke("write_file", &Args { path, content, expected, before, restored }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("write_file deser: {e}"))
}

/// Tell the backend whether this window has unsaved edits. While it does, the
/// backend refuses to close the window or quit.
pub async fn set_window_dirty(dirty: bool) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args {
        dirty: bool,
    }
    tauri_invoke("set_window_dirty", &Args { dirty }).await?;
    Ok(())
}

/// Tell the backend the user backed out of quitting or restarting.
pub async fn cancel_exit() -> Result<(), String> {
    tauri_invoke_no_args("cancel_exit").await?;
    Ok(())
}

/// The notes in each of these folders.
pub async fn list_folders(paths: &[String]) -> Result<Vec<FolderNotes>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        paths: &'a [String],
        #[serde(rename = "withEmpty")]
        with_empty: bool,
    }
    let val = tauri_invoke("list_folders", &Args { paths, with_empty: crate::phone::is_phone() }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("list_folders deser: {e}"))
}

/// The note that a link in the note at `note_path` leads to.
pub async fn find_linked_note(
    note_path: Option<&str>,
    folders: &[String],
    target: &str,
    is_wikilink: bool,
) -> Result<Option<String>, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        note_path: Option<&'a str>,
        folders: &'a [String],
        target: &'a str,
        is_wikilink: bool,
    }
    let val = tauri_invoke("find_linked_note", &Args { note_path, folders, target, is_wikilink }).await?;
    Ok(val.as_string())
}

/// The notes under `folders` that link to the one at `note_path`.
pub async fn notes_linking_to(note_path: &str, folders: &[String]) -> Result<Vec<NoteMatches>, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        note_path: &'a str,
        folders: &'a [String],
    }
    let val = tauri_invoke("notes_linking_to", &Args { note_path, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("notes_linking_to deser: {e}"))
}

/// Save a picture next to the note at `note_path`. `data` is in base64.
/// Returns the markdown that shows it.
pub async fn save_image(note_path: &str, extension: &str, data: &str) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        note_path: &'a str,
        extension: &'a str,
        data: &'a str,
    }
    let val = tauri_invoke("save_image", &Args { note_path, extension, data }).await?;
    val.as_string().ok_or_else(|| "save_image: expected string".to_string())
}

/// Get the markdown that shows the picture at `path` in the note at
/// `note_path`. Unless it is in `folder`, it is copied next to the note.
pub async fn add_image(note_path: &str, folder: Option<&str>, path: &str) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        note_path: &'a str,
        folder: Option<&'a str>,
        path: &'a str,
    }
    let val = tauri_invoke("add_image", &Args { note_path, folder, path }).await?;
    val.as_string().ok_or_else(|| "add_image: expected string".to_string())
}

/// `open` is the path and the text of a note with unsaved edits.
pub async fn search_notes(folders: &[String], query: &str, open: Option<(String, String)>) -> Result<SearchResults, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        folders: &'a [String],
        query: &'a str,
        open_path: Option<String>,
        open_note: Option<String>,
    }
    let (open_path, open_note) = open.unzip();
    let val = tauri_invoke("search_notes", &Args { folders, query, open_path, open_note }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("search_notes deser: {e}"))
}

/// The unticked tasks in the notes under `folders`, as they are on disk.
pub async fn list_tasks(folders: &[String]) -> Result<TaskList, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        folders: &'a [String],
    }
    let val = tauri_invoke("list_tasks", &Args { folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("list_tasks deser: {e}"))
}

/// Change a task in a note that isn't open. Returns what the note
/// says now and the line of the task, or `None` if the task isn't there any more.
pub async fn change_task(path: &str, line: usize, source: &str, change: &TaskChange) -> Result<Option<(String, usize)>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        line: usize,
        source: &'a str,
        change: &'a TaskChange,
    }
    let val = tauri_invoke("change_task", &Args { path, line, source, change }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("change_task deser: {e}"))
}

/// Watch these folders, and no others.
pub async fn watch_folders(paths: &[String]) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        paths: &'a [String],
    }
    tauri_invoke("watch_folders", &Args { paths }).await.map(|_| ())
}

/// Keep which folders are open. `opened` is the one that was opened just now.
pub async fn set_folders(folders: &[OpenFolder], opened: Option<&str>) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        folders: &'a [OpenFolder],
        opened: Option<&'a str>,
    }
    tauri_invoke("set_folders", &Args { folders, opened }).await.map(|_| ())
}

// ---------------------------------------------------------------------------
// Config commands
// ---------------------------------------------------------------------------

/// What the backend left for the page before it started.
pub struct StartInfo {
    pub config: AppConfig,
    pub workspaces: Workspaces,
    /// The notes that were in the last folders when they were last read.
    pub lists: Vec<FolderNotes>,
    /// The note that was open last, if it is still in one of them.
    pub note: Option<StartNote>,
}

pub fn start_info() -> Option<StartInfo> {
    let start = reflect_get(&web_sys::window()?.into(), "__RUSTYNOTES_START__").ok()?;
    let text = |key| reflect_get(&start, key).ok()?.as_string();
    let config = serde_json::from_str(&text("config")?).ok()?;
    let workspaces = Workspaces::read(&text("workspaces").unwrap_or_default());
    let lists = text("lists").and_then(|lists| serde_json::from_str(&lists).ok()).unwrap_or_default();
    let note = text("note").and_then(|note| serde_json::from_str(&note).ok());
    Some(StartInfo { config, workspaces, lists, note })
}

/// Have the main window open with this note next time.
pub async fn remember_note(path: &str, tabs: &[String], stacks: &[TabStack]) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        tabs: &'a [String],
        stacks: &'a [TabStack],
    }
    tauri_invoke("remember_note", &Args { path, tabs, stacks }).await?;
    Ok(())
}

pub async fn save_workspaces(workspaces: &Workspaces) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        workspaces: &'a Workspaces,
    }
    tauri_invoke("save_workspaces", &Args { workspaces }).await.map(|_| ())
}

/// Which of these notes are still there.
pub async fn notes_there(paths: &[String]) -> Result<Vec<String>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        paths: &'a [String],
    }
    let there = tauri_invoke("notes_there", &Args { paths }).await?;
    serde_wasm_bindgen::from_value(there).map_err(|e| format!("notes_there deser: {e}"))
}

pub async fn get_config() -> Result<AppConfig, String> {
    let val = tauri_invoke_no_args("get_config").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("get_config deser: {e}"))
}

/// Change one thing in the settings. Another part of the app may have changed
/// others since they were last read here.
pub async fn change_config(change: impl FnOnce(&mut AppConfig)) -> Result<(), String> {
    let mut config = get_config().await?;
    change(&mut config);
    save_config_cmd(config).await
}

pub async fn save_config_cmd(config: AppConfig) -> Result<(), String> {
    // The Tauri command parameter is named `config_data` (snake_case),
    // which maps to `configData` on the JS/IPC side.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        config_data: AppConfig,
    }
    tauri_invoke("save_config_cmd", &Args { config_data: config }).await?;
    Ok(())
}

/// Keep how this window shows notes and files, for the next start.
pub async fn save_view(editor_mode: EditorMode, nav_mode: NavMode) -> Result<(), String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        editor_mode: EditorMode,
        nav_mode: NavMode,
    }
    tauri_invoke("save_view", &Args { editor_mode, nav_mode }).await?;
    Ok(())
}

/// Switch to the theme `active`: "light", "dark" or "auto".
pub async fn set_theme(active: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        active: &'a str,
    }
    tauri_invoke("set_theme", &Args { active }).await?;
    Ok(())
}

/// Do what the item of the menu bar with this id does.
pub async fn press_menu_item(id: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        id: &'a str,
    }
    tauri_invoke("press_menu_item", &Args { id }).await?;
    Ok(())
}

pub async fn open_settings() -> Result<(), String> {
    tauri_invoke_no_args("open_settings").await?;
    Ok(())
}

/// Open the settings window at the list of keyboard shortcuts.
pub async fn open_shortcuts() -> Result<(), String> {
    tauri_invoke_no_args("open_shortcuts").await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Quick capture
// ---------------------------------------------------------------------------

/// `time` is now, to tell which note is today's.
pub async fn capture_info(time: &str) -> Result<CaptureInfo, String> {
    let val = tauri_invoke("capture_info", &TimeArgs { time }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("capture_info deser: {e}"))
}

/// Save what was typed at `time` and the clips with it, in the inbox if `to` is
/// `None`.
pub async fn save_capture(text: &str, clips: &[Clip], time: &str, to: Option<&Target>) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        text: &'a str,
        clips: &'a [Clip],
        time: &'a str,
        to: Option<&'a Target>,
    }
    tauri_invoke("save_capture", &Args { text, clips, time, to }).await?;
    Ok(())
}

/// Keep a picture that was pasted until it is saved. `data` is in base64.
pub async fn add_capture_picture(extension: &str, data: &str) -> Result<Picture, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        extension: &'a str,
        data: &'a str,
    }
    let val = tauri_invoke("add_capture_picture", &Args { extension, data }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("add_capture_picture deser: {e}"))
}

/// Take what other apps shared. `kept` are the pictures that are still needed.
pub async fn take_shared(kept: Option<Vec<String>>) -> Result<Shared, String> {
    #[derive(Serialize)]
    struct Args {
        kept: Option<Vec<String>>,
    }
    let val = tauri_invoke("take_shared", &Args { kept }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("take_shared deser: {e}"))
}

/// Go back to the app that was there before.
pub fn leave_app(message: &str) {
    #[derive(Serialize)]
    struct Args {
        message: String,
    }
    let message = message.to_owned();
    leptos::task::spawn_local(async move {
        if let Err(e) = tauri_invoke("leave_app", &Args { message }).await {
            web_sys::console::error_1(&format!("leave_app: {e}").into());
        }
    });
}

/// Where the page can load a file from, if the app allows that. As
/// `images::asset_url` in the backend.
pub fn asset_url(path: &str) -> String {
    let start = if crate::phone::is_phone() { "http://asset.localhost/" } else { "asset://localhost/" };
    format!("{start}{}", js_sys::encode_uri_component(path))
}

pub fn forget_capture_picture(path: String) {
    #[derive(Serialize)]
    struct Args {
        path: String,
    }
    leptos::task::spawn_local(async move {
        if let Err(e) = tauri_invoke("forget_capture_picture", &Args { path }).await {
            web_sys::console::error_1(&format!("forget_capture_picture: {e}").into());
        }
    });
}

/// Listen for things from other apps for quick capture.
pub fn listen_grabbed(event_name: &str, callback: impl Fn(Grabbed) + 'static) {
    listen_window(event_name, move |event| {
        let grabbed = reflect_get(&event, "payload")
            .and_then(|payload| serde_wasm_bindgen::from_value::<Grabbed>(payload).map_err(|e| e.to_string()));
        match grabbed {
            Ok(grabbed) => callback(grabbed),
            Err(e) => web_sys::console::error_1(&format!("grabbed deser: {e}").into()),
        }
    });
}

/// Have macOS ask whether the app can read what is selected in others.
pub fn allow_selection() {
    run_command("allow_selection");
}

pub async fn open_at_login() -> Result<Access, String> {
    let val = tauri_invoke_no_args("open_at_login").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("open_at_login deser: {e}"))
}

pub async fn set_open_at_login(on: bool) -> Result<Access, String> {
    #[derive(Serialize)]
    struct Args {
        on: bool,
    }
    let val = tauri_invoke("set_open_at_login", &Args { on }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("set_open_at_login deser: {e}"))
}

/// Open the list of login items in System Settings.
pub fn show_login_items() {
    run_command("show_login_items");
}

/// What quick capture saved and wasn't filed yet.
pub async fn read_inbox() -> Result<Inbox, String> {
    let val = tauri_invoke_no_args("read_inbox").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("read_inbox deser: {e}"))
}

#[derive(Serialize)]
struct TimeArgs<'a> {
    time: &'a str,
}

/// Get the path of the daily note of `time`, which is made if it isn't there.
pub async fn open_daily_note(time: &str) -> Result<String, String> {
    let val = tauri_invoke("open_daily_note", &TimeArgs { time }).await?;
    val.as_string().ok_or_else(|| "open_daily_note: expected string result".to_string())
}

pub async fn daily_info() -> Result<DailyInfo, String> {
    let val = tauri_invoke_no_args("daily_info").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("daily_info deser: {e}"))
}

pub async fn list_templates() -> Result<Templates, String> {
    let val = tauri_invoke_no_args("list_templates").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("list_templates deser: {e}"))
}

/// Get the path of the template for daily notes, or of an example of one for
/// other notes. It is made if it isn't there.
pub async fn make_template(is_daily: bool) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        is_daily: bool,
    }
    let val = tauri_invoke("make_template", &Args { is_daily }).await?;
    val.as_string().ok_or_else(|| "make_template: expected string result".to_string())
}

/// What `template` says at `time` in the note at `note`, if that has a file.
pub async fn fill_template(template: &str, note: Option<&str>, time: &str) -> Result<String, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        template: &'a str,
        note: Option<&'a str>,
        time: &'a str,
    }
    let val = tauri_invoke("fill_template", &Args { template, note, time }).await?;
    val.as_string().ok_or_else(|| "fill_template: expected string result".to_string())
}

/// Make a note at `path` from `template`.
pub async fn new_from_template(template: &str, path: &str, time: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        template: &'a str,
        path: &'a str,
        time: &'a str,
    }
    tauri_invoke("new_from_template", &Args { template, path, time }).await?;
    Ok(())
}

/// Move a capture out of the inbox. `None` if it isn't there any more.
pub async fn file_capture(inbox: &str, capture: &Capture, to: &Target) -> Result<Option<Filed>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        inbox: &'a str,
        capture: &'a Capture,
        to: &'a Target,
    }
    let val = tauri_invoke("file_capture", &Args { inbox, capture, to }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("file_capture deser: {e}"))
}

/// Put a capture back in the inbox.
pub async fn unfile_capture(filed: &Filed) -> Result<Unfiled, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        filed: &'a Filed,
    }
    let val = tauri_invoke("unfile_capture", &Args { filed }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("unfile_capture deser: {e}"))
}

/// Blank turns quick capture off.
pub async fn set_capture_shortcut(shortcut: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        shortcut: &'a str,
    }
    tauri_invoke("set_capture_shortcut", &Args { shortcut }).await?;
    Ok(())
}

fn run_command(cmd: &'static str) {
    leptos::task::spawn_local(async move {
        if let Err(e) = tauri_invoke_no_args(cmd).await {
            web_sys::console::error_1(&format!("{cmd}: {e}").into());
        }
    });
}

/// Tell the backend that the page can be shown, and which pictures it still has
/// from last time.
pub async fn capture_ready(pictures: Vec<String>) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args {
        pictures: Vec<String>,
    }
    tauri_invoke("capture_ready", &Args { pictures }).await?;
    Ok(())
}

pub fn hide_capture() {
    run_command("hide_capture");
}

/// What Claude can reach.
pub async fn claude_info() -> Result<ClaudeInfo, String> {
    let val = tauri_invoke_no_args("claude_info").await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("claude_info deser: {e}"))
}

/// Let Claude read a folder, or not any more.
pub async fn allow_claude(folder: &str, on: bool) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        folder: &'a str,
        on: bool,
    }
    tauri_invoke("allow_claude", &Args { folder, on }).await.map(|_| ())
}

/// Have the Claude app start RustyNotes to reach the notes, or not any more.
pub async fn connect_claude(on: bool) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args {
        on: bool,
    }
    tauri_invoke("connect_claude", &Args { on }).await.map(|_| ())
}

/// Open the settings window at what Claude can reach.
pub async fn open_claude_settings() -> Result<(), String> {
    tauri_invoke_no_args("open_claude_settings").await.map(|_| ())
}

/// Open the settings window at quick capture.
pub fn open_capture_settings() {
    run_command("open_capture_settings");
}

// ---------------------------------------------------------------------------
// Export, copy and print commands
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteArgs<'a> {
    markdown: &'a str,
    note_path: Option<&'a str>,
}

/// Save the note as a page at `output_path`. Returns how many of its images
/// were not found.
/// A picture in the note that Word can't show.
#[derive(serde::Deserialize)]
pub struct ToDraw {
    pub key: String,
    pub url: String,
}

/// The same picture as a PNG in base64, with its size in pixels.
#[derive(Serialize)]
pub struct DrawnPicture {
    pub key: String,
    pub png: String,
    pub width: f64,
    pub height: f64,
}

pub async fn pictures_to_draw(markdown: &str, note_path: Option<&str>) -> Result<Vec<ToDraw>, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        markdown: &'a str,
        note_path: Option<&'a str>,
    }
    let val = tauri_invoke("pictures_to_draw", &Args { markdown, note_path }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("pictures_to_draw deser: {e}"))
}

/// Returns how many of the note's images were not found.
pub async fn export_word(
    markdown: &str,
    note_path: Option<&str>,
    output_path: &str,
    drawn: &[DrawnPicture],
) -> Result<usize, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        markdown: &'a str,
        note_path: Option<&'a str>,
        output_path: &'a str,
        drawn: &'a [DrawnPicture],
    }
    let val = tauri_invoke("export_word", &Args { markdown, note_path, output_path, drawn }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("export_word deser: {e}"))
}

pub async fn export_file(markdown: &str, note_path: Option<&str>, output_path: &str) -> Result<usize, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        markdown: &'a str,
        note_path: Option<&'a str>,
        output_path: &'a str,
    }
    let val = tauri_invoke("export_file", &Args { markdown, note_path, output_path }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("export_file deser: {e}"))
}

/// What the backend put on the clipboard.
#[derive(Debug, Default, serde::Deserialize)]
pub struct Copied {
    pub notes: Vec<String>,
    pub tokens: usize,
    pub images: usize,
}

pub async fn copy_markdown(markdown: &str) -> Result<Copied, String> {
    let val = tauri_invoke("copy_markdown", &NoteArgs { markdown, note_path: None }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("copy_markdown deser: {e}"))
}

pub async fn copy_with_linked_notes(
    markdown: &str,
    note_path: Option<&str>,
    folders: &[String],
) -> Result<Copied, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        markdown: &'a str,
        note_path: Option<&'a str>,
        folders: &'a [String],
    }
    let val = tauri_invoke("copy_with_linked_notes", &Args { markdown, note_path, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("copy_with_linked_notes deser: {e}"))
}

/// A note in the AI context tray.
#[derive(Clone, Serialize)]
pub struct PickedNote {
    pub path: String,
    /// What it says, if that isn't saved yet.
    pub text: Option<String>,
}

#[derive(Serialize)]
struct ContextArgs<'a> {
    notes: &'a [PickedNote],
    folders: &'a [String],
}

/// How many tokens there are in the notes of the AI context tray.
#[derive(serde::Deserialize)]
pub struct ContextSizes {
    /// `None` for a note that can't be read.
    pub notes: Vec<Option<usize>>,
    pub tokens: usize,
    pub images: usize,
}

pub async fn context_sizes(notes: &[PickedNote], folders: &[String]) -> Result<ContextSizes, String> {
    let val = tauri_invoke("context_sizes", &ContextArgs { notes, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("context_sizes deser: {e}"))
}

pub async fn copy_context(notes: &[PickedNote], folders: &[String]) -> Result<Copied, String> {
    let val = tauri_invoke("copy_context", &ContextArgs { notes, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("copy_context deser: {e}"))
}

pub async fn context_links(notes: &[PickedNote], folders: &[String]) -> Result<Vec<String>, String> {
    let val = tauri_invoke("context_links", &ContextArgs { notes, folders }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("context_links deser: {e}"))
}

pub async fn copy_formatted(markdown: &str, note_path: Option<&str>) -> Result<(), String> {
    tauri_invoke("copy_formatted", &NoteArgs { markdown, note_path }).await.map(|_| ())
}

pub async fn copy_text(text: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        text: &'a str,
    }
    tauri_invoke("copy_text", &Args { text }).await.map(|_| ())
}

/// Open the print dialog for this window.
pub async fn print_window(markdown: &str, note_path: Option<&str>) -> Result<(), String> {
    tauri_invoke("print_window", &NoteArgs { markdown, note_path }).await.map(|_| ())
}

// ---------------------------------------------------------------------------
// Markdown command
// ---------------------------------------------------------------------------

/// The note as HTML, with the images that are next to it. Diagrams get the
/// `colors` of a theme, or without them those for paper.
pub async fn parse_markdown(
    content: &str,
    note_path: Option<&str>,
    colors: Option<&HashMap<String, String>>,
) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        content: &'a str,
        note_path: Option<&'a str>,
        colors: Option<&'a HashMap<String, String>>,
    }
    let val = tauri_invoke("parse_markdown", &Args { content, note_path, colors }).await?;
    val.as_string()
        .ok_or_else(|| "parse_markdown: expected string result".to_string())
}

/// What to show for pieces of the markdown in the note at `note_path`, as safe
/// HTML. Blank where the markdown itself is best.
pub async fn draw_pieces(
    pieces: &[String],
    note_path: Option<&str>,
    colors: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        pieces: &'a [String],
        note_path: Option<&'a str>,
        colors: &'a HashMap<String, String>,
    }
    let val = tauri_invoke("draw_pieces", &Args { pieces, note_path, colors }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("draw_pieces deser: {e}"))
}

/// The colours of `code`: how many bytes, and the class for them. Nothing for
/// an unknown language.
pub async fn highlight_code(language: &str, code: &str) -> Result<Vec<(usize, String)>, String> {
    #[derive(Serialize)]
    struct Args<'a> {
        language: &'a str,
        code: &'a str,
    }
    let val = tauri_invoke("highlight_code", &Args { language, code }).await?;
    serde_wasm_bindgen::from_value(val).map_err(|e| format!("highlight_code deser: {e}"))
}

/// Open a link in the system's browser.
pub async fn open_url(url: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        url: &'a str,
    }
    tauri_invoke("plugin:opener|open_url", &Args { url }).await.map(|_| ())
}

// ---------------------------------------------------------------------------
// Dialog functions (plugin namespace: __TAURI__.dialog)
// ---------------------------------------------------------------------------

/// Call a function on the `__TAURI__.dialog` plugin namespace and await its
/// `Promise`.
async fn dialog_call(method: &str, options: &JsValue) -> Result<JsValue, String> {
    let window = web_sys::window().ok_or("no global `window`")?;
    let tauri = reflect_get(&window, "__TAURI__")?;
    let dialog = reflect_get(&tauri, "dialog")?;
    let func = js_sys::Function::from(reflect_get(&dialog, method)?);
    let promise = func
        .call1(&dialog, options)
        .map_err(|e| format!("dialog.{method}: {e:?}"))?;
    JsFuture::from(js_sys::Promise::from(promise))
        .await
        .map_err(|e| format!("dialog.{method} rejected: {e:?}"))
}

pub async fn open_folder_dialog(several: bool) -> Result<Vec<String>, String> {
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"directory".into(), &JsValue::TRUE)
        .map_err(|e| format!("set directory: {e:?}"))?;
    js_sys::Reflect::set(&opts, &"multiple".into(), &several.into())
        .map_err(|e| format!("set multiple: {e:?}"))?;

    let val = dialog_call("open", &opts.into()).await?;
    if val.is_null() || val.is_undefined() {
        Ok(Vec::new())
    } else if several {
        serde_wasm_bindgen::from_value(val).map_err(|e| format!("open_folder_dialog deser: {e}"))
    } else {
        Ok(val.as_string().into_iter().collect())
    }
}

/// Have the person pick a note. The dialog starts at `current`.
pub async fn open_note_dialog(current: &str) -> Result<Option<String>, String> {
    #[derive(Serialize)]
    struct Filter {
        name: &'static str,
        extensions: [&'static str; 2],
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Options<'a> {
        default_path: &'a str,
        filters: [Filter; 1],
    }
    let filters = [Filter { name: "Markdown", extensions: ["md", "markdown"] }];
    let options = serde_wasm_bindgen::to_value(&Options { default_path: current, filters }).map_err(|e| e.to_string())?;
    Ok(dialog_call("open", &options).await?.as_string())
}

/// Have the person pick pictures.
pub async fn open_pictures_dialog() -> Result<Vec<String>, String> {
    #[derive(Serialize)]
    struct Filter {
        name: &'static str,
        extensions: &'static [&'static str],
    }
    #[derive(Serialize)]
    struct Options {
        multiple: bool,
        filters: [Filter; 1],
    }
    let extensions = &["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "bmp", "tif", "tiff"];
    let options = serde_wasm_bindgen::to_value(&Options { multiple: true, filters: [Filter { name: "Pictures", extensions }] });
    let picked = dialog_call("open", &options.map_err(|e| e.to_string())?).await?;
    if picked.is_null() || picked.is_undefined() {
        return Ok(Vec::new());
    }
    serde_wasm_bindgen::from_value(picked).map_err(|e| format!("open_pictures_dialog deser: {e}"))
}

pub async fn save_file_dialog(default_name: &str) -> Result<Option<String>, String> {
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"defaultPath".into(), &JsValue::from_str(default_name))
        .map_err(|e| format!("set defaultPath: {e:?}"))?;

    let val = dialog_call("save", &opts.into()).await?;
    if val.is_null() || val.is_undefined() {
        Ok(None)
    } else {
        Ok(val.as_string())
    }
}

// ---------------------------------------------------------------------------
// Window
// ---------------------------------------------------------------------------

/// Show the current webview window via `__TAURI__.window.getCurrentWindow().show()`.
pub fn show_current_window() {
    let run = || -> Result<(), String> {
        let window = web_sys::window().ok_or("no global `window`")?;
        let tauri = reflect_get(&window, "__TAURI__")?;
        let window_ns = reflect_get(&tauri, "window")?;
        let get_current =
            js_sys::Function::from(reflect_get(&window_ns, "getCurrentWindow")?);
        let current_win = get_current
            .call0(&window_ns)
            .map_err(|e| format!("getCurrentWindow: {e:?}"))?;
        let show_fn = js_sys::Function::from(reflect_get(&current_win, "show")?);
        show_fn
            .call0(&current_win)
            .map_err(|e| format!("show: {e:?}"))?;
        Ok(())
    };
    if let Err(e) = run() {
        web_sys::console::error_1(&format!("show_current_window: {e}").into());
    }
}

/// Helper: call a method on the current Tauri window.
fn call_current_window(method: &str) {
    let run = || -> Result<(), String> {
        let window = web_sys::window().ok_or("no global `window`")?;
        let tauri = reflect_get(&window, "__TAURI__")?;
        let window_ns = reflect_get(&tauri, "window")?;
        let get_current =
            js_sys::Function::from(reflect_get(&window_ns, "getCurrentWindow")?);
        let current_win = get_current
            .call0(&window_ns)
            .map_err(|e| format!("getCurrentWindow: {e:?}"))?;
        let func = js_sys::Function::from(reflect_get(&current_win, method)?);
        func.call0(&current_win)
            .map_err(|e| format!("{method}: {e:?}"))?;
        Ok(())
    };
    if let Err(e) = run() {
        web_sys::console::error_1(&format!("call_current_window({method}): {e}").into());
    }
}

pub fn close_current_window() {
    call_current_window("close");
}

pub fn toggle_maximize_current_window() {
    call_current_window("toggleMaximize");
}

pub fn is_mac() -> bool {
    web_sys::window()
        .and_then(|w| w.navigator().platform().ok())
        .is_some_and(|platform| platform.contains("Mac"))
}

async fn is_fullscreen() -> Result<bool, String> {
    let window = web_sys::window().ok_or("no global `window`")?;
    let tauri = reflect_get(&window, "__TAURI__")?;
    let window_ns = reflect_get(&tauri, "window")?;
    let get_current = js_sys::Function::from(reflect_get(&window_ns, "getCurrentWindow")?);
    let current = get_current
        .call0(&window_ns)
        .map_err(|e| format!("getCurrentWindow: {e:?}"))?;
    let query = js_sys::Function::from(reflect_get(&current, "isFullscreen")?);
    let promise = query
        .call0(&current)
        .map_err(|e| format!("isFullscreen: {e:?}"))?;
    let answer = JsFuture::from(js_sys::Promise::from(promise))
        .await
        .map_err(|e| format!("isFullscreen: {e:?}"))?;
    Ok(answer.is_truthy())
}

/// Leave room in our title bars for the close, minimize and zoom buttons that
/// macOS draws over the page, except in full screen, where it hides them.
pub fn make_room_for_window_buttons() {
    if !is_mac() {
        return;
    }
    let set = |shown: bool| {
        if let Some(root) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        {
            let _ = root.class_list().toggle_with_force("window-buttons", shown);
        }
    };
    let update = move || {
        leptos::task::spawn_local(async move {
            match is_fullscreen().await {
                Ok(fullscreen) => set(!fullscreen),
                Err(e) => web_sys::console::error_1(&e.into()),
            }
        });
    };
    set(true);
    update();
    // Entering and leaving full screen both resize the window.
    listen_window_event("tauri://resize", update);
}

/// Whether a mouse event landed on a button inside a title bar, rather than on
/// the bar itself. Dragging and double-click zoom belong to the bar only.
pub fn is_on_button(ev: &web_sys::MouseEvent) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| el.closest("button").ok().flatten())
        .is_some()
}

pub fn start_dragging() {
    call_current_window("startDragging");
}

pub async fn open_folder_in_window(path: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    tauri_invoke("open_folder_in_window", &Args { path }).await?;
    Ok(())
}

/// Open the native file picker dialog. The backend handles the result
/// internally (spawns a new file window). Fire-and-forget from the frontend.
pub async fn open_file_dialog() -> Result<(), String> {
    tauri_invoke_no_args("open_file_dialog").await?;
    Ok(())
}

/// Open a specific file path in a new window directly.
pub async fn open_file_in_new_window(path: &str) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    tauri_invoke("open_file_in_new_window", &Args { path }).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Update commands
// ---------------------------------------------------------------------------

pub async fn check_for_update_cmd() -> Result<Option<String>, String> {
    let val = tauri_invoke_no_args("check_for_update").await?;
    if val.is_null() || val.is_undefined() {
        Ok(None)
    } else {
        let version = js_sys::Reflect::get(&val, &"version".into())
            .ok()
            .and_then(|v| v.as_string());
        Ok(version)
    }
}

pub async fn apply_update_cmd() -> Result<(), String> {
    tauri_invoke_no_args("apply_update").await?;
    Ok(())
}

pub async fn restart_after_update_cmd() -> Result<(), String> {
    tauri_invoke_no_args("restart_after_update").await?;
    Ok(())
}

pub async fn get_current_version() -> Result<String, String> {
    let val = tauri_invoke_no_args("get_current_version").await?;
    val.as_string()
        .ok_or_else(|| "get_current_version: expected string".to_string())
}

pub async fn dismiss_update_cmd() -> Result<(), String> {
    tauri_invoke_no_args("dismiss_update").await?;
    Ok(())
}

pub fn listen_update_status(callback: impl Fn(String) + 'static) {
    listen_event("update-status", move |payload: JsValue| {
        if let Ok(inner) = reflect_get(&payload, "payload") {
            if let Ok(json) = js_sys::JSON::stringify(&inner) {
                if let Some(s) = json.as_string() {
                    callback(s);
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Event listeners (app-lifetime — closures are `.forget()`-ed)
// ---------------------------------------------------------------------------

/// Listen to the `open-folder-with-file` Tauri event.
/// Calls the callback with `(folder, file)` strings.
pub fn listen_open_folder_with_file(callback: impl Fn(String, String) + 'static) {
    use serde::Deserialize;
    #[derive(Deserialize)]
    struct Payload {
        folder: String,
        file: String,
    }
    listen_event("open-folder-with-file", move |payload: JsValue| {
        if let Ok(inner) = reflect_get(&payload, "payload") {
            match serde_wasm_bindgen::from_value::<Payload>(inner) {
                Ok(p) => callback(p.folder, p.file),
                Err(e) => {
                    web_sys::console::error_1(
                        &format!("open-folder-with-file deser: {e}").into(),
                    );
                }
            }
        }
    });
}

/// Listen to a payload-less Tauri event (e.g. `menu:save`) sent to this
/// window or broadcast to all windows.
///
/// This must go through the window's own `listen`: the global
/// `event.listen` also receives events targeted at other windows.
pub fn listen_window_event(event_name: &str, cb: impl Fn() + 'static) {
    listen_window(event_name, move |_| cb());
}

/// Listen for what is picked in the Format menu. The callback gets its name.
pub fn listen_format(callback: impl Fn(String) + 'static) {
    listen_window("menu:format", move |event| {
        if let Some(name) = reflect_get(&event, "payload").ok().and_then(|name| name.as_string()) {
            callback(name);
        }
    });
}

/// Listen for notes saved in other windows of the app. The callback gets the
/// path and the note.
pub fn listen_note_saved(callback: impl Fn(String, String) + 'static) {
    listen_window("note-saved", move |event| {
        let saved = reflect_get(&event, "payload")
            .and_then(|payload| serde_wasm_bindgen::from_value::<(String, String)>(payload).map_err(|e| e.to_string()));
        match saved {
            Ok((path, content)) => callback(path, content),
            Err(e) => web_sys::console::error_1(&format!("note-saved deser: {e}").into()),
        }
    });
}

/// Listen for pictures dropped on this window. The callback gets their paths,
/// and where on the page they were dropped.
pub fn listen_images_dropped(callback: impl Fn(Vec<String>, (f64, f64)) + 'static) {
    #[derive(serde::Deserialize)]
    struct Payload {
        paths: Vec<String>,
        x: f64,
        y: f64,
    }
    listen_window("images-dropped", move |event| {
        let payload = reflect_get(&event, "payload");
        match payload.and_then(|payload| serde_wasm_bindgen::from_value::<Payload>(payload).map_err(|e| e.to_string())) {
            Ok(dropped) => callback(dropped.paths, (dropped.x, dropped.y)),
            Err(e) => web_sys::console::error_1(&format!("images-dropped deser: {e}").into()),
        }
    });
}

fn listen_window(event_name: &str, cb: impl Fn(JsValue) + 'static) {
    let run = || -> Result<(), String> {
        let window = web_sys::window().ok_or("no global `window`")?;
        let tauri = reflect_get(&window, "__TAURI__")?;
        let ns = reflect_get(&tauri, "webviewWindow")?;
        let get_current = js_sys::Function::from(reflect_get(&ns, "getCurrentWebviewWindow")?);
        let current = get_current
            .call0(&ns)
            .map_err(|e| format!("getCurrentWebviewWindow: {e:?}"))?;
        let listen_fn = js_sys::Function::from(reflect_get(&current, "listen")?);

        let closure = Closure::wrap(Box::new(cb) as Box<dyn Fn(JsValue)>);
        listen_fn
            .call2(&current, &JsValue::from_str(event_name), closure.as_ref())
            .map_err(|e| format!("listen('{event_name}'): {e:?}"))?;

        // App-lifetime listener — intentionally leak the closure.
        closure.forget();
        Ok(())
    };
    if let Err(e) = run() {
        web_sys::console::error_1(&format!("listen_window_event('{event_name}'): {e}").into());
    }
}

/// Listen for markdown files changing in the watched folder. Calls the
/// callback with the affected paths.
pub fn listen_file_changed(callback: impl Fn(Vec<String>) + 'static) {
    use serde::Deserialize;
    #[derive(Deserialize)]
    struct Payload {
        paths: Vec<String>,
    }
    listen_event("file-changed", move |payload: JsValue| {
        if let Ok(inner) = reflect_get(&payload, "payload") {
            match serde_wasm_bindgen::from_value::<Payload>(inner) {
                Ok(p) => callback(p.paths),
                Err(e) => {
                    web_sys::console::error_1(&format!("file-changed deser: {e}").into());
                }
            }
        }
    });
}

/// Listen to the `config-changed` Tauri event. Deserialises the payload
/// into `AppConfig` before calling the callback.
pub fn listen_config_changed(callback: impl Fn(AppConfig) + 'static) {
    listen_event("config-changed", move |payload: JsValue| {
        if let Ok(inner) = reflect_get(&payload, "payload") {
            match serde_wasm_bindgen::from_value::<AppConfig>(inner) {
                Ok(config) => callback(config),
                Err(e) => {
                    web_sys::console::error_1(
                        &format!("config-changed deser: {e}").into(),
                    );
                }
            }
        }
    });
}

/// Low-level helper: call `__TAURI__.event.listen(event_name, handler)`.
/// The `Closure` is `.forget()`-ed since these are app-lifetime listeners.
pub fn listen_event(event_name: &str, handler: impl Fn(JsValue) + 'static) {
    let run = || -> Result<(), String> {
        let window = web_sys::window().ok_or("no global `window`")?;
        let tauri = reflect_get(&window, "__TAURI__")?;
        let event_ns = reflect_get(&tauri, "event")?;
        let listen_fn = js_sys::Function::from(reflect_get(&event_ns, "listen")?);

        let closure = Closure::wrap(Box::new(handler) as Box<dyn Fn(JsValue)>);
        listen_fn
            .call2(
                &event_ns,
                &JsValue::from_str(event_name),
                closure.as_ref(),
            )
            .map_err(|e| format!("event.listen('{event_name}'): {e:?}"))?;

        // App-lifetime listener — intentionally leak the closure.
        closure.forget();
        Ok(())
    };
    if let Err(e) = run() {
        web_sys::console::error_1(&format!("listen_event('{event_name}'): {e}").into());
    }
}
