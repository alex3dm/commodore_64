#![forbid(unsafe_code)]

mod cli;
mod headless;
mod input;
mod window;

use std::process::ExitCode;

use c64_core::roms::Roms;
use c64_core::system::System;

fn main() -> ExitCode {
    let config = match cli::parse_args(std::env::args().skip(1)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            eprintln!(
                "использование: c64-app [--roms DIR] [--headless] [--frames N] [--screenshot FILE] [--scale N]"
            );
            return ExitCode::from(2);
        }
    };

    let roms = match Roms::load_from_dir(&config.roms) {
        Ok(roms) => roms,
        Err(error) => {
            eprintln!("не удалось загрузить ROM: {error}");
            eprintln!("положите kernal.rom, basic.rom и chargen.rom в {}", config.roms.display());
            return ExitCode::from(2);
        }
    };
    let system = System::new(roms);

    let result = if config.headless {
        headless::run_headless(config, system).map_err(|error| format!("headless: {error}"))
    } else {
        window::run_window(config, system).map_err(|error| format!("окно: {error}"))
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
