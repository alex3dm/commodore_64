#![forbid(unsafe_code)]

mod audio;
mod cli;
mod demo;
mod headless;
mod input;
mod wav;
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
                "использование: c64-app [--roms DIR] [--headless] [--frames N] [--screenshot FILE] [--scale N] [--demo-tune] [--sid-model 6581|8580] [--wav FILE]"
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
    let mut system = System::new(roms);
    system.sid_mut().set_model(config.sid_model);
    if config.demo_tune {
        // Даём KERNAL дойти до READY, чтобы за демо-музыкой был знакомый экран.
        for _ in 0..250 {
            system.run_frame();
        }
        let mut boot_audio = Vec::new();
        system.drain_audio(&mut boot_audio);
        demo::start(&mut system);
    }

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
