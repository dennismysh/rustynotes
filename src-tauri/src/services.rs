//! "Capture in RustyNotes" in the Services menu of other apps, which macOS shows
//! for selected text, links and pictures. It needs no access to other apps, as
//! they hand over what is selected. `Info.plist` describes it.

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSPasteboard};
use objc2_foundation::NSString;
use rustynotes_common::clip::Grabbed;
use tauri::AppHandle;

use crate::{capture, selection};

static APP: OnceLock<AppHandle> = OnceLock::new();

define_class!(
    // SAFETY: NSObject can be subclassed freely, and there is nothing to drop.
    #[unsafe(super(NSObject))]
    #[name = "RustyNotesServices"]
    struct Provider;

    impl Provider {
        // The name of `NSMessage` in `Info.plist`, with what macOS adds.
        #[unsafe(method(captureSelection:userData:error:))]
        fn capture(&self, clipboard: &NSPasteboard, _data: Option<&NSString>, _error: *mut *mut NSString) {
            let Some(app) = APP.get() else { return };
            let clips = selection::read(clipboard, None);
            if !clips.is_empty() {
                capture::show_with(app, Grabbed { clips, page: None });
            }
        }
    }
);

/// Call once, on the main thread.
pub fn install(app: &AppHandle) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if APP.set(app.clone()).is_err() {
        return;
    }
    // SAFETY: `init` of NSObject takes nothing.
    let provider: Retained<Provider> = unsafe { msg_send![Provider::alloc(), init] };
    let object: &AnyObject = &provider;
    // SAFETY: it has the method that `Info.plist` names.
    unsafe { NSApplication::sharedApplication(mtm).setServicesProvider(Some(object)) };
    // The app doesn't keep it.
    std::mem::forget(provider);
}
