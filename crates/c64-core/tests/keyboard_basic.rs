use c64_core::keyboard::Key;
use c64_core::roms::Roms;
use c64_core::system::System;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("keyboard-тест требует ROM в roms/: {error}; положите kernal.rom, basic.rom, chargen.rom")
    })
}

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
                0x2B => '+',
                _ => ' ',
            });
        }
        text.push('\n');
    }
    text
}

fn press(system: &mut System, key: Key) {
    system.keyboard_mut().set_key(key, true);
    system.run_frame();
    system.run_frame();
    system.keyboard_mut().set_key(key, false);
    system.run_frame();
    system.run_frame();
}

#[test]
fn basic_print_one_plus_one() {
    let mut system = System::new(load_roms());
    for _ in 0..250 {
        system.run_frame();
    }

    for key in [
        Key::P,
        Key::R,
        Key::I,
        Key::N,
        Key::T,
        Key::Space,
        Key::Num1,
        Key::Plus,
        Key::Num1,
        Key::Return,
    ] {
        press(&mut system, key);
    }

    for _ in 0..20 {
        system.run_frame();
    }

    let text = screen_text(system.ram());
    assert!(text.contains("READY."), "{text}");
    assert!(
        text.lines().any(|line| line.trim() == "2"),
        "BASIC должен вывести 2:\n{text}"
    );
}
