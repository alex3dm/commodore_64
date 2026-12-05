//! Headless-вывод: PPM-скриншот без окна.

use std::fs::File;
use std::io::{self, BufWriter, Write};

use c64_core::framebuffer::Framebuffer;
use c64_core::sid::AUDIO_SAMPLE_RATE;
use c64_core::system::System;

use crate::cli::CliConfig;
use crate::wav::write_wav;

/// Пишет кадр в бинарный PPM (P6).
pub fn write_ppm<W: Write>(writer: &mut W, fb: &Framebuffer) -> io::Result<()> {
    write!(writer, "P6\n{} {}\n255\n", fb.width(), fb.height())?;
    for &pixel in fb.as_slice() {
        writer.write_all(&[
            (pixel >> 16) as u8,
            (pixel >> 8) as u8,
            pixel as u8,
        ])?;
    }
    Ok(())
}

/// Выполняет N кадров, пишет скриншот и WAV, если они запрошены.
pub fn run_headless(config: CliConfig, mut system: System) -> io::Result<()> {
    let mut audio = Vec::new();
    let mut scratch = Vec::new();

    for _ in 0..config.frames {
        system.run_frame();
        system.drain_audio(&mut scratch);
        if config.wav.is_some() {
            audio.append(&mut scratch);
        } else {
            scratch.clear();
        }
    }

    if let Some(path) = &config.screenshot {
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        write_ppm(&mut writer, system.framebuffer())?;
        writer.flush()?;
    }

    if let Some(path) = &config.wav {
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        write_wav(&mut writer, &audio, AUDIO_SAMPLE_RATE)?;
        writer.flush()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::roms::{BASIC_SIZE, CHARGEN_SIZE, KERNAL_SIZE, Roms};
    use c64_core::system::System;
    use std::path::PathBuf;

    fn temp_roms(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "c64_app_roms_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("kernal.rom"), vec![0u8; KERNAL_SIZE]).unwrap();
        std::fs::write(dir.join("basic.rom"), vec![0u8; BASIC_SIZE]).unwrap();
        std::fs::write(dir.join("chargen.rom"), vec![0u8; CHARGEN_SIZE]).unwrap();
        dir
    }

    #[test]
    fn ppm_has_p6_header_and_rgb_bytes() {
        let fb = Framebuffer::new();
        let mut out = Vec::new();
        write_ppm(&mut out, &fb).unwrap();
        assert!(out.starts_with(b"P6\n384 272\n255\n"));
        assert_eq!(out.len(), b"P6\n384 272\n255\n".len() + 384 * 272 * 3);
    }

    #[test]
    fn headless_writes_ppm_from_system() {
        let dir = temp_roms("headless");
        let path = std::env::temp_dir().join(format!(
            "c64_headless_{}.ppm",
            std::process::id()
        ));
        let roms = Roms::load_from_dir(&dir).unwrap();
        let system = System::new(roms);
        let config = CliConfig {
            headless: true,
            frames: 1,
            screenshot: Some(path.clone()),
            scale: 1,
            roms: dir.clone(),
            demo_tune: false,
            sid_model: c64_core::sid::SidModel::Mos6581,
            wav: None,
            cart: None,
            demo_cart: false,
        };

        run_headless(config, system).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"P6\n384 272\n255\n"));
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn headless_writes_wav_file() {
        let dir = temp_roms("wav");
        let path = std::env::temp_dir().join(format!(
            "c64_headless_{}.wav",
            std::process::id()
        ));
        let roms = Roms::load_from_dir(&dir).unwrap();
        let system = System::new(roms);
        let config = CliConfig {
            headless: true,
            frames: 1,
            screenshot: None,
            scale: 1,
            roms: dir.clone(),
            demo_tune: false,
            sid_model: c64_core::sid::SidModel::Mos6581,
            wav: Some(path.clone()),
            cart: None,
            demo_cart: false,
        };

        run_headless(config, system).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"RIFF"));
        assert_eq!(&data[8..12], b"WAVE");
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }
}
