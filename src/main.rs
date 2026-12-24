use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    // Double-clicking an archive (or no arguments at all on a desktop)
    // opens the GUI; explicit commands stay in the terminal.
    let gui = args.is_empty()
        || args[0] == "gui"
        || (args.len() == 1 && zipfox::is_archive_path(&args[0]));
    if gui {
        let initial = if args.len() == 1 && zipfox::is_archive_path(&args[0]) {
            Some(args[0].clone())
        } else {
            None
        };
        return match zipfox::gui::run_gui(initial) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => { eprintln!("zipfox: error: {e}"); ExitCode::from(1) }
        };
    }
    match zipfox::run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("zipfox: error: {e}"); ExitCode::from(1) }
    }
}
