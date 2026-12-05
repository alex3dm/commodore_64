//! Экранный буфер 384×272 в формате 0x00RRGGBB.

pub const FB_WIDTH: usize = 384;
pub const FB_HEIGHT: usize = 272;

/// Кадр в памяти. Пиксели хранятся построчно, цвет — 0x00RRGGBB.
pub struct Framebuffer {
    pixels: Vec<u32>,
}

impl Framebuffer {
    pub fn new() -> Self {
        Self {
            pixels: vec![0; FB_WIDTH * FB_HEIGHT],
        }
    }

    pub fn width(&self) -> usize {
        FB_WIDTH
    }

    pub fn height(&self) -> usize {
        FB_HEIGHT
    }

    pub fn set(&mut self, x: usize, y: usize, rgb: u32) {
        assert!(
            x < FB_WIDTH && y < FB_HEIGHT,
            "пиксель вне экрана: ({x}, {y})"
        );
        self.pixels[y * FB_WIDTH + x] = rgb & 0x00FF_FFFF;
    }

    pub fn get(&self, x: usize, y: usize) -> u32 {
        assert!(
            x < FB_WIDTH && y < FB_HEIGHT,
            "пиксель вне экрана: ({x}, {y})"
        );
        self.pixels[y * FB_WIDTH + x]
    }

    pub fn fill(&mut self, rgb: u32) {
        self.pixels.fill(rgb & 0x00FF_FFFF);
    }

    pub fn as_slice(&self) -> &[u32] {
        &self.pixels
    }
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framebuffer_has_pal_screen_size() {
        let fb = Framebuffer::new();
        assert_eq!(fb.width(), 384);
        assert_eq!(fb.height(), 272);
        assert_eq!(fb.as_slice().len(), 384 * 272);
    }

    #[test]
    fn set_and_get_pixel_roundtrip() {
        let mut fb = Framebuffer::new();
        fb.set(10, 20, 0x00123456);
        assert_eq!(fb.get(10, 20), 0x00123456);
    }

    #[test]
    fn fill_sets_every_pixel() {
        let mut fb = Framebuffer::new();
        fb.fill(0x00ABCDEF);
        assert!(fb.as_slice().iter().all(|&pixel| pixel == 0x00ABCDEF));
    }
}
