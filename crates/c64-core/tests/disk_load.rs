use c64_core::d64::D64;
use c64_core::keyboard::Key;
use c64_core::roms::Roms;
use c64_core::system::System;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("disk-тест требует ROM в roms/: {error}")
    })
}

fn test_disk() -> D64 {
    let mut bytes = vec![0u8; 174_848];

    // BAM: каталог 18/1, имя/ID, свободные секторы не важны для чтения.
    let bam = 17 * 21 * 256;
    bytes[bam] = 18;
    bytes[bam + 1] = 1;
    bytes[bam + 2] = 0x41;
    bytes[bam + 0x90..bam + 0x9A].copy_from_slice(b"TESTDISK  ");
    bytes[bam + 0xA2] = b'A';
    bytes[bam + 0xA3] = b'B';

    // Каталог 18/1: одна запись TEST, файл на 1/0.
    let dir = bam + 256;
    bytes[dir] = 0;
    bytes[dir + 1] = 0xFF;
    let entry = dir + 2;
    bytes[entry] = 0x82;
    bytes[entry + 1] = 1;
    bytes[entry + 2] = 0;
    bytes[entry + 3..entry + 19].fill(0xA0);
    bytes[entry + 3..entry + 7].copy_from_slice(b"TEST");
    bytes[entry + 30] = 1;

    // Файл: load address $0400, затем байт-маркер.
    let file = 0;
    bytes[file] = 0;
    bytes[file + 1] = 0;
    bytes[file + 2..file + 5].copy_from_slice(&[0x00, 0x04, 0x42]);

    D64::from_bytes(&bytes).unwrap()
}

fn press(system: &mut System, key: Key) {
    system.keyboard_mut().set_key(key, true);
    system.run_frame();
    system.run_frame();
    system.keyboard_mut().set_key(key, false);
    system.run_frame();
    system.run_frame();
}

fn press_shifted(system: &mut System, key: Key) {
    system.keyboard_mut().set_key(Key::ShiftLeft, true);
    system.keyboard_mut().set_key(key, true);
    system.run_frame();
    system.run_frame();
    system.keyboard_mut().set_key(key, false);
    system.keyboard_mut().set_key(Key::ShiftLeft, false);
    system.run_frame();
    system.run_frame();
}

fn type_load_command(system: &mut System) {
    for key in [Key::L, Key::O, Key::A, Key::D] {
        press(system, key);
    }
    press_shifted(system, Key::Num2); // "
    for key in [Key::T, Key::E, Key::S, Key::T] {
        press(system, key);
    }
    press_shifted(system, Key::Num2); // "
    for key in [Key::Comma, Key::Num8, Key::Comma, Key::Num1, Key::Return] {
        press(system, key);
    }
}

#[test]
fn kernal_loads_prg_from_generated_d64() {
    let mut system = System::new(load_roms());
    system.attach_drive(test_disk()).unwrap();
    for _ in 0..250 {
        system.run_frame();
    }
    type_load_command(&mut system);
    for _ in 0..300 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x42);
}
