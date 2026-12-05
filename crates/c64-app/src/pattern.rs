//! Тестовый паттерн для проверки окна и headless-вывода.

use c64_core::framebuffer::{FB_HEIGHT, FB_WIDTH, Framebuffer};

/// Первые восемь цветов палитры Pepto PAL.
const PEPTO: [u32; 8] = [
    0x000000, 0xFFFFFF, 0x68372B, 0x70A4B2, 0x6F3D86, 0x588D43, 0x352879, 0xB8C76F,
];

/// Восемь вертикальных полос по 48 пикселей.
pub fn render_test_pattern() -> Framebuffer {
    let mut fb = Framebuffer::new();
    for y in 0..FB_HEIGHT {
        for x in 0..FB_WIDTH {
            fb.set(x, y, PEPTO[x / 48]);
        }
    }
    fb
}

/// Растягивает кадр целочисленным коэффициентом, повторяя пиксели.
pub fn scale_framebuffer(fb: &Framebuffer, scale: u32) -> Vec<u32> {
    let scale = scale as usize;
    let width = fb.width() * scale;
    let mut out = vec![0; width * fb.height() * scale];
    for y in 0..fb.height() {
        for x in 0..fb.width() {
            let rgb = fb.get(x, y);
            for dy in 0..scale {
                for dx in 0..scale {
                    out[(y * scale + dy) * width + x * scale + dx] = rgb;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_has_eight_vertical_bars() {
        let fb = render_test_pattern();
        assert_eq!(fb.get(0, 0), 0x00000000);
        assert_eq!(fb.get(48, 0), 0x00FFFFFF);
        assert_eq!(fb.get(96, 0), 0x0068372B);
        assert_eq!(fb.get(383, 271), 0x00B8C76F);
    }

    #[test]
    fn scaling_replicates_pixels() {
        let fb = render_test_pattern();
        let scaled = scale_framebuffer(&fb, 2);
        assert_eq!(scaled.len(), 384 * 2 * 272 * 2);
        assert_eq!(scaled[2 * 384 * 2 + 2], fb.get(1, 1));
    }
}
