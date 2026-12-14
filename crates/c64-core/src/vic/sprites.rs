//! Спрайтовый движок VIC-II.

use super::{Vic, VicBus, PALETTE};
use crate::framebuffer::FB_WIDTH;

/// В системе координат спрайтов VIC левый край экранного окна находится
/// на X=24, а в нашем framebuffer окно начинается с x=32.
const SPRITE_X_OFFSET: i32 = 8;

/// Такт линии (phi1), на котором спрайт `sprite` читает указатель и данные.
/// PAL 6569: p-access спрайтов 0..2 на циклах 58/60/62, спрайтов 3..7 —
/// 1/3/5/7/9 следующей линии, то есть с шагом 2 в кольце 63 тактов.
pub(super) fn sprite_fetch_tick(sprite: u8) -> u8 {
    let line = super::CYCLES_PER_LINE as u8;
    (56 + 2 * sprite) % line
}

fn sprite_slot(sprite: u8) -> u8 {
    let line = super::CYCLES_PER_LINE as u8;
    (sprite_fetch_tick(sprite) + 1) % line
}

/// Проверка Y-совпадения (циклы 55/56 VIC-II): включает DMA спрайта.
pub(super) fn check_sprite_dma(vic: &mut Vic) {
    let raster_low = vic.raster as u8;
    for sprite in 0..8u8 {
        let bit = 1u8 << sprite;
        if vic.regs[0x15] & bit == 0 {
            continue;
        }
        let y = vic.regs[sprite as usize * 2 + 1];
        let dma = &mut vic.sprite_dma[sprite as usize];
        if !dma.active && y == raster_low {
            dma.active = true;
            dma.next_row = 0;
            dma.expand_phase = false;
            dma.dma_done = false;
        }
    }
}

/// Цикл 16 линии: выключает DMA спрайтов, закончивших 21 строку.
pub(super) fn finish_dma_lines(vic: &mut Vic) {
    for dma in &mut vic.sprite_dma {
        if dma.dma_done {
            dma.active = false;
            dma.dma_done = false;
        }
    }
}

/// Читает p-access и три s-access байта спрайта на его слоте.
pub(super) fn fetch_sprite(vic: &mut Vic, bus: &VicBus, sprite: u8) {
    let bit = 1u8 << sprite;
    let screen_base = bus
        .bank_base
        .wrapping_add(((vic.regs[0x18] >> 4) as u16 & 0x0F) << 10);
    let pointer =
        bus.ram[(screen_base as usize + 0x3F8 + sprite as usize) & 0xFFFF] as u16;
    let enabled = vic.regs[0x15] & bit != 0;
    let y_expand = vic.regs[0x17] & bit != 0;
    let dma = &mut vic.sprite_dma[sprite as usize];

    if !enabled {
        dma.active = false;
        dma.dma_done = false;
        dma.visible = false;
        dma.data = [0; 3];
        return;
    }
    if !dma.active || dma.next_row >= 21 {
        dma.visible = false;
        dma.data = [0; 3];
        return;
    }

    let row = dma.next_row as u16;
    let data_addr = bus
        .bank_base
        .wrapping_add(pointer * 64)
        .wrapping_add(row * 3);
    dma.data = [
        bus.ram[data_addr as usize & 0xFFFF],
        bus.ram[(data_addr + 1) as usize & 0xFFFF],
        bus.ram[(data_addr + 2) as usize & 0xFFFF],
    ];
    dma.visible = true;

    if y_expand {
        if dma.expand_phase {
            dma.expand_phase = false;
            dma.next_row += 1;
        } else {
            dma.expand_phase = true;
        }
    } else {
        dma.next_row += 1;
    }
    if dma.next_row >= 21 {
        dma.dma_done = true;
    }
}

/// Низкий BA/RDY для спрайтового DMA в этом такте линии.
/// Для активного слота заняты такты s-3..=s+1 (3 такта подвода BA и
/// 2 такта p/s-access).
pub(super) fn sprite_stalls_cpu(vic: &Vic, cycle: u8) -> bool {
    let line = super::CYCLES_PER_LINE as u8;
    for sprite in 0..8u8 {
        if !vic.sprite_dma[sprite as usize].active {
            continue;
        }
        let slot = sprite_slot(sprite);
        let delta = (cycle + line - slot) % line;
        if delta == 60 || delta == 61 || delta == 62 || delta == 0 || delta == 1 {
            return true;
        }
    }
    false
}

/// Рисует спрайты для текущей raster-линии; пиксели пишутся в строку `fb_y`.
pub(super) fn render(vic: &mut Vic, fb_y: u16, foreground: &[bool; FB_WIDTH]) {
    let Some(geometry) = vic.line_geometry else {
        return;
    };
    let window = super::border::window_for(vic, geometry);

    // Битовая маска спрайтов, уже нарисовавших пиксель в колонке.
    let mut occupied = [0u8; FB_WIDTH];
    let mut sprite_sprite = 0u8;
    let mut sprite_data = 0u8;

    // Спрайт 0 имеет наивысший приоритет, поэтому рисуем от 7 к 0.
    for sprite in (0u8..8).rev() {
        let bit = 1u8 << sprite;
        if vic.regs[0x15] & bit == 0 {
            continue;
        }
        let dma = vic.sprite_dma[sprite as usize];
        if !dma.visible {
            continue;
        }
        let bits = (dma.data[0] as u32) << 16
            | (dma.data[1] as u32) << 8
            | dma.data[2] as u32;

        let sprite_x = (vic.regs[sprite as usize * 2] as i32
            | ((((vic.regs[0x10] >> sprite) & 1) as i32) << 8))
            + SPRITE_X_OFFSET;

        let multicolor = vic.regs[0x1C] & bit != 0;
        let x_expand = vic.regs[0x1D] & bit != 0;
        let behind = vic.regs[0x1B] & bit != 0;
        let color = vic.regs[0x27 + sprite as usize] & 0x0F;
        let mc0 = vic.regs[0x25] & 0x0F;
        let mc1 = vic.regs[0x26] & 0x0F;

        let pixels = if multicolor { 12 } else { 24 };
        for pixel in 0..pixels {
            let value = if multicolor {
                (bits >> (22 - pixel * 2)) & 0x03
            } else {
                (bits >> (23 - pixel)) & 0x01
            };
            if value == 0 {
                continue;
            }

            let sprite_color = if multicolor {
                match value {
                    1 => mc0,
                    2 => color,
                    _ => mc1,
                }
            } else {
                color
            };

            let width = if multicolor { 2 } else { 1 };
            let repeat = if x_expand { 2 } else { 1 };
            let base_x = sprite_x + (pixel * width * repeat) as i32;
            for dx in 0..width {
                for r in 0..repeat {
                    let x = base_x + (dx * repeat + r) as i32;
                    if x < 0 || x >= FB_WIDTH as i32 {
                        continue;
                    }
                    let x = x as usize;
                    if x < window.left as usize || x >= (window.left + window.width) as usize {
                        continue;
                    }

                    if foreground[x] {
                        sprite_data |= bit;
                    }
                    if occupied[x] != 0 {
                        sprite_sprite |= occupied[x] | bit;
                    }
                    occupied[x] |= bit;

                    if !(behind && foreground[x]) {
                        vic.framebuffer
                            .set(x, fb_y as usize, PALETTE[sprite_color as usize]);
                    }
                }
            }
        }
    }

    vic.sprite_sprite_collisions |= sprite_sprite;
    vic.sprite_data_collisions |= sprite_data;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vic::render::render_line;

    fn setup() -> Vic {
        let mut vic = Vic::new();
        vic.write_register(0xD011, 0x1B);
        vic.write_register(0xD016, 0x08);
        vic.write_register(0xD018, 0x15);
        vic.write_register(0xD020, 0x00);
        vic.write_register(0xD021, 0x06);
        vic.raster = 67;
        vic
    }

    fn run_events(vic: &mut Vic, bus: &VicBus, last_cycle: u8) {
        for cycle in 0..=last_cycle {
            if cycle == 14 {
                finish_dma_lines(vic);
            }
            if cycle == 53 || cycle == 54 {
                check_sprite_dma(vic);
            }
            for sprite in 0..8u8 {
                if sprite_fetch_tick(sprite) == cycle {
                    fetch_sprite(vic, bus, sprite);
                }
            }
        }
    }

    fn draw(vic: &mut Vic, ram: &[u8; 65536], color_ram: &[u8; 1024], chargen: &[u8; 4096]) {
        let target = vic.raster;
        let bus = VicBus {
            ram,
            color_ram,
            chargen,
            bank_base: 0,
        };
        vic.raster = target.wrapping_sub(1);
        run_events(vic, &bus, 62);
        vic.raster = target;
        run_events(vic, &bus, 54);
        for col in 0..40 {
            vic.video_matrix[col] = ram[0x0400 + 2 * 40 + col];
            vic.color_matrix[col] = color_ram[2 * 40 + col] & 0x0F;
        }
        render_line(vic, target, &bus);
    }

    fn prepare_pointer(ram: &mut [u8; 65536], pointer: u8) {
        ram[0x07F8] = pointer;
    }

    #[test]
    fn sprite_renders_at_position() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;

        let mut vic = setup();
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD027, 0x02);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(108, 51), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(109, 51), PALETTE[6]);
    }

    #[test]
    fn disabled_sprite_is_not_rendered() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;

        let mut vic = setup();
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD027, 0x02);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(108, 51), PALETTE[6]);
    }

    #[test]
    fn sprite_multicolor_and_expansion() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0b01_10_11_00;

        let mut vic = setup();
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD01C, 0x01); // multicolor
        vic.write_register(0xD01D, 0x01); // X expansion
        vic.write_register(0xD027, 0x02);
        vic.write_register(0xD025, 0x04);
        vic.write_register(0xD026, 0x05);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(108, 51), PALETTE[4]);
        assert_eq!(vic.framebuffer().get(112, 51), PALETTE[2]);
        assert_eq!(vic.framebuffer().get(116, 51), PALETTE[5]);
        assert_eq!(vic.framebuffer().get(120, 51), PALETTE[6]);
    }

    #[test]
    fn sprite_uses_ninth_x_bit() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;

        let mut vic = setup();
        vic.write_register(0xD000, 44); // 300 = 256 + 44
        vic.write_register(0xD010, 0x01);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD027, 0x02);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(308, 51), PALETTE[2]);
    }

    #[test]
    fn sprite_is_clipped_by_border() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;

        let mut vic = setup();
        vic.write_register(0xD000, 0);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD027, 0x02);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_eq!(vic.framebuffer().get(8, 51), PALETTE[0]);
    }

    #[test]
    fn sprite_y_expansion_repeats_rows() {
        let mut ram = [0u8; 65536];
        let color_ram = [0u8; 1024];
        let chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;

        let mut vic = setup();
        vic.write_register(0xD000, 100);
        vic.write_register(0xD001, 66);
        vic.write_register(0xD015, 0x01);
        vic.write_register(0xD017, 0x01);
        vic.write_register(0xD027, 0x02);

        vic.raster = 67;
        draw(&mut vic, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(108, 51), PALETTE[2]);

        vic.raster = 68;
        draw(&mut vic, &ram, &color_ram, &chargen);
        assert_eq!(vic.framebuffer().get(108, 52), PALETTE[2]);
    }

    #[test]
    fn sprite_priority_respects_foreground() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;
        ram[0x07F9] = 0x20;
        ram[0x0459] = 1;
        color_ram[89] = 1;
        chargen[8..16].fill(0xFF);

        for (priority, expected) in [(0x00, PALETTE[2]), (0x01, PALETTE[1])] {
            let mut vic = setup();
            vic.write_register(0xD000, 100);
            vic.write_register(0xD001, 66);
            vic.write_register(0xD015, 0x01);
            vic.write_register(0xD01B, priority);
            vic.write_register(0xD027, 0x02);
            draw(&mut vic, &ram, &color_ram, &chargen);
            assert_eq!(
                vic.framebuffer().get(108, 51),
                expected,
                "priority {priority}"
            );
        }
    }

    #[test]
    fn sprite_collisions_set_and_clear_flags() {
        let mut ram = [0u8; 65536];
        let mut color_ram = [0u8; 1024];
        let mut chargen = [0u8; 4096];
        prepare_pointer(&mut ram, 0x20);
        ram[0x0800] = 0x80;
        ram[0x07F9] = 0x20;
        ram[0x0459] = 1;
        color_ram[89] = 1;
        chargen[8..16].fill(0xFF);

        let mut vic = setup();
        for sprite in 0..2 {
            vic.write_register(0xD000 + sprite * 2, 100);
            vic.write_register(0xD001 + sprite * 2, 66);
            vic.write_register(0xD027 + sprite, (0x02 + sprite) as u8);
        }
        vic.write_register(0xD015, 0x03);
        draw(&mut vic, &ram, &color_ram, &chargen);

        assert_ne!(vic.read_register(0xD01E) & 0x03, 0, "sprite-sprite");
        assert_ne!(vic.read_register(0xD01F) & 0x01, 0, "sprite-background");
        assert_eq!(vic.read_register(0xD01E), 0, "чтение сбрасывает");
    }
}
