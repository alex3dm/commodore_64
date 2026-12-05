use c64_core::roms::Roms;
use c64_core::system::System;

fn screen_text(ram: &[u8; 65536]) -> String {
    let mut text = String::new();
    for row in 0..25 {
        for col in 0..40 {
            let code = ram[0x0400 + row * 40 + col];
            text.push(match code {
                0x01..=0x1A => (b'A' + code - 1) as char,
                0x30..=0x39 => (b'0' + code - 0x30) as char,
                0x20 => ' ',
                0x2A => '*',
                0x2E => '.',
                _ => ' ',
            });
        }
        text.push('\n');
    }
    text
}

#[test]
fn boots_to_ready() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    let roms = match Roms::load_from_dir(&dir) {
        Ok(roms) => roms,
        Err(error) => {
            eprintln!("пропуск boot-теста: {error}; положите ROM в roms/");
            return;
        }
    };

    let mut system = System::new(roms);
    for _ in 0..200 {
        system.run_frame();
    }

    let text = screen_text(system.ram());
    assert!(text.contains("COMMODORE 64 BASIC V2"), "{text}");
    assert!(text.contains("38911 BASIC BYTES FREE"), "{text}");
    assert!(text.contains("READY."), "{text}");
}
