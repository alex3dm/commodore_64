//! Графический конвейер VIC-II: текстовый режим и режимы M3.

use super::{border, Vic, VicBus, PALETTE};
#[cfg(test)]
use super::sprites;

#[cfg(test)]
pub(super) fn render_line(vic: &mut Vic, y: u16, bus: &VicBus) {
    let fb_y = y.saturating_sub(border::RASTER_CROP_TOP);
    border::paint(vic, fb_y);
    vic.line_foreground.fill(false);
    vic.line_geometry = border::geometry(vic);

    let Some(geometry) = vic.line_geometry else {
        return;
    };
    let window = border::window_for(vic, geometry);
    let yscroll = (vic.regs[0x11] & 0x07) as u16;
    let (row, line_in_char) = char_position(y, yscroll, window.rows);
    vic.display_state = true;
    vic.vc_base = row * 40;
    vic.rc = line_in_char as u8;

    for chunk in 0..(window.width / 8) {
        render_chunk(vic, y, chunk as u8, bus);
    }

    let foreground = vic.line_foreground;
    sprites::render(vic, fb_y, &foreground);
}

/// Рисует один 8-пиксельный кусок видимой строки. Регистры читаются
/// в момент вызова, поэтому изменения D011/D016/D018 внутри строки
/// попадают в соответствующие куски.
pub(super) fn render_chunk(vic: &mut Vic, y: u16, chunk: u8, bus: &VicBus) {
    let Some(geometry) = vic.line_geometry else {
        return;
    };
    let window = border::window_for(vic, geometry);
    let x_start = geometry.left + chunk as u16 * 8;
    let x_end = (x_start + 8).min(geometry.left + geometry.width);
    if x_start >= x_end {
        return;
    }
    let fb_y = y.saturating_sub(border::RASTER_CROP_TOP);

    let background = (vic.regs[0x21] & 0x0F) as usize;
    let den = vic.regs[0x11] & 0x10 != 0;
    if !den {
        for x in x_start..x_end {
            vic.framebuffer
                .set(x as usize, fb_y as usize, PALETTE[background]);
            vic.line_foreground[x as usize] = false;
        }
        return;
    }

    if !vic.display_state {
        for x in x_start..x_end {
            vic.framebuffer
                .set(x as usize, fb_y as usize, PALETTE[background]);
            vic.line_foreground[x as usize] = false;
        }
        return;
    }

    let ecm = vic.regs[0x11] & 0x40 != 0;
    let bmm = vic.regs[0x11] & 0x20 != 0;
    let mcm = vic.regs[0x16] & 0x10 != 0;
    let bitmap_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 3) as u16 & 0x01) << 13);
    let row = ((vic.vc_base / 40) % window.rows) as u16;
    let line_in_char = vic.rc as u16;
    let invalid = ecm && (bmm || mcm);

    for x in x_start..x_end {
        // XSCROLL сдвигает изображение вправо внутри неподвижного окна
        // (так же, как VIC-II/VICE): слева появляется полоса фона, а
        // правый край знакомест обрезается бордюром, а не заворачивается.
        let relative = x as i32 - window.left as i32 - window.xscroll as i32;
        let x_in = relative.max(0) as u16;
        let col = x_in / 8;
        if relative < 0 || col >= window.cols {
            vic.line_foreground[x as usize] = false;
            vic.framebuffer
                .set(x as usize, fb_y as usize, PALETTE[background]);
            continue;
        }
        let xpix = x_in % 8;
        let screen_index = (row * 40 + col) as usize;
        let screen_byte = vic.video_matrix[col as usize];
        let color_nibble = (vic.color_matrix[col as usize] & 0x0F) as usize;

        let (color_index, is_foreground) = if invalid {
            (0, false)
        } else if !bmm {
            render_text_pixel(
                vic,
                bus,
                screen_byte,
                color_nibble,
                line_in_char,
                xpix,
                ecm,
                mcm,
            )
        } else {
            render_bitmap_pixel(
                bus,
                bitmap_base,
                screen_index,
                line_in_char,
                screen_byte,
                color_nibble,
                xpix,
                mcm,
                background,
            )
        };

        vic.line_foreground[x as usize] = is_foreground;
        vic.framebuffer
            .set(x as usize, fb_y as usize, PALETTE[color_index]);
    }
}

/// Позиция знакоместа для raster-линии (только для тестового рендера
/// целой строки в обход тактового автомата VIC).
#[cfg(test)]
fn char_position(raster: u16, yscroll: u16, rows: u16) -> (u16, u16) {
    let delta = raster.saturating_sub(0x30 + yscroll);
    ((delta / 8) % rows, delta % 8)
}

/// c-access на badline: заполняет видео-матрицу и color RAM на строку.
pub(super) fn fill_matrix(vic: &mut Vic, bus: &VicBus) {
    let screen_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 4) as u16 & 0x0F) << 10);

    for col in 0..40usize {
        let screen_index = (vic.vc_base as usize + col) & 0x03FF;
        vic.video_matrix[col] =
            bus.ram[(screen_base as usize + screen_index) & 0xFFFF];
        vic.color_matrix[col] = bus.color_ram[screen_index & 0x3FF] & 0x0F;
    }
}

fn render_text_pixel(
    vic: &Vic,
    bus: &VicBus,
    screen_byte: u8,
    color_nibble: usize,
    line_in_char: u16,
    xpix: u16,
    ecm: bool,
    mcm: bool,
) -> (usize, bool) {
    let background = (vic.regs[0x21] & 0x0F) as usize;
    let char_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 1) as u16 & 0x07) << 11);
    let code = if ecm {
        screen_byte & 0x3F
    } else {
        screen_byte
    };
    let char_addr = char_base
        .wrapping_add(code as u16 * 8)
        .wrapping_add(line_in_char);
    let char_offset = char_addr.wrapping_sub(bus.bank_base) & 0x3FFF;
    // CHARGEN виден VIC только в банках 0 ($1000) и 2 ($9000). В банках
    // 1 и 3 по этому адресу лежит RAM, где игры держат свой шрифт.
    let chargen_visible = matches!(bus.bank_base, 0x0000 | 0x8000);
    let glyph = if chargen_visible && (0x1000..0x2000).contains(&char_offset) {
        bus.chargen[((char_offset - 0x1000) & 0x0FFF) as usize]
    } else {
        bus.ram[(char_addr as usize) & 0xFFFF]
    };

    let ecm_background = if ecm {
        let selection = (screen_byte >> 6) & 0x03;
        match selection {
            0 => vic.regs[0x21] as usize & 0x0F,
            1 => vic.regs[0x22] as usize & 0x0F,
            2 => vic.regs[0x23] as usize & 0x0F,
            _ => vic.regs[0x24] as usize & 0x0F,
        }
    } else {
        background
    };

    if mcm && color_nibble & 0x08 != 0 {
        let pair = (glyph >> (6 - (xpix / 2) * 2)) & 0x03;
        let foreground = pair >= 2;
        let color = match pair {
            0 => ecm_background,
            1 => vic.regs[0x22] as usize & 0x0F,
            2 => vic.regs[0x23] as usize & 0x0F,
            _ => color_nibble & 0x07,
        };
        (color, foreground)
    } else {
        let bit = (glyph >> (7 - xpix)) & 1;
        if bit != 0 {
            (color_nibble & 0x0F, true)
        } else {
            (ecm_background, false)
        }
    }
}

fn render_bitmap_pixel(
    bus: &VicBus,
    bitmap_base: u16,
    screen_index: usize,
    line_in_char: u16,
    screen_byte: u8,
    color_nibble: usize,
    xpix: u16,
    mcm: bool,
    background: usize,
) -> (usize, bool) {
    let bitmap_addr = bitmap_base
        .wrapping_add((screen_index as u16) * 8)
        .wrapping_add(line_in_char);
    let data = bus.ram[(bitmap_addr as usize) & 0xFFFF];

    if mcm {
        let pair = (data >> (6 - (xpix / 2) * 2)) & 0x03;
        let foreground = pair >= 2;
        let color = match pair {
            0 => background,
            1 => (screen_byte >> 4) as usize & 0x0F,
            2 => screen_byte as usize & 0x0F,
            _ => color_nibble,
        };
        (color, foreground)
    } else {
        let bit = (data >> (7 - xpix)) & 1;
        if bit != 0 {
            ((screen_byte >> 4) as usize & 0x0F, true)
        } else {
            (screen_byte as usize & 0x0F, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup<'a>(
        vic: &mut Vic,
        ram: &'a mut [u8; 65536],
        color_ram: &'a mut [u8; 1024],
        chargen: &'a mut [u8; 4096],
    ) -> VicBus<'a> {
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        vic.raster = 51;
        VicBus {
            ram,
            color_ram,
            chargen,
            bank_base: 0,
        }
    }

    fn render(vic: &mut Vic, bus: &VicBus) {
        for col in 0..40 {
            vic.video_matrix[col] = bus.ram[0x0400 + col];
            vic.color_matrix[col] = bus.color_ram[col] & 0x0F;
        }
        render_line(vic, 51, bus);
    }

    #[test]
    fn render_chunk_fills_visible_line() {
        let ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        chargen[8..16].fill(0xFF);

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        vic.raster = 51;
        let bus = VicBus {
            ram: &ram,
            color_ram: &color_ram,
            chargen: &chargen,
            bank_base: 0,
        };
        vic.video_matrix[0] = 1;
        vic.color_matrix[0] = 1;
        vic.line_geometry = border::geometry(&vic);
        vic.display_state = true;
        vic.vc_base = 0;
        vic.rc = 0;

        for chunk in 0..40 {
            render_chunk(&mut vic, 51, chunk, &bus);
        }

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(0, 35), PALETTE[0]);
    }

    #[test]
    fn multicolor_text_uses_four_colors() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1;
        color_ram[0] = 0x0F; // MC=1, foreground 7
        chargen[8] = 0b00_11_10_01;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x18); // MCM + CSEL
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD022, 0x00);
        vic.write_register(0xD023, 0x02);
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6]);
        assert_eq!(vic.framebuffer().get(34, 35), PALETTE[7]);
        assert_eq!(vic.framebuffer().get(36, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(38, 35), PALETTE[0]);
    }

    #[test]
    fn standard_bitmap_uses_screen_nibbles() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 0x21; // fg 2, bg 1
        ram[0x2000] = 0b1010_1010;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x3B); // BMM + DEN + RSEL
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x18); // screen $0400, bitmap $2000
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(33, 35), PALETTE[1]);
    }

    #[test]
    fn multicolor_bitmap_uses_pair_colors() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 0x21;
        color_ram[0] = 0x03;
        ram[0x2000] = 0b00_01_10_11;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x3B);
        vic.write_register(0xD016, 0x18); // MCM
        vic.write_register(0xD018, 0x18);
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6]);
        assert_eq!(vic.framebuffer().get(34, 35), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(36, 35), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(38, 35), PALETTE[3]);
    }

    #[test]
    fn ecm_text_uses_screen_background_bits() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 0b1100_0001; // фон 3, код 1
        color_ram[0] = 0x07;
        chargen[8] = 0b1111_0000;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x5B); // ECM + DEN + RSEL
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD024, 0x01);
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[7]);
        assert_eq!(vic.framebuffer().get(36, 35), PALETTE[1]);
    }

    #[test]
    fn den_off_shows_background_color() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x08); // RSEL, DEN=0
        vic.write_register(0xD016, 0x08);
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6]);
    }

    #[test]
    fn xscroll_shifts_pixels_right_with_background_gap() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1;
        color_ram[0] = 1;
        chargen[8] = 0x40; // пиксель в позиции 1

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x0B); // CSEL + xscroll=3
        vic.write_register(0xD018, 0x15);
        let bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &bus);

        // XSCROLL сдвигает содержимое вправо: слева полоса фона,
        // пиксель знакоместа 0 (xpix=1) оказывается на 32+3+1=36.
        assert_eq!(vic.framebuffer().get(32, 35), PALETTE[6]);
        assert_eq!(vic.framebuffer().get(34, 35), PALETTE[6]);
        assert_eq!(vic.framebuffer().get(35, 35), PALETTE[6]);
        assert_eq!(vic.framebuffer().get(36, 35), PALETTE[1]);
    }

    #[test]
    fn xscroll_clips_right_edge_without_wrapping() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        // Знакоместо 39: пиксели xpix=0 и xpix=1.
        ram[0x0400 + 39] = 1;
        color_ram[39] = 1;
        chargen[8] = 0xC0;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x0F); // CSEL + xscroll=7
        vic.write_register(0xD018, 0x15);
        let bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &bus);

        // Знакоместо 39 начинается с x=351: виден только xpix=0,
        // xpix=1 уходит за окно (x=352 — уже бордюр), заворота нет.
        assert_eq!(vic.framebuffer().get(351, 35), PALETTE[1]);
        assert_eq!(vic.framebuffer().get(352, 35), PALETTE[0]);
    }

    #[test]
    fn glyph_line_advances_with_raster() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1;
        color_ram[0] = 1;
        chargen[8 + 7] = 0xFF; // заполнена только седьмая линия глифа

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B); // DEN + RSEL + yscroll=3
        vic.write_register(0xD016, 0x08); // CSEL
        vic.write_register(0xD018, 0x15); // chargen в банке 0
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        for col in 0..40 {
            vic.video_matrix[col] = bus.ram[0x0400 + col];
            vic.color_matrix[col] = bus.color_ram[col] & 0x0F;
        }

        render_line(&mut vic, 51, &bus); // первая badline: линия 0 глифа
        assert_eq!(
            vic.framebuffer().get(32, 35),
            PALETTE[6],
            "нулевая линия глифа пустая"
        );

        vic.raster = 58;
        render_line(&mut vic, 58, &bus); // raster + 7: седьмая линия глифа
        assert_eq!(
            vic.framebuffer().get(32, 42),
            PALETTE[1],
            "седьмая линия глифа должна быть видна"
        );
    }

    #[test]
    fn invalid_ecm_bmm_mcm_is_black() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1;
        color_ram[0] = 1;
        chargen[8..16].fill(0xFF);

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x7B); // ECM+BMM
        vic.write_register(0xD016, 0x18); // +MCM
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);

        assert_eq!(vic.framebuffer().get(32, 35), 0);
    }

    #[test]
    fn badline_caches_video_matrix_and_color_ram() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        ram[0x0400] = 0x2A;
        color_ram[0] = 0x03;

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD018, 0x15);
        vic.raster = 51; // первая badline для yscroll=3
        let bus = VicBus {
            ram: &ram,
            color_ram: &color_ram,
            chargen: &chargen,
            bank_base: 0,
        };
        fill_matrix(&mut vic, &bus);

        assert_eq!(vic.video_matrix[0], 0x2A);
        assert_eq!(vic.color_matrix[0], 0x03);
    }

    #[test]
    fn invalid_modes_render_black() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        ram[0x0400] = 1;
        color_ram[0] = 1;
        chargen[8..16].fill(0xFF);

        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x5B); // ECM
        vic.write_register(0xD016, 0x18); // MCM → invalid
        let mut bus = setup(&mut vic, &mut ram, &mut color_ram, &mut chargen);
        render(&mut vic, &mut bus);
        assert_eq!(vic.framebuffer().get(32, 35), 0);

        vic.write_register(0xD011, 0x7B); // ECM+BMM
        vic.write_register(0xD016, 0x08);
        render(&mut vic, &mut bus);
        assert_eq!(vic.framebuffer().get(32, 35), 0);
    }
}
