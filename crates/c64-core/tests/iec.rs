use c64_core::d64::D64;
use c64_core::roms::Roms;
use c64_core::system::System;

fn fake_roms(with_dos: bool) -> Roms {
    let mut kernal = Box::new([0xEA; 8192]);
    kernal[0x1FFC] = 0x00;
    kernal[0x1FFD] = 0xE0;
    Roms {
        kernal,
        basic: Box::new([0u8; 8192]),
        chargen: Box::new([0u8; 4096]),
        dos1541: with_dos.then(|| Box::new([0u8; 16384])),
    }
}

fn empty_disk() -> D64 {
    D64::from_bytes(&vec![0u8; 174_848]).unwrap()
}

#[test]
fn missing_dos_rom_is_an_error() {
    let mut system = System::new(fake_roms(false));
    assert!(system.attach_drive(empty_disk()).is_err());
}

#[test]
fn drive_attaches_when_dos_rom_is_present() {
    let mut system = System::new(fake_roms(true));
    system.attach_drive(empty_disk()).unwrap();
    assert!(system.drive().is_some());
}
