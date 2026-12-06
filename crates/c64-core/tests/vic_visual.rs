use c64_core::roms::Roms;
use c64_core::system::System;
use std::collections::HashSet;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("visual-тест требует ROM в roms/: {error}; положите kernal.rom, basic.rom, chargen.rom")
    })
}

#[test]
fn boot_screen_has_c64_border_and_background_colors() {
    let mut system = System::new(load_roms());
    for _ in 0..250 {
        system.run_frame();
    }

    let framebuffer = system.framebuffer();
    assert_eq!(
        framebuffer.get(0, 0),
        0x006C_5EB5,
        "бордюр KERNAL — light blue"
    );
    assert!(
        framebuffer.as_slice().contains(&0x0035_2879),
        "на экране должен быть синий фон KERNAL"
    );

    let colors: HashSet<u32> = framebuffer.as_slice().iter().copied().collect();
    assert!(colors.len() >= 2, "экран не должен быть однотонным");
}

#[test]
fn boot_text_rows_are_not_duplicated() {
    let mut system = System::new(load_roms());
    for _ in 0..250 {
        system.run_frame();
    }

    let framebuffer = system.framebuffer();
    let background = 0x0035_2879;
    // Стандартный boot-экран: строки 1, 3 и 5 содержат текст,
    // строки 0, 2, 4 — пустые. Проверяем ровно один 8-пиксельный
    // диапазон на строку; дубликат текста в соседней строке — баг
    // отображения raster-координат.
    for row in 0..8usize {
        let top = 35 + row * 8;
        let mut text_pixels = 0;
        for y in top..top + 8 {
            for x in 32..352 {
                if framebuffer.get(x, y) != background {
                    text_pixels += 1;
                }
            }
        }
        let expected = matches!(row, 1 | 3 | 5);
        if expected {
            assert!(
                text_pixels > 0,
                "строка {row} (y={top}) должна содержать текст"
            );
        } else if row == 6 {
            // В строке 6 может мигать курсор — один блок 8×8.
            assert!(
                text_pixels <= 64,
                "строка {row}: лишний текст, пикселей {text_pixels}"
            );
        } else {
            assert_eq!(
                text_pixels, 0,
                "строка {row} (y={top}) должна быть пустой, пикселей {text_pixels}"
            );
        }
    }
}
