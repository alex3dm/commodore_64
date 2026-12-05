//! VIC-II 6569: растр и текстовый режим (M2).
//!
//! Полные режимы (bitmap, multicolor, ECM, спрайты, badlines) появятся в M3.
//! Пока VIC умеет то, что нужно KERNAL для загрузки: растр, растровые IRQ,
//! текстовый экран с CHARGEN, color RAM, бордюром и фоном.

use crate::framebuffer::{FB_HEIGHT, FB_WIDTH, Framebuffer};

const CYCLES_PER_LINE: u16 = 63;
const LINES_PER_FRAME: u16 = 312;

/// Палитра Pepto PAL.
const PALETTE: [u32; 16] = [
    0x000000, 0xFFFFFF, 0x68372B, 0x70A4B2, 0x6F3D86, 0x588D43, 0x352879, 0xB8C76F,
    0x6F4F25, 0x433900, 0x9A6759, 0x444444, 0x6C6C6C, 0x9AD284, 0x6C5EB5, 0x959595,
];

/// Что VIC видит в своём 16K-банке.
pub struct VicBus<'a> {
    pub ram: &'a [u8; 65536],
    pub color_ram: &'a [u8; 1024],
    pub chargen: &'a [u8; 4096],
    pub bank_base: u16,
}

pub struct Vic {
    regs: [u8; 0x40],
    raster: u16,
    raster_compare_high: bool,
    cycle: u8,
    frame_complete: bool,
    framebuffer: Framebuffer,
}

impl Vic {
    pub fn new() -> Self {
        Self {
            regs: [0; 0x40],
            raster: 0,
            raster_compare_high: false,
            cycle: 0,
            frame_complete: false,
            framebuffer: Framebuffer::new(),
        }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x40];
        self.raster = 0;
        self.raster_compare_high = false;
        self.cycle = 0;
        self.frame_complete = false;
        self.framebuffer.fill(0);
    }

    pub fn read_register(&mut self, addr: u16) -> u8 {
        let reg = (addr & 0x3F) as usize;
        match reg {
            0x11 => {
                (self.regs[0x11] & 0x7F) | (((self.raster >> 8) as u8 & 0x01) << 7)
            }
            0x12 => self.raster as u8,
            0x19 => {
                (self.regs[0x19] & 0x0F) | if self.irq() { 0x80 } else { 0 }
            }
            0x1E | 0x1F => 0,
            0x00..=0x2E => self.regs[reg],
            _ => 0xFF,
        }
    }

    pub fn write_register(&mut self, addr: u16, value: u8) {
        let reg = (addr & 0x3F) as usize;
        match reg {
            0x11 => {
                self.raster_compare_high = value & 0x80 != 0;
                self.regs[0x11] = value & 0x7F;
            }
            0x12 => self.regs[0x12] = value, // значение сравнения растра
            0x19 => self.regs[0x19] &= !(value & 0x0F),
            0x00..=0x2E => self.regs[reg] = value,
            _ => {}
        }
    }

    pub fn tick(&mut self, bus: &mut VicBus) {
        if self.cycle == 0 {
            self.render_line(self.raster, bus);
            let compare = ((self.raster_compare_high as u16) << 8) | self.regs[0x12] as u16;
            if self.raster == compare {
                self.regs[0x19] |= 0x01;
            }
        }

        self.cycle += 1;
        if self.cycle == CYCLES_PER_LINE as u8 {
            self.cycle = 0;
            self.raster += 1;
            if self.raster == LINES_PER_FRAME {
                self.raster = 0;
                self.frame_complete = true;
            }
        }
    }

    pub fn irq(&self) -> bool {
        (self.regs[0x19] & self.regs[0x1A] & 0x0F) != 0
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    pub fn raster(&self) -> u16 {
        self.raster
    }

    pub fn take_frame(&mut self) -> bool {
        std::mem::take(&mut self.frame_complete)
    }

    fn render_line(&mut self, y: u16, bus: &VicBus) {
        if y >= FB_HEIGHT as u16 {
            return;
        }

        let border = (self.regs[0x20] & 0x0F) as usize;
        for x in 0..FB_WIDTH {
            self.framebuffer.set(x, y as usize, PALETTE[border]);
        }

        let rsel = self.regs[0x11] & 0x08 != 0;
        let den = self.regs[0x11] & 0x10 != 0;
        let top = if rsel { 35u16 } else { 39 };
        let height = if rsel { 200u16 } else { 192 };
        if y < top || y >= top + height {
            return;
        }

        let csel = self.regs[0x16] & 0x08 != 0;
        let left = if csel { 32u16 } else { 40 };
        let width = if csel { 320u16 } else { 304 };
        let rows = if rsel { 25u16 } else { 24 };
        let cols = if csel { 40u16 } else { 38 };
        let yscroll = (self.regs[0x11] & 0x07) as u16;
        let xscroll = (self.regs[0x16] & 0x07) as u16;
        let background = (self.regs[0x21] & 0x0F) as usize;

        if !den {
            for x in left..left + width {
                self.framebuffer
                    .set(x as usize, y as usize, PALETTE[background]);
            }
            return;
        }

        let screen_base = bus
            .bank_base
            .wrapping_add(((self.regs[0x18] >> 4) as u16 & 0x0F) << 10);
        let char_base = bus
            .bank_base
            .wrapping_add(((self.regs[0x18] >> 1) as u16 & 0x07) << 11);
        let line_in_char = ((y - top + yscroll) % 8) as u16;
        let row = ((y - top + yscroll) / 8) % rows;

        for x in left..left + width {
            let x_in = x - left + xscroll;
            let col = (x_in / 8) % cols;
            let xpix = (x_in % 8) as u16;
            let screen_index = (row * 40 + col) as usize;
            let code = bus.ram[(screen_base as usize + screen_index) & 0xFFFF] as u16;
            let color = (bus.color_ram[screen_index & 0x3FF] & 0x0F) as usize;

            let char_addr = char_base.wrapping_add(code * 8).wrapping_add(line_in_char);
            let char_offset = char_addr.wrapping_sub(bus.bank_base) & 0x3FFF;
            let glyph = if (0x1000..0x2000).contains(&char_offset) {
                bus.chargen[((char_offset - 0x1000) & 0x0FFF) as usize]
            } else {
                bus.ram[(char_addr as usize) & 0xFFFF]
            };

            let bit = (glyph >> (7 - xpix)) & 1;
            let color_index = if bit != 0 { color } else { background };
            self.framebuffer
                .set(x as usize, y as usize, PALETTE[color_index]);
        }
    }
}

impl Default for Vic {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus<'a>(
        ram: &'a [u8; 65536],
        color_ram: &'a [u8; 1024],
        chargen: &'a [u8; 4096],
    ) -> VicBus<'a> {
        VicBus {
            ram,
            color_ram,
            chargen,
            bank_base: 0,
        }
    }

    #[test]
    fn frame_is_19656_cycles() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = Vic::new();
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..19_656 {
            vic.tick(&mut bus);
        }

        assert!(vic.take_frame());
        assert!(!vic.take_frame());
        assert_eq!(vic.raster(), 0);
    }

    #[test]
    fn raster_irq_fires_and_acknowledges() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = Vic::new();
        let mut bus = bus(&ram, &color_ram, &chargen);

        vic.write_register(0xD012, 100);
        vic.write_register(0xD01A, 0x01);

        for _ in 0..(63 * 100 + 63) {
            vic.tick(&mut bus);
        }

        assert!(vic.irq());
        assert_ne!(vic.read_register(0xD019) & 0x01, 0);
        vic.write_register(0xD019, 0x01);
        assert!(!vic.irq());
    }

    #[test]
    fn raster_irq_fires_on_line_300() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = Vic::new();
        let mut bus = bus(&ram, &color_ram, &chargen);

        vic.write_register(0xD011, 0x80 | 0x1B); // high bit сравнения + режим
        vic.write_register(0xD012, 44); // 300 = 256 + 44
        vic.write_register(0xD01A, 0x01);

        for _ in 0..(63 * 299) {
            vic.tick(&mut bus);
        }
        vic.write_register(0xD019, 0x01); // сбросить всё, что было раньше
        for _ in 0..64 {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.raster(), 300);
        assert!(vic.irq(), "IRQ на строке 300 должен сработать");
    }

    #[test]
    fn text_mode_renders_character() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1; // screen code 'A'
        color_ram[0] = 1; // белый
        for byte in &mut chargen[8..16] {
            *byte = 0xFF; // сплошной глиф
        }

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B); // DEN, RSEL, yscroll=3
        vic.write_register(0xD016, 0x08); // CSEL, xscroll=0
        vic.write_register(0xD018, 0x15); // screen $0400, char $1000
        vic.write_register(0xD020, 0x00); // чёрный бордюр
        vic.write_register(0xD021, 0x06); // синий фон
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..(63 * 35 + 1) {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(32, 35), 0x00FF_FFFF, "символ");
        assert_eq!(vic.framebuffer().get(0, 35), 0x0000_0000, "бордюр");
    }

    #[test]
    fn chargen_is_visible_in_all_vic_banks() {
        for bank in 0u16..4 {
            let bank_base = bank << 14;
            let mut ram = [0u8; 65536];
            let mut color_ram = [0u8; 1024];
            let mut chargen = [0u8; 4096];
            ram[bank_base as usize + 0x0400] = 1;
            color_ram[0] = 1;
            for byte in &mut chargen[8..16] {
                *byte = 0xFF;
            }

            let mut vic = Vic::new();
            vic.write_register(0xD011, 0x1B);
            vic.write_register(0xD016, 0x08);
            vic.write_register(0xD018, 0x15);
            vic.write_register(0xD020, 0x00);
            vic.write_register(0xD021, 0x06);
            let mut bus = VicBus {
                ram: &ram,
                color_ram: &color_ram,
                chargen: &chargen,
                bank_base,
            };

            for _ in 0..(63 * 35 + 1) {
                vic.tick(&mut bus);
            }

            assert_eq!(
                vic.framebuffer().get(32, 35),
                0x00FF_FFFF,
                "CHARGEN в банке {bank}"
            );
        }
    }
}
