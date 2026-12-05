use c64_core::roms::Roms;
use c64_core::system::System;

fn roms_with_program(program: &[u8]) -> Roms {
    let mut kernal = Box::new([0xEA; 8192]);
    kernal[..program.len()].copy_from_slice(program);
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
fn cpu_program_writes_sid_and_produces_audio() {
    let program = [
        0xA9, 0x00, 0x8D, 0x00, 0xD4, // LDA #$00; STA $D400
        0xA9, 0x10, 0x8D, 0x01, 0xD4, // LDA #$10; STA $D401
        0xA9, 0x21, 0x8D, 0x04, 0xD4, // LDA #$21; STA $D404
        0xA9, 0x0F, 0x8D, 0x18, 0xD4, // LDA #$0F; STA $D418
        0x4C, 0x00, 0xE0,             // JMP $E000 (повторять запись)
    ];
    let mut system = System::new(roms_with_program(&program));
    system.run_frame();

    let mut audio = Vec::new();
    assert_eq!(system.drain_audio(&mut audio), audio.len());
    assert!(audio.len() > 100);
    assert!(audio.iter().any(|&sample| sample.unsigned_abs() > 500));
    assert_eq!(system.drain_audio(&mut Vec::new()), 0);
}

#[test]
fn load_program_writes_ram_and_moves_pc() {
    let mut system = System::new(roms_with_program(&[]));
    let program = [0xA9, 0x42, 0x8D, 0x00, 0x04, 0x4C, 0x05, 0x20];
    system.load_program(0x2000, &program).unwrap();
    system.run_cycles(20);

    assert_eq!(system.ram()[0x0400], 0x42);
    assert!((0x2000..0x2010).contains(&system.cpu_pc()));
    assert!(system.load_program(0xFFFF, &[0xEA, 0xEA]).is_err());
    assert!(system.load_program(0x2000, &[]).is_err());
}
