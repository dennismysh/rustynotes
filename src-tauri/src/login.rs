//! Opening the app when the person logs in, so that quick capture works right
//! away. It then starts without a window. macOS keeps whether it is on, and
//! lists it in System Settings.

use rustynotes_common::Access;

/// Starts the app without a window.
pub const BACKGROUND: &str = "--background";

/// Whether nobody opened the app: it was started at login, or by its updater
/// while it had no windows. Call while the app starts.
pub fn is_background_start() -> bool {
    std::env::args().any(|arg| arg == BACKGROUND) || system::is_login_start()
}

#[tauri::command]
pub fn open_at_login() -> Access {
    system::status()
}

#[tauri::command]
pub fn set_open_at_login(on: bool) -> Result<Access, String> {
    system::set(on)?;
    Ok(system::status())
}

/// Open the list of login items in System Settings.
#[tauri::command]
pub fn show_login_items() {
    system::show();
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::runtime::AnyClass;
    use objc2_foundation::NSAppleEventManager;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};
    use rustynotes_common::Access;

    // The event that opens an app, and what it says about a start at login.
    const OPEN_APPLICATION: u32 = u32::from_be_bytes(*b"oapp");
    const PROPERTIES: u32 = u32::from_be_bytes(*b"prdt");
    const AS_LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit");

    /// Not before macOS 13.
    fn is_available() -> bool {
        AnyClass::get(c"SMAppService").is_some()
    }

    pub fn is_login_start() -> bool {
        let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
        let reason = event.paramDescriptorForKeyword(PROPERTIES);
        event.eventID() == OPEN_APPLICATION && reason.is_some_and(|reason| reason.enumCodeValue() == AS_LOGIN_ITEM)
    }

    pub fn status() -> Access {
        if !is_available() {
            return Access::Unavailable;
        }
        // SAFETY: the class is there.
        match unsafe { SMAppService::mainAppService().status() } {
            SMAppServiceStatus::Enabled => Access::On,
            SMAppServiceStatus::RequiresApproval => Access::Blocked,
            _ => Access::Off,
        }
    }

    pub fn set(on: bool) -> Result<(), String> {
        if !is_available() {
            return Err("This needs macOS 13 or newer".into());
        }
        // SAFETY: the class is there.
        let result = unsafe {
            let service = SMAppService::mainAppService();
            if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
        };
        // Turned off in System Settings, it counts as an error too.
        result.or_else(|e| if on && status() == Access::Blocked { Ok(()) } else { Err(e.localizedDescription().to_string()) })
    }

    pub fn show() {
        if is_available() {
            // SAFETY: the class is there.
            unsafe { SMAppService::openSystemSettingsLoginItems() };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use rustynotes_common::Access;

    pub fn is_login_start() -> bool {
        false
    }

    pub fn status() -> Access {
        Access::Unavailable
    }

    pub fn set(_: bool) -> Result<(), String> {
        Err("Not on this system".into())
    }

    pub fn show() {}
}
