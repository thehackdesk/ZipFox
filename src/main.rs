use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    // args_os + explicit UTF-8 check: a non-UTF-8 argument is a clear
    // error, never a panic.
    let mut args: Vec<String> = Vec::new();
    for arg in env::args_os().skip(1) {
        match arg.to_str() {
            Some(s) => args.push(s.to_string()),
            None => {
                eprintln!(
                    "zipfox: error: argument is not valid UTF-8: {}",
                    arg.to_string_lossy()
                );
                return ExitCode::from(1);
            }
        }
    }
    // Double-clicking an archive (or no arguments at all on a desktop)
    // opens the GUI; explicit commands stay in the terminal.
    // `zipfox gui <archive>` opens that archive in the GUI.
    if args.is_empty() || args[0] == "gui" {
        let initial = match args.get(1) {
            None => None,
            Some(path) if args.len() == 2 && zipfox::is_archive_path(path) => {
                Some(path.clone())
            }
            Some(other) => {
                eprintln!(
                    "zipfox: error: 'gui' takes at most one archive argument (got '{other}')"
                );
                return ExitCode::from(1);
            }
        };
        return match zipfox::gui::run_gui(initial) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("zipfox: error: {e}");
                ExitCode::from(1)
            }
        };
    }
    if args.len() == 1 && zipfox::is_archive_path(&args[0]) {
        return match zipfox::gui::run_gui(Some(args[0].clone())) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("zipfox: error: {e}");
                ExitCode::from(1)
            }
        };
    }
    match zipfox::run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zipfox: error: {e}");
            ExitCode::from(1)
        }
    }
}
