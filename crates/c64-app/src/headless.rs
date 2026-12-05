//! Headless-вывод: PPM-скриншот без окна.

use std::fs::File;
use std::io::{self, BufWriter, Write};

use c64_core::framebuffer::Framebuffer;

use crate::cli::CliConfig;
use crate::pattern::render_test_pattern;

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

/// Выполняет headless-запуск: пишет скриншот, если он запрошен.
pub fn run_headless(config: CliConfig) -> io::Result<()> {
    let _ = config.frames;

    if let Some(path) = &config.screenshot {
        let framebuffer = render_test_pattern();
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        write_ppm(&mut writer, &framebuffer)?;
        writer.flush()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::render_test_pattern;

    #[test]
    fn ppm_has_p6_header_and_rgb_bytes() {
        let fb = render_test_pattern();
        let mut out = Vec::new();
        write_ppm(&mut out, &fb).unwrap();
        assert!(out.starts_with(b"P6\n384 272\n255\n"));
        assert_eq!(out.len(), b"P6\n384 272\n255\n".len() + 384 * 272 * 3);
    }

    #[test]
    fn run_headless_writes_screenshot() {
        let path = std::env::temp_dir().join(format!(
            "c64_headless_{}.ppm",
            std::process::id()
        ));
        let config = CliConfig {
            headless: true,
            frames: 1,
            screenshot: Some(path.clone()),
            scale: 1,
        };
        run_headless(config).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"P6\n384 272\n255\n"));
        std::fs::remove_file(&path).ok();
    }
}
