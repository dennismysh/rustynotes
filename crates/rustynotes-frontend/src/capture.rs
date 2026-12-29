//! Writing the keys and the note of quick capture, for its window and its
//! settings. No DOM.

/// A key by its `code` in key events, as people know it.
fn key_name(code: &str) -> Option<String> {
    if let Some(name) = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")) {
        return Some(name.to_owned());
    }
    if code.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=20).contains(&n)) {
        return Some(code.to_owned());
    }
    let name = match code {
        "Space" => "Space",
        "Enter" => "↩",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Backquote" => "`",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        _ => return None,
    };
    Some(name.to_owned())
}

/// The shortcut in the config, as Mac menus show it.
pub fn symbols(shortcut: &str) -> String {
    let symbol = |part: &str| match part {
        "Ctrl" => "⌃".to_owned(),
        "Alt" => "⌥".to_owned(),
        "Shift" => "⇧".to_owned(),
        "Cmd" => "⌘".to_owned(),
        code => key_name(code).unwrap_or_else(|| code.to_owned()),
    };
    shortcut.split('+').map(symbol).collect()
}

#[derive(Clone, Copy, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

/// The shortcut that was pressed, as the config has it. An error says why it
/// can't work in every app.
pub fn shortcut(held: Modifiers, code: &str) -> Result<String, &'static str> {
    if key_name(code).is_none() {
        return Err("This key can't be used");
    }
    let names = [(held.ctrl, "Ctrl"), (held.alt, "Alt"), (held.shift, "Shift"), (held.cmd, "Cmd")];
    let mut parts: Vec<_> = names.iter().filter(|(held, _)| *held).map(|(_, name)| *name).collect();
    // Or it would take away what other apps and typing use, such as ⌘C or ⇧A.
    let is_function_key = code.starts_with('F');
    let is_space = code == "Space" && parts != ["Shift"];
    if parts.len() < 2 && !is_function_key && !(is_space && !parts.is_empty()) {
        return Err("Hold at least two of ⌃ ⌥ ⇧ ⌘");
    }
    parts.push(code);
    Ok(parts.join("+"))
}

/// The last two parts of a path, to tell where a note is.
pub fn short_path(path: &str) -> String {
    let parts: Vec<_> = path.rsplit('/').take(2).filter(|part| !part.is_empty()).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_show_as_in_mac_menus() {
        assert_eq!(symbols(&rustynotes_common::default_capture_shortcut()), "⌃⌥⌘N");
        assert_eq!(symbols("Alt+Space"), "⌥Space");
    }

    #[test]
    fn keys_that_other_apps_need_are_refused() {
        let none = Modifiers::default();
        let cmd = Modifiers { cmd: true, ..none };
        let alt = Modifiers { alt: true, ..none };
        let shift = Modifiers { shift: true, ..none };
        assert!(shortcut(cmd, "KeyC").is_err());
        assert!(shortcut(shift, "Space").is_err());
        assert!(shortcut(none, "Space").is_err());
        assert!(shortcut(cmd, "Unidentified").is_err());
        assert_eq!(shortcut(alt, "Space").unwrap(), "Alt+Space");
        assert_eq!(shortcut(none, "F5").unwrap(), "F5");
        assert_eq!(shortcut(Modifiers { cmd: true, ctrl: true, alt: true, ..none }, "KeyN").unwrap(), rustynotes_common::default_capture_shortcut());
    }

    #[test]
    fn a_path_is_shortened_to_the_folder_and_note() {
        assert_eq!(short_path("/Users/me/Notes/Inbox.md"), "Notes / Inbox.md");
        assert_eq!(short_path("/Inbox.md"), "Inbox.md");
    }
}
