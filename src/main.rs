mod cli;
mod gui;
mod installer;
mod qr;
mod storage;
mod totp;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if !args.is_empty() {
        if !cli::handle_cli_args(&args) {
            eprintln!("Error: Unknown command or argument '{}'", args[0]);
            eprintln!("Run 'totp-reader --help' for usage instructions.");
            std::process::exit(1);
        }
        return;
    }

    if let Err(e) = gui::run_gui() {
        eprintln!("Failed to start GUI: {e}");
        // Fallback to CLI list/watch
        eprintln!("Falling back to CLI mode:");
        cli::handle_cli_args(&["--watch".to_string()]);
    }
}
