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
