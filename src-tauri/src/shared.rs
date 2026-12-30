//! What other apps share with the one on a phone. `Shared.kt` writes each share
//! in a folder of the app's own, and the page takes it from here.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use rustynotes_common::clip::{as_address, Clip, Link, Shared};
use serde::Deserialize;

use crate::{capture_files, images};

/// One share, as `Shared.kt` writes it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Share {
    title: String,
    text: String,
    /// The names of the files next to it.
    pictures: Vec<String>,
    missed: usize,
}

/// Take what was shared since the last time. `kept` are the pictures from
/// before that are still needed, which only the start of the app says.
#[cfg(mobile)]
#[tauri::command(async)]
pub fn take_shared(kept: Option<Vec<String>>) -> Shared {
    if let Some(kept) = kept {
        capture_files::keep_only(&kept);
    }
    crate::paths::data_dir().map(|data| take(&data.join("shared"))).unwrap_or_default()
}

/// Go back to the app that was there before, and say `message` over it.
#[cfg(target_os = "android")]
#[tauri::command]
pub fn leave_app(window: tauri::WebviewWindow, message: String) -> Result<(), String> {
    let leave = move |webview: tauri::webview::PlatformWebview| {
        webview.jni_handle().exec(move |env, activity, _| {
            let done = env
                .new_string(&message)
                .and_then(|message| env.call_method(activity, "leave", "(Ljava/lang/String;)V", &[(&message).into()]).map(|_| ()));
            if let Err(e) = done {
                eprintln!("leave: {e}");
                let _ = env.exception_clear();
            }
        });
    };
    window.with_webview(leave).map_err(|e| e.to_string())
}

fn take(folder: &Path) -> Shared {
    static LOCK: Mutex<()> = Mutex::new(());
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let folders = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    // The others are still being written.
    let mut folders: Vec<_> = folders.filter(|path| path.extension().is_none()).collect();
    folders.sort();
    let mut all = Shared::default();
    for folder in folders {
        let share = fs::read_to_string(folder.join("share.json")).map_err(|e| e.to_string());
        match share.and_then(|share| serde_json::from_str::<Share>(&share).map_err(|e| e.to_string())) {
            Ok(share) => add(&mut all, &folder, share),
            Err(e) => {
                eprintln!("shared: {e}");
                all.missed += 1;
            }
        }
        let _ = fs::remove_dir_all(&folder);
    }
    all
}

fn add(all: &mut Shared, folder: &Path, share: Share) {
    all.missed += share.missed;
    for name in share.pictures {
        let path = folder.join(name);
        let extension = path.extension().unwrap_or_default().to_string_lossy().into_owned();
        let picture = if images::is_image(&path) { fs::read(&path).map_err(|e| e.to_string()) } else { Err("not a picture".into()) };
        match picture.and_then(|bytes| capture_files::draft("", &extension, &bytes)) {
            Ok(picture) => all.clips.push(Clip { picture: Some(picture), added: true, ..Default::default() }),
            Err(e) => {
                eprintln!("shared picture: {e}");
                all.missed += 1;
            }
        }
    }
    let (title, text) = (share.title.trim(), share.text.trim());
    if let Some(address) = as_address(text) {
        let link = Link { address: address.into(), title: title.into() };
        all.clips.push(Clip { link: Some(link), added: true, ..Default::default() });
        return;
    }
    let title = Some(title).filter(|title| !text.contains(title));
    for part in title.into_iter().chain([text]).filter(|part| !part.is_empty()) {
        if !all.text.is_empty() {
            all.text.push_str("\n\n");
        }
        all.text.push_str(part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_what_was_shared_once() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, json: &str| {
            fs::create_dir_all(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("share.json"), json).unwrap();
        };
        write("1", r#"{"title":"A page","text":"https://a.b/c"}"#);
        write("2", r#"{"title":"Milk","text":" Milk and eggs\n","pictures":["0.jpg","1.exe"],"missed":1}"#);
        fs::write(dir.path().join("2/0.jpg"), "x").unwrap();
        write("3", r#"{"title":"List","text":"One"}"#);
        write("4.part", "{}");
        let shared = take(dir.path());
        assert_eq!(shared.text, "Milk and eggs\n\nList\n\nOne");
        assert_eq!(shared.clips[0].link, Some(Link { address: "https://a.b/c".into(), title: "A page".into() }));
        let picture = Path::new(&shared.clips[1].picture.as_ref().unwrap().path);
        assert_eq!((shared.clips.len(), shared.missed, fs::read_to_string(picture).unwrap()), (2, 2, "x".into()));
        assert_eq!(take(dir.path()), Shared::default());
        assert!(dir.path().join("4.part").exists());
        capture_files::forget(picture);
    }
}
