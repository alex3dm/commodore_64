use c64_core::bus::{Bus, CpuBus};
use c64_core::cart::Cart;
use c64_core::cia::Cia;
use c64_core::joystick::{JoystickButton, JoystickPort};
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
            cart: None,
        };
        bus.write(0xA000, 0x5A);
    }

    assert_eq!(ram[0xA000], 0x5A);
    assert_eq!(roms.basic[0], 0x00, "ROM под банком не должен меняться");
}

fn cart_with_byte(value: u8) -> Cart {
    let mut bank = [0xEA; 0x2000];
    bank[0] = value;
    let mut crt = Vec::new();
    crt.extend_from_slice(b"C64 CARTRIDGE   ");
    crt.extend_from_slice(&0x40u32.to_be_bytes());
    crt.extend_from_slice(&0x0100u16.to_be_bytes());
    crt.extend_from_slice(&0u16.to_be_bytes());
    crt.push(0); // EXROM active
    crt.push(1); // GAME inactive
    crt.extend_from_slice(&[0u8; 6]);
    crt.extend_from_slice(&[0u8; 32]);
    crt.extend_from_slice(b"CHIP");
    crt.extend_from_slice(&(16 + bank.len() as u32).to_be_bytes());
    crt.extend_from_slice(&0u16.to_be_bytes());
    crt.extend_from_slice(&0u16.to_be_bytes());
    crt.extend_from_slice(&0x8000u16.to_be_bytes());
    crt.extend_from_slice(&(bank.len() as u16).to_be_bytes());
    crt.extend_from_slice(&bank);
    Cart::from_crt(&crt).unwrap()
}

#[test]
fn normal_cart_write_goes_to_ram_under_rom() {
    let cart = cart_with_byte(0x99);
    let roms = fake_roms();
    let mut ram = [0u8; 65536];
    let mut color_ram = [0u8; 1024];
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
            cart: Some(&cart),
        };
        assert_eq!(bus.read(0x8000), 0x99);
        bus.write(0x8000, 0x5A);
        assert_eq!(bus.read(0x8000), 0x99);
    }

    assert_eq!(ram[0x8000], 0x5A);
}

#[test]
fn joystick_two_appears_on_cia1_port_a() {
    let mut system = System::new(fake_roms());
    system
        .joystick_mut()
        .set(JoystickPort::Two, JoystickButton::Up, true);
    system.cia1_mut().write(0x02, 0x00); // DDRA: входы
    system.tick();

    assert_eq!(system.cia1().port_a() & 0x01, 0);
    assert_eq!(system.cia1().port_a() & 0x02, 0x02);
}

#[test]
fn joystick_one_appears_on_cia1_port_b() {
    let mut system = System::new(fake_roms());
    system
        .joystick_mut()
        .set(JoystickPort::One, JoystickButton::Fire, true);
    system.cia1_mut().write(0x03, 0x00); // DDRB: входы
    system.tick();

    assert_eq!(system.cia1().port_b() & 0x10, 0);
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
            cart: None,
        };
        bus.write(0xD020, 0x03);
    }

    assert_eq!(ram[0xD020], 0x00);
    assert_eq!(vic.read_register(0xD020), 0x03);
}

#[test]
fn all_ram_port_routes_d000_to_ram() {
    let mut ram = [0u8; 65536];
    ram[0xD020] = 0x11;
    ram[0xD800] = 0x44;
    ram[0xDFFF] = 0x22;
    let mut color_ram = [0u8; 1024];
    color_ram[0] = 0x0A;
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
            cpu_port: 0x34,
            cart: None,
        };
        assert_eq!(bus.read(0xD020), 0x11);
        assert_eq!(bus.read(0xD800), 0x44);
        assert_eq!(bus.read(0xDFFF), 0x22);
        bus.write(0xD020, 0x33);
        bus.write(0xD800, 0x55);
        bus.write(0xDFFF, 0x66);
    }

    assert_eq!(ram[0xD020], 0x33);
    assert_eq!(ram[0xD800], 0x55);
    assert_eq!(ram[0xDFFF], 0x66);
    assert_eq!(vic.read_register(0xD020), 0x00);
    assert_eq!(color_ram[0], 0x0A);
}

#[test]
fn cia_timer_irq_is_visible_on_underflow_cycle() {
    let mut system = System::new(fake_roms());
    system.cia1_mut().write(0x04, 1); // Timer A low
    system.cia1_mut().write(0x05, 0); // Timer A high
    system.cia1_mut().write(0x0E, 0x11); // start + force load
    system.cia1_mut().write(0x0D, 0x81); // enable Timer A IRQ
    assert!(
        !system.cpu_irq_line(),
        "IRQ line must be low before underflow"
    );

    system.tick();
    assert!(
        !system.cia1().irq(),
        "latch=1 underflows on the second tick (period latch+1)"
    );
    assert!(!system.cpu_irq_line());

    system.tick();

    assert!(system.cia1().irq(), "timer A flag must be set");
    assert!(
        system.cpu_irq_line(),
        "CPU must see the IRQ on the same tick"
    );
}

#[test]
fn cia_and_vic_irq_collide_on_same_tick() {
    let mut system = System::new(fake_roms());
    system.vic_mut().write_register(0xD012, 65);
    system.vic_mut().write_register(0xD01A, 0x01);
    while system.vic().raster() != 65 {
        system.tick();
    }

    system.cia1_mut().write(0x04, 1);
    system.cia1_mut().write(0x05, 0);
    system.cia1_mut().write(0x0E, 0x11);
    system.cia1_mut().write(0x0D, 0x81);

    system.tick();
    system.tick();

    assert!(system.vic().irq(), "raster IRQ must be pending");
    assert!(system.cia1().irq(), "timer IRQ must be pending");
    assert!(system.cpu_irq_line(), "CPU must see both sources");
}
