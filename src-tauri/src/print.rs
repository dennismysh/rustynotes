//! The Mac's print dialog, which also saves as PDF.

use tauri::WebviewWindow;

/// Tauri can print too, but only without margins.
#[cfg(target_os = "macos")]
pub fn print(window: &WebviewWindow, title: String) -> tauri::Result<()> {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{class, msg_send};

    /// In points: three quarters of an inch.
    const MARGIN: f64 = 54.0;

    let title = std::ffi::CString::new(title.replace('\0', "")).unwrap_or_default();
    window.with_webview(move |webview| {
        // SAFETY: runs on the main thread, with a WKWebView and the NSWindow
        // that it is in. Margins are CGFloat, which is f64 on every Mac.
        unsafe {
            let view: *mut AnyObject = webview.inner().cast();
            let window: *mut AnyObject = webview.ns_window().cast();
            let shared: Retained<AnyObject> = msg_send![class!(NSPrintInfo), sharedPrintInfo];
            // A copy, so that these margins don't stay for the whole app.
            let info: Retained<AnyObject> = msg_send![&*shared, copy];
            let _: () = msg_send![&*info, setTopMargin: MARGIN];
            let _: () = msg_send![&*info, setRightMargin: MARGIN];
            let _: () = msg_send![&*info, setBottomMargin: MARGIN];
            let _: () = msg_send![&*info, setLeftMargin: MARGIN];
            let operation: Retained<AnyObject> = msg_send![view, printOperationWithPrintInfo: &*info];
            let title: Retained<AnyObject> = msg_send![class!(NSString), stringWithUTF8String: title.as_ptr()];
            let _: () = msg_send![&*operation, setJobTitle: &*title];
            let _: () = msg_send![&*operation, setCanSpawnSeparateThread: true];
            let _: () = msg_send![
                &*operation,
                runOperationModalForWindow: window,
                delegate: std::ptr::null_mut::<AnyObject>(),
                didRunSelector: None::<Sel>,
                contextInfo: std::ptr::null_mut::<std::ffi::c_void>(),
            ];
        }
    })
}

#[cfg(not(target_os = "macos"))]
pub fn print(window: &WebviewWindow, _title: String) -> tauri::Result<()> {
    window.print()
}
