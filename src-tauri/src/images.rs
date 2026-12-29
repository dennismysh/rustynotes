//! Finding the pictures on disk that a note shows, and adding new ones.

use std::path::{Component, Path, PathBuf};

use base64::Engine;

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
    let path = if path.is_absolute() { path.to_path_buf() } else { folder?.join(path) };
    (media_type(&path).is_some() && path.is_file()).then_some(path)
}

/// The address by which the app's own pages can show `path`, once the asset
/// scope allows it.
pub fn asset_url(path: &Path) -> String {
    format!("asset://localhost/{}", urlencoding::encode(&path.to_string_lossy()))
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
    write_new(note, name, bytes).map(|name| markdown("", &name))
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
    write_new(note, names, &bytes).map(|name| markdown(&stem, &name))
}

/// Write `bytes` next to `note` under the first of `names` that is free, or
/// that already is the same picture.
fn write_new(note: &Path, names: impl Iterator<Item = String>, bytes: &[u8]) -> Result<String, String> {
    use std::io::{ErrorKind, Write};
    let folder = note.parent().ok_or("This note has no folder")?;
    for name in names {
        let path = folder.join(&name);
        match std::fs::File::options().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|()| name).map_err(|e| e.to_string()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let same_size = std::fs::metadata(&path).is_ok_and(|file| file.len() == bytes.len() as u64);
                if same_size && std::fs::read(&path).is_ok_and(|old| old == bytes) {
                    return Ok(name);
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

fn markdown(text: &str, address: &str) -> String {
    let text: String = text.chars().flat_map(|c| ['\\'].into_iter().filter(move |_| "[]\\".contains(c)).chain([c])).collect();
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
    format!("![{text}]({escaped})")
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
