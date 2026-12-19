//! Бордерный блок VIC-II (в M3 расширяется до открытия бордюра).

use super::{Vic, PALETTE};
use crate::framebuffer::{FB_HEIGHT, FB_WIDTH};

/// Смещение видимой области: raster 16 соответствует y=0 framebuffer.
/// Поэтому raster 51 (верх окна при RSEL=1) попадает в строку 35.
pub(super) const RASTER_CROP_TOP: u16 = 16;

pub(super) struct Window {
    pub(super) left: u16,
    pub(super) width: u16,
    pub(super) rows: u16,
    pub(super) cols: u16,
    pub(super) yscroll: u16,
    pub(super) xscroll: u16,
}

/// Заливает строку цветом бордюра (для тестового рендера целой строки).
#[cfg(test)]
pub(super) fn paint(vic: &mut Vic, y: u16) {
    paint_slice(vic, y, 0, FB_WIDTH as u16);
}

fn paint_slice(vic: &mut Vic, y: u16, x_start: u16, width: u16) {
    if y >= FB_HEIGHT as u16 {
        return;
    }
    let border = (vic.regs[0x20] & 0x0F) as usize;
    let x_end = (x_start + width).min(FB_WIDTH as u16);
    for x in x_start..x_end {
        vic.framebuffer.set(x as usize, y as usize, PALETTE[border]);
    }
}

/// Рисует 8 пикселей бордюра, приходящиеся на такт `cycle`.
///
/// Кадр обрезан по горизонтали так, что x=0 соответствует такту 11,
/// а x=376..383 — такту 58. Поэтому запись в `$D020` внутри строки
/// влияет только на ещё не нарисованные куски текущей строки.
pub(super) fn paint_cycle(vic: &mut Vic, y: u16, cycle: u8) {
    if !(11..=58).contains(&cycle) {
        return;
    }
    let x_start = (cycle - 11) as u16 * 8;
    paint_slice(vic, y, x_start, 8);
}

/// Геометрия окна, зафиксированная в начале растровой строки.
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub(super) left: u16,
    pub(super) width: u16,
    pub(super) rows: u16,
    pub(super) cols: u16,
}

pub(super) fn geometry(vic: &Vic) -> Option<Geometry> {
    let rsel = vic.regs[0x11] & 0x08 != 0;
    let csel = vic.regs[0x16] & 0x08 != 0;
    let top = if rsel { 35 } else { 39 };
    let height = if rsel { 200 } else { 192 };
    let left = if csel { 32 } else { 40 };
    let width = if csel { 320 } else { 304 };
    let rows = if rsel { 25 } else { 24 };
    let cols = if csel { 40 } else { 38 };
    let y = vic.raster.saturating_sub(RASTER_CROP_TOP);

    if y >= FB_HEIGHT as u16 || y < top || y >= top + height {
        return None;
    }

    Some(Geometry { left, width, rows, cols })
}

pub(super) fn window_for(vic: &Vic, geometry: Geometry) -> Window {
    Window {
        left: geometry.left,
        width: geometry.width,
        rows: geometry.rows,
        cols: geometry.cols,
        yscroll: (vic.regs[0x11] & 0x07) as u16,
        xscroll: (vic.regs[0x16] & 0x07) as u16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vic::render::render_line;

    fn framebuffer(
        vic: &mut Vic,
        y: u16,
        ram: &[u8; 65536],
        color_ram: &[u8; 1024],
        chargen: &[u8; 4096],
    ) {
        let raster = y + RASTER_CROP_TOP;
        vic.raster = raster;
        let bus = super::super::VicBus {
            ram,
            color_ram,
            chargen,
            bank_base: 0,
        };
        render_line(vic, raster, &bus);
    }

    fn base_vic() -> Vic {
        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x03);
        vic.write_register(0xD021, 0x06);
        vic
    }

    #[test]
    fn border_color_and_geometry() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        let mut vic = base_vic();
        framebuffer(&mut vic, 35, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(0, 35), PALETTE[3], "бордюр");
        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6], "экран");
    }

    #[test]
    fn rsel_and_csel_change_window() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];

        let mut vic = base_vic();
        vic.write_register(0xD016, 0x00); // CSEL=0 → 38 колонок
        framebuffer(&mut vic, 35, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(35, 35), PALETTE[3]);
        assert_eq!(vic.framebuffer().get(40, 35), PALETTE[6]);

        let mut vic = base_vic();
        vic.write_register(0xD011, 0x13); // RSEL=0, DEN=1
        framebuffer(&mut vic, 35, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(0, 35), PALETTE[3]);
        framebuffer(&mut vic, 39, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(32, 39), PALETTE[6]);
    }

    #[test]
    fn window_bottom_edges_are_border() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];

        let mut vic = base_vic(); // RSEL=1: окно 35..234
        framebuffer(&mut vic, 234, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(32, 234), PALETTE[6], "низ окна");
        framebuffer(&mut vic, 235, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(32, 235), PALETTE[3], "нижний бордюр");

        let mut vic = base_vic();
        vic.write_register(0xD011, 0x13); // RSEL=0: окно 39..230
        framebuffer(&mut vic, 230, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(32, 230), PALETTE[6], "низ окна RSEL=0");
        framebuffer(&mut vic, 231, &ram, &color_ram, &chargen);
        assert_eq!(
            vic.framebuffer().get(32, 231),
            PALETTE[3],
            "нижний бордюр RSEL=0"
        );
    }
}
