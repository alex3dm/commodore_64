#![forbid(unsafe_code)]

mod audio;
mod cli;
mod demo;
mod demo_cart;
mod headless;
mod input;
mod monitor;
mod wav;
mod window;

use std::process::ExitCode;

use c64_core::cart::Cart;
use c64_core::d64::D64;
use c64_core::roms::Roms;
use c64_core::system::System;

fn main() -> ExitCode {
    let config = match cli::parse_args(std::env::args().skip(1)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            eprintln!(
                "использование: c64-app [--roms DIR] [--headless] [--frames N] [--screenshot FILE] [--scale N] [--demo-tune] [--sid-model 6581|8580] [--wav FILE] [--cart FILE | --demo-cart] [--disk FILE] [--dump-dir DIR] [--trace N] [--monitor]"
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
    let cart = match load_cart(&config) {
        Ok(cart) => cart,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let mut system = System::new_with_cart(roms, cart);
    system.sid_mut().set_model(config.sid_model);

    if let Some(path) = &config.disk {
        let disk = match D64::from_file(path) {
            Ok(disk) => disk,
            Err(error) => {
                eprintln!("диск: {error}");
                return ExitCode::from(2);
            }
        };
        if let Err(error) = system.attach_drive(disk) {
            eprintln!("диск: {error}");
            return ExitCode::from(2);
        }
    }
    if config.demo_tune {
        // Даём KERNAL дойти до READY, чтобы за демо-музыкой был знакомый экран.
        for _ in 0..250 {
            system.run_frame();
        }
        let mut boot_audio = Vec::new();
        system.drain_audio(&mut boot_audio);
        demo::start(&mut system);
    }

    if config.monitor {
        return match monitor::run(system) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("монитор: {error}");
                ExitCode::FAILURE
            }
        };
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

fn load_cart(config: &cli::CliConfig) -> Result<Option<Cart>, String> {
    if config.demo_cart {
        demo_cart::cart()
            .map(Some)
            .map_err(|error| format!("демо-картридж: {error}"))
    } else if let Some(path) = &config.cart {
        Cart::from_file(path)
            .map(Some)
            .map_err(|error| format!("картридж: {error}"))
    } else {
        Ok(None)
    }
}
