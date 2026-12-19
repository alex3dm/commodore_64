use c64_core::roms::Roms;
use c64_core::system::System;
use c64_core::tape::Tape;

fn dummy_roms() -> Roms {
    Roms {
        kernal: Box::new([0u8; 8192]),
        basic: Box::new([0u8; 8192]),
        chargen: Box::new([0u8; 4096]),
        dos1541: None,
    }
}

fn sense_probe_program() -> [u8; 14] {
    [
        0xA9, 0x10, // LDA #$10
        0x24, 0x01, // BIT $01 — как в KERNAL TapeCheckPlayPressed
        0xAD, 0x01, 0x00, // LDA $01
        0x8D, 0x00, 0x02, // STA $0200
        0xA9, 0x17, // LDA #$17
        0x85, 0x01, // STA $01 (мотор включён)
    ]
}

#[test]
fn system_wires_sense_motor_and_flag() {
    let mut system = System::new(dummy_roms());
    assert!(system.tape().is_none());
    system.attach_tape(Tape::from_pulses(vec![0, 100, 100]).unwrap());
    let mut program = sense_probe_program().to_vec();
    program.extend_from_slice(&[0x4C, 0x0E, 0x02]); // JMP $020E — цикл
    system.load_program(0x0200, &program).unwrap();
    system.run_cycles(30);
    assert_eq!(system.ram()[0x0200] & 0x10, 0, "опрос PLAY включает SENSE=0");
    assert!(system.tape_motor_on());
    assert_ne!(system.cia1().debug_state().icr_flags & 0x10, 0);
    system.reset();
    assert!(system.tape().is_some());
    assert!(!system.tape_motor_on());
    assert_eq!(system.cia1().debug_state().icr_flags & 0x10, 0);
}

#[test]
fn no_tape_keeps_sense_high_and_motor_off() {
    let mut system = System::new(dummy_roms());
    let program = sense_probe_program();
    system.load_program(0x0200, &program).unwrap();
    system.run_cycles(30);
    assert_ne!(system.ram()[0x0200] & 0x10, 0);
    assert!(!system.tape_motor_on());
}
