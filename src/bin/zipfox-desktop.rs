//! ZipFox desktop entry point — no console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let initial = std::env::args().nth(1).filter(|a| zipfox::is_archive_path(a));
    if let Err(e) = zipfox::gui::run_gui(initial) {
        eprintln!("zipfox: error: {e}");
        std::process::exit(1);
    }
}
