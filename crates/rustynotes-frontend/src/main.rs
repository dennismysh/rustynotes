mod accent;
mod app;
mod capture;
mod changes;
mod color;
mod commands;
mod components;
mod context_tray;
mod daily;
mod export;
mod folders;
mod format;
mod history;
mod inbox;
mod note_files;
mod note_links;
mod phone;
mod recent;
mod review;
mod save;
mod share;
mod shortcuts;
mod state;
mod tabs;
mod tasks;
mod tauri_ipc;
mod theme;
mod workspaces;

use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(app::App);
}
