//! Lets the unsaved-edits check run when macOS itself asks the app to quit:
//! from the Dock, at logout, restart or shutdown.
//!
//! macOS asks the application delegate through `applicationShouldTerminate:`.
//! Tauri's delegate does not implement it, which means "yes, right away", so
//! this adds the method to it.

use std::sync::OnceLock;

use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{class, ffi, msg_send, sel};
use tauri::AppHandle;

use crate::commands::unsaved::{blocks_exit, Exit};

// NSApplicationTerminateReply
const TERMINATE_CANCEL: usize = 0;
const TERMINATE_NOW: usize = 1;

static APP: OnceLock<AppHandle> = OnceLock::new();

extern "C-unwind" fn should_terminate(
    _delegate: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> usize {
    match APP.get() {
        Some(app) if blocks_exit(app, Exit::Quit) => TERMINATE_CANCEL,
        _ => TERMINATE_NOW,
    }
}

/// Call once, on the main thread, after the event loop has been created.
pub fn install(app: &AppHandle) {
    if APP.set(app.clone()).is_err() {
        return;
    }
    // SAFETY: runs on the main thread. The function matches the signature of
    // `applicationShouldTerminate:`, which "Q@:@" encodes: it returns an
    // NSUInteger and takes the receiver, the selector and one object.
    let added = unsafe {
        let ns_app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![ns_app, delegate];
        match delegate.as_ref() {
            Some(object) => {
                let function = std::mem::transmute::<
                    extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
                    Imp,
                >(should_terminate);
                let class = std::ptr::from_ref(object.class()).cast_mut();
                let added = ffi::class_addMethod(
                    class,
                    sel!(applicationShouldTerminate:),
                    function,
                    c"Q@:@".as_ptr(),
                );
                // AppKit may have noted which methods the delegate has.
                let _: () = msg_send![ns_app, setDelegate: delegate];
                added
            }
            None => Bool::NO,
        }
    };
    if !added.as_bool() {
        eprintln!("quitting from the Dock will not check for unsaved edits");
    }
}
