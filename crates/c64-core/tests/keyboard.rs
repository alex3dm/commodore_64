use c64_core::keyboard::Key;
use c64_core::roms::Roms;
use c64_core::system::System;

fn fake_roms(nmi_vector: u16) -> Roms {
    let mut kernal = Box::new([0xEA; 8192]);
    // NMI-обработчик в $E100: INC $02; RTI — считает входы в NMI.
    kernal[0x100] = 0xE6;
    kernal[0x101] = 0x02;
    kernal[0x102] = 0x40;
    kernal[0x1FFA] = nmi_vector as u8;
    kernal[0x1FFB] = (nmi_vector >> 8) as u8;
    kernal[0x1FFC] = 0x00;
    kernal[0x1FFD] = 0xE0;
    Roms {
        kernal,
        basic: Box::new([0u8; 8192]),
        chargen: Box::new([0u8; 4096]),
        dos1541: None,
    }
}

#[test]
fn system_feeds_cia1_rows() {
    let mut system = System::new(fake_roms(0xE100));
    system.keyboard_mut().set_key(Key::A, true);
    system.cia1_mut().write(0x02, 0xFF); // DDRA: outputs
    system.cia1_mut().write(0x00, 0xFD); // низкая колонка PA1
    system.tick();

    assert_eq!(
        system.cia1().port_b() & 0x04,
        0,
        "строка A должна быть низкой"
    );
    assert_eq!(
        system.cia1().port_b() & 0x08,
        0x08,
        "остальные строки высокие"
    );

    system.keyboard_mut().set_key(Key::A, false);
    system.tick();
    assert_eq!(
        system.cia1().port_b() & 0x04,
        0x04,
        "отпущенная A не должна тянуть строку вниз"
    );
}

#[test]
fn restore_generates_one_nmi() {
    let mut system = System::new(fake_roms(0xE100));
    // RAM при старте заполнена псевдослучайными байтами, поэтому считаем
    // приращение счётчика, а не абсолютное значение.
    let initial = system.ram()[0x02];

    system.keyboard_mut().set_key(Key::Restore, true);
    for _ in 0..64 {
        system.tick();
    }
    let after_press = system.ram()[0x02];
    assert_eq!(
        after_press,
        initial.wrapping_add(1),
        "RESTORE должен дать ровно один NMI, PC={:04X}",
        system.cpu_pc()
    );

    system.keyboard_mut().set_key(Key::Restore, false);
    for _ in 0..64 {
        system.tick();
    }
    assert_eq!(
        system.ram()[0x02],
        after_press,
        "после отпускания RESTORE новых NMI быть не должно"
    );
}
