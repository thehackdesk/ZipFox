//! ZipFox desktop entry point — GUI subsystem, no console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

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

    let initial = args
        .first()
        .filter(|a| zipfox::is_archive_path(a))
        .cloned();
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
