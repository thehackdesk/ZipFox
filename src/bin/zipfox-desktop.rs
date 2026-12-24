//! ZipFox desktop entry point — GUI subsystem, no console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // args_os + explicit UTF-8 check: never panic on a non-UTF-8 path.
    let mut args: Vec<String> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some(s) => args.push(s.to_string()),
            None => {
                dialog(
                    "ZipFox",
                    &format!(
                        "This path is not valid UTF-8 and cannot be opened safely:\n{}",
                        arg.to_string_lossy()
                    ),
                    true,
                );
                std::process::exit(1);
            }
        }
    }

    // Explorer "Extract Here with ZipFox": extract beside the archive and
    // report with a dialog, never a console window.
    if args.first().map(String::as_str) == Some("--extract-here") {
        let Some(archive) = args.get(1) else {
            dialog("ZipFox", "No archive was given to extract.", true);
            std::process::exit(1);
        };
        let out = std::path::Path::new(archive)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| ".".into());
        match zipfox::run(vec![
            "extract".into(),
            archive.clone(),
            "--out".into(),
            out.clone(),
        ]) {
            Ok(()) => dialog(
                "ZipFox",
                &format!("Extracted safely to:\n{out}"),
                false,
            ),
            Err(e) => {
                dialog("ZipFox — extraction refused", &e.to_string(), true);
                std::process::exit(1);
            }
        }
        return;
    }

    // Accept a bare archive path and `gui <archive>` alike.
    let initial = match args.first().map(String::as_str) {
        Some("gui") => args.get(1).filter(|a| zipfox::is_archive_path(a)).cloned(),
        _ => args.first().filter(|a| zipfox::is_archive_path(a)).cloned(),
    };
    if let Err(e) = zipfox::gui::run_gui(initial) {
        dialog("ZipFox", &format!("ZipFox could not start:\n{e}"), true);
        std::process::exit(1);
    }
}

fn dialog(title: &str, text: &str, error: bool) {
    rfd::MessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_level(if error {
            rfd::MessageLevel::Error
        } else {
            rfd::MessageLevel::Info
        })
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}
