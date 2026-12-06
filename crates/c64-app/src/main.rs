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

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use c64_core::cart::Cart;
use c64_core::d64::D64;
use c64_core::roms::Roms;
use c64_core::system::System;

fn main() -> ExitCode {
    let mut config = match cli::parse_args(std::env::args().skip(1)) {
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
        let (work_path, disk) = match prepare_work_disk(path, config.save_disk.as_deref()) {
            Ok(work) => work,
            Err(error) => {
                eprintln!("диск: {error}");
                return ExitCode::from(2);
            }
        };
        if let Err(error) = system.attach_drive(disk) {
            eprintln!("диск: {error}");
            return ExitCode::from(2);
        }
        config.save_disk = Some(work_path);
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
        let result = monitor::run(&mut system);
        if result.is_ok() {
            if let Some(path) = &config.save_disk {
                if let Err(error) = flush_disk(&mut system, path) {
                    eprintln!("диск: {error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        return match result {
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

pub(crate) fn prepare_work_disk(
    source: &Path,
    save: Option<&Path>,
) -> Result<(PathBuf, D64), String> {
    let work = save.map(Path::to_path_buf).unwrap_or_else(|| {
        let stem = source
            .file_stem()
            .map_or_else(|| "disk".into(), |stem| stem.to_string_lossy());
        PathBuf::from("saves").join(format!("{stem}.d64"))
    });
    if work == source {
        return Err("рабочая копия совпадает с исходным образом".into());
    }
    if let Some(parent) = work.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("не удалось создать {}: {error}", parent.display()))?;
    }
    if !work.exists() {
        std::fs::copy(source, &work)
            .map_err(|error| format!("не удалось скопировать {}: {error}", source.display()))?;
    }
    let disk = D64::from_file(&work).map_err(|error| error.to_string())?;
    Ok((work, disk))
}

pub(crate) fn flush_disk(system: &mut System, path: &Path) -> Result<(), String> {
    let Some(drive) = system.drive_mut() else {
        return Ok(());
    };
    drive.commit().map_err(|error| error.to_string())?;
    let Some(image) = drive.image() else {
        return Ok(());
    };
    image.write_file(path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_d64_is_not_modified() {
        let dir = std::env::temp_dir().join(format!("c64_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.d64");
        let work = dir.join("work.d64");
        std::fs::write(
            &source,
            D64::blank(b"SOURCE          ", b'A', b'B').to_bytes(),
        )
        .unwrap();
        let before = std::fs::read(&source).unwrap();

        let (path, mut disk) = prepare_work_disk(&source, Some(&work)).unwrap();
        disk.write_sector(1, 0, &[0x42; 256]).unwrap();
        disk.write_file(&path).unwrap();

        assert_eq!(std::fs::read(&source).unwrap(), before);
        assert_ne!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir_all(&dir).ok();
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
