//! Where the app keeps what is its own.

#[cfg(desktop)]
pub use dirs::{cache_dir, config_dir, data_dir, data_local_dir};

#[cfg(mobile)]
pub use mobile::{cache_dir, config_dir, data_dir, data_local_dir, init};

/// Only the system knows the folders of a phone app, and it has to be running
/// to say so.
#[cfg(mobile)]
mod mobile {
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use tauri::{AppHandle, Manager};

    struct Dirs {
        data: PathBuf,
        cache: PathBuf,
    }

    static DIRS: OnceLock<Dirs> = OnceLock::new();

    /// Call before anything else asks for a folder.
    pub fn init(app: &AppHandle) -> tauri::Result<()> {
        let dirs = Dirs { data: app.path().app_data_dir()?, cache: app.path().app_cache_dir()? };
        let _ = DIRS.set(dirs);
        Ok(())
    }

    pub fn data_dir() -> Option<PathBuf> {
        DIRS.get().map(|dirs| dirs.data.clone())
    }

    pub fn data_local_dir() -> Option<PathBuf> {
        data_dir()
    }

    pub fn config_dir() -> Option<PathBuf> {
        data_dir()
    }

    pub fn cache_dir() -> Option<PathBuf> {
        DIRS.get().map(|dirs| dirs.cache.clone())
    }
}
