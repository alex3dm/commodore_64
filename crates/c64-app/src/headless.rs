//! Headless-вывод: PPM-скриншот без окна.

use std::fs::File;
use std::io::{self, BufWriter, Write};

use c64_core::framebuffer::Framebuffer;
use c64_core::sid::AUDIO_SAMPLE_RATE;
use c64_core::system::System;

use crate::cli::CliConfig;
use crate::disks::DiskSet;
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

/// Выполняет N кадров, пишет скриншот, WAV и debug-дамп, если запрошены.
pub fn run_headless(config: CliConfig, mut system: System, mut disks: DiskSet) -> io::Result<()> {
    if let Some(capacity) = config.trace {
        system.enable_trace(capacity);
    }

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

    if let Some(dir) = &config.dump_dir {
        write_dump(dir, &system, config.trace.is_some())?;
    }

    disks
        .flush_current(&mut system)
        .map_err(io::Error::other)?;

    Ok(())
}

fn write_dump(dir: &std::path::Path, system: &System, with_trace: bool) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;

    let mut screen = BufWriter::new(File::create(dir.join("screen.ppm"))?);
    write_ppm(&mut screen, system.framebuffer())?;
    screen.flush()?;

    std::fs::write(dir.join("ram.bin"), system.ram())?;

    let regs = system.registers();
    let mut regs_file = BufWriter::new(File::create(dir.join("regs.txt"))?);
    writeln!(
        regs_file,
        "PC={:04X} A={:02X} X={:02X} Y={:02X} SP={:02X} P={:02X} CYCLES={} INSTRUCTIONS={} RASTER={}",
        regs.pc,
        regs.a,
        regs.x,
        regs.y,
        regs.sp,
        regs.p,
        regs.cycles,
        regs.instructions,
        system.vic().raster()
    )?;
    regs_file.flush()?;

    if with_trace {
        let mut trace_file = BufWriter::new(File::create(dir.join("trace.txt"))?);
        for entry in system.trace() {
            writeln!(
                trace_file,
                "{:04X} {:02X} A={:02X} X={:02X} Y={:02X} SP={:02X} P={:02X}",
                entry.pc, entry.opcode, entry.a, entry.x, entry.y, entry.sp, entry.p
            )?;
        }
        trace_file.flush()?;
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
            dump_dir: None,
            trace: None,
            monitor: false,
            fullscreen: false,
            no_warp: false,
            disks: Vec::new(),
            save_disks: Vec::new(),
            tape: None,
        };

        run_headless(config, system, DiskSet::prepare(&[], &[]).unwrap()).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"P6\n384 272\n255\n"));
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn headless_writes_debug_dump() {
        let dir = temp_roms("dump");
        let out = std::env::temp_dir().join(format!("c64_dump_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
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
            wav: None,
            cart: None,
            demo_cart: false,
            dump_dir: Some(out.clone()),
            trace: Some(32),
            monitor: false,
            fullscreen: false,
            no_warp: false,
            disks: Vec::new(),
            save_disks: Vec::new(),
            tape: None,
        };

        run_headless(config, system, DiskSet::prepare(&[], &[]).unwrap()).unwrap();
        assert_eq!(std::fs::read(out.join("ram.bin")).unwrap().len(), 65536);
        assert!(std::fs::read_to_string(out.join("regs.txt"))
            .unwrap()
            .contains("PC="));
        assert!(out.join("trace.txt").exists());
        assert!(out.join("screen.ppm").exists());
        std::fs::remove_dir_all(&out).ok();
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
            dump_dir: None,
            trace: None,
            monitor: false,
            fullscreen: false,
            no_warp: false,
            disks: Vec::new(),
            save_disks: Vec::new(),
            tape: None,
        };

        run_headless(config, system, DiskSet::prepare(&[], &[]).unwrap()).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"RIFF"));
        assert_eq!(&data[8..12], b"WAVE");
        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&dir).ok();
    }
}
