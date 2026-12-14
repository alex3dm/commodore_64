use c64_core::roms::Roms;
use c64_core::system::System;
use c64_core::vic::{Vic, VicBus};

fn empty_bus<'a>(
    ram: &'a [u8; 65536],
    color_ram: &'a [u8; 1024],
    chargen: &'a [u8; 4096],
) -> VicBus<'a> {
    VicBus {
        ram,
        color_ram,
        chargen,
        bank_base: 0,
    }
}

#[test]
fn badline_asserts_ba_and_rdy_cycles() {
    let ram = [0u8; 65536];
    let color_ram = [0u8; 1024];
    let chargen = [0u8; 4096];
    let mut bus = empty_bus(&ram, &color_ram, &chargen);
    let mut vic = Vic::new();

    vic.write_register(0xD011, 0x10); // DEN=1, yscroll=0

    for _ in 0..(63 * 0x30) {
        vic.tick(&mut bus);
    }
    assert_eq!(vic.raster(), 0x30);
    assert!(vic.badline());

    let mut ba = [false; 63];
    let mut rdy = [false; 63];
    for (cycle, (ba_slot, rdy_slot)) in ba.iter_mut().zip(rdy.iter_mut()).enumerate() {
        *ba_slot = vic.ba();
        *rdy_slot = vic.rdy();
        assert_eq!(vic.cycle_in_line(), cycle as u8);
        vic.tick(&mut bus);
    }

    for cycle in 0..63 {
        let expected = (12..=54).contains(&cycle);
        assert_eq!(ba[cycle], expected, "BA на цикле {cycle}");
        assert_eq!(rdy[cycle], expected, "RDY на цикле {cycle}");
    }
}

fn fake_roms() -> Roms {
    let mut kernal = Box::new([0xEA; 8192]);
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
fn system_stalls_cpu_on_badline_reads() {
    let mut bad = System::new(fake_roms());
    bad.vic_mut().write_register(0xD011, 0x10); // DEN=1, yscroll=0
    bad.run_cycles(63 * 0x30);
    assert!(bad.vic().badline());
    let before = bad.cpu_cycles();
    bad.run_cycles(63);
    let bad_delta = bad.cpu_cycles() - before;

    let mut normal = System::new(fake_roms());
    normal.vic_mut().write_register(0xD011, 0x00); // DEN=0 → не badline
    normal.run_cycles(63 * 0x30);
    let before = normal.cpu_cycles();
    normal.run_cycles(63);
    let normal_delta = normal.cpu_cycles() - before;

    assert_eq!(normal_delta, 63);
    assert!(
        bad_delta < normal_delta,
        "badline должен украсть такты: {bad_delta} против {normal_delta}"
    );
}

#[test]
fn raster_irq_is_visible_on_compare_cycle() {
    let mut system = System::new(fake_roms());
    system.vic_mut().write_register(0xD012, 10);
    system.vic_mut().write_register(0xD01A, 0x01);

    // 63 cycles per line: after 630 ticks the VIC is at line 10, cycle 0,
    // and the next tick is the compare cycle.
    for _ in 0..630 {
        system.tick();
    }
    assert!(!system.vic().irq(), "flag must be low before the compare line");
    assert!(!system.cpu_irq_line(), "IRQ line must be low before compare");

    system.tick();

    assert!(system.vic().irq(), "raster flag must be set on line 10");
    assert!(system.cpu_irq_line(), "CPU must see the raster IRQ same tick");
}

#[test]
fn system_stalls_cpu_on_sprite_dma() {
    let mut with_sprite = System::new(fake_roms());
    with_sprite.vic_mut().write_register(0xD011, 0x08); // DEN=0
    with_sprite.vic_mut().write_register(0xD015, 0x01);
    with_sprite.vic_mut().write_register(0xD001, 100);
    with_sprite.run_cycles(63 * 100 + 63); // до строки 101
    let before = with_sprite.cpu_cycles();
    with_sprite.run_cycles(63);
    let sprite_delta = with_sprite.cpu_cycles() - before;

    let mut without_sprite = System::new(fake_roms());
    without_sprite.vic_mut().write_register(0xD011, 0x08);
    without_sprite.run_cycles(63 * 100 + 63);
    let before = without_sprite.cpu_cycles();
    without_sprite.run_cycles(63);
    let normal_delta = without_sprite.cpu_cycles() - before;

    assert_eq!(normal_delta, 63);
    assert!(
        sprite_delta < normal_delta,
        "спрайтовый DMA должен красть такты: {sprite_delta} против {normal_delta}"
    );
}
