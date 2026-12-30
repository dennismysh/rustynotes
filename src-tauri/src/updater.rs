//! Auto-update logic: check GitHub Releases for new versions, download DMG,
//! mount/copy/unmount, verify install, and relaunch.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

const GITHUB_REPO: &str = "dennismysh/rustynotes";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const TEMP_DIR: &str = "/tmp/rustynotes-update";
const INSTALL_PATH: &str = "/Applications/rustynotes.app";
/// Same volume as INSTALL_PATH, so the final swap is a rename.
const STAGED_PATH: &str = "/Applications/.rustynotes-update.app";
const BACKUP_PATH: &str = "/Applications/.rustynotes-previous.app";
const BINARY_PATH: &str = "/Applications/rustynotes.app/Contents/MacOS/rustynotes";
const DMG_SUFFIX: &str = "-macos-universal.dmg";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    Available { version: String },
    Downloading,
    Installing,
    Ready,
    Error(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum UpdateError {
    NetworkError(String),
    ApiError(String),
    ParseError(String),
    VersionParseError(String),
    DownloadFailed(String),
    DmgMountFailed(String),
    AppNotFoundInDmg,
    CopyFailed(String),
    VerificationFailed { expected: String, found: String },
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NetworkError(_) => write!(f, "Couldn\u{2019}t reach GitHub \u{2014} check your connection"),
            Self::ApiError(_) => write!(f, "GitHub API error \u{2014} try again later"),
            Self::ParseError(_) => write!(f, "Unexpected response from GitHub"),
            Self::VersionParseError(_) => write!(f, "Invalid version format in release"),
            Self::DownloadFailed(_) => write!(f, "Download failed \u{2014} check your connection"),
            Self::DmgMountFailed(_) => write!(f, "Couldn\u{2019}t open the update file"),
            Self::AppNotFoundInDmg => write!(f, "Update file is damaged or incomplete"),
            Self::CopyFailed(_) => write!(f, "Couldn\u{2019}t install update \u{2014} check /Applications permissions"),
            Self::VerificationFailed { .. } => write!(f, "Downloaded update has the wrong version \u{2014} try updating manually"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Check GitHub Releases for a newer version.
/// Returns `Ok(None)` if there is nothing to install, `Ok(Some(info))` if update available,
/// `Err(e)` if something went wrong.
pub fn check_for_update() -> Result<Option<UpdateInfo>, UpdateError> {
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        GITHUB_REPO
    );

    let response = ureq::get(&url)
        .header("User-Agent", "rustynotes-updater")
        .header("Accept", "application/vnd.github.v3+json")
        .call()
        .map_err(|e| UpdateError::NetworkError(e.to_string()))?;

    let body_str = response
        .into_body()
        .read_to_string()
        .map_err(|e| UpdateError::ApiError(e.to_string()))?;

    let body: serde_json::Value =
        serde_json::from_str(&body_str).map_err(|e| UpdateError::ParseError(e.to_string()))?;

    installable_update(&body, CURRENT_VERSION)
}

/// The update in a GitHub release, if it is newer than `current_version` and
/// its DMG can be downloaded. A release is published some minutes before its
/// build finishes, so a missing DMG means "not yet", not an error.
fn installable_update(
    body: &serde_json::Value,
    current_version: &str,
) -> Result<Option<UpdateInfo>, UpdateError> {
    let tag = body["tag_name"]
        .as_str()
        .ok_or_else(|| UpdateError::ParseError("missing tag_name".into()))?;
    let remote_version = tag.trim_start_matches('v');

    let remote = semver::Version::parse(remote_version)
        .map_err(|e| UpdateError::VersionParseError(e.to_string()))?;
    let current = semver::Version::parse(current_version)
        .map_err(|e| UpdateError::VersionParseError(e.to_string()))?;

    if remote <= current {
        return Ok(None);
    }

    let assets = body["assets"]
        .as_array()
        .ok_or_else(|| UpdateError::ParseError("missing assets array".into()))?;

    let Some(dmg_asset) = assets.iter().find(|a| {
        a["state"] == "uploaded" && a["name"].as_str().is_some_and(|n| n.ends_with(DMG_SUFFIX))
    }) else {
        return Ok(None);
    };

    let download_url = dmg_asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| UpdateError::ParseError("missing download URL".into()))?;

    Ok(Some(UpdateInfo {
        version: remote_version.to_string(),
        download_url: download_url.to_string(),
    }))
}

/// Verify an app bundle's version matches expectations by reading Info.plist.
fn verify_bundle_version(bundle: &Path, expected_version: &str) -> Result<(), UpdateError> {
    let plist_path = bundle.join("Contents/Info.plist");

    let output = Command::new("plutil")
        .args([
            "-extract",
            "CFBundleShortVersionString",
            "raw",
            "-o",
            "-",
        ])
        .arg(&plist_path)
        .output()
        .map_err(|e| UpdateError::VerificationFailed {
            expected: expected_version.to_string(),
            found: format!("plutil failed: {e}"),
        })?;

    if !output.status.success() {
        return Err(UpdateError::VerificationFailed {
            expected: expected_version.to_string(),
            found: format!(
                "plutil error: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        });
    }

    let installed_version = String::from_utf8_lossy(&output.stdout).trim().to_string();

    if installed_version != expected_version {
        return Err(UpdateError::VerificationFailed {
            expected: expected_version.to_string(),
            found: installed_version,
        });
    }

    Ok(())
}

/// Largest update download accepted. ureq caps `read_to_vec` at 10 MB by
/// default, below the ~16 MB DMG, which made every update fail; the limit
/// is set explicitly and the body is streamed to disk instead of buffered.
const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;

/// Stream `url` into `dest`.
fn download_to_file(url: &str, dest: &Path) -> Result<(), UpdateError> {
    let response = ureq::get(url)
        .call()
        .map_err(|e| UpdateError::DownloadFailed(e.to_string()))?;

    let mut reader = response
        .into_body()
        .into_with_config()
        .limit(MAX_DOWNLOAD_BYTES)
        .reader();

    let mut file =
        fs::File::create(dest).map_err(|e| UpdateError::DownloadFailed(e.to_string()))?;
    std::io::copy(&mut reader, &mut file)
        .map_err(|e| UpdateError::DownloadFailed(e.to_string()))?;
    file.flush()
        .map_err(|e| UpdateError::DownloadFailed(e.to_string()))?;
    Ok(())
}

/// Download a DMG, mount it, stage and verify the bundle, swap it in, and clean up.
pub fn download_and_install(url: &str, expected_version: &str) -> Result<(), UpdateError> {
    let temp_dir = Path::new(TEMP_DIR);
    let dmg_path = temp_dir.join("rustynotes.dmg");
    let mount_point = temp_dir.join("mount");

    let _ = fs::remove_dir_all(temp_dir);
    fs::create_dir_all(temp_dir).map_err(|e| UpdateError::DownloadFailed(e.to_string()))?;

    download_to_file(url, &dmg_path)?;

    let mount_status = Command::new("hdiutil")
        .args([
            "attach",
            dmg_path.to_str().unwrap(),
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
            mount_point.to_str().unwrap(),
        ])
        .output()
        .map_err(|e| UpdateError::DmgMountFailed(e.to_string()))?;

    if !mount_status.status.success() {
        return Err(UpdateError::DmgMountFailed(
            String::from_utf8_lossy(&mount_status.stderr).to_string(),
        ));
    }

    let mounted_app = mount_point.join("rustynotes.app");
    if !mounted_app.exists() {
        let _ = Command::new("hdiutil")
            .args(["detach", mount_point.to_str().unwrap()])
            .output();
        return Err(UpdateError::AppNotFoundInDmg);
    }

    let result = install_from(&mounted_app, expected_version);

    // Always clean up, regardless of the result
    let _ = Command::new("hdiutil")
        .args(["detach", mount_point.to_str().unwrap()])
        .output();
    let _ = fs::remove_dir_all(STAGED_PATH);
    let _ = fs::remove_dir_all(temp_dir);

    result
}

/// Copy the new bundle next to the installed one, verify the copy, then swap
/// it in. The installed app is untouched until a verified copy is ready.
fn install_from(mounted_app: &Path, expected_version: &str) -> Result<(), UpdateError> {
    let staged = Path::new(STAGED_PATH);
    // A leftover directory would make `cp -R` nest the bundle inside it.
    let _ = fs::remove_dir_all(staged);

    let cp_status = Command::new("cp")
        .arg("-R")
        .arg(mounted_app)
        .arg(staged)
        .output()
        .map_err(|e| UpdateError::CopyFailed(e.to_string()))?;
    if !cp_status.status.success() {
        return Err(UpdateError::CopyFailed(
            String::from_utf8_lossy(&cp_status.stderr).to_string(),
        ));
    }

    verify_bundle_version(staged, expected_version)?;

    swap_bundle(staged, Path::new(INSTALL_PATH), Path::new(BACKUP_PATH))
        .map_err(|e| UpdateError::CopyFailed(e.to_string()))
}

/// Replace `install` with `staged`, putting the old bundle back on failure.
/// All three paths must be on the same volume.
fn swap_bundle(staged: &Path, install: &Path, backup: &Path) -> std::io::Result<()> {
    let had_install = install.exists();
    if had_install {
        // Only discard an old backup while an installed app still exists.
        let _ = fs::remove_dir_all(backup);
        fs::rename(install, backup)?;
    }
    if let Err(e) = fs::rename(staged, install) {
        if had_install {
            let _ = fs::rename(backup, install);
        }
        return Err(e);
    }
    let _ = fs::remove_dir_all(backup);
    Ok(())
}

/// Start the new version, without a window if it is to stay `in_background`.
pub fn relaunch(in_background: bool) -> Result<(), String> {
    Command::new(BINARY_PATH)
        .args(in_background.then_some(crate::login::BACKGROUND))
        .spawn()
        .map_err(|e| format!("relaunch: {e}"))?;
    Ok(())
}

pub fn current_version() -> &'static str {
    CURRENT_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_current_version_is_valid_semver() {
        let v = semver::Version::parse(CURRENT_VERSION);
        assert!(v.is_ok(), "CARGO_PKG_VERSION is not valid semver: {CURRENT_VERSION}");
    }

    fn release(assets: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "tag_name": "v2.0.0", "assets": assets })
    }

    fn dmg(state: &str) -> serde_json::Value {
        serde_json::json!({
            "name": "RustyNotes-v2.0.0-macos-universal.dmg",
            "state": state,
            "browser_download_url": "https://example.com/update.dmg",
        })
    }

    #[test]
    fn test_release_without_a_finished_dmg_is_not_an_update() {
        for assets in [serde_json::json!([]), serde_json::json!([dmg("open")])] {
            assert!(installable_update(&release(assets), "1.0.0").unwrap().is_none());
        }
    }

    #[test]
    fn test_newer_release_with_dmg_is_an_update() {
        let body = release(serde_json::json!([dmg("uploaded")]));
        let info = installable_update(&body, "1.0.0").unwrap().unwrap();
        assert_eq!(info.version, "2.0.0");
        assert_eq!(info.download_url, "https://example.com/update.dmg");
        assert!(installable_update(&body, "2.0.0").unwrap().is_none());
    }

    #[test]
    fn test_update_error_display_network() {
        let err = UpdateError::NetworkError("connection refused".into());
        assert_eq!(
            err.to_string(),
            "Couldn\u{2019}t reach GitHub \u{2014} check your connection"
        );
    }

    #[test]
    fn test_update_error_display_verification_failed() {
        let err = UpdateError::VerificationFailed {
            expected: "0.4.0".into(),
            found: "0.3.1".into(),
        };
        assert_eq!(
            err.to_string(),
            "Downloaded update has the wrong version \u{2014} try updating manually"
        );
    }

    #[test]
    fn test_update_error_display_all_variants() {
        let variants: Vec<UpdateError> = vec![
            UpdateError::NetworkError("test".into()),
            UpdateError::ApiError("test".into()),
            UpdateError::ParseError("test".into()),
            UpdateError::VersionParseError("test".into()),
            UpdateError::DownloadFailed("test".into()),
            UpdateError::DmgMountFailed("test".into()),
            UpdateError::AppNotFoundInDmg,
            UpdateError::CopyFailed("test".into()),
            UpdateError::VerificationFailed {
                expected: "1.0".into(),
                found: "0.9".into(),
            },
        ];
        for v in variants {
            assert!(!v.to_string().is_empty(), "Empty display for {v:?}");
        }
    }

    #[test]
    fn test_verify_fails_for_missing_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let result = verify_bundle_version(&dir.path().join("none.app"), "99.99.99");
        assert!(result.is_err());
    }

    fn bundle(path: &Path, marker: &str) {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join("marker"), marker).unwrap();
    }

    #[test]
    fn test_swap_replaces_installed_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let [staged, install, backup] = ["new", "app", "old"].map(|n| dir.path().join(n));
        bundle(&staged, "new");
        bundle(&install, "old");

        swap_bundle(&staged, &install, &backup).unwrap();

        assert_eq!(fs::read_to_string(install.join("marker")).unwrap(), "new");
        assert!(!staged.exists());
        assert!(!backup.exists());
    }

    #[test]
    fn test_failed_swap_restores_installed_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let [staged, install, backup] = ["missing", "app", "old"].map(|n| dir.path().join(n));
        bundle(&install, "old");

        assert!(swap_bundle(&staged, &install, &backup).is_err());

        assert_eq!(fs::read_to_string(install.join("marker")).unwrap(), "old");
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;

    /// Downloads the real v0.4.1 DMG (~16 MB) to prove bodies over ureq's
    /// 10 MB default limit get through. Needs the network, so it is ignored
    /// by default: `cargo test -p rustynotes -- --ignored download`.
    #[test]
    #[ignore]
    fn download_larger_than_ten_megabytes() {
        let url = "https://github.com/dennismysh/rustynotes/releases/download/v0.4.1/RustyNotes-v0.4.1-macos-universal.dmg";
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("update.dmg");
        download_to_file(url, &dest).expect("download should succeed");
        let size = fs::metadata(&dest).unwrap().len();
        assert!(size > 10 * 1024 * 1024, "only {size} bytes written");
    }
}
