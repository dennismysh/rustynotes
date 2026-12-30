//! The panel that shows quick capture on a Mac.
//!
//! An ordinary window can only have the keyboard when its app is in front, and
//! bringing the app to the front would bring its other windows along, and leave
//! an app that is full screen. A panel that is "nonactivating" can take the
//! keyboard while the other app stays in front. macOS only heeds that when the
//! panel is created with it, which Tauri can't do. So we create the panel, and
//! move the page there from a window of Tauri's that is never shown.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSFloatingWindowLevel, NSPanel, NSScreen, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tauri::WebviewWindow;

use crate::capture::{HEIGHT, WIDTH};

thread_local! {
    /// Only there on the main thread.
    static PANEL: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
}

fn panel() -> Option<Retained<NSPanel>> {
    PANEL.with_borrow(Clone::clone)
}

/// Call on the main thread, as for the ones below.
pub fn show(window: &WebviewWindow) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = match panel() {
        Some(panel) => panel,
        None => match create(window, mtm) {
            Some(panel) => PANEL.with_borrow_mut(|slot| slot.insert(panel).clone()),
            None => return,
        },
    };
    if !panel.isVisible() {
        place(&panel, mtm);
    }
    panel.orderFrontRegardless();
    panel.makeKeyWindow();
}

pub fn hide() {
    if let Some(panel) = panel() {
        panel.orderOut(None);
    }
}

/// Let the app that was in front have the keyboard, when there is nothing of
/// ours to see. Making the page took it away.
pub fn give_way() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).deactivate();
    }
}

pub fn is_focused() -> bool {
    panel().is_some_and(|panel| panel.isVisible() && panel.isKeyWindow())
}

fn create(window: &WebviewWindow, mtm: MainThreadMarker) -> Option<Retained<NSPanel>> {
    let window: *mut NSWindow = window.ns_window().ok()?.cast();
    // SAFETY: Tauri's window exists as long as the app, because closing it only
    // hides the panel, and this is the main thread.
    let window = unsafe { window.as_ref() }?;
    let page = window.contentView()?;
    let keyboard = window.firstResponder();

    let size = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT));
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        size,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: we keep a reference to it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    panel.setTitlebarAppearsTransparent(true);
    panel.setHidesOnDeactivate(false);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setContentView(Some(&page));
    panel.makeFirstResponder(keyboard.as_deref());
    Some(panel)
}

/// In the middle of the screen that is in use, a bit above its centre.
fn place(panel: &NSPanel, mtm: MainThreadMarker) {
    let Some(screen) = NSScreen::mainScreen(mtm) else { return panel.center() };
    let (screen, size) = (screen.visibleFrame(), panel.frame().size);
    panel.setFrameOrigin(NSPoint::new(
        screen.origin.x + (screen.size.width - size.width) / 2.0,
        screen.origin.y + (screen.size.height - size.height) * 0.7,
    ));
}
