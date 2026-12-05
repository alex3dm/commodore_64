use c64_core::bus::{Bus, CpuBus};
use c64_core::cia::Cia;
use c64_core::roms::Roms;
use c64_core::sid::Sid;
use c64_core::system::System;
use c64_core::vic::Vic;

fn fake_roms() -> Roms {
    let mut kernal = Box::new([0u8; 8192]);
    kernal[0] = 0xEA; // NOP по $E000
    kernal[0x1FFC] = 0x00; // reset-вектор $E000
    kernal[0x1FFD] = 0xE0;
    Roms {
        kernal,
        basic: Box::new([0u8; 8192]),
        chargen: Box::new([0u8; 4096]),
        dos1541: None,
    }
}

#[test]
fn reset_uses_kernal_vector() {
    let mut system = System::new(fake_roms());
    assert_eq!(system.cpu_pc(), 0xE000);
    system.tick();
    assert_eq!(system.cpu_pc(), 0xE001);
}

#[test]
fn write_under_rom_hits_ram() {
    let mut ram = [0u8; 65536];
    let mut color_ram = [0u8; 1024];
    let roms = fake_roms();
    let mut vic = Vic::new();
    let mut sid = Sid::new();
    let mut cia1 = Cia::new();
    let mut cia2 = Cia::new();

    {
        let mut bus = CpuBus {
            ram: &mut ram,
            color_ram: &mut color_ram,
            roms: &roms,
            vic: &mut vic,
            sid: &mut sid,
            cia1: &mut cia1,
            cia2: &mut cia2,
            cpu_port: 0x37,
        };
        bus.write(0xA000, 0x5A);
    }

    assert_eq!(ram[0xA000], 0x5A);
    assert_eq!(roms.basic[0], 0x00, "ROM под банком не должен меняться");
}

#[test]
fn io_write_does_not_touch_ram() {
    let mut ram = [0u8; 65536];
    let mut color_ram = [0u8; 1024];
    let roms = fake_roms();
    let mut vic = Vic::new();
    let mut sid = Sid::new();
    let mut cia1 = Cia::new();
    let mut cia2 = Cia::new();

    {
        let mut bus = CpuBus {
            ram: &mut ram,
            color_ram: &mut color_ram,
            roms: &roms,
            vic: &mut vic,
            sid: &mut sid,
            cia1: &mut cia1,
            cia2: &mut cia2,
            cpu_port: 0x37,
        };
        bus.write(0xD020, 0x03);
    }

    assert_eq!(ram[0xD020], 0x00);
    assert_eq!(vic.read_register(0xD020), 0x03);
}
