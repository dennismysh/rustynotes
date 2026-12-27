//! Finding the pictures on disk that a note shows.

use std::path::{Path, PathBuf};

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
    fn tells_local_from_remote() {
        assert!(is_local("a.png") && is_local("../a b.png") && is_local("/a.png"));
        assert!(!is_local("https://a.b/c.png") && !is_local("//a.b/c.png") && !is_local("data:image/png,x") && !is_local(""));
    }
}
