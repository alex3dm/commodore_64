//! Графический конвейер VIC-II: текстовый режим и режимы M3.

use super::{border, sprites, Vic, VicBus, PALETTE};

pub(super) fn render_line(vic: &mut Vic, y: u16, bus: &VicBus) {
    border::paint(vic, y);

    let Some(window) = border::window(vic) else {
        return;
    };

    let background = (vic.regs[0x21] & 0x0F) as usize;
    let den = vic.regs[0x11] & 0x10 != 0;
    if !den {
        for x in window.left..window.left + window.width {
            vic.framebuffer
                .set(x as usize, y as usize, PALETTE[background]);
        }
        sprites::render(vic, y, bus);
        return;
    }

    let screen_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 4) as u16 & 0x0F) << 10);
    let char_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 1) as u16 & 0x07) << 11);
    let line_in_char = ((y - window.top + window.yscroll) % 8) as u16;
    let row = ((y - window.top + window.yscroll) / 8) % window.rows;

    for x in window.left..window.left + window.width {
        let x_in = x - window.left + window.xscroll;
        let col = (x_in / 8) % window.cols;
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
        vic.framebuffer
            .set(x as usize, y as usize, PALETTE[color_index]);
    }

    sprites::render(vic, y, bus);
}
