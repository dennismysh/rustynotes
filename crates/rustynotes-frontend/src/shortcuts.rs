//! Every keyboard shortcut in the app, for the page in Settings that lists
//! them. The keys are written as on a Mac, the only place the app ships. No DOM.
//!
//! Nothing here handles a key. That is done in `src-tauri/src/menu.rs`,
//! `src-tauri/src/capture.rs`, `save.rs`, `toolbar.rs`, `components/review_view.rs`, `components/history_view.rs`, `components/task_list.rs`, `components/inbox_view.rs`, `components/inbox_picker.rs`, `components/capture_window.rs`, `components/template_picker.rs`, `components/navigation/` and the `keys.rs` of each
//! editor, so change this list along with them.

pub struct Group {
    pub title: &'static str,
    /// Where these work, if the title doesn't say it.
    pub note: &'static str,
    pub shortcuts: &'static [Shortcut],
}

pub struct Shortcut {
    pub action: &'static str,
    /// Any one of these does it.
    pub keys: &'static [&'static str],
}

const fn s(action: &'static str, keys: &'static [&'static str]) -> Shortcut {
    Shortcut { action, keys }
}

/// In a group of its own, as its keys can be changed in Settings.
pub const CAPTURE: &str = "Save a thought to your notes";
pub const CAPTURE_GROUP: &str = "From any app";

pub const GROUPS: &[Group] = &[
    Group {
        title: "General",
        note: "",
        shortcuts: &[
            s("New file", &["⌘N"]),
            s("Open file", &["⌘O"]),
            s("Open folder", &["⇧⌘O"]),
            s("Save", &["⌘S"]),
            s("Copy as Markdown", &["⇧⌘C"]),
            s("Print or save as PDF", &["⌘P"]),
            s("Hide or show the outline and word count", &["⌥⌘O"]),
            s("Open or close the version history", &["⇧⌘H"]),
            s("Enter or leave focus mode", &["⇧⌘F"]),
            s("Close window", &["⇧⌘W"]),
            s("Minimize window", &["⌘M"]),
            s("Enter or leave full screen", &["⌃⌘F", "fn F"]),
            s("Hide RustyNotes", &["⌘H"]),
            s("Hide other apps", &["⌥⌘H"]),
            s("Quit", &["⌘Q"]),
            s("Show keyboard shortcuts", &["⌥⌘/"]),
        ],
    },
    Group {
        title: "Editor modes",
        note: "",
        shortcuts: &[
            s("Source", &["⌘1"]),
            s("Rich", &["⌘2"]),
            s("Split", &["⌘3"]),
            s("Preview", &["⌘4"]),
        ],
    },
    Group {
        title: "Folder window",
        note: "Not in a window that shows a single file.",
        shortcuts: &[
            s("Open today's note", &["⇧⌘D"]),
            s("New note from a template, or insert one", &["⇧⌘N"]),
            s("New tab", &["⌘T"]),
            s("Close tab, or the window with the last one", &["⌘W"]),
            s("Next or previous tab", &["⌃⇥", "⌃⇧⇥"]),
            s("Switch to another workspace, by its place in the list", &["⌃⌘1 – 9"]),
            s("Open a file in a new tab", &["⌘ click", "⌘↩"]),
            s("Open all notes of a folder in a stack", &["⌘ click", "⌘↩"]),
            s("Hide or show the AI context", &["⌥⌘A"]),
            s("Copy the notes in the AI context", &["⌥⇧⌘C"]),
            s("Hide or show the tasks in all notes", &["⌥⌘T"]),
            s("Hide or show the tasks that are due", &["⌥⇧⌘T"]),
            s("Open or close the inbox", &["⌥⌘I"]),
            s("Search notes, or run a command by its name", &["⌘K"]),
            s("Next match in your notes", &["⌘G"]),
            s("Previous match in your notes", &["⇧⌘G"]),
            s("Settings", &["⌘,"]),
            s("Hide or show the sidebar or Miller columns", &["⌘\\"]),
            s("Browse files in the sidebar", &["⇧⌘1"]),
            s("Browse files in Miller columns", &["⇧⌘2"]),
            s("Browse files in the breadcrumb", &["⇧⌘3"]),
        ],
    },
    Group {
        title: "Resizing panes",
        note: "Drag the edge between two panes, or press ⇥ until it has the keyboard.",
        shortcuts: &[
            s("Move the edge", &["←", "→", "↑", "↓"]),
            s("Smallest or largest size", &["Home", "End"]),
            s("Back to the usual size", &["↩", "double click"]),
        ],
    },
    Group {
        title: "Tasks",
        note: "While the list of tasks or its search box has the keyboard.",
        shortcuts: &[
            s("Previous or next task", &["↑", "↓"]),
            s("Tick or untick", &["Space"]),
            s("Set when it is due", &["D"]),
            s("Open the note at the task", &["↩"]),
            s("Go back to the note", &["Esc"]),
        ],
    },
    Group {
        title: "Quick capture",
        note: "In the small window that its shortcut opens.",
        shortcuts: &[
            s("Save", &["↩"]),
            s("Pick another note, a task or a new note to save to", &["⌘↩"]),
            s("Add a link to the page in the browser", &["⌘L"]),
            s("New line", &["⇧↩"]),
            s("Close, and keep what you typed", &["Esc"]),
        ],
    },
    Group {
        title: "Inbox",
        note: "While you go through what quick capture saved.",
        shortcuts: &[
            s("Add to a note", &["A"]),
            s("Add to a note as a task", &["A, then ⇧↩"]),
            s("Make it a new note", &["N"]),
            s("Turn into a task", &["T"]),
            s("Add to today's note", &["D"]),
            s("Delete", &["⌫"]),
            s("Edit in the inbox note", &["↩"]),
            s("Previous or next, without filing", &["↑", "↓"]),
            s("Undo filing", &["⌘Z"]),
            s("Back to the note", &["Esc"]),
        ],
    },
    Group {
        title: "Templates",
        note: "While you pick one.",
        shortcuts: &[
            s("New note from the template", &["↩"]),
            s("Insert the template in the open note", &["⇧↩"]),
            s("Go back, or close", &["Esc"]),
        ],
    },
    Group {
        title: "File list",
        note: "While the list or its search box has the keyboard.",
        shortcuts: &[
            s("Previous or next file", &["↑", "↓"]),
            s("First match in the next or previous file", &["⌥↓", "⌥↑"]),
            s("Open file or folder", &["↩"]),
            s("Add to the AI context, or take out", &["⌥↩"]),
            s("Go into folder", &["→"]),
            s("Go back out", &["←"]),
            s("List only commands", &["⌘K, then >"]),
            s("Close the search", &["Esc"]),
        ],
    },
    Group {
        title: "Editing",
        note: "In Source and in Rich.",
        shortcuts: &[
            s("Undo", &["⌘Z"]),
            s("Redo", &["⇧⌘Z"]),
            s("Cut", &["⌘X"]),
            s("Copy", &["⌘C"]),
            s("Paste", &["⌘V"]),
            s("Select all", &["⌘A"]),
            s("Find in the note, also in Preview", &["⌘F"]),
            s("Date for when a task is due", &["due:friday Space"]),
        ],
    },
    Group {
        title: "Reviewing changes",
        note: "While you go through what another app changed in the note.",
        shortcuts: &[
            s("Previous or next change", &["↑", "↓"]),
            s("Accept the change", &["↩"]),
            s("Reject the change", &["⌫"]),
            s("Undo accepting or rejecting", &["⌘Z"]),
            s("Back to the note", &["Esc"]),
        ],
    },
    Group {
        title: "Version history",
        note: "While you look at earlier copies of the note.",
        shortcuts: &[
            s("Previous or next copy", &["↑", "↓"]),
            s("Undo restoring", &["⌘Z"]),
            s("Back to the note", &["Esc"]),
        ],
    },
    Group {
        title: "Rich: formatting",
        note: "",
        shortcuts: &[
            s("Bold", &["⌘B"]),
            s("Italic", &["⌘I"]),
            s("Code", &["⌘E"]),
            s("Strikethrough", &["⇧⌘S"]),
            s("Heading 1 to 6", &["⌥⌘1 – 6"]),
            s("Plain paragraph", &["⌥⌘0"]),
            s("Format menu, with everything there is", &["⌘/"]),
            s("Link, or change the one at the cursor", &["⌘L"]),
            s("Code block", &["⌥⌘C"]),
            s("Quote", &["⇧⌘B"]),
            s("Numbered list", &["⇧⌘7"]),
            s("Bulleted list", &["⇧⌘8"]),
            s("Task list", &["⇧⌘9"]),
            s("Indent or outdent list item", &["Tab", "⇧Tab"]),
            s("Next or previous table cell", &["Tab", "⇧Tab"]),
            s("Add table row above or below", &["⌥⌘↑", "⌥⌘↓"]),
            s("Add table column before or after", &["⌥⌘←", "⌥⌘→"]),
            s("Delete table row", &["⇧⌘⌫"]),
            s("Delete table column", &["⌥⌘⌫"]),
            s("Move the block, item or row up or down", &["⌥↑", "⌥↓"]),
            s("Duplicate the block, item or row", &["⌥⇧↓"]),
            s("Line break in the same paragraph", &["⇧↩", "⌘↩"]),
            s("Open link", &["⌘ click"]),
        ],
    },
    Group {
        title: "Rich: as you type",
        note: "Press ⌫ right after one to get back what you typed.",
        shortcuts: &[
            s("Heading 1 to 6", &["# Space", "###### Space"]),
            s("Bulleted list", &["- Space"]),
            s("Numbered list", &["1. Space"]),
            s("Task", &["[ ] Space"]),
            s("Quote", &["> Space"]),
            s("Code block", &["``` ↩"]),
            s("Horizontal rule", &["---"]),
            s("Bold", &["**text**"]),
            s("Italic", &["*text*"]),
            s("Code", &["`text`"]),
            s("Strikethrough", &["~~text~~"]),
            s("Table", &["| a | b | ↩"]),
            s("Link", &["[text](address)"]),
            s("Link to a note", &["[[name"]),
        ],
    },
    Group {
        title: "Source: find",
        note: "",
        shortcuts: &[
            s("Find and replace", &["⌘F"]),
            s("Next match", &["⌘G", "F3"]),
            s("Previous match", &["⇧⌘G", "⇧F3"]),
            s("Close the find bar", &["Esc"]),
            s("Go to line", &["⌥⌘G"]),
        ],
    },
    Group {
        title: "Source: cursors and selection",
        note: "",
        shortcuts: &[
            s("Add next match to selection", &["⌘D"]),
            s("Select all matches of selection", &["⇧⌘L"]),
            s("Add cursor above or below", &["⌥⌘↑", "⌥⌘↓"]),
            s("Add or remove a cursor", &["⌘ click"]),
            s("Select a rectangle", &["⌥ drag"]),
            s("Back to one cursor", &["Esc"]),
            s("Select line", &["⌃L"]),
            s("Select the surrounding syntax", &["⌘I"]),
            s("Undo or redo a cursor move", &["⌘U", "⇧⌘U"]),
        ],
    },
    Group {
        title: "Source: lines",
        note: "",
        shortcuts: &[
            s("Move line up or down", &["⌥↑", "⌥↓"]),
            s("Copy line up or down", &["⌥⇧↑", "⌥⇧↓"]),
            s("New line below", &["⌘↩"]),
            s("Delete line", &["⇧⌘K"]),
            s("Outdent or indent", &["⌘[", "⌘]"]),
            s("Comment line", &["⌘/"]),
            s("Comment selection", &["⌥⇧A"]),
            s("Fold or unfold", &["⌥⌘[", "⌥⌘]"]),
            s("Fold or unfold everything", &["⌃⌥[", "⌃⌥]"]),
        ],
    },
    Group {
        title: "Source: moving and deleting",
        note: "Hold ⇧ while moving to select.",
        shortcuts: &[
            s("Previous or next word", &["⌥←", "⌥→"]),
            s("Start or end of row", &["⌘←", "⌘→"]),
            s("Start or end of line", &["⌃A", "⌃E"]),
            s("Start or end of note", &["⌘↑", "⌘↓"]),
            s("Page up or down", &["⌃↑", "⌃↓"]),
            s("Matching bracket", &["⇧⌘\\"]),
            s("Delete previous or next word", &["⌥⌫", "⌥⌦"]),
            s("Delete to start or end of row", &["⌘⌫", "⌘⌦"]),
            s("Delete to end of line", &["⌃K"]),
            s("Swap the letters around the cursor", &["⌃T"]),
            s("Split line after the cursor", &["⌃O"]),
            s("Show suggestions", &["⌃Space"]),
        ],
    },
];

/// Keys as in the list above, taken apart for the editors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    pub command: bool,
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    /// As in `KeyboardEvent::key`, with letters in lowercase.
    pub key: String,
}

impl Press {
    pub fn parse(keys: &str) -> Self {
        let mut press = Self::default();
        for c in keys.chars() {
            match c {
                '⌘' => press.command = true,
                '⌃' => press.control = true,
                '⌥' => press.option = true,
                '⇧' => press.shift = true,
                '↑' => press.key = "ArrowUp".into(),
                '↓' => press.key = "ArrowDown".into(),
                '←' => press.key = "ArrowLeft".into(),
                '→' => press.key = "ArrowRight".into(),
                '⌫' => press.key = "Backspace".into(),
                c => press.key.extend(c.to_lowercase()),
            }
        }
        press
    }
}

/// Whether every word of `query` is in what the shortcut does, where it works
/// or its keys, which can be spelled out, as in "cmd shift".
pub fn matches(title: &str, action: &str, keys: &[&str], query: &str) -> bool {
    let mut text = format!("{title} {action}");
    for keys in keys {
        text.push(' ');
        text.push_str(keys);
        text.push(' ');
        for c in keys.chars() {
            match c {
                '⌘' => text.push_str(" cmd command "),
                '⌥' => text.push_str(" option alt "),
                '⌃' => text.push_str(" ctrl control "),
                '⇧' => text.push_str(" shift "),
                '⌫' => text.push_str(" backspace delete "),
                '⌦' => text.push_str(" forward delete "),
                '↩' => text.push_str(" enter return "),
                '↑' => text.push_str(" up arrow "),
                '↓' => text.push_str(" down arrow "),
                '←' => text.push_str(" left arrow "),
                '→' => text.push_str(" right arrow "),
                _ => text.push(c),
            }
        }
    }
    let text = text.to_lowercase();
    let is_key = |word: &str| keys.iter().any(|keys| keys.to_lowercase().contains(word));
    // One letter is a key, not a part of some word.
    query.to_lowercase().split_whitespace().all(|word| if word.chars().count() == 1 { is_key(word) } else { text.contains(word) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<&'static str> {
        let all = GROUPS.iter().flat_map(|g| g.shortcuts.iter().map(move |s| (g, s)));
        all.filter(|(g, s)| matches(g.title, s.action, s.keys, query)).map(|(_, s)| s.action).collect()
    }

    const SEARCH: &str = "Search notes, or run a command by its name";

    #[test]
    fn finds_by_action_and_by_keys() {
        assert_eq!(found("search NOTES"), [SEARCH]);
        assert_eq!(found("⌘K"), [SEARCH, "List only commands", "Delete line"]);
        assert_eq!(found("cmd shift k"), ["Delete line"]);
        assert_eq!(found("rich quote"), ["Quote", "Quote"]);
        assert!(found("zzz").is_empty());
        assert_eq!(found(" ").len(), GROUPS.iter().map(|g| g.shortcuts.len()).sum::<usize>());
    }

    #[test]
    fn takes_keys_apart() {
        let row = Press { command: true, option: true, key: "ArrowUp".into(), ..Press::default() };
        assert_eq!(Press::parse("⌥⌘↑"), row);
        assert_eq!(Press::parse("⇧⌘K"), Press { command: true, shift: true, key: "k".into(), ..Press::default() });
    }

    #[test]
    fn modifiers_are_in_the_order_of_mac_menus() {
        for keys in GROUPS.iter().flat_map(|g| g.shortcuts).flat_map(|s| s.keys) {
            let order: Vec<_> = keys.chars().filter_map(|c| "⌃⌥⇧⌘".find(c)).collect();
            assert!(order.is_sorted(), "{keys}");
        }
    }
}
