use c64_core::d64::D64;
use c64_core::keyboard::Key;
use c64_core::roms::Roms;
use c64_core::system::System;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir)
        .unwrap_or_else(|error| panic!("disk-write-тест требует ROM в roms/: {error}"))
}

fn boot_with_work_disk() -> System {
    let mut system = System::new(load_roms());
    system
        .attach_drive(D64::blank(b"TESTDISK        ", b'A', b'B'))
        .unwrap();
    for _ in 0..250 {
        system.run_frame();
    }
    system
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

fn key_for_char(character: char) -> Option<Key> {
    Some(match character {
        'A' => Key::A,
        'B' => Key::B,
        'C' => Key::C,
        'D' => Key::D,
        'E' => Key::E,
        'F' => Key::F,
        'G' => Key::G,
        'H' => Key::H,
        'I' => Key::I,
        'J' => Key::J,
        'K' => Key::K,
        'L' => Key::L,
        'M' => Key::M,
        'N' => Key::N,
        'O' => Key::O,
        'P' => Key::P,
        'Q' => Key::Q,
        'R' => Key::R,
        'S' => Key::S,
        'T' => Key::T,
        'U' => Key::U,
        'V' => Key::V,
        'W' => Key::W,
        'X' => Key::X,
        'Y' => Key::Y,
        'Z' => Key::Z,
        '0' => Key::Num0,
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        '6' => Key::Num6,
        '7' => Key::Num7,
        '8' => Key::Num8,
        '9' => Key::Num9,
        ' ' => Key::Space,
        ',' => Key::Comma,
        ':' => Key::Colon,
        '.' => Key::Period,
        '/' => Key::Slash,
        '=' => Key::Equal,
        '+' => Key::Plus,
        '-' => Key::Minus,
        '@' => Key::At,
        '*' => Key::Star,
        _ => return None,
    })
}

/// Вводит текст в BASIC. `"` на C64 — Shift+2, `$` — Shift+4.
fn type_text(system: &mut System, text: &str) {
    for character in text.chars() {
        match character {
            '"' => press_shifted(system, Key::Num2),
            '$' => press_shifted(system, Key::Num4),
            '\r' | '\n' => press(system, Key::Return),
            _ => press(
                system,
                key_for_char(character).unwrap_or_else(|| panic!("нет клавиши для {character:?}")),
            ),
        }
    }
}

fn screen_text(ram: &[u8; 65536]) -> String {
    let mut text = String::new();
    for row in 0..25 {
        let line: String = (0..40)
            .map(|column| {
                let byte = ram[0x0400 + row * 40 + column];
                match byte {
                    0x01..=0x1A => (b'A' + byte - 1) as char,
                    0x20 => ' ',
                    0x30..=0x39 => byte as char,
                    0x2A => '*',
                    0x2C => ',',
                    0x22 => '"',
                    0x3A => ':',
                    0x3F => '?',
                    0x2F => '/',
                    0x24 => '$',
                    0x2E => '.',
                    0x3D => '=',
                    0x2B => '+',
                    0x2D => '-',
                    0x40 => '@',
                    _ => '.',
                }
            })
            .collect();
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn run_frames(system: &mut System, count: usize) {
    for _ in 0..count {
        system.run_frame();
    }
}

#[test]
fn kernal_saves_and_reloads_prg() {
    let mut system = boot_with_work_disk();
    type_text(&mut system, "10 PRINT 42\r");
    type_text(&mut system, "SAVE\"TEST\",8\r");
    run_frames(&mut system, 300);

    system.drive_mut().unwrap().commit().unwrap();
    let image = system.drive().unwrap().image().unwrap();
    let file = image.file("TEST").expect("SAVE должен создать TEST");
    assert_eq!(
        &file[..2],
        &[0x01, 0x08],
        "PRG должен начинаться с адреса загрузки $0801"
    );
    assert!(file.len() > 2, "файл не должен быть пустым");

    // Очищаем экран, чтобы вывод RUN нельзя было спутать с набранной
    // ранее строкой 10 PRINT 42.
    press_shifted(&mut system, Key::Home);
    type_text(&mut system, "LOAD\"TEST\",8\r");
    run_frames(&mut system, 300);
    type_text(&mut system, "RUN\r");
    run_frames(&mut system, 60);

    let screen = screen_text(system.ram());
    assert!(
        screen.contains("42"),
        "RUN после LOAD должен напечатать 42; экран:\n{screen}"
    );
}

/// Форматирование диска через DOS: OPEN 15,8,15,"N:NEW,ID":CLOSE 15.
/// Занимает около минуты в debug-сборке: DOS пишет все дорожки.
#[test]
fn dos_format_creates_named_disk() {
    let mut system = boot_with_work_disk();
    type_text(&mut system, "OPEN15,8,15,\"N:NEW,ID\":CLOSE15\r");

    let mut frames = 0;
    let mut saw_motor = false;
    while frames < 20_000 {
        system.run_frame();
        frames += 1;
        let motor = system.drive().unwrap().motor();
        saw_motor |= motor;
        if saw_motor && !motor && screen_text(system.ram()).contains("READY.") {
            break;
        }
    }
    assert!(saw_motor, "DOS должен был включить мотор дисковода");
    assert!(frames < 20_000, "форматирование не завершилось");

    system.drive_mut().unwrap().commit().unwrap();
    let image = system.drive().unwrap().image().unwrap();
    let bam = image.sector(18, 0).expect("BAM должен существовать");
    let name = String::from_utf8_lossy(&bam[0x90..0xA0]);
    assert!(
        name.starts_with("NEW"),
        "после N:NEW,ID имя диска должно быть NEW, получено {name:?}"
    );
    assert_eq!(&bam[0xA2..0xA4], b"ID", "ID диска должен быть ID");
    assert!(
        image.directory().is_empty(),
        "после форматирования каталог пуст"
    );
    for track in 1..=35u8 {
        let entry = &bam[4 + (track as usize - 1) * 4..][..4];
        let bits: u32 = entry[1..4].iter().map(|byte| byte.count_ones()).sum();
        assert_eq!(
            entry[0] as u32, bits,
            "BAM дорожки {track} должен быть согласован"
        );
    }
}

#[test]
fn attach_drive_requires_dos_rom() {
    let mut roms = load_roms();
    roms.dos1541 = None;
    let mut system = System::new(roms);
    let error = system
        .attach_drive(D64::blank(b"TESTDISK        ", b'A', b'B'))
        .unwrap_err();
    assert!(error.contains("dos1541"), "неожиданная ошибка: {error}");
}

#[test]
fn save_on_full_disk_reports_error() {
    let mut system = System::new(load_roms());
    let blank = D64::blank(b"FULLDISK        ", b'A', b'B');
    let mut bytes = blank.to_bytes();
    let bam = 17 * 21 * 256;
    for track in 1..=35 {
        let entry = bam + 4 + (track - 1) * 4;
        bytes[entry] = 0;
        bytes[entry + 1..entry + 4].fill(0);
    }
    system
        .attach_drive(D64::from_bytes(&bytes).unwrap())
        .unwrap();
    run_frames(&mut system, 250);

    type_text(&mut system, "10 PRINT 42\r");
    type_text(&mut system, "SAVE\"TEST\",8\r");
    run_frames(&mut system, 300);

    let mut error = Vec::new();
    for addr in 0x02D5..0x02FD {
        error.push(system.drive_mut().unwrap().read(addr));
    }
    let error = String::from_utf8_lossy(&error);
    system.drive_mut().unwrap().commit().unwrap();
    let image = system.drive().unwrap().image().unwrap();
    assert!(
        image.directory().is_empty(),
        "на полном диске файл не должен появиться"
    );
    assert!(
        error.contains("ERROR") || error.contains("67") || error.contains("72"),
        "DOS должен сообщить об ошибке; буфер: {error:?}"
    );
}
