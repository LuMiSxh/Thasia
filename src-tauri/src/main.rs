#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(error) = thasia_tauri_lib::run() {
        eprintln!("Thasia could not start: {error}");
        std::process::exit(1);
    }
}
