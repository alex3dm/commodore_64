mod common;

use c64_core::cpu::{Cpu6510, FLAG_B, FLAG_C, FLAG_I, FLAG_N, FLAG_U, FLAG_V, FLAG_Z};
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

#[test]
fn zp_index_wraps() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$90 ; LDA $80,X → читает $10 (не $00/$01: это порт CPU)
    bus.ram[0x0010] = 0x77;
    bus.load(0x0200, &[0xA2, 0x90, 0xB5, 0x80]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!(cpu.a(), 0x77);
}

#[test]
fn absolute_x_without_page_cross_is_four_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; LDA $0400,X
    bus.ram[0x0401] = 0x5A;
    bus.load(0x0200, &[0xA2, 0x01, 0xBD, 0x00, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!(cpu.a(), 0x5A);
}

#[test]
fn absolute_x_with_page_cross_is_five_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; LDA $04FF,X → $0500
    bus.ram[0x0500] = 0x6B;
    bus.load(0x0200, &[0xA2, 0x01, 0xBD, 0xFF, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(cpu.a(), 0x6B);
}

#[test]
fn absolute_y_reads_value() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDY #$02 ; LDA $0400,Y
    bus.ram[0x0402] = 0xB7;
    bus.load(0x0200, &[0xA0, 0x02, 0xB9, 0x00, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!(cpu.a(), 0xB7);
}

#[test]
fn indirect_x_reads_pointer() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$10 ; LDA ($20,X) → указатель $30/$31 → $0400
    bus.ram[0x0030] = 0x00;
    bus.ram[0x0031] = 0x04;
    bus.ram[0x0400] = 0x44;
    bus.load(0x0200, &[0xA2, 0x10, 0xA1, 0x20]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(cpu.a(), 0x44);
}

#[test]
fn indirect_y_without_page_cross_is_five_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDY #$01 ; LDA ($20),Y
    bus.ram[0x0020] = 0x00;
    bus.ram[0x0021] = 0x04;
    bus.ram[0x0401] = 0x55;
    bus.load(0x0200, &[0xA0, 0x01, 0xB1, 0x20]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(cpu.a(), 0x55);
}

#[test]
fn indirect_y_with_page_cross_is_six_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDY #$01 ; LDA ($20),Y, база $04FF → $0500
    bus.ram[0x0020] = 0xFF;
    bus.ram[0x0021] = 0x04;
    bus.ram[0x0500] = 0x66;
    bus.load(0x0200, &[0xA0, 0x01, 0xB1, 0x20]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(cpu.a(), 0x66);
}

#[test]
fn sta_absolute_x_is_always_five_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; LDA #$33 ; STA $0300,X
    bus.load(0x0200, &[0xA2, 0x01, 0xA9, 0x33, 0x9D, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(bus.ram[0x0301], 0x33);
}

#[test]
fn sta_indirect_y_is_six_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDY #$01 ; LDA #$77 ; STA ($20),Y
    bus.ram[0x0020] = 0x00;
    bus.ram[0x0021] = 0x03;
    bus.load(0x0200, &[0xA0, 0x01, 0xA9, 0x77, 0x91, 0x20]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(bus.ram[0x0301], 0x77);
}

#[test]
fn transfers_copy_registers_and_set_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$80 ; TAX ; TXA ; TAY ; TYA
    bus.load(0x0200, &[0xA9, 0x80, 0xAA, 0x8A, 0xA8, 0x98]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..5 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!((cpu.a(), cpu.x(), cpu.y()), (0x80, 0x80, 0x80));
    assert_ne!(cpu.p() & FLAG_N, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn tsx_sets_flags_and_txs_does_not() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$80 ; TXS ; TSX
    bus.load(0x0200, &[0xA2, 0x80, 0x9A, 0xBA]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.sp(), 0x80);
    assert_eq!(cpu.x(), 0x80);
    assert_ne!(cpu.p() & FLAG_N, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn pha_and_pla_roundtrip() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$FF ; TXS ; LDA #$12 ; PHA ; LDA #$00 ; PLA
    bus.load(0x0200, &[0xA2, 0xFF, 0x9A, 0xA9, 0x12, 0x48, 0xA9, 0x00, 0x68]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // LDX
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // TXS
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // LDA #$12
    assert_eq!(run_one(&mut cpu, &mut bus), 3); // PHA
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // LDA #$00
    assert_eq!(run_one(&mut cpu, &mut bus), 4); // PLA
    assert_eq!(cpu.a(), 0x12);
    assert_eq!(cpu.sp(), 0xFF);
    assert_eq!(bus.ram[0x01FF], 0x12);
}

#[test]
fn php_pushes_break_and_unused_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0x08]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 3);
    assert_ne!(bus.ram[0x01FD] & (FLAG_B | FLAG_U), 0);
    assert_eq!(cpu.sp(), 0xFC);
}

#[test]
fn plp_loads_status() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$40 ; PHA ; PLP
    bus.load(0x0200, &[0xA9, 0x40, 0x48, 0x28]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_ne!(cpu.p() & FLAG_V, 0);
}

#[test]
fn index_registers_increment_and_decrement_with_wrap() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$FF ; INX ; DEX ; LDY #$00 ; DEY ; INY
    bus.load(0x0200, &[0xA2, 0xFF, 0xE8, 0xCA, 0xA0, 0x00, 0x88, 0xC8]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..6 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.x(), 0xFF);
    assert_eq!(cpu.y(), 0x00);
    assert_ne!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn branch_taken_across_page_takes_four_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // $02F9 LDX #$02 ; $02FB DEX ; $02FC BNE +3 → $0301
    bus.load(0x02F9, &[0xA2, 0x02, 0xCA, 0xD0, 0x03]);
    bus.start(&mut cpu, 0x02F9);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!(cpu.pc(), 0x0301);
}

#[test]
fn branch_not_taken_takes_two_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; DEX ; BNE +5
    bus.load(0x0200, &[0xA2, 0x01, 0xCA, 0xD0, 0x05]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert_eq!(cpu.pc(), 0x0205);
}

#[test]
fn all_branch_conditions_taken_and_not_taken() {
    // (опкод, флаги, взято ли)
    let cases = [
        (0x10, 0x00, true),  // BPL
        (0x10, 0x80, false),
        (0x30, 0x80, true),  // BMI
        (0x30, 0x00, false),
        (0x50, 0x00, true),  // BVC
        (0x50, 0x40, false),
        (0x70, 0x40, true),  // BVS
        (0x70, 0x00, false),
        (0x90, 0x00, true),  // BCC
        (0x90, 0x01, false),
        (0xB0, 0x01, true),  // BCS
        (0xB0, 0x00, false),
        (0xD0, 0x00, true),  // BNE
        (0xD0, 0x02, false),
        (0xF0, 0x02, true),  // BEQ
        (0xF0, 0x00, false),
    ];

    for (opcode, flags, taken) in cases {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        // LDA #flags ; PHA ; PLP ; <branch> +2 ; NOP ; NOP
        let program = [0xA9, flags, 0x48, 0x28, opcode, 0x02, 0xEA, 0xEA];
        bus.load(0x0200, &program);
        bus.start(&mut cpu, 0x0200);
        run_one(&mut cpu, &mut bus);
        run_one(&mut cpu, &mut bus);
        run_one(&mut cpu, &mut bus);
        let ticks = run_one(&mut cpu, &mut bus);
        assert_eq!(ticks, if taken { 3 } else { 2 }, "опкод {opcode:02X}");
        assert_eq!(
            cpu.pc(),
            if taken { 0x0208 } else { 0x0206 },
            "опкод {opcode:02X}"
        );
    }
}

#[test]
fn backward_branch_loops() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // $0200 LDX #$03 ; $0202 DEX ; $0203 BNE $0202
    bus.load(0x0200, &[0xA2, 0x03, 0xCA, 0xD0, 0xFD]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // DEX → 2
    assert_eq!(run_one(&mut cpu, &mut bus), 3); // BNE taken
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // DEX → 1
    assert_eq!(run_one(&mut cpu, &mut bus), 3); // BNE taken
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // DEX → 0
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // BNE not taken
    assert_eq!(cpu.pc(), 0x0205);
}

#[test]
fn jmp_indirect_page_bug() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x10FF] = 0x00;
    bus.ram[0x1000] = 0x30;
    bus.ram[0x1100] = 0x99;
    bus.load(0x0200, &[0x6C, 0xFF, 0x10]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(cpu.pc(), 0x3000);
}

#[test]
fn jsr_and_rts_roundtrip() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // JSR $0300; RTS — RTS возвращает на адрес после JSR, то есть $0203
    bus.load(0x0200, &[0x20, 0x00, 0x03]);
    bus.load(0x0300, &[0x60]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(cpu.pc(), 0x0300);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(cpu.pc(), 0x0203);
}

#[test]
fn stx_and_sty_store_index_registers() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$11 ; LDY #$22 ; STX $20 ; STY $21
    bus.load(0x0200, &[0xA2, 0x11, 0xA0, 0x22, 0x86, 0x20, 0x84, 0x21]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0020], 0x11);
    assert_eq!(bus.ram[0x0021], 0x22);
}

#[test]
fn stx_sty_zero_page_indexed() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; LDY #$01 ; STX $20,Y ; STY $30,X
    bus.load(0x0200, &[0xA2, 0x01, 0xA0, 0x01, 0x96, 0x20, 0x94, 0x30]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0021], 0x01);
    assert_eq!(bus.ram[0x0031], 0x01);
}

#[test]
fn nop_preserves_registers_and_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$80 ; NOP
    bus.load(0x0200, &[0xA9, 0x80, 0xEA]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    let before = (cpu.a(), cpu.x(), cpu.y(), cpu.sp(), cpu.p());
    run_one(&mut cpu, &mut bus);
    assert_eq!((cpu.a(), cpu.x(), cpu.y(), cpu.sp(), cpu.p()), before);
}

#[test]
fn adc_binary_overflow_and_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$50 ; CLC ; ADC #$50
    bus.load(0x0200, &[0xA9, 0x50, 0x18, 0x69, 0x50]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0xA0);
    assert_ne!(cpu.p() & FLAG_V, 0);
    assert_eq!(cpu.p() & FLAG_C, 0);
}

#[test]
fn adc_binary_carry_out_sets_carry_and_zero() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$FF ; CLC ; ADC #$01
    bus.load(0x0200, &[0xA9, 0xFF, 0x18, 0x69, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x00);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn adc_decimal_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$99 ; SED ; CLC ; ADC #$01 → $00, C=1
    bus.load(0x0200, &[0xA9, 0x99, 0xF8, 0x18, 0x69, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x00);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn sbc_binary_without_borrow_sets_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$50 ; SEC ; SBC #$10
    bus.load(0x0200, &[0xA9, 0x50, 0x38, 0xE9, 0x10]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x40);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_eq!(cpu.p() & FLAG_V, 0);
}

#[test]
fn sbc_binary_borrow_clears_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$00 ; SEC ; SBC #$01
    bus.load(0x0200, &[0xA9, 0x00, 0x38, 0xE9, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0xFF);
    assert_eq!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn sbc_decimal_borrow() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$00 ; SED ; SEC ; SBC #$01 → $99, C=0
    bus.load(0x0200, &[0xA9, 0x00, 0xF8, 0x38, 0xE9, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x99);
    assert_eq!(cpu.p() & FLAG_C, 0);
}

#[test]
fn logical_ops_and_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$F0 ; AND #$3C ; ORA #$03 ; EOR #$FF
    bus.load(0x0200, &[0xA9, 0xF0, 0x29, 0x3C, 0x09, 0x03, 0x49, 0xFF]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0xCC);
    assert_ne!(cpu.p() & FLAG_N, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn compare_ops_set_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$10 ; CMP #$10 ; LDA #$0F ; CMP #$10 ; LDX #$80 ; CPX #$80 ; LDY #$00 ; CPY #$01
    bus.load(
        0x0200,
        &[
            0xA9, 0x10, 0xC9, 0x10, 0xA9, 0x0F, 0xC9, 0x10, 0xA2, 0x80, 0xE0, 0x80, 0xA0, 0x00,
            0xC0, 0x01,
        ],
    );
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & FLAG_Z, 0);
    assert_ne!(cpu.p() & FLAG_C, 0);

    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);

    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & FLAG_Z, 0);
    assert_ne!(cpu.p() & FLAG_C, 0);

    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & FLAG_C, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn bit_sets_n_v_and_z() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$00 ; BIT $0300, в памяти $C0
    bus.ram[0x0300] = 0xC0;
    bus.load(0x0200, &[0xA9, 0x00, 0x2C, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x00);
    assert_ne!(cpu.p() & FLAG_Z, 0);
    assert_ne!(cpu.p() & FLAG_V, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn asl_accumulator_sets_carry_and_zero() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$80 ; ASL A
    bus.load(0x0200, &[0xA9, 0x80, 0x0A]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x00);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn rol_uses_carry_in() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // SEC ; LDA #$80 ; ROL A
    bus.load(0x0200, &[0x38, 0xA9, 0x80, 0x2A]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x01);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn lsr_and_ror_use_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$01 ; LSR A ; LDA #$01 ; ROR A
    bus.load(0x0200, &[0xA9, 0x01, 0x4A, 0xA9, 0x01, 0x6A]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x80);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn rmw_zero_page_takes_five_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0020] = 0x80;
    bus.load(0x0200, &[0x06, 0x20]); // ASL $20
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(bus.ram[0x0020], 0x00);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_ne!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn inc_dec_memory_wrap() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0xFF;
    // INC $0300 ; DEC $0300
    bus.load(0x0200, &[0xEE, 0x00, 0x03, 0xCE, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(bus.ram[0x0300], 0x00);
    assert_ne!(cpu.p() & FLAG_Z, 0);
    assert_eq!(run_one(&mut cpu, &mut bus), 6);
    assert_eq!(bus.ram[0x0300], 0xFF);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn rmw_absolute_x_takes_seven_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0401] = 0x40;
    // LDX #$01 ; ASL $0400,X
    bus.load(0x0200, &[0xA2, 0x01, 0x1E, 0x00, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 7);
    assert_eq!(bus.ram[0x0401], 0x80);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn adc_absolute_x_page_cross_is_five_cycles() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$01 ; LDA #$00 ; CLC ; ADC $04FF,X
    bus.ram[0x0500] = 0x01;
    bus.load(0x0200, &[0xA2, 0x01, 0xA9, 0x00, 0x18, 0x7D, 0xFF, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(run_one(&mut cpu, &mut bus), 5);
    assert_eq!(cpu.a(), 0x01);
}

#[test]
fn flag_instructions_toggle_bits() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // SEC; CLC; SED; CLD; SEI; CLI; LDA #$40; PHA; PLP; CLV
    bus.load(
        0x0200,
        &[0x38, 0x18, 0xF8, 0xD8, 0x78, 0x58, 0xA9, 0x40, 0x48, 0x28, 0xB8],
    );
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & FLAG_C, 0);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & FLAG_C, 0);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & 0x08, 0);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & 0x08, 0);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & FLAG_I, 0);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & FLAG_I, 0);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_ne!(cpu.p() & FLAG_V, 0);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.p() & FLAG_V, 0);
}

#[test]
fn brk_pushes_return_address_and_status_then_rti_returns() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // $0200 BRK; $0201 NOP
    bus.load(0x0200, &[0x00, 0xEA]);
    bus.ram[0xFFFE] = 0x00;
    bus.ram[0xFFFF] = 0x04;
    bus.load(0x0400, &[0x40]); // RTI
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 7);
    assert_eq!(cpu.pc(), 0x0400);
    assert_eq!(bus.ram[0x01FD], 0x02); // PCH
    assert_eq!(bus.ram[0x01FC], 0x02); // PCL (PC+2)
    assert_ne!(bus.ram[0x01FB] & FLAG_B, 0);
    assert_eq!(cpu.sp(), 0xFA);
    assert_eq!(run_one(&mut cpu, &mut bus), 6); // RTI
    assert_eq!(cpu.pc(), 0x0202);
    assert_eq!(cpu.sp(), 0xFD);
}

#[test]
fn irq_ignored_while_i_set() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xEA]); // NOP
    bus.ram[0xFFFE] = 0x00;
    bus.ram[0xFFFF] = 0x04;
    bus.start(&mut cpu, 0x0200);
    cpu.set_irq(true);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert_eq!(cpu.pc(), 0x0201);
}

#[test]
fn irq_serviced_after_cli() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // $0200 CLI; $0201 NOP
    bus.load(0x0200, &[0x58, 0xEA]);
    bus.ram[0xFFFE] = 0x00;
    bus.ram[0xFFFF] = 0x04;
    bus.load(0x0400, &[0x40]); // RTI
    bus.start(&mut cpu, 0x0200);
    cpu.set_irq(true);

    let mut ticks = 0;
    while cpu.pc() != 0x0400 && ticks < 30 {
        if cpu.tick(&mut bus) {
            ticks += 1;
        }
    }
    assert_eq!(cpu.pc(), 0x0400, "IRQ должен увести в обработчик");
    assert_eq!(bus.ram[0x01FD], 0x02); // PCH адреса возврата $0201
    assert_eq!(bus.ram[0x01FC], 0x01); // PCL
}

#[test]
fn nmi_serviced_once() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xEA]); // NOP
    bus.ram[0xFFFA] = 0x00;
    bus.ram[0xFFFB] = 0x05;
    bus.load(0x0500, &[0x40]); // RTI
    bus.start(&mut cpu, 0x0200);
    cpu.pulse_nmi();

    let mut ticks = 0;
    while cpu.pc() != 0x0500 && ticks < 30 {
        if cpu.tick(&mut bus) {
            ticks += 1;
        }
    }
    assert_eq!(cpu.pc(), 0x0500);
    assert_eq!(bus.ram[0x01FD], 0x02);
    assert_eq!(bus.ram[0x01FC], 0x00);

    assert_eq!(run_one(&mut cpu, &mut bus), 6); // RTI
    assert_eq!(cpu.pc(), 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2); // NOP
    assert_eq!(cpu.pc(), 0x0201);
    assert_eq!(cpu.sp(), 0xFD);
}

#[test]
fn rdy_low_stalls_read_cycle_without_losing_state() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xA9, 0x42]);
    bus.start(&mut cpu, 0x0200);
    assert!(cpu.tick(&mut bus)); // выборка опкода
    cpu.set_rdy(true);
    assert!(!cpu.tick(&mut bus)); // чтение остановлено
    cpu.set_rdy(false);
    assert!(cpu.tick(&mut bus));
    assert_eq!(cpu.a(), 0x42);
    assert_eq!(cpu.cycles(), 2);
}

#[test]
fn rdy_does_not_stall_write_cycle() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xA9, 0x99, 0x8D, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus); // LDA

    // STA $0300: выборка опкода, два чтения адреса, затем запись.
    assert!(cpu.tick(&mut bus));
    assert!(cpu.tick(&mut bus));
    assert!(cpu.tick(&mut bus));
    cpu.set_rdy(true);
    assert!(cpu.tick(&mut bus)); // запись выполняется несмотря на RDY
    assert_eq!(bus.ram[0x0300], 0x99);
    cpu.set_rdy(false);
}

#[test]
fn nmi_pending_survives_rdy_stall() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0xEA]);
    bus.ram[0xFFFA] = 0x00;
    bus.ram[0xFFFB] = 0x05;
    bus.load(0x0500, &[0x40]);
    bus.start(&mut cpu, 0x0200);
    cpu.pulse_nmi();
    cpu.set_rdy(true);
    assert!(!cpu.tick(&mut bus));
    cpu.set_rdy(false);

    let mut ticks = 0;
    while cpu.pc() != 0x0500 && ticks < 30 {
        if cpu.tick(&mut bus) {
            ticks += 1;
        }
    }
    assert_eq!(cpu.pc(), 0x0500);
}

#[test]
fn lax_loads_a_and_x() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x5A;
    bus.load(0x0200, &[0xAF, 0x00, 0x03]); // LAX $0300
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 4);
    assert_eq!((cpu.a(), cpu.x()), (0x5A, 0x5A));
    assert_eq!(cpu.p() & (FLAG_N | FLAG_Z), 0);
}

#[test]
fn sax_stores_a_and_x() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$F0 ; LDX #$0F ; SAX $0300
    bus.load(0x0200, &[0xA9, 0xF0, 0xA2, 0x0F, 0x8F, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0300], 0x00);
}

#[test]
fn dcp_decrements_then_compares() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x42;
    // LDA #$41 ; DCP $0300
    bus.load(0x0200, &[0xA9, 0x41, 0xCF, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(bus.ram[0x0300], 0x41);
    assert_ne!(cpu.p() & FLAG_Z, 0);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn slo_shifts_then_oras() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x80;
    // LDA #$01 ; SLO $0300
    bus.load(0x0200, &[0xA9, 0x01, 0x0F, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(bus.ram[0x0300], 0x00);
    assert_eq!(cpu.a(), 0x01);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn isc_increments_then_subtracts() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x10;
    // SEC ; LDA #$20 ; ISC $0300
    bus.load(0x0200, &[0x38, 0xA9, 0x20, 0xEF, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0300], 0x11);
    assert_eq!(cpu.a(), 0x0F);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn rla_rotates_then_ands() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x80;
    // SEC ; LDA #$FF ; RLA $0300
    bus.load(0x0200, &[0x38, 0xA9, 0xFF, 0x2F, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0300], 0x01);
    assert_eq!(cpu.a(), 0x01);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn sre_shifts_then_eors() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x02;
    // LDA #$FF ; SRE $0300
    bus.load(0x0200, &[0xA9, 0xFF, 0x4F, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(bus.ram[0x0300], 0x01);
    assert_eq!(cpu.a(), 0xFE);
    assert_eq!(cpu.p() & FLAG_C, 0);
}

#[test]
fn rra_rotates_then_adds() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x02;
    // SEC ; LDA #$00 ; RRA $0300
    bus.load(0x0200, &[0x38, 0xA9, 0x00, 0x6F, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(bus.ram[0x0300], 0x81);
    assert_eq!(cpu.a(), 0x81);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn anc_ands_and_copies_negative_to_carry() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$80 ; ANC #$80
    bus.load(0x0200, &[0xA9, 0x80, 0x0B, 0x80]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x80);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn alr_ands_then_lsr() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$FF ; ALR #$0F
    bus.load(0x0200, &[0xA9, 0xFF, 0x4B, 0x0F]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x07);
    assert_ne!(cpu.p() & FLAG_C, 0);
}

#[test]
fn arr_ands_then_ror_with_special_flags() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // SEC ; LDA #$FF ; ARR #$FF
    bus.load(0x0200, &[0x38, 0xA9, 0xFF, 0x6B, 0xFF]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0xFF);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_eq!(cpu.p() & FLAG_V, 0);
    assert_ne!(cpu.p() & FLAG_N, 0);
}

#[test]
fn sbx_subtracts_into_x() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$FF ; LDX #$0F ; SBX #$01
    bus.load(0x0200, &[0xA9, 0xFF, 0xA2, 0x0F, 0xCB, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.x(), 0x0E);
    assert_ne!(cpu.p() & FLAG_C, 0);
    assert_eq!(cpu.p() & FLAG_Z, 0);
}

#[test]
fn las_loads_a_and_x_from_sp_and_memory() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0300] = 0x3C;
    // LDX #$F0 ; TXS ; LDY #$00 ; LAS $0300,Y
    bus.load(0x0200, &[0xA2, 0xF0, 0x9A, 0xA0, 0x00, 0xBB, 0x00, 0x03]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..4 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!((cpu.a(), cpu.x()), (0x30, 0x30));
}

#[test]
fn xaa_is_deterministic() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDX #$0F ; XAA #$AA
    bus.load(0x0200, &[0xA2, 0x0F, 0x8B, 0xAA]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);
    assert_eq!(cpu.a(), 0x0A);
}

#[test]
fn ahx_shx_shy_tas_store_deterministic_values() {
    // AHX $0300,Y: A=$F5, X=$0F, Y=1 → $05 & ($03+1) = $04
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0xA2, 0x0F, 0xA0, 0x01, 0xA9, 0xF5, 0x9F, 0x00, 0x03]);
        bus.start(&mut cpu, 0x0200);
        for _ in 0..4 {
            run_one(&mut cpu, &mut bus);
        }
        assert_eq!(bus.ram[0x0301], 0x04);
    }

    // SHX $0300,Y: X=$0F, Y=1 → $0F & ($03+1) = $04
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0xA2, 0x0F, 0xA0, 0x01, 0x9E, 0x00, 0x03]);
        bus.start(&mut cpu, 0x0200);
        for _ in 0..3 {
            run_one(&mut cpu, &mut bus);
        }
        assert_eq!(bus.ram[0x0301], 0x04);
    }

    // SHY $0300,X: Y=1, X=1 → $01 & ($03+1) = $00
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0xA0, 0x01, 0xA2, 0x01, 0x9C, 0x00, 0x03]);
        bus.start(&mut cpu, 0x0200);
        for _ in 0..3 {
            run_one(&mut cpu, &mut bus);
        }
        assert_eq!(bus.ram[0x0301], 0x00);
    }

    // TAS $0300,Y: A=$F5, X=$0F → SP=$05, $05 & ($03+1) = $04
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0xA2, 0x0F, 0xA9, 0xF5, 0xA0, 0x01, 0x9B, 0x00, 0x03]);
        bus.start(&mut cpu, 0x0200);
        for _ in 0..4 {
            run_one(&mut cpu, &mut bus);
        }
        assert_eq!(cpu.sp(), 0x05);
        assert_eq!(bus.ram[0x0301], 0x04);
    }
}

#[test]
fn illegal_nops_have_correct_cycles() {
    // 0x1A — implied, 2 такта
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0x1A]);
        bus.start(&mut cpu, 0x0200);
        assert_eq!(run_one(&mut cpu, &mut bus), 2);
    }

    // 0x80 — immediate, 2 такта
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0x80, 0x00]);
        bus.start(&mut cpu, 0x0200);
        assert_eq!(run_one(&mut cpu, &mut bus), 2);
    }

    // 0x0C — absolute, 4 такта
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0x0C, 0x00, 0x03]);
        bus.start(&mut cpu, 0x0200);
        assert_eq!(run_one(&mut cpu, &mut bus), 4);
    }

    // 0x5C — absolute,X с переходом страницы, 5 тактов
    {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[0xA2, 0x01, 0x5C, 0xFF, 0x04]);
        bus.start(&mut cpu, 0x0200);
        run_one(&mut cpu, &mut bus);
        assert_eq!(run_one(&mut cpu, &mut bus), 5);
    }
}

#[test]
fn jam_opcode_halts_cpu() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.load(0x0200, &[0x02]);
    bus.start(&mut cpu, 0x0200);
    assert_eq!(run_one(&mut cpu, &mut bus), 2);
    assert!(cpu.is_jammed());
    let pc = cpu.pc();
    assert!(cpu.tick(&mut bus));
    assert_eq!(cpu.pc(), pc);
}

#[test]
fn all_256_opcodes_do_not_panic() {
    for opcode in 0u8..=255 {
        let mut bus = TestBus::new();
        let mut cpu = Cpu6510::new();
        bus.load(0x0200, &[opcode, 0x00, 0x00, 0x00, 0x00]);
        bus.start(&mut cpu, 0x0200);
        for _ in 0..50 {
            cpu.tick(&mut bus);
        }
    }
}

#[test]
fn dummy_read_on_page_cross_is_visible_on_bus() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0500] = 0x6B;
    // LDX #$01 ; LDA $04FF,X → $0500, dummy read из $0400
    bus.load(0x0200, &[0xA2, 0x01, 0xBD, 0xFF, 0x04]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);

    bus.start_recording();
    run_one(&mut cpu, &mut bus);
    bus.stop_recording();

    let reads: Vec<u16> = bus
        .accesses
        .iter()
        .filter(|access| !access.write)
        .map(|access| access.addr)
        .collect();
    assert!(reads.contains(&0x0400), "нет dummy read: {reads:?}");
    assert_eq!(reads.last(), Some(&0x0500));
}

#[test]
fn dummy_read_on_zero_page_indexed_is_visible_on_bus() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0010] = 0x77;
    // LDX #$90 ; LDA $80,X → $10, dummy read из $80
    bus.load(0x0200, &[0xA2, 0x90, 0xB5, 0x80]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);

    bus.start_recording();
    run_one(&mut cpu, &mut bus);
    bus.stop_recording();

    let reads: Vec<u16> = bus
        .accesses
        .iter()
        .filter(|access| !access.write)
        .map(|access| access.addr)
        .collect();
    assert!(reads.contains(&0x0080), "нет dummy read: {reads:?}");
    assert_eq!(reads.last(), Some(&0x0010));
}

#[test]
fn indirect_y_store_dummy_read_precedes_write() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    bus.ram[0x0020] = 0xFF;
    bus.ram[0x0021] = 0x04;
    // LDY #$01 ; LDA #$77 ; STA ($20),Y → dummy read $0400, запись $0500
    bus.load(0x0200, &[0xA0, 0x01, 0xA9, 0x77, 0x91, 0x20]);
    bus.start(&mut cpu, 0x0200);
    run_one(&mut cpu, &mut bus);
    run_one(&mut cpu, &mut bus);

    bus.start_recording();
    run_one(&mut cpu, &mut bus);
    bus.stop_recording();

    let read_pos = bus
        .accesses
        .iter()
        .position(|access| !access.write && access.addr == 0x0400)
        .expect("нет dummy read из $0400");
    let write_pos = bus
        .accesses
        .iter()
        .position(|access| access.write && access.addr == 0x0500)
        .expect("нет записи в $0500");
    assert!(read_pos < write_pos, "dummy read должен идти до записи");
}

#[test]
fn port_sense_input_overrides_bit4_on_read() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    // LDA #$37 ; STA $01 ; LDA $01
    bus.load(0x0200, &[0xA9, 0x37, 0x85, 0x01, 0xA5, 0x01]);
    bus.start(&mut cpu, 0x0200);
    cpu.set_port_input(0x00); // PLAY нажата: SENSE=0
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x27, "банкинг сохраняется, bit4 читается с входа");
    assert_eq!(cpu.port_ddr(), 0x2F);
}
