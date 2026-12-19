//! VIC-II 6569: цикловая модель PAL для M3.

mod border;
mod render;
mod sprites;

use crate::framebuffer::{FB_WIDTH, Framebuffer};

const WRITE_LOG_CAPACITY: usize = 65_536;

/// Состояние спрайта и захваченные данные для текущей/следующей линии.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SpriteDma {
    pub(super) active: bool,
    pub(super) next_row: u8,
    pub(super) expand_phase: bool,
    pub(super) visible: bool,
    pub(super) data: [u8; 3],
    pub(super) dma_done: bool,
}

/// Последняя запись в регистр VIC с координатой растровой линии.
#[derive(Clone, Copy, Debug)]
pub struct VicWrite {
    pub raster: u16,
    pub cycle: u8,
    pub reg: u8,
    pub value: u8,
}

pub(super) const CYCLES_PER_LINE: u16 = 63;
pub(super) const LINES_PER_FRAME: u16 = 312;

/// Палитра Pepto PAL.
pub(super) const PALETTE: [u32; 16] = [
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
    pub(super) regs: [u8; 0x40],
    pub(super) raster: u16,
    raster_compare_high: bool,
    cycle: u8,
    badline: bool,
    ba_low: bool,
    rdy_low: bool,
    pub(super) video_matrix: [u8; 40],
    pub(super) color_matrix: [u8; 40],
    pub(super) display_state: bool,
    pub(super) vc_base: u16,
    pub(super) rc: u8,
    sprite_sprite_collisions: u8,
    sprite_data_collisions: u8,
    frame_complete: bool,
    frame_count: u64,
    framebuffer: Framebuffer,
    pub(super) line_foreground: [bool; FB_WIDTH],
    pub(in crate::vic) line_geometry: Option<border::Geometry>,
    pub(super) sprite_dma: [SpriteDma; 8],
    write_log_current: Vec<VicWrite>,
    write_log_previous: Vec<VicWrite>,
}

impl Vic {
    pub fn new() -> Self {
        Self {
            regs: [0; 0x40],
            raster: 0,
            raster_compare_high: false,
            cycle: 0,
            badline: false,
            ba_low: false,
            rdy_low: false,
            video_matrix: [0; 40],
            color_matrix: [0; 40],
            display_state: false,
            vc_base: 0,
            rc: 0,
            sprite_sprite_collisions: 0,
            sprite_data_collisions: 0,
            frame_complete: false,
            frame_count: 0,
            framebuffer: Framebuffer::new(),
            line_foreground: [false; FB_WIDTH],
            line_geometry: None,
            sprite_dma: [SpriteDma::default(); 8],
            write_log_current: Vec::with_capacity(WRITE_LOG_CAPACITY),
            write_log_previous: Vec::with_capacity(WRITE_LOG_CAPACITY),
        }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x40];
        self.raster = 0;
        self.raster_compare_high = false;
        self.cycle = 0;
        self.badline = false;
        self.ba_low = false;
        self.rdy_low = false;
        self.video_matrix = [0; 40];
        self.color_matrix = [0; 40];
        self.display_state = false;
        self.vc_base = 0;
        self.rc = 0;
        self.sprite_sprite_collisions = 0;
        self.sprite_data_collisions = 0;
        self.frame_complete = false;
        self.frame_count = 0;
        self.framebuffer.fill(0);
        self.line_foreground.fill(false);
        self.line_geometry = None;
        self.sprite_dma = [SpriteDma::default(); 8];
        self.write_log_current.clear();
        self.write_log_previous.clear();
    }

    pub fn read_register(&mut self, addr: u16) -> u8 {
        let reg = (addr & 0x3F) as usize;
        match reg {
            0x11 => {
                (self.regs[0x11] & 0x7F) | (((self.raster >> 8) as u8 & 0x01) << 7)
            }
            0x12 => self.raster as u8,
            0x19 => (self.regs[0x19] & 0x0F) | if self.irq() { 0x80 } else { 0 },
            0x1E => {
                let value = self.sprite_sprite_collisions;
                self.sprite_sprite_collisions = 0;
                value
            }
            0x1F => {
                let value = self.sprite_data_collisions;
                self.sprite_data_collisions = 0;
                value
            }
            0x00..=0x2E => self.regs[reg],
            _ => 0xFF,
        }
    }

    pub fn write_register(&mut self, addr: u16, value: u8) {
        let reg = (addr & 0x3F) as usize;
        if self.write_log_current.len() < WRITE_LOG_CAPACITY {
            self.write_log_current.push(VicWrite {
                raster: self.raster,
                cycle: self.cycle,
                reg: reg as u8,
                value,
            });
        }
        match reg {
            0x11 => {
                self.raster_compare_high = value & 0x80 != 0;
                self.regs[0x11] = value & 0x7F;
            }
            0x12 => self.regs[0x12] = value,
            0x19 => self.regs[0x19] &= !(value & 0x0F),
            0x1E | 0x1F => {}
            0x00..=0x2E => self.regs[reg] = value,
            _ => {}
        }
    }

    /// Выставляет raster IRQ до того, как процессор опросит линию IRQ
    /// в текущем такте.
    pub fn begin_cycle(&mut self) {
        if self.cycle == 0 {
            let compare = ((self.raster_compare_high as u16) << 8) | self.regs[0x12] as u16;
            if self.raster == compare {
                self.regs[0x19] |= 0x01;
            }
        }
    }

    pub fn tick(&mut self, bus: &mut VicBus) {
        if self.cycle == 0 {
            self.line_foreground.fill(false);
            self.line_geometry = border::geometry(self);
        }
        // Такт 14: переход idle → display по условию badline, сброс RC и
        // c-access (заполнение видео-матрицы).
        if self.cycle == 14 && self.badline_condition() {
            self.display_state = true;
            self.rc = 0;
            render::fill_matrix(self, bus);
        }

        let fb_y = self.raster.saturating_sub(border::RASTER_CROP_TOP);
        let screen_chunk = self.line_geometry.and_then(|geometry| {
            let start_cycle = 11 + (geometry.left / 8) as u8;
            let chunks = (geometry.width / 8) as u8;
            let cycle = self.cycle;
            if cycle >= start_cycle && cycle < start_cycle + chunks {
                Some(cycle - start_cycle)
            } else {
                None
            }
        });
        match screen_chunk {
            Some(chunk) => render::render_chunk(self, self.raster, chunk, bus),
            None => border::paint_cycle(self, fb_y, self.cycle),
        }
        // Такт 58: RC=7 завершает текстовую строку (VCBASE=VC) и при
        // отсутствии badline переводит VIC в idle до следующей badline.
        if self.cycle == 58 {
            let was_display = self.display_state;
            if self.rc == 7 {
                if was_display {
                    self.vc_base = (self.vc_base + 40) & 0x03FF;
                }
                self.display_state = false;
            }
            if self.badline_condition() {
                self.display_state = true;
            }
            if self.display_state {
                self.rc = (self.rc + 1) & 7;
            }
        }
        if self.cycle == 54 && self.line_geometry.is_some() {
            let foreground = self.line_foreground;
            let fb_y = self.raster.saturating_sub(border::RASTER_CROP_TOP);
            sprites::render(self, fb_y, &foreground);
        }
        // События спрайтового секвенсора привязаны к тактам VIC:
        // этот вызов обрабатывает phi1 следующего такта линии.
        if self.cycle == 14 {
            sprites::finish_dma_lines(self);
        }
        if self.cycle == 53 || self.cycle == 54 {
            sprites::check_sprite_dma(self);
        }
        for sprite in 0..8u8 {
            if sprites::sprite_fetch_tick(sprite) == self.cycle {
                sprites::fetch_sprite(self, bus, sprite);
            }
        }

        self.cycle += 1;
        if self.cycle == CYCLES_PER_LINE as u8 {
            self.cycle = 0;
            self.raster += 1;
            if self.raster == LINES_PER_FRAME {
                self.raster = 0;
                self.frame_complete = true;
                self.frame_count += 1;
                self.write_log_previous = std::mem::take(&mut self.write_log_current);
                self.display_state = false;
                self.vc_base = 0;
                self.rc = 0;
            }
            self.badline = self.badline_condition();
        }

        let badline_active = self.badline && (12..=54).contains(&self.cycle);
        let sprite_active = sprites::sprite_stalls_cpu(self, self.cycle);
        let active = badline_active || sprite_active;
        self.ba_low = active;
        self.rdy_low = active;
    }

    pub fn irq(&self) -> bool {
        (self.regs[0x19] & self.regs[0x1A] & 0x0F) != 0
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    pub fn debug_regs(&self) -> [u8; 0x40] {
        self.regs
    }

    pub fn video_matrix(&self) -> &[u8; 40] {
        &self.video_matrix
    }

    pub fn color_matrix(&self) -> &[u8; 40] {
        &self.color_matrix
    }

    pub fn write_log(&self) -> &[VicWrite] {
        &self.write_log_previous
    }

    pub fn raster(&self) -> u16 {
        self.raster
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    pub fn cycle_in_line(&self) -> u8 {
        self.cycle
    }

    pub fn badline(&self) -> bool {
        self.badline
    }

    pub fn ba(&self) -> bool {
        self.ba_low
    }

    pub fn rdy(&self) -> bool {
        self.rdy_low
    }

    pub fn take_frame(&mut self) -> bool {
        std::mem::take(&mut self.frame_complete)
    }

    fn badline_condition(&self) -> bool {
        self.regs[0x11] & 0x10 != 0
            && (self.raster & 0x07) == (self.regs[0x11] as u16 & 0x07)
            && (0x30..=0xF7).contains(&self.raster)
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
            vic.begin_cycle();
            vic.tick(&mut bus);
        }

        assert!(vic.irq());
        assert_ne!(vic.read_register(0xD019) & 0x01, 0);
        vic.write_register(0xD019, 0x01);
        assert!(!vic.irq());
    }

    #[test]
    fn acknowledged_raster_irq_is_not_reasserted_by_tick() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = Vic::new();
        let mut bus = bus(&ram, &color_ram, &chargen);

        vic.write_register(0xD012, 100);
        vic.write_register(0xD01A, 0x01);
        for _ in 0..(63 * 100) {
            vic.begin_cycle();
            vic.tick(&mut bus);
        }

        vic.begin_cycle();
        assert!(vic.irq(), "compare flag must be set on line 100");
        vic.write_register(0xD019, 0x01);
        assert!(!vic.irq(), "writing D019 must acknowledge the flag");

        vic.tick(&mut bus);
        assert!(!vic.irq(), "tick must not re-raise an acknowledged flag");
    }

    #[test]
    fn raster_irq_fires_on_line_300() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = Vic::new();
        let mut bus = bus(&ram, &color_ram, &chargen);

        vic.write_register(0xD011, 0x80 | 0x1B);
        vic.write_register(0xD012, 44);
        vic.write_register(0xD01A, 0x01);

        for _ in 0..(63 * 299) {
            vic.begin_cycle();
            vic.tick(&mut bus);
        }
        vic.write_register(0xD019, 0x01);
        for _ in 0..64 {
            vic.begin_cycle();
            vic.tick(&mut bus);
        }

        assert_eq!(vic.raster(), 300);
        assert!(vic.irq());
    }

    #[test]
    fn text_mode_renders_character() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400 + 80] = 1;
        color_ram[80] = 1;
        for byte in &mut chargen[8..16] {
            *byte = 0xFF;
        }

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..(63 * 67 + 55) {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(32, 51), 0x00FF_FFFF);
        assert_eq!(vic.framebuffer().get(0, 51), 0x0000_0000);
    }

    #[test]
    fn border_color_changes_are_drawn_per_cycle() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x00);
        vic.raster = 51;
        let mut bus = bus(&ram, &color_ram, &chargen);

        // Запись $D020 на такте 6 должна попасть в левый бордюр этой же
        // строки (такты 11..14), а не только со следующей строки.
        for _ in 0..6 {
            vic.tick(&mut bus);
        }
        vic.write_register(0xD020, 0x01);
        for _ in 0..6 {
            vic.tick(&mut bus);
        }
        // Запись в середине левого бордюра красит только оставшиеся пиксели.
        vic.write_register(0xD020, 0x02);
        for _ in 0..51 {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(0, 35), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(7, 35), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(8, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(31, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(352, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(383, 35), PALETTE[2]);
    }

    #[test]
    fn yscroll_split_hides_badline_and_keeps_rc_stable() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        // Строка 0 экрана — символ 1 (заполнена только 7-я линия глифа),
        // строка 1 — символ 2 (линия 0 = 0x80, остальные пустые).
        ram[0x0400..0x0428].fill(1);
        ram[0x0428..0x0450].fill(2);
        color_ram[0..40].fill(1);
        color_ram[40..80].fill(2);
        chargen[8 + 7] = 0xFF;
        chargen[16] = 0x80;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B); // DEN + RSEL + yscroll=3
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        let mut bus = bus(&ram, &color_ram, &chargen);

        while vic.raster() < 61 {
            if vic.raster() == 58 && vic.cycle_in_line() == 39 {
                // Как в Maniac Mansion: меняем YSCROLL перед плохой
                // строкой 59, чтобы подавить c-access.
                vic.write_register(0xD011, 0x1C);
            }
            vic.tick(&mut bus);
        }

        // Raster 58 (fb 42) — последняя линия строки 0: RC=7 на всю ширину,
        // хотя YSCROLL уже изменён в середине строки.
        assert_eq!(vic.framebuffer().get(32, 42), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(330, 42), PALETTE[1]);
        // Raster 59 (fb 43) — idle-строка: фон, без старой матрицы.
        assert_eq!(vic.framebuffer().get(32, 43), PALETTE[6]);
        // Raster 60 (fb 44) — новая badline: строка 1, RC=0.
        assert_eq!(vic.framebuffer().get(32, 44), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(33, 44), PALETTE[6]);
    }

    #[test]
    fn mid_line_csel_change_keeps_line_geometry() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        vic.raster = 51;
        vic.badline = true;
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..20 {
            vic.tick(&mut bus);
        }
        vic.write_register(0xD016, 0x00); // CSEL=0 mid-line
        for _ in 0..35 {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(72, 35), PALETTE[6], "no border hole");
        assert_eq!(vic.framebuffer().get(80, 35), PALETTE[6]);
    }

    #[test]
    fn sprite_renders_from_tick_path() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        ram[0x07F8] = 0x20;
        ram[0x0800] = 0x80;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 51);
        vic.write_register(0xD027, 0x02);
        vic.raster = 51;
        let mut bus = bus(&ram, &color_ram, &chargen);

        // Спрайт с Y=51 появляется со следующей строки (raster 52),
        // а X-координата сдвинута на +8 относительно окна framebuffer.
        for _ in 0..(63 + 60) {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(108, 36), PALETTE[2]);
    }

    #[test]
    fn sprite_dma_stalls_reads_on_slot_window() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        ram[0x07F8] = 0x20;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x08); // DEN=0: без badline
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD001, 100);
        vic.raster = 100;
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..63 {
            vic.tick(&mut bus);
        }
        assert_eq!(vic.raster(), 101);

        let mut rdy = Vec::new();
        let mut ba = Vec::new();
        for cycle in 0..63u8 {
            assert_eq!(vic.cycle_in_line(), cycle);
            if vic.rdy() {
                rdy.push(cycle);
            }
            if vic.ba() {
                ba.push(cycle);
            }
            vic.tick(&mut bus);
        }
        let expected: Vec<u8> = (54..=58).collect();
        assert_eq!(rdy, expected, "RDY на окне слота спрайта 0");
        assert_eq!(ba, expected, "BA на окне слота спрайта 0");
    }

    #[test]
    fn sprite_y_write_mid_line_keeps_current_line_and_starts_next() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        ram[0x07F8] = 0x20;
        // Разные строки спрайта: row0 — пиксель 1, row19 — пиксель 0,
        // row20 — пиксели 0 и 1.
        ram[0x0800 + 0 * 3] = 0b0100_0000;
        ram[0x0800 + 19 * 3] = 0b1000_0000;
        ram[0x0800 + 20 * 3] = 0b1100_0000;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 104);
        vic.write_register(0xD027, 0x02);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x00);
        vic.raster = 100;
        let mut bus = bus(&ram, &color_ram, &chargen);

        while vic.raster < 127 {
            if vic.raster == 124 && vic.cycle_in_line() == 33 {
                // Мультиплексор IK+: в середине строки переписывает Y
                // спрайта на следующую полосу.
                vic.write_register(0xD001, 125);
            }
            vic.tick(&mut bus);
        }

        assert_eq!(
            vic.framebuffer().get(108, 108),
            PALETTE[2],
            "строка raster 124 не должна пропадать после записи Y (row 19 старой полосы)"
        );
        assert_eq!(
            vic.framebuffer().get(108, 109),
            PALETTE[2],
            "row 20 старой полосы на raster 125"
        );
        assert_eq!(
            vic.framebuffer().get(109, 109),
            PALETTE[2],
            "второй пиксель row 20"
        );
        assert_eq!(
            vic.framebuffer().get(108, 110),
            PALETTE[0],
            "новая полоса начинается с row 0"
        );
        assert_eq!(
            vic.framebuffer().get(109, 110),
            PALETTE[2],
            "row 0 новой полосы на raster 126"
        );
    }

    #[test]
    fn mid_line_d011_change_affects_later_chunks() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        ram[0x0400] = 2;
        ram[0x0400 + 21] = 2;
        color_ram[0] = 1;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        vic.raster = 51;
        vic.badline = true;
        let mut bus = bus(&ram, &color_ram, &chargen);

        for _ in 0..20 {
            vic.tick(&mut bus);
        }
        vic.write_register(0xD011, 0x3B); // bitmap from the next chunk
        for _ in 0..40 {
            vic.tick(&mut bus);
        }

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6], "left stays text");
        assert_eq!(
            vic.framebuffer().get(200, 35),
            PALETTE[2],
            "right uses bitmap color"
        );
    }

    #[test]
    fn chargen_visibility_depends_on_vic_bank() {
        for bank in 0u16..4 {
            let bank_base = (bank << 14) as usize;
            let mut ram = [0u8; 65536];
            let mut color_ram = [0u8; 1024];
            let mut chargen = [0u8; 4096];
            ram[bank_base + 0x0400 + 80] = 1;
            color_ram[80] = 1;
            if bank == 0 || bank == 2 {
                // В банках 0 и 2 VIC видит CHARGEN.
                chargen[8..16].fill(0xFF);
            } else {
                // В банках 1 и 3 по этому адресу RAM с кастомным шрифтом.
                ram[bank_base + 0x1000 + 8..bank_base + 0x1000 + 16].fill(0xFF);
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
                bank_base: bank << 14,
            };

            for _ in 0..(63 * 67 + 55) {
                vic.tick(&mut bus);
            }

            assert_eq!(
                vic.framebuffer().get(32, 51),
                0x00FF_FFFF,
                "шрифт в VIC-банке {bank}"
            );
        }
    }
}
