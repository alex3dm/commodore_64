#![forbid(unsafe_code)]

mod cli;
mod headless;
mod pattern;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    let config = match cli::parse_args(std::env::args().skip(1)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            eprintln!(
                "использование: c64-app [--headless] [--frames N] [--screenshot FILE] [--scale N]"
            );
            return ExitCode::from(2);
        }
    };

    let result = if config.headless {
        headless::run_headless(config).map_err(|error| format!("headless: {error}"))
    } else {
        window::run_window(config).map_err(|error| format!("окно: {error}"))
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
