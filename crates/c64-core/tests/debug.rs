use c64_core::roms::Roms;
use c64_core::system::{BreakReason, System};

fn fake_roms_with_program(program: &[u8]) -> Roms {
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
fn registers_and_trace_are_exposed() {
    let mut system = System::new(fake_roms_with_program(&[
        0xA9, 0x42, 0xEA, 0x4C, 0x02, 0xE0,
    ]));
    system.enable_trace(8);
    system.run_cycles(10);

    let regs = system.registers();
    assert_eq!(regs.a, 0x42);
    assert!(regs.instructions >= 1);
    assert!(!system.trace().is_empty());
}

#[test]
fn pc_breakpoint_stops_execution() {
    let mut system = System::new(fake_roms_with_program(&[
        0xEA, 0xEA, 0xEA, 0xEA, 0x4C, 0x00, 0xE0,
    ]));
    system.set_pc_breakpoint(Some(0xE002));
    assert_eq!(system.run_until_break(100), BreakReason::Pc(0xE002));
    assert_eq!(system.cpu_pc(), 0xE002);
}

#[test]
fn pc_breakpoint_on_last_allowed_cycle_is_reported() {
    let mut system = System::new(fake_roms_with_program(&[0xEA, 0xEA]));
    system.set_pc_breakpoint(Some(0xE002));
    // На третьем такте CPU выбирает второй NOP и PC становится $E002
    // ровно на границе лимита.
    assert_eq!(system.run_until_break(3), BreakReason::Pc(0xE002));
}

#[test]
fn raster_breakpoint_and_cycle_limit_work() {
    let mut system = System::new(fake_roms_with_program(&[0x4C, 0x00, 0xE0]));
    system.set_raster_breakpoint(Some(5));
    assert!(matches!(
        system.run_until_break(50_000),
        BreakReason::Raster(5)
    ));

    system.set_raster_breakpoint(None);
    assert_eq!(system.run_until_break(10), BreakReason::CycleLimit);
}

#[test]
fn step_gives_up_on_jammed_cpu() {
    let mut system = System::new(fake_roms_with_program(&[0x02])); // JAM
    assert!(system.step_instruction(), "сам JAM ещё считается инструкцией");
    assert!(!system.step_instruction(), "после JAM шаг должен сдаться");
}

#[test]
fn step_executes_one_instruction() {
    let mut system = System::new(fake_roms_with_program(&[0xEA, 0xEA]));
    let before = system.registers().instructions;
    assert!(system.step_instruction());
    assert_eq!(system.registers().instructions, before + 1);
}
