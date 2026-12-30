// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(desktop)]
    if std::env::args().nth(1).as_deref() == Some(rustynotes_lib::FOR_CLAUDE) {
        return rustynotes_lib::serve_claude();
    }
    rustynotes_lib::run()
}
