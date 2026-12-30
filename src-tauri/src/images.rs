//! Finding the pictures on disk that a note shows, and adding new ones.

use std::path::{Component, Path, PathBuf};

use base64::Engine;

use crate::note_links::normal;

/// The media type of an image, from its name.
fn media_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// Whether `src` is on this computer, rather than on the web or in the note.
pub fn is_local(src: &str) -> bool {
    let scheme = src.split([':', '/', '?', '#']).next().unwrap_or_default();
    !src.is_empty() && !src.starts_with("//") && !src[scheme.len()..].starts_with(':')
}

/// The image file that `src` means in a note in `folder`, if there is one.
pub fn find(folder: Option<&Path>, src: &str) -> Option<PathBuf> {
    if !is_local(src) {
        return None;
    }
    let src = src.split(['?', '#']).next()?;
    let name = urlencoding::decode(src).ok()?;
    let path = Path::new(&*name);
    // Without `..`, which the page can't load from.
    let path = if path.is_absolute() { path.to_path_buf() } else { folder?.join(path) };
    (media_type(&path).is_some() && path.is_file()).then(|| normal(&path))
}

/// The address by which the app's own pages can show `path`, once the asset
/// scope allows it.
pub fn asset_url(path: &Path) -> String {
    // Android has web addresses only.
    let start = if cfg!(target_os = "android") { "http://asset.localhost/" } else { "asset://localhost/" };
    format!("{start}{}", urlencoding::encode(&path.to_string_lossy()))
}

/// The whole image as an address, for a page that has to work anywhere.
pub fn data_url(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{};base64,{data}", media_type(path)?))
}

/// Whether this is a picture that a note can show.
pub fn is_image(path: &Path) -> bool {
    media_type(path).is_some()
}

/// Write a picture that has no file yet next to `note`, and return what to put
/// in the note for it. `extension` is without the dot.
pub fn save_new(note: &Path, extension: &str, bytes: &[u8]) -> Result<String, String> {
    let stem = note.file_stem().map_or_else(|| "image".into(), |stem| stem.to_string_lossy().replace(' ', "-"));
    let name = (1..).map(|n| format!("{stem}-{n}.{extension}"));
    write_new(note, name, bytes).map(|(name, _)| markdown("", &name))
}

/// A picture that is next to a note now.
pub struct Placed {
    pub path: PathBuf,
    /// Not if the same picture was there before.
    pub is_new: bool,
}

/// Write a picture next to `note`, named after the note. `time` is part of the
/// name, if there is one.
pub fn place(note: &Path, time: Option<&str>, extension: &str, bytes: &[u8]) -> Result<Placed, String> {
    let stem = note.file_stem().unwrap_or_default().to_string_lossy().replace(' ', "-");
    let first = time.map(|time| format!("{stem}-{}", time.replace(' ', "-").replace(':', "")));
    let start = first.clone().unwrap_or(stem);
    let numbered = (if first.is_some() { 2 } else { 1 }..).map(|n| format!("{start}-{n}"));
    let names = first.into_iter().chain(numbered).map(|name| format!("{name}.{extension}"));
    let (name, is_new) = write_new(note, names, bytes)?;
    Ok(Placed { path: note.with_file_name(name), is_new })
}

/// Whether `place` made the picture at `path` for a capture in `inbox`.
pub fn is_from_capture(inbox: &Path, path: &Path) -> bool {
    const PATTERN: &str = "-0000-00-00-0000";
    let stem = inbox.file_stem().unwrap_or_default().to_string_lossy().replace(' ', "-");
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let fits = |(c, wanted): (u8, u8)| if wanted == b'0' { c.is_ascii_digit() } else { c == wanted };
    let Some(rest) = name.strip_prefix(&stem) else { return false };
    let is_number = |rest: &[u8]| rest.is_empty() || rest[0] == b'-' && rest.len() > 1 && rest[1..].iter().all(u8::is_ascii_digit);
    path.parent() == inbox.parent()
        && rest.len() >= PATTERN.len()
        && rest.bytes().zip(PATTERN.bytes()).all(fits)
        && is_number(&rest.as_bytes()[PATTERN.len()..])
}

/// What to write in `note` as the address of the picture at `path`.
pub fn address(note: &Path, path: &Path) -> String {
    escaped(&relative(note.parent().unwrap_or(Path::new("")), path))
}

/// What to put in `note` to show the picture at `path`. It is copied next to
/// the note, unless it is in `folder`, the open one, or below the note already.
pub fn add(note: &Path, folder: Option<&Path>, path: &Path) -> Result<String, String> {
    let beside = note.parent().ok_or("This note has no folder")?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if !is_image(path) {
        return Err(format!("{} is not a picture", path.display()));
    }
    let folder = folder.filter(|folder| beside.starts_with(folder)).unwrap_or(beside);
    if path.starts_with(folder) {
        return Ok(markdown(&stem, &relative(beside, path)));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let extension = path.extension().unwrap_or_default().to_string_lossy().into_owned();
    let first = std::iter::once(format!("{stem}.{extension}"));
    let names = first.chain((2..).map(|n| format!("{stem}-{n}.{extension}")));
    write_new(note, names, &bytes).map(|(name, _)| markdown(&stem, &name))
}

/// Write `bytes` next to `note` under the first of `names` that is free, or
/// that already is the same picture. Returns the name, and whether it is new.
fn write_new(note: &Path, names: impl Iterator<Item = String>, bytes: &[u8]) -> Result<(String, bool), String> {
    use std::io::{ErrorKind, Write};
    let folder = note.parent().ok_or("This note has no folder")?;
    for name in names {
        let path = folder.join(&name);
        match std::fs::File::options().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|()| (name, true)).map_err(|e| e.to_string()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let same_size = std::fs::metadata(&path).is_ok_and(|file| file.len() == bytes.len() as u64);
                if same_size && std::fs::read(&path).is_ok_and(|old| old == bytes) {
                    return Ok((name, false));
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("No free name".into())
}

/// The way from `folder` to `path`, with `/` between the parts.
fn relative(folder: &Path, path: &Path) -> String {
    let (from, to): (Vec<Component>, Vec<Component>) = (folder.components().collect(), path.components().collect());
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let up = from[same..].iter().map(|_| "..".to_owned());
    let down = to[same..].iter().map(|part| part.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

pub fn markdown(text: &str, address: &str) -> String {
    let text: String = text.chars().flat_map(|c| ['\\'].into_iter().filter(move |_| "[]\\".contains(c)).chain([c])).collect();
    format!("![{text}]({})", escaped(address))
}

pub fn escaped(address: &str) -> String {
    // Only what would end the address or mean something in it, to keep it
    // readable.
    let mut escaped = String::new();
    for c in address.chars() {
        if c.is_whitespace() || c.is_control() || "()<>%#?\\\"".contains(c) {
            c.to_string().bytes().for_each(|byte| escaped.push_str(&format!("%{byte:02X}")));
        } else {
            escaped.push(c);
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_images_next_to_the_note() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("my pic.PNG"), "x").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "x").unwrap();
        let folder = Some(dir.path());
        assert_eq!(find(folder, "my%20pic.PNG"), Some(dir.path().join("my pic.PNG")));
        assert!(find(folder, "./my%20pic.PNG?raw=1").is_some());
        assert!(find(folder, "secret.txt").is_none());
        assert!(find(folder, "gone.png").is_none());
        assert!(find(folder, "https://example.com/a.png").is_none());
        assert!(find(None, "my%20pic.PNG").is_none());
        assert_eq!(data_url(&dir.path().join("my pic.PNG")).unwrap(), "data:image/png;base64,eA==");
    }

    #[test]
    fn saves_a_new_picture_next_to_the_note() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("My day.md");
        assert_eq!(save_new(&note, "png", b"a").unwrap(), "![](My-day-1.png)");
        assert_eq!(save_new(&note, "png", b"b").unwrap(), "![](My-day-2.png)");
        // Pasted again.
        assert_eq!(save_new(&note, "png", b"a").unwrap(), "![](My-day-1.png)");
        assert_eq!(std::fs::read(dir.path().join("My-day-2.png")).unwrap(), b"b");
    }

    #[test]
    fn pictures_of_captures_are_known_by_their_name() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = dir.path().join("My inbox.md");
        let time = Some("2026-12-29 15:06");
        let name = |bytes| place(&inbox, time, "png", bytes).unwrap().path;
        assert_eq!(name(b"a"), dir.path().join("My-inbox-2026-12-29-1506.png"));
        assert_eq!(name(b"b"), dir.path().join("My-inbox-2026-12-29-1506-2.png"));
        assert!(!place(&inbox, time, "png", b"b").unwrap().is_new);
        assert!(is_from_capture(&inbox, &name(b"a")) && is_from_capture(&inbox, &name(b"b")));
        for other in ["My-inbox-1.png", "cat.png", "My-inbox-2026-12-29-1506-b.png", "My-inbox-2026-12-29.png", "in/My-inbox-2026-12-29-1506.png"] {
            assert!(!is_from_capture(&inbox, &dir.path().join(other)), "{other}");
        }
        assert_eq!(address(&dir.path().join("a/b.md"), &dir.path().join("c d.png")), "../c%20d.png");
    }

    #[test]
    fn adds_a_picture_that_has_a_file() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (note, folder) = (dir.path().join("sub/a.md"), Some(dir.path()));
        std::fs::create_dir_all(dir.path().join("sub/in")).unwrap();
        for file in [dir.path().join("sub/in/x.png"), dir.path().join("top.png"), other.path().join("a (1) [b].PNG")] {
            std::fs::write(file, "x").unwrap();
        }
        assert_eq!(add(&note, folder, &dir.path().join("sub/in/x.png")).unwrap(), "![x](in/x.png)");
        assert_eq!(add(&note, folder, &dir.path().join("top.png")).unwrap(), "![top](../top.png)");
        let copied = add(&note, folder, &other.path().join("a (1) [b].PNG")).unwrap();
        assert_eq!(copied, r"![a (1) \[b\]](a%20%281%29%20[b].PNG)");
        assert!(dir.path().join("sub/a (1) [b].PNG").exists());
        assert_eq!(find(note.parent(), "a%20%281%29%20[b].PNG"), Some(dir.path().join("sub/a (1) [b].PNG")));
        // Without an open folder, the note's own is what counts.
        assert_eq!(add(&note, None, &dir.path().join("top.png")).unwrap(), "![top](top.png)");
        assert!(add(&note, folder, &note).is_err());
    }

    #[test]
    fn tells_local_from_remote() {
        assert!(is_local("a.png") && is_local("../a b.png") && is_local("/a.png"));
        assert!(!is_local("https://a.b/c.png") && !is_local("//a.b/c.png") && !is_local("data:image/png,x") && !is_local(""));
    }
}
