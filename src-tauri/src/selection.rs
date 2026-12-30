//! Reading what is selected in the app in front, for quick capture on a Mac.
//!
//! macOS lets an app do that once the person allows it under Accessibility.
//! Most apps then say what text is selected. Of the others, and for anything but
//! text, we choose Copy in their menu, read what that copied, and put back what
//! was on the clipboard.
//!
//! Asking another app takes as long as that app needs to answer, so `grab` runs
//! off the main thread. The clipboard is only for the main thread.

use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSWorkspace};
use objc2_application_services::{AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use rustynotes_common::clip::{as_address, is_picture, Clip, Grabbed, Link};
use tauri::AppHandle;

use crate::{capture, capture_files};

/// How long another app may take to answer, in seconds.
const ANSWER: f32 = 0.25;
/// And to copy.
const COPY: Duration = Duration::from_millis(400);
/// And to look for a web page in a window.
const SEARCH: Duration = Duration::from_millis(200);
const MAX_PICTURES: usize = 10;

pub fn is_allowed() -> bool {
    // SAFETY: always sound to call.
    unsafe { AXIsProcessTrusted() }
}

/// Have macOS show its question, which leads to System Settings.
pub fn ask() {
    let key = CFString::from_static_str("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_slices(&[&*key], &[CFBoolean::new(true)]);
    // SAFETY: the dictionary holds what this option is documented to.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
}

/// Run `f` on the main thread, and wait for what it returns.
fn on_main<T: Send + 'static>(app: &AppHandle, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (send, receive) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(autoreleasepool(|_| f()));
    })
    .ok()?;
    receive.recv().ok()
}

/// What is selected in the app in front. Not on the main thread.
pub fn grab(app: &AppHandle) -> Grabbed {
    let front = on_main(app, || {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some((front.processIdentifier(), front.localizedName().map(|name| name.to_string()).unwrap_or_default()))
    });
    let Some((pid, name)) = front.flatten().filter(|(pid, _)| *pid != std::process::id() as i32) else { return Grabbed::default() };
    // SAFETY: any number is fine here.
    let front = Element(unsafe { AXUIElement::new_application(pid) });
    front.be_quick();

    let focused = front.element("AXFocusedUIElement");
    let page = page(&front, focused.as_ref(), &name);
    if let Some(focused) = &focused {
        if focused.text("AXSubrole").as_deref() == Some("AXSecureTextField") {
            return Grabbed::default();
        }
        if let Some(text) = focused.text("AXSelectedText") {
            if !text.trim().is_empty() && !text.contains('\u{fffc}') {
                return Grabbed { clips: vec![Clip { text, link: page, ..Default::default() }], page: None };
            }
            let is_text = ["AXTextField", "AXTextArea", "AXComboBox", "AXWebArea"].map(Some).contains(&focused.text("AXRole").as_deref());
            if text.is_empty() && is_text {
                return Grabbed { clips: Vec::new(), page };
            }
        }
    }
    let mut clips = copy(app, &front, page.clone());
    // An app can be slow to answer the first time.
    let page = page.or_else(|| self::page(&front, front.element("AXFocusedUIElement").as_ref(), &name));
    clips.iter_mut().for_each(|clip| add_page(clip, page.as_ref()));
    let page = page.filter(|_| clips.is_empty());
    Grabbed { clips, page }
}

/// Say which page `clip` is from, unless that is known.
fn add_page(clip: &mut Clip, page: Option<&Link>) {
    let Some(page) = page else { return };
    match &mut clip.link {
        Some(link) if link.address == page.address && link.title.is_empty() => link.title = page.title.clone(),
        None => clip.link = Some(page.clone()),
        _ => {}
    }
}

/// The page that is open in a browser.
fn page(app: &Element, focused: Option<&Element>, name: &str) -> Option<Link> {
    let window = app.element("AXFocusedWindow")?;
    let (mut address, mut title) = (None, None);
    // Safari may not say what has the focus.
    let is_in_page = focused.is_some_and(|focused| focused.text("AXRole").as_deref() != Some("AXWindow"));
    let mut at = if is_in_page { focused.map(|focused| Element(focused.0.clone())) } else { window.find("AXWebArea") };
    // The outermost page: there can be others in it.
    for _ in 0..60 {
        let Some(element) = at else { break };
        if element.text("AXRole").as_deref() == Some("AXWebArea") {
            address = element.address("AXURL").or(address);
            let own = ["AXTitle", "AXDescription"].into_iter().filter_map(|name| element.text(name));
            title = own.into_iter().find(|title| !title.trim().is_empty()).or(title);
        }
        at = element.element("AXParent");
    }
    let address = address.or_else(|| window.text("AXDocument")).filter(|address| Link::is_web(address))?;
    let title = title.or_else(|| window.text("AXTitle")).unwrap_or_default();
    // Some browsers put their own name behind it.
    let title = title.rsplit_once(&format!(" - {name}")).map_or(title.as_str(), |(title, _)| title);
    Some(Link { address, title: title.trim().to_owned() })
}

// ---- Other apps ----

/// Something on screen in another app.
struct Element(CFRetained<AXUIElement>);

impl Element {
    fn be_quick(&self) {
        // SAFETY: always sound to call.
        unsafe { self.0.set_messaging_timeout(ANSWER) };
    }

    fn get(&self, name: &'static str) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: `value` can be written to.
        let error = unsafe { self.0.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut value)) };
        if error != AXError::Success {
            return None;
        }
        // SAFETY: a value that was copied is ours to release.
        NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) })
    }

    fn text(&self, name: &'static str) -> Option<String> {
        Some(self.get(name)?.downcast_ref::<CFString>()?.to_string())
    }

    fn address(&self, name: &'static str) -> Option<String> {
        let value = self.get(name)?;
        let address = value.downcast_ref::<CFURL>()?.string();
        Some(address.to_string())
    }

    fn number(&self, name: &'static str) -> Option<i64> {
        self.get(name)?.downcast_ref::<CFNumber>()?.as_i64()
    }

    fn element(&self, name: &'static str) -> Option<Self> {
        let element = Self(self.get(name)?.downcast::<AXUIElement>().ok()?);
        element.be_quick();
        Some(element)
    }

    /// The first one in it with this role.
    fn find(&self, role: &str) -> Option<Self> {
        let start = Instant::now();
        let mut level = self.children();
        while !level.is_empty() && start.elapsed() < SEARCH {
            if let Some(at) = level.iter().position(|element| element.text("AXRole").as_deref() == Some(role)) {
                return Some(level.swap_remove(at));
            }
            level = level.iter().take_while(|_| start.elapsed() < SEARCH).flat_map(Self::children).collect();
        }
        None
    }

    fn children(&self) -> Vec<Self> {
        let Some(children) = self.get("AXChildren").and_then(|children| children.downcast::<CFArray>().ok()) else { return Vec::new() };
        // SAFETY: everything in a CFArray of children is an object.
        let children: CFRetained<CFArray<CFType>> = unsafe { CFRetained::cast_unchecked(children) };
        let children = children.iter().filter_map(|child| child.downcast::<AXUIElement>().ok().map(Self));
        children.inspect(Self::be_quick).collect()
    }
}

/// Copy in the menu of an app, by its key, as its name depends on the language.
fn copy_item(app: &Element) -> Option<Element> {
    // The first two are of macOS and the app itself.
    let menus = app.element("AXMenuBar")?.children().into_iter().skip(2);
    // With ⌘ and nothing else.
    let is_copy = |item: &Element| {
        item.text("AXMenuItemCmdChar").as_deref() == Some("C") && item.number("AXMenuItemCmdModifiers") == Some(0)
    };
    menus.take(5).flat_map(|menu| menu.children()).flat_map(|menu| menu.children()).find(is_copy)
}

/// What Copy gives. The clipboard stays as it is.
fn copy(app: &AppHandle, front: &Element, page: Option<Link>) -> Vec<Clip> {
    let Some(item) = copy_item(front) else { return Vec::new() };
    if item.get("AXEnabled").is_some_and(|is_enabled| is_enabled.downcast_ref::<CFBoolean>().is_some_and(|on| !on.as_bool())) {
        return Vec::new();
    }
    let Some((before, old)) = on_main(app, || {
        let clipboard = NSPasteboard::generalPasteboard();
        (clipboard.changeCount(), Contents::of(&clipboard))
    }) else {
        return Vec::new();
    };
    // SAFETY: always sound to call. Slow apps answer after they are done, or not.
    unsafe { item.0.perform_action(&CFString::from_static_str("AXPress")) };
    let start = Instant::now();
    let count = || on_main(app, || {
        let clipboard = NSPasteboard::generalPasteboard();
        (clipboard.changeCount(), clipboard.types().is_some_and(|types| !types.is_empty()))
    });
    loop {
        match count() {
            Some((now, has_some)) if now != before && has_some => break,
            _ if start.elapsed() > COPY => return Vec::new(),
            _ => sleep(Duration::from_millis(10)),
        }
    }
    // It can be written in several steps.
    sleep(Duration::from_millis(30));
    let read = on_main(app, move || {
        let clipboard = NSPasteboard::generalPasteboard();
        let clips = read(&clipboard, page);
        old.put(&clipboard);
        clips
    });
    read.unwrap_or_default()
}

/// Everything on the clipboard.
struct Contents(Vec<Vec<(String, Vec<u8>)>>);

impl Contents {
    fn of(clipboard: &NSPasteboard) -> Self {
        let data = |item: Retained<NSPasteboardItem>| {
            let types = item.types();
            types.iter().filter_map(|kind| Some((kind.to_string(), item.dataForType(&kind)?.to_vec()))).collect()
        };
        Self(clipboard.pasteboardItems().map(|items| items.iter().map(data).collect()).unwrap_or_default())
    }

    fn put(self, clipboard: &NSPasteboard) {
        clipboard.clearContents();
        let items = self.0.into_iter().map(|data| {
            let item = NSPasteboardItem::new();
            for (kind, data) in data {
                item.setData_forType(&objc2_foundation::NSData::with_bytes(&data), &NSString::from_str(&kind));
            }
            ProtocolObject::from_retained(item)
        });
        let items: Vec<_> = items.collect();
        if !items.is_empty() {
            clipboard.writeObjects(&NSArray::from_retained_slice(&items));
        }
    }
}

// ---- Clipboards ----

const EMPTY_SELECTION: &str = "\"isFromEmptySelection\":true";

/// Chromium keeps what a page adds to the clipboard as UTF-16.
fn is_empty_selection(data: &[u8]) -> bool {
    EMPTY_SELECTION.encode_utf16().flat_map(u16::to_le_bytes).eq(data.iter().copied())
}

/// What was copied, from a clipboard of any kind. `page` is where, if that is
/// known. Call on the main thread.
pub fn read(clipboard: &NSPasteboard, page: Option<Link>) -> Vec<Clip> {
    let text_of = |kind: &str| clipboard.stringForType(&NSString::from_str(kind)).map(|text| text.to_string());
    let data_of = |kind: &str| clipboard.dataForType(&NSString::from_str(kind)).map(|data| data.to_vec());
    // Password managers mark what they copy.
    let has = |kind: &str| clipboard.types().is_some_and(|types| types.iter().any(|found| found.to_string() == kind));
    if has("org.nspasteboard.ConcealedType") {
        return Vec::new();
    }
    // VS Code copies the line when nothing is selected.
    if data_of("org.chromium.web-custom-data").is_some_and(|data| data.windows(EMPTY_SELECTION.len() * 2).any(is_empty_selection)) {
        return Vec::new();
    }

    let items = clipboard.pasteboardItems();
    let files = items.iter().flat_map(|items| items.iter()).filter_map(|item| {
        let address = item.stringForType(&NSString::from_str("public.file-url"))?;
        objc2_foundation::NSURL::URLWithString(&address)?.path().map(|path| PathBuf::from(path.to_string()))
    });
    let pictures: Vec<Clip> = files.take(MAX_PICTURES).filter_map(|path| capture::picture_clip(&path)).collect();
    if !pictures.is_empty() {
        return pictures;
    }

    let text = text_of("public.utf8-plain-text").unwrap_or_default();
    let from = text_of("org.chromium.source-url").or_else(|| data_of("com.apple.webarchive").and_then(|archive| archive_address(&archive)));
    let from = from.filter(|address| Link::is_web(address));
    let link = match (page, from) {
        (Some(page), Some(from)) if page.address != from => Some(Link { address: from, title: page.title }),
        (None, Some(from)) => Some(Link { address: from, title: String::new() }),
        (page, _) => page,
    };
    if is_picture(&text, &text_of("public.html").unwrap_or_default(), "") {
        if let Some((extension, bytes)) = picture_data(data_of) {
            let picture = capture_files::draft("", extension, &bytes).inspect_err(|e| eprintln!("quick capture: {e}")).ok();
            return picture.map(|picture| Clip { picture: Some(picture), link, ..Default::default() }).into_iter().collect();
        }
    }
    // A link that was copied, with what it says.
    let address = text_of("public.url").filter(|address| Link::is_web(address));
    if let Some(address) = address.or_else(|| as_address(&text).map(str::to_owned)) {
        let own = as_address(&text).is_none().then(|| text.clone()).unwrap_or_default();
        let title = text_of("public.url-name").unwrap_or(own);
        return vec![Clip { link: Some(Link { address, title }), ..Default::default() }];
    }
    if text.trim().is_empty() {
        return Vec::new();
    }
    vec![Clip { text, link, ..Default::default() }]
}

fn picture_data(data_of: impl Fn(&str) -> Option<Vec<u8>>) -> Option<(&'static str, Vec<u8>)> {
    let files = [("com.compuserve.gif", "gif"), ("public.png", "png"), ("public.jpeg", "jpg")];
    let file = files.into_iter().find_map(|(kind, extension)| Some((extension, data_of(kind)?)));
    file.or_else(|| Some(("png", to_png(&data_of("public.tiff")?)?)))
}

fn to_png(picture: &[u8]) -> Option<Vec<u8>> {
    let picture = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &objc2_foundation::NSData::with_bytes(picture))?;
    // SAFETY: there are no properties that could be wrong.
    let png = unsafe { picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    png.map(|png| png.to_vec())
}

/// The page that something copied in Safari is from.
fn archive_address(archive: &[u8]) -> Option<String> {
    let archive: plist::Value = plist::from_bytes(archive).ok()?;
    let main = archive.as_dictionary()?.get("WebMainResource")?.as_dictionary()?;
    Some(main.get("WebResourceURL")?.as_string()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(data: &[(&str, &[u8])]) -> Vec<Clip> {
        let clipboard = NSPasteboard::pasteboardWithUniqueName();
        Contents(vec![data.iter().map(|(kind, data)| (kind.to_string(), data.to_vec())).collect()]).put(&clipboard);
        assert_eq!(Contents::of(&clipboard).0[0].len(), data.len(), "{data:?}");
        read(&clipboard, None)
    }

    const TEXT: &str = "public.utf8-plain-text";

    #[test]
    fn reads_text_and_where_it_is_from() {
        let clips = copied(&[(TEXT, b"Hi"), ("org.chromium.source-url", b"https://x.org/a")]);
        assert_eq!((clips[0].text.as_str(), clips[0].link.as_ref().unwrap().address.as_str()), ("Hi", "https://x.org/a"));
        assert!(copied(&[(TEXT, b"secret"), ("org.nspasteboard.ConcealedType", b"1")]).is_empty());
        let custom = |data: &str| [0; 5].into_iter().chain(data.encode_utf16().flat_map(u16::to_le_bytes)).collect::<Vec<_>>();
        let vs_code = |data| copied(&[(TEXT, b"line\n"), ("org.chromium.web-custom-data", &custom(data))]).len();
        assert_eq!(vs_code(r#"vscode-editor-data{"isFromEmptySelection":true}"#), 0);
        assert_eq!(vs_code(r#"vscode-editor-data{"isFromEmptySelection":false}"#), 1);
    }

    #[test]
    fn reads_links() {
        let link = |data| copied(data)[0].link.clone().map(|link| (link.address, link.title)).unwrap();
        assert_eq!(link(&[(TEXT, b"https://x.org/a")]), ("https://x.org/a".into(), String::new()));
        assert_eq!(link(&[("public.url", b"https://x.org/a"), ("public.url-name", b"A")]), ("https://x.org/a".into(), "A".into()));
    }

    #[test]
    fn a_tiff_becomes_a_png() {
        // One grey pixel.
        let mut tiff = b"MM\0*\0\0\0\x0a\x80\0\0\x08".to_vec();
        for (tag, kind, count, value) in [(256, 3, 1, 1), (257, 3, 1, 1), (258, 3, 1, 8), (259, 3, 1, 1), (262, 3, 1, 1), (273, 4, 1, 8), (278, 3, 1, 1), (279, 4, 1, 1u32)] {
            tiff.extend([tag as u16, kind as u16].iter().flat_map(|n| n.to_be_bytes()));
            tiff.extend(u32::to_be_bytes(count));
            tiff.extend(if kind == 3 { value << 16 } else { value }.to_be_bytes());
        }
        tiff.extend([0; 4]);
        let clips = copied(&[("public.tiff", &tiff)]);
        let path = &clips[0].picture.as_ref().unwrap().path;
        assert!(path.ends_with(".png") && std::fs::read(path).unwrap().starts_with(b"\x89PNG"));
    }
}
