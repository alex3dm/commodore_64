mod common;

use c64_core::cpu::{Cpu6510, FLAG_I};
use common::{TestBus, run_one};

#[test]
fn reset_reads_vector_and_sets_interrupt_disable() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0xFFFC] = 0x34;
    bus.ram[0xFFFD] = 0x12;
    cpu.reset(&mut bus);
    assert_eq!(cpu.pc(), 0x1234);
    assert_eq!(cpu.sp(), 0xFD);
    assert_ne!(cpu.p() & FLAG_I, 0);
}

#[test]
fn lda_immediate_loads_a_in_two_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xA9, 0x42]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert_eq!(cpu.a(), 0x42);
    assert_eq!(cpu.pc(), 0x0202);
}

#[test]
fn sta_absolute_writes_memory() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$99 ; STA $0300
    bus.load(0x0200, &[0xA9, 0x99, 0x8D, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!(bus.ram[0x0300], 0x99);
    assert_eq!(cpu.pc(), 0x0205);
}

#[test]
fn jmp_absolute_changes_pc() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0x4C, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 3);
    assert_eq!(cpu.pc(), 0x0300);
}

#[test]
fn port_latch_intercepts_zero_page_io() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$35 ; STA $01 ; LDA $01
    bus.load(0x0200, &[0xA9, 0x35, 0x85, 0x01, 0xA5, 0x01]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x35);
    assert_eq!(cpu.port_value(), 0x35);
    assert_eq!(bus.ram[0x0001], 0);
}

#[test]
fn trace_records_executed_instructions() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // NOP ; LDA #$42
    bus.load(0x0200, &[0xEA, 0xA9, 0x42]);
    bus.start(&mut cpu, 0x0200);
    cpu.enable_trace(8);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    let trace = cpu.trace();
    assert_eq!(trace.len(), 2);
    assert_eq!((trace[0].pc, trace[0].opcode), (0x0200, 0xEA));
    assert_eq!((trace[1].pc, trace[1].opcode), (0x0201, 0xA9));
}
