# RustyNotes

A local-first markdown editor for the Mac, written in Rust from the file watcher to the text cursor.

No cloud. No accounts. Your files, your machine.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/split-dark.png">
  <img alt="A note in Split mode: folders on the left, markdown source in the middle, and the formatted note with an equation and a table on the right" src="docs/images/split-light.png">
</picture>

## Install

Download the DMG from the [latest release](https://github.com/dennismysh/rustynotes/releases/latest) and drag the app to Applications. It is signed and notarized, and runs on both Apple silicon and Intel Macs.

RustyNotes updates itself from GitHub Releases. You can turn that off in Settings.

## Features

- **Four editor modes:** Source, Rich (edit the formatted note in place), Split and Preview
- **Source editor:** folding, multiple cursors, find and replace, wrapped lines
- **Rich editor:** markdown turns into formatting as you type, and blocks you don't edit are saved exactly as they were
- **Rendering:** tables, task lists, footnotes, alerts, LaTeX math, highlighted code and Mermaid diagrams, drawn in the colours of your theme
- **Several folders at once:** keep Work and Personal side by side. Search, tasks and note links cover them all, and you can hide a folder until you need it
- **Three ways to browse:** sidebar tree, Miller columns or breadcrumb. Hide the panel when you only want the note
- **Start page:** with no note open, today's note, a new note, your captures and the notes you had open last are one click away
- **Side panel:** the outline, your tasks, the AI context and earlier versions share one panel on the right
- **Panes your size:** drag the edge between any two panes to resize them, and double-click it to go back
- **Format menu:** everything Rich can do is in one place, behind the Aa button, Cmd+/ and the Format menu of the menu bar: headings, lists, alerts, links, pictures, tables, code, equations, diagrams, footnotes, and moving or copying a block. On a phone it is a bar under the note
- **Tables:** add one from the Format menu, or type `| a | b |` and press Enter. Add, delete and align columns and rows in Rich, from the button beside the row or the keyboard
- **Drawn as you write:** equations, diagrams, pictures and links to notes show in Rich as they will look. Put the cursor in one to see and edit its markdown
- **Pictures:** paste or drop one on a note. It is saved next to the note, and linked to
- **Links between notes:** type `[[` for a list of notes to link to, click a link to open the note, and see which notes link to the open one
- **Finding text:** in every mode, with replacing in Source
- **Focus mode:** only the note on screen, dimmed but for the paragraph you are in
- **Outline:** a panel with the note's headings to jump to, its word count and reading time. Select some text to count only that
- **Tabs:** Cmd+click or right-click a file to open it in a new one. Edits you haven't saved stay in their tab, and the tabs are there again next time
- **Workspaces:** keep a set of folders and tabs for each thing you work on, and switch with Ctrl+Cmd+1 to 9, from Cmd+K, or from the menu below the file list. Each comes back as you left it, unsaved edits included. Start one with New Workspace in that menu
- **Tab stacks:** Cmd+click or right-click a folder to open all its notes as a stack, or drop a tab on another to stack them. Click a stack's name to fold it, double-click to rename it
- **Search:** Cmd+K opens a search box over the window. It finds notes by name and by what they say, and opens them at the match
- **Commands:** Cmd+K also runs any action by its name, such as "export word" or "dark". Type `>` first to see only the commands
- **Quick capture:** press Ctrl+Option+Cmd+N in any app, type a thought and press Enter. It goes at the end of `Inbox.md`, or another note you choose, with the date and time. You can change the keys in Settings
- **Capture text, links and pictures:** what you have selected in the other app comes along: text with a link to its web page, a picture, or a picture file. macOS asks you to allow this once under Accessibility. Without it, use Services > Capture in RustyNotes in the other app's menu, or paste. Cmd+Enter saves to another note, a new one or your tasks instead of the inbox, and RustyNotes can open at login so the shortcut always works
- **Inbox:** Cmd+Option+I goes through what you captured, one at a time, with a key to file each: A adds it to a note, N makes it a new note, T turns it into a task, D adds it to today's note and Delete deletes it. Cmd+Z puts it back
- **Daily notes:** Cmd+Shift+D opens today's note, named after the date in a `Daily` folder, and makes it if it isn't there. Quick capture can save there instead of the inbox, under the time
- **Templates:** every note in the `Templates` folder is one. Cmd+Shift+N starts a new note from it, or inserts it in the open one, with `{{title}}`, `{{date}}`, `{{time}}`, `{{yesterday}}` and `{{tomorrow}}` filled in. `{{date:dddd, MMMM D}}` sets how a date is written, and `Templates/Daily.md` is what daily notes start with
- **Themes:** dark, light or following the system, with eight accent colours or your own, each tuned for light and dark, and your choice of font and line height
- **Reviewing AI edits:** when Claude Code or any other app changes a note, also while RustyNotes is closed, see what changed in red and green, and accept or reject each change. Your unsaved edits are kept
- **Version history:** go back to an earlier copy of any note, or bring back just one part of it. Copies are made as notes change, also by other apps, and stay on your Mac
- **Saving your way:** with Cmd+S, after a delay, or when the window loses focus. If another app changed the file, RustyNotes asks before overwriting it
- **Tasks:** Cmd+Option+T lists every unticked box in all your notes. Tick one off there, or click it to open the note at that line
- **Due dates:** end a task with a day, such as `due:friday` or `due:3d`, and it becomes the date, as in `due:2027-01-08`. Cmd+Option+Shift+T shows what is due today and what is overdue, from all your notes. Press D on a task in the list to give it another day. Dates written by Obsidian's Tasks and Dataview plugins (`📅 2027-01-08`, `[due:: 2027-01-08]`) work too
- **AI context:** pick notes or whole folders in the file list, add the notes they link to, see how many tokens they take, and copy them all at once for an AI chat
- **Connect Claude to your notes:** in Settings > Claude, choose the folders Claude can search and read, and connect the Claude app or Claude Code. It can add to your inbox, marked as from Claude, and you file what it adds. It can't change or delete your notes. macOS may ask whether Claude can open the folder, as the Claude app starts the connection
- **Copying for AI chats and other apps:** as Markdown, with the notes it links to, formatted for Mail and Word, or just the file path. Each code block has its own copy button
- **Export and print:** a Word document with real equations, tables and footnotes, a single HTML file with its images built in, or print and save as PDF
- **Safe to open:** scripts in a note never run
- **Picks up where you left off:** window size, position, folders and tabs

Settings are kept in `~/Library/Application Support/rustynotes/config.json`, with the workspaces in `workspaces.json` and earlier copies of notes as text files in the `history` folder next to it. Copies thin out as they get older: one a minute for the last hour, then one every ten minutes for a day, one an hour for a week, one a day for a year, and one a week after that.

## Keyboard shortcuts

These are the main ones. The app lists them all under **Help > Keyboard Shortcuts** (Cmd+Option+/).

| Keys | Action |
|------|--------|
| Ctrl+Option+Cmd+N | Save a thought to your notes, from any app |
| Cmd+1 / 2 / 3 / 4 | Source / Rich / Split / Preview |
| Cmd+Shift+1 / 2 / 3 | Sidebar / Miller columns / breadcrumb |
| Cmd+\\ | Hide / show the sidebar or Miller columns |
| Cmd+Option+O | Hide / show the outline and word count |
| Cmd+Option+A | Hide / show the AI context |
| Cmd+Option+Shift+C | Copy the notes in the AI context |
| Cmd+Option+T | Hide / show the tasks in all your notes |
| Cmd+Option+Shift+T | Hide / show the tasks that are due |
| Cmd+Option+I | Open / close the inbox |
| Cmd+Shift+D | Open today's note |
| Cmd+Shift+N | New note from a template, or insert one |
| Cmd+Shift+H | Open / close the version history |
| Cmd+F | Find in the note |
| Cmd+Shift+F | Enter / leave focus mode |
| Cmd+N | New file |
| Cmd+O | Open file |
| Cmd+Shift+O | Open folder |
| Cmd+S | Save |
| Cmd+K | Search the names and text of your notes, or run a command by its name |
| Cmd+G / Cmd+Shift+G | Next / previous match |
| Cmd+Shift+C | Copy the selection or note as Markdown |
| Cmd+P | Print or save as PDF |
| Cmd+, | Settings |
| Ctrl+Cmd+F | Full screen |
| Cmd+T / Cmd+W | New tab / close tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+Cmd+1 to 9 | Switch to another workspace |

In Source:

| Keys | Action |
|------|--------|
| Cmd+F | Find and replace |
| Cmd+D | Add the next match to the selection |
| Cmd+Option+Up / Down | Add a cursor above / below |
| Cmd+Option+[ / ] | Fold / unfold |
| Cmd+Option+G | Go to line |

In Rich:

| Keys | Action |
|------|--------|
| Cmd+/ | Format menu, with everything there is |
| Cmd+B / I / E | Bold / italic / code |
| Cmd+L | Add, change or remove a link |
| Cmd+Option+1 to 6 | Heading |
| Cmd+Shift+7 / 8 / 9 | Numbered / bulleted / task list |
| Option+Up / Down | Move the block, list item or table row |
| Option+Shift+Down | Duplicate it |
| Cmd+Option+arrows | Add a table row or column on that side |
| Cmd+Shift+Delete / Cmd+Option+Delete | Delete the table row / column |

## Architecture

```
Tauri 2 (Rust)              Leptos (Rust/WASM)
+-----------------+         +------------------+
| File I/O        |  IPC    | App state        |
| Markdown parser |<------->| Reactive signals |
| Math (MathML)   |         | Components       |
| Diagrams (SVG)  |         |                  |
| Syntax highlight|         | Source editor    |
| Config system   |         | Rich editor      |
| File watcher    |         | Theme engine     |
+-----------------+         +------------------+
```

The app is built with [Tauri 2](https://v2.tauri.app/) and [Leptos](https://leptos.dev/). The backend handles markdown parsing, code highlighting, math, diagrams and files. The frontend is Rust compiled to WebAssembly, and both editors are our own. There is no hand-written JavaScript and nothing to install from npm.

## Building from source

You need:

- [Rust](https://rustup.rs/) (stable)
- `wasm32-unknown-unknown` target: `rustup target add wasm32-unknown-unknown`
- [Trunk](https://trunkrs.dev/): `cargo install trunk`
- [Tauri CLI](https://v2.tauri.app/): `cargo install tauri-cli`

```bash
# Run in development mode
cargo tauri dev

# Build for production
cargo tauri build
```

The production build is written to `target/release/bundle/`.

### Android

An early version runs on Android 7 and later. It keeps its notes in a folder of its own on the phone and doesn't sync them. Other apps can share text, links and pictures to its inbox. With the Android SDK and NDK installed, and `NDK_HOME` pointing at the NDK:

```bash
rustup target add aarch64-linux-android
cargo tauri android build --apk --target aarch64
```

Without a key of your own in `src-tauri/gen/android/key.properties`, the app is signed with a test key and installs as "RustyNotes Test".

The editors and frontend can be tested on any system. The backend tests run on a Mac:

```bash
cargo test -p rustynotes-editor -p rustynotes-rich -p rustynotes-frontend
cargo test -p rustynotes -p rustynotes-common
```

## Project Structure

```
src-tauri/              Tauri backend (Rust)
  src/
    lib.rs              App entry, plugin registration
    markdown_parser.rs  Comrak + Syntect rendering
    math.rs             LaTeX to MathML
    diagrams.rs         Mermaid to SVG images
    sanitize.rs         Takes out what could run in a note's HTML
    search.rs           Search inside notes
    note_links.rs       Which note a link leads to, and which notes link to one
    images.rs           Finds images next to a note
    print.rs            Print dialog
    fs_ops.rs           File I/O, directory listing, search
    history.rs          Earlier copies of notes, and what is left to review
    daily.rs            Daily notes and templates
    capture.rs          Quick capture: its shortcut, window and note
    capture_panel.rs    The Mac panel that shows it over other apps
    capture_files.rs    Pictures that it hasn't saved yet
    selection.rs        Reads what is selected in the app in front (macOS)
    services.rs         "Capture in RustyNotes" in the Services menu (macOS)
    login.rs            Opening the app at login
    config.rs           Config load/save
    watcher.rs          File system watcher
    workspaces.rs       The workspaces on disk
    updater.rs          Updates from GitHub Releases
    menu.rs             Menu bar
    commands/           Tauri IPC command handlers
    export/             HTML and Word export, copying several notes at once

crates/
  rustynotes-frontend/  Leptos frontend (Rust -> WASM)
    src/
      app.rs            Router, main view, settings view
      state.rs          Reactive signals (AppState)
      tabs.rs           Which notes have a tab, their stacks, and their unsaved edits
      save.rs           Save logic, file loading
      folders.rs        The open folders and the list of their notes
      workspaces.rs     Switching between sets of folders and tabs
      recent.rs         The notes that were open last
      changes.rs        Comparing and merging notes, accepting and rejecting changes
      review.rs         Reviewing what another app changed in the open note
      history.rs        Going back to an earlier copy of the open note
      daily.rs          Opening today's note, notes from templates
      context_tray.rs   The notes picked for an AI chat
      export.rs         Copying, exporting and printing the open note
      tauri_ipc.rs      Tauri IPC bindings
      theme.rs          Theme resolution + CSS variable injection
      components/
        capture_window.rs  The window of quick capture
        capture_picker.rs  Picks another note to save it to
        template_picker.rs Picks a template and names the new note
        place.rs        Scrolling to a search match in Rich and Preview
        find_bar.rs     Find bar of Rich and Preview
        focus.rs        Focus mode
        tab_bar.rs      Tabs and stacks above the note, and dragging them
        context_menu.rs The menu of a right click
        review_bar.rs   Says that another app changed the note
        review_view.rs  The changes in red and green
        history_view.rs Earlier copies of the note
        note_panel/     The panel on the right with its tabs, the outline, notes that link here, and word count
        context_tray.rs The AI context, and the buttons that add to it
        format_menu.rs  Everything Rich can do, the bar on a phone, and asking for a link
        copy_code.rs    Copy button on code blocks
        toolbar.rs      Title bar + toolbar (view modes, the note's menu)
        titlebar.rs     Reusable title bar for secondary windows
        editor/         Source, Rich, Split editors
        preview/        Markdown preview (IPC-rendered)
        navigation/     Sidebar, Miller columns, breadcrumb, search
        settings/       Settings window + categories
        single_file/    Window for a single file
        onboarding/     The first window, the start page and tips

  rustynotes-editor/    Source editor without the screen: text, undo, commands, colours

  rustynotes-rich/      Rich editor without the screen: blocks, markdown, undo, commands

  rustynotes-common/    Shared types (AppConfig, FileNode, enums)

styles/                 CSS
  base.css              Main stylesheet + theme tokens
  settings.css          Settings window styles
  export.css            The look of HTML exports
  code.css              Code colours, also used in HTML exports
  math.css              Math layout, also used in HTML exports
  diagrams.css          Diagram layout, also used in HTML exports
  themes/               Theme JSON files (dark/light)
```

## Tech Stack

| Layer | Technology |
|-------|-----------|
| Framework | Tauri 2 |
| Frontend | Leptos 0.7 (CSR, WASM) |
| Source editor | Own, in Rust (`rustynotes-editor`) |
| Rich editor | Own, in Rust (`rustynotes-rich`, reads markdown with pulldown-cmark) |
| Markdown parser | Comrak |
| Syntax highlighting | Syntect |
| Math rendering | pulldown-latex (MathML) |
| Diagrams | merman (Mermaid in Rust) |
| Build (WASM) | Trunk |

## License

[MIT](LICENSE)
