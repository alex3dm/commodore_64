#![forbid(unsafe_code)]

mod audio;
mod cli;
mod demo;
mod disks;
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
                "использование: c64-app [--roms DIR] [--headless] [--frames N] [--screenshot FILE] [--scale N] [--demo-tune] [--sid-model 6581|8580] [--wav FILE] [--cart FILE | --demo-cart] [--disk FILE] [--save-disk FILE] [--dump-dir DIR] [--trace N] [--monitor]"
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
    } else if let Some(path) = &config.save_disk {
        let disk = match prepare_blank_disk(path) {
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
    if let Some(parent) = work.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("не удалось создать {}: {error}", parent.display()))?;
    }
    // Проверяем идентичность после создания родителя: путь вида
    // `missing/../source.d64` до создания `missing` ещё не резолвится.
    if same_file(source, &work) {
        return Err("рабочая копия совпадает с исходным образом".into());
    }
    if !work.exists() {
        std::fs::copy(source, &work)
            .map_err(|error| format!("не удалось скопировать {}: {error}", source.display()))?;
    }
    make_writable(&work)?;
    let disk = D64::from_file(&work).map_err(|error| error.to_string())?;
    Ok((work, disk))
}

/// Создаёт пустой рабочий диск, если файла ещё нет, иначе переиспользует
/// существующий. Так `--save-disk` работает и без `--disk`.
pub(crate) fn prepare_blank_disk(path: &Path) -> Result<D64, String> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("не удалось создать {}: {error}", parent.display()))?;
    }
    if path.exists() {
        make_writable(path)?;
        return D64::from_file(path).map_err(|error| error.to_string());
    }
    let disk = D64::blank(b"BLANK           ", b'0', b'0');
    disk.write_file(path).map_err(|error| error.to_string())?;
    Ok(disk)
}

/// Сравнивает файлы по идентичности, а не по строке пути: ловит `./`,
/// симлинки, хардлинки и различия регистра на нечувствительной ФС.
pub(crate) fn same_file(left: &Path, right: &Path) -> bool {
    if let (Ok(left_meta), Ok(right_meta)) =
        (std::fs::metadata(left), std::fs::metadata(right))
    {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            return left_meta.dev() == right_meta.dev() && left_meta.ino() == right_meta.ino();
        }
        #[cfg(not(unix))]
        {
            return std::fs::canonicalize(left).ok() == std::fs::canonicalize(right).ok();
        }
    }
    canonical_path(left) == canonical_path(right)
}

fn canonical_path(path: &Path) -> Option<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = std::fs::canonicalize(parent).ok()?;
    Some(parent.join(path.file_name()?))
}

/// Рабочая копия должна быть записываемой, даже если исходник был
/// доступен только на чтение: `fs::copy` копирует и права.
fn make_writable(path: &Path) -> Result<(), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("не удалось прочитать права {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode();
        if mode & 0o200 == 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o200))
                .map_err(|error| {
                    format!("не удалось сделать {} записываемым: {error}", path.display())
                })?;
        }
    }
    #[cfg(not(unix))]
    {
        let mut permissions = metadata.permissions();
        if permissions.readonly() {
            permissions.set_readonly(false);
            std::fs::set_permissions(path, permissions).map_err(|error| {
                format!("не удалось сделать {} записываемым: {error}", path.display())
            })?;
        }
    }
    Ok(())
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

    #[test]
    fn working_copy_rejects_path_aliases() {
        let dir = std::env::temp_dir().join(format!("c64_alias_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.d64");
        std::fs::write(&source, D64::blank(b"SOURCE          ", b'A', b'B').to_bytes())
            .unwrap();

        let dotted = dir.join(".").join("source.d64");
        assert!(
            prepare_work_disk(&source, Some(&dotted)).is_err(),
            "путь с ./ не должен считаться отдельным файлом"
        );

        let missing = dir.join("missing").join("..").join("source.d64");
        assert!(
            prepare_work_disk(&source, Some(&missing)).is_err(),
            "путь через ещё не созданный каталог не должен обходить проверку"
        );

        #[cfg(unix)]
        {
            let symlink = dir.join("symlink.d64");
            std::os::unix::fs::symlink(&source, &symlink).unwrap();
            assert!(
                prepare_work_disk(&source, Some(&symlink)).is_err(),
                "симлинк на исходник не должен приниматься"
            );

            let hardlink = dir.join("hardlink.d64");
            std::fs::hard_link(&source, &hardlink).unwrap();
            assert!(
                prepare_work_disk(&source, Some(&hardlink)).is_err(),
                "хардлинк на исходник не должен приниматься"
            );
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn read_only_source_gets_writable_work_copy() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("c64_readonly_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.d64");
        std::fs::write(&source, D64::blank(b"SOURCE          ", b'A', b'B').to_bytes())
            .unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444)).unwrap();

        let work = dir.join("work.d64");
        let (path, mut disk) = prepare_work_disk(&source, Some(&work)).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_ne!(mode & 0o200, 0, "рабочая копия должна быть записываемой");
        disk.write_sector(1, 0, &[0x42; 256]).unwrap();
        disk.write_file(&path).unwrap();

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_disk_without_source_creates_blank() {
        let dir = std::env::temp_dir().join(format!("c64_blank_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blank.d64");

        let disk = prepare_blank_disk(&path).unwrap();
        assert!(path.exists(), "пустой D64 должен быть создан сразу");
        assert!(disk.directory().is_empty());

        let mut changed = D64::from_file(&path).unwrap();
        changed.write_sector(1, 0, &[0x42; 256]).unwrap();
        changed.write_file(&path).unwrap();
        let reused = prepare_blank_disk(&path).unwrap();
        assert_eq!(
            reused.sector(1, 0),
            Some(&[0x42; 256]),
            "существующий рабочий диск не должен затираться"
        );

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
