//! Процессор MOS 6510.
//!
//! Процессор цикловый: один вызов [`Cpu6510::tick`] — один такт и не более
//! одного обращения к шине. Это нужно, чтобы VIC-II мог останавливать CPU
//! линией RDY и чтобы игры с растровыми эффектами и турбо-загрузчиками
//! работали точно.
//!
//! Внутри инструкция разложена на фазы: выборка опкода, выборка операндов,
//! обращение к памяти. Регистры меняются в тот такт, когда это делает
//! настоящий 6510.

use std::collections::VecDeque;

use crate::bus::Bus;

pub const FLAG_C: u8 = 0x01;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_D: u8 = 0x08;
pub const FLAG_B: u8 = 0x10;
pub const FLAG_U: u8 = 0x20;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_N: u8 = 0x80;

/// Одна запись трассировки: что и с какими регистрами выполнялось.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceEntry {
    pub pc: u16,
    pub opcode: u8,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Implied,
    Accumulator,
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    IndirectX,
    IndirectY,
    Indirect,
    Relative,
    StackPush,
    StackPull,
    JumpSubroutine,
    ReturnSubroutine,
    Break,
    ReturnInterrupt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum InterruptKind {
    Irq,
    Nmi,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Lda,
    Ldx,
    Ldy,
    Sta,
    Stx,
    Sty,
    Adc,
    Sbc,
    And,
    Ora,
    Eor,
    Cmp,
    Cpx,
    Cpy,
    Bit,
    Asl,
    Lsr,
    Rol,
    Ror,
    Inc,
    Dec,
    Clc,
    Sec,
    Cli,
    Sei,
    Cld,
    Sed,
    Clv,
    Tax,
    Txa,
    Tay,
    Tya,
    Tsx,
    Txs,
    Pha,
    Php,
    Pla,
    Plp,
    Inx,
    Iny,
    Dex,
    Dey,
    Bpl,
    Bmi,
    Bvc,
    Bvs,
    Bcc,
    Bcs,
    Bne,
    Beq,
    Jmp,
    Jsr,
    Rts,
    Brk,
    Rti,
    Nop,
    Slo,
    Rla,
    Sre,
    Rra,
    Sax,
    Lax,
    Dcp,
    Isc,
    Anc,
    Alr,
    Arr,
    Sbx,
    Las,
    Xaa,
    Ahx,
    Shx,
    Shy,
    Tas,
    Jam,
}

impl Op {
    fn is_store(self) -> bool {
        matches!(
            self,
            Op::Sta | Op::Stx | Op::Sty | Op::Sax | Op::Ahx | Op::Shx | Op::Shy | Op::Tas
        )
    }

    fn is_rmw(self) -> bool {
        matches!(
            self,
            Op::Asl
                | Op::Lsr
                | Op::Rol
                | Op::Ror
                | Op::Inc
                | Op::Dec
                | Op::Slo
                | Op::Rla
                | Op::Sre
                | Op::Rra
                | Op::Dcp
                | Op::Isc
        )
    }
}

struct TraceRing {
    entries: VecDeque<TraceEntry>,
    capacity: usize,
}

/// Состояние процессора 6510.
pub struct Cpu6510 {
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    pc: u16,
    p: u8,

    // Порт $00/$01: направление и данные.
    port_ddr: u8,
    port_data: u8,
    port_input: u8,
    port_sense_probes: u64,
    port_enabled: bool,

    cycles: u64,
    instructions: u64,

    irq_line: bool,
    nmi_pending: bool,
    rdy_low: bool,
    jammed: bool,

    interrupt: Option<InterruptKind>,
    int_phase: u8,

    opcode: u8,
    op: Option<Op>,
    mode: Mode,
    phase: u8,
    addr: u16,
    ptr: u16,
    temp: u8,

    trace: Option<TraceRing>,
}

impl Cpu6510 {
    pub fn new() -> Self {
        Self::with_port(true)
    }

    /// 6502 без порта $00/$01 — для 1541.
    pub fn new_6502() -> Self {
        Self::with_port(false)
    }

    fn with_port(port_enabled: bool) -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            p: FLAG_I | FLAG_U,
            port_ddr: 0x2F,
            port_data: 0x37,
            port_input: 0x10,
            port_sense_probes: 0,
            port_enabled,
            cycles: 0,
            instructions: 0,
            irq_line: false,
            nmi_pending: false,
            rdy_low: false,
            jammed: false,
            interrupt: None,
            int_phase: 0,
            opcode: 0,
            op: None,
            mode: Mode::Implied,
            phase: 0,
            addr: 0,
            ptr: 0,
            temp: 0,
            trace: None,
        }
    }

    /// Сброс: читает reset-вектор, ставит SP и флаги, очищает счётчики.
    /// Такты не расходует.
    pub fn reset(&mut self, bus: &mut impl Bus) {
        self.a = 0;
        self.x = 0;
        self.y = 0;
        self.sp = 0xFD;
        self.p = FLAG_I | FLAG_U;
        self.port_ddr = 0x2F;
        self.port_data = 0x37;
        self.port_input = 0x10;
        self.port_sense_probes = 0;

        let lo = self.read(bus, 0xFFFC) as u16;
        let hi = self.read(bus, 0xFFFD) as u16;
        self.pc = (hi << 8) | lo;

        self.cycles = 0;
        self.instructions = 0;
        self.irq_line = false;
        self.nmi_pending = false;
        self.rdy_low = false;
        self.jammed = false;
        self.interrupt = None;
        self.int_phase = 0;
        self.op = None;
        self.phase = 0;
        self.addr = 0;
        self.ptr = 0;
        self.temp = 0;

        if let Some(trace) = &mut self.trace {
            trace.entries.clear();
        }
    }

    /// Один такт. `true` — такт израсходован, `false` — процессор остановлен
    /// низким уровнем RDY.
    pub fn tick(&mut self, bus: &mut impl Bus) -> bool {
        if self.jammed {
            self.cycles += 1;
            return true;
        }

        // RDY останавливает только циклы чтения.
        if self.rdy_low && self.next_cycle_is_read() {
            return false;
        }

        if self.interrupt.is_some() {
            self.step_interrupt(bus);
            self.cycles += 1;
            return true;
        }

        if self.op.is_none() {
            // Прерывания опрашиваются на границе инструкции; NMI важнее IRQ.
            if self.nmi_pending {
                self.nmi_pending = false;
                self.interrupt = Some(InterruptKind::Nmi);
                self.int_phase = 0;
            } else if self.irq_line && self.p & FLAG_I == 0 {
                self.interrupt = Some(InterruptKind::Irq);
                self.int_phase = 0;
            }

            if self.interrupt.is_some() {
                self.step_interrupt(bus);
                self.cycles += 1;
                return true;
            }

            let pc = self.pc;
            let opcode = self.read(bus, pc);
            self.pc = pc.wrapping_add(1);
            self.record_trace(pc, opcode);
            let (op, mode) = self.decode(opcode);
            self.opcode = opcode;
            self.op = Some(op);
            self.mode = mode;
            self.phase = 0;
            self.addr = 0;
            self.ptr = 0;
            self.cycles += 1;
            return true;
        }

        self.step(bus);
        self.cycles += 1;
        true
    }

    /// Будет ли следующий такт читать шину. Нужно для RDY: запись и
    /// внутренние такты не останавливаются.
    fn next_cycle_is_read(&self) -> bool {
        if self.interrupt.is_some() {
            return matches!(self.int_phase, 5 | 6);
        }
        let Some(op) = self.op else {
            return true; // выборка опкода
        };
        match self.mode {
            Mode::Implied | Mode::Accumulator => false,
            Mode::Immediate => true,
            Mode::ZeroPage => self.phase == 0 || (self.phase == 1 && !op.is_store()),
            Mode::ZeroPageX | Mode::ZeroPageY => {
                self.phase <= 1 || (self.phase == 2 && !op.is_store())
            }
            Mode::Absolute => {
                if op == Op::Jmp {
                    self.phase <= 1
                } else {
                    self.phase <= 1 || (self.phase == 2 && !op.is_store())
                }
            }
            Mode::AbsoluteX | Mode::AbsoluteY => {
                if self.phase <= 2 {
                    true
                } else if self.phase == 3 {
                    op.is_rmw() || !op.is_store()
                } else {
                    false
                }
            }
            Mode::IndirectX | Mode::IndirectY => {
                if self.phase <= 3 {
                    true
                } else if self.phase == 4 {
                    op.is_rmw() || !op.is_store()
                } else {
                    false
                }
            }
            Mode::Indirect => true,
            Mode::Relative => self.phase == 0,
            Mode::StackPush => self.phase == 0,
            Mode::StackPull => true,
            Mode::JumpSubroutine => self.phase == 0 || self.phase == 4,
            Mode::ReturnSubroutine => {
                self.phase == 0 || self.phase == 2 || self.phase == 3
            }
            Mode::Break => self.phase == 0 || self.phase >= 4,
            Mode::ReturnInterrupt => self.phase < 4,
        }
    }

    pub fn set_irq(&mut self, level: bool) {
        self.irq_line = level;
    }

    pub fn irq_line(&self) -> bool {
        self.irq_line
    }

    pub fn pulse_nmi(&mut self) {
        self.nmi_pending = true;
    }

    pub fn set_rdy(&mut self, low: bool) {
        self.rdy_low = low;
    }

    pub fn port_value(&self) -> u8 {
        self.port_data
    }

    pub fn port_ddr(&self) -> u8 {
        self.port_ddr
    }

    /// Внешний уровень на входах порта (значим бит 4 — SENSE).
    pub fn set_port_input(&mut self, input: u8) {
        self.port_input = input;
    }

    /// Уровни выводов порта при чтении `$01`.
    pub fn port_pins(&self) -> u8 {
        (self.port_data & self.port_ddr)
            | (self.port_data & !self.port_ddr & !0x10)
            | (self.port_input & !self.port_ddr & 0x10)
    }

    /// Счётчик опросов `BIT $01` с `A = $10` (проверка кнопки PLAY).
    pub fn port_sense_probes(&self) -> u64 {
        self.port_sense_probes
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    pub fn instructions_executed(&self) -> u64 {
        self.instructions
    }

    pub fn is_jammed(&self) -> bool {
        self.jammed
    }

    pub fn a(&self) -> u8 {
        self.a
    }

    pub fn x(&self) -> u8 {
        self.x
    }

    pub fn y(&self) -> u8 {
        self.y
    }

    pub fn sp(&self) -> u8 {
        self.sp
    }

    pub fn pc(&self) -> u16 {
        self.pc
    }

    /// Отладочный/демонстрационный переход: начинает новую инструкцию
    /// с указанного адреса, сбрасывая незавершённую. Такты не меняются.
    pub fn set_pc(&mut self, pc: u16) {
        self.pc = pc;
        self.op = None;
        self.phase = 0;
        self.interrupt = None;
        self.int_phase = 0;
    }

    /// Вход SO: устанавливает флаг переполнения (используется 1541).
    pub fn set_overflow(&mut self, level: bool) {
        if level {
            self.p |= FLAG_V;
        } else {
            self.p &= !FLAG_V;
        }
    }

    pub fn p(&self) -> u8 {
        self.p
    }

    pub fn enable_trace(&mut self, capacity: usize) {
        self.trace = Some(TraceRing {
            entries: VecDeque::with_capacity(capacity),
            capacity,
        });
    }

    pub fn trace(&self) -> Vec<TraceEntry> {
        self.trace
            .as_ref()
            .map(|trace| trace.entries.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn decode(&self, opcode: u8) -> (Op, Mode) {
        use Mode::*;
        use Op::*;
        match opcode {
            0xA9 => (Lda, Immediate),
            0xA5 => (Lda, ZeroPage),
            0xB5 => (Lda, ZeroPageX),
            0xAD => (Lda, Absolute),
            0xBD => (Lda, AbsoluteX),
            0xB9 => (Lda, AbsoluteY),
            0xA1 => (Lda, IndirectX),
            0xB1 => (Lda, IndirectY),

            0xA2 => (Ldx, Immediate),
            0xA6 => (Ldx, ZeroPage),
            0xB6 => (Ldx, ZeroPageY),
            0xAE => (Ldx, Absolute),
            0xBE => (Ldx, AbsoluteY),

            0xA0 => (Ldy, Immediate),
            0xA4 => (Ldy, ZeroPage),
            0xB4 => (Ldy, ZeroPageX),
            0xAC => (Ldy, Absolute),
            0xBC => (Ldy, AbsoluteX),

            0x85 => (Sta, ZeroPage),
            0x95 => (Sta, ZeroPageX),
            0x8D => (Sta, Absolute),
            0x9D => (Sta, AbsoluteX),
            0x99 => (Sta, AbsoluteY),
            0x81 => (Sta, IndirectX),
            0x91 => (Sta, IndirectY),

            0x86 => (Stx, ZeroPage),
            0x96 => (Stx, ZeroPageY),
            0x8E => (Stx, Absolute),

            0x84 => (Sty, ZeroPage),
            0x94 => (Sty, ZeroPageX),
            0x8C => (Sty, Absolute),

            0x69 => (Adc, Immediate),
            0x65 => (Adc, ZeroPage),
            0x75 => (Adc, ZeroPageX),
            0x6D => (Adc, Absolute),
            0x7D => (Adc, AbsoluteX),
            0x79 => (Adc, AbsoluteY),
            0x61 => (Adc, IndirectX),
            0x71 => (Adc, IndirectY),

            0xE9 => (Sbc, Immediate),
            0xE5 => (Sbc, ZeroPage),
            0xF5 => (Sbc, ZeroPageX),
            0xED => (Sbc, Absolute),
            0xFD => (Sbc, AbsoluteX),
            0xF9 => (Sbc, AbsoluteY),
            0xE1 => (Sbc, IndirectX),
            0xF1 => (Sbc, IndirectY),

            0x29 => (And, Immediate),
            0x25 => (And, ZeroPage),
            0x35 => (And, ZeroPageX),
            0x2D => (And, Absolute),
            0x3D => (And, AbsoluteX),
            0x39 => (And, AbsoluteY),
            0x21 => (And, IndirectX),
            0x31 => (And, IndirectY),

            0x09 => (Ora, Immediate),
            0x05 => (Ora, ZeroPage),
            0x15 => (Ora, ZeroPageX),
            0x0D => (Ora, Absolute),
            0x1D => (Ora, AbsoluteX),
            0x19 => (Ora, AbsoluteY),
            0x01 => (Ora, IndirectX),
            0x11 => (Ora, IndirectY),

            0x49 => (Eor, Immediate),
            0x45 => (Eor, ZeroPage),
            0x55 => (Eor, ZeroPageX),
            0x4D => (Eor, Absolute),
            0x5D => (Eor, AbsoluteX),
            0x59 => (Eor, AbsoluteY),
            0x41 => (Eor, IndirectX),
            0x51 => (Eor, IndirectY),

            0xC9 => (Cmp, Immediate),
            0xC5 => (Cmp, ZeroPage),
            0xD5 => (Cmp, ZeroPageX),
            0xCD => (Cmp, Absolute),
            0xDD => (Cmp, AbsoluteX),
            0xD9 => (Cmp, AbsoluteY),
            0xC1 => (Cmp, IndirectX),
            0xD1 => (Cmp, IndirectY),

            0xE0 => (Cpx, Immediate),
            0xE4 => (Cpx, ZeroPage),
            0xEC => (Cpx, Absolute),

            0xC0 => (Cpy, Immediate),
            0xC4 => (Cpy, ZeroPage),
            0xCC => (Cpy, Absolute),

            0x24 => (Bit, ZeroPage),
            0x2C => (Bit, Absolute),

            0x0A => (Asl, Accumulator),
            0x06 => (Asl, ZeroPage),
            0x16 => (Asl, ZeroPageX),
            0x0E => (Asl, Absolute),
            0x1E => (Asl, AbsoluteX),

            0x4A => (Lsr, Accumulator),
            0x46 => (Lsr, ZeroPage),
            0x56 => (Lsr, ZeroPageX),
            0x4E => (Lsr, Absolute),
            0x5E => (Lsr, AbsoluteX),

            0x2A => (Rol, Accumulator),
            0x26 => (Rol, ZeroPage),
            0x36 => (Rol, ZeroPageX),
            0x2E => (Rol, Absolute),
            0x3E => (Rol, AbsoluteX),

            0x6A => (Ror, Accumulator),
            0x66 => (Ror, ZeroPage),
            0x76 => (Ror, ZeroPageX),
            0x6E => (Ror, Absolute),
            0x7E => (Ror, AbsoluteX),

            0xE6 => (Inc, ZeroPage),
            0xF6 => (Inc, ZeroPageX),
            0xEE => (Inc, Absolute),
            0xFE => (Inc, AbsoluteX),

            0xC6 => (Dec, ZeroPage),
            0xD6 => (Dec, ZeroPageX),
            0xCE => (Dec, Absolute),
            0xDE => (Dec, AbsoluteX),

            0x18 => (Clc, Implied),
            0x38 => (Sec, Implied),
            0x58 => (Cli, Implied),
            0x78 => (Sei, Implied),
            0xD8 => (Cld, Implied),
            0xF8 => (Sed, Implied),
            0xB8 => (Clv, Implied),

            0x03 => (Slo, IndirectX),
            0x07 => (Slo, ZeroPage),
            0x0F => (Slo, Absolute),
            0x13 => (Slo, IndirectY),
            0x17 => (Slo, ZeroPageX),
            0x1B => (Slo, AbsoluteY),
            0x1F => (Slo, AbsoluteX),

            0x23 => (Rla, IndirectX),
            0x27 => (Rla, ZeroPage),
            0x2F => (Rla, Absolute),
            0x33 => (Rla, IndirectY),
            0x37 => (Rla, ZeroPageX),
            0x3B => (Rla, AbsoluteY),
            0x3F => (Rla, AbsoluteX),

            0x43 => (Sre, IndirectX),
            0x47 => (Sre, ZeroPage),
            0x4F => (Sre, Absolute),
            0x53 => (Sre, IndirectY),
            0x57 => (Sre, ZeroPageX),
            0x5B => (Sre, AbsoluteY),
            0x5F => (Sre, AbsoluteX),

            0x63 => (Rra, IndirectX),
            0x67 => (Rra, ZeroPage),
            0x6F => (Rra, Absolute),
            0x73 => (Rra, IndirectY),
            0x77 => (Rra, ZeroPageX),
            0x7B => (Rra, AbsoluteY),
            0x7F => (Rra, AbsoluteX),

            0x83 => (Sax, IndirectX),
            0x87 => (Sax, ZeroPage),
            0x8F => (Sax, Absolute),
            0x97 => (Sax, ZeroPageY),

            0xA3 => (Lax, IndirectX),
            0xA7 => (Lax, ZeroPage),
            0xAB => (Lax, Immediate),
            0xAF => (Lax, Absolute),
            0xB3 => (Lax, IndirectY),
            0xB7 => (Lax, ZeroPageY),
            0xBF => (Lax, AbsoluteY),

            0xC3 => (Dcp, IndirectX),
            0xC7 => (Dcp, ZeroPage),
            0xCF => (Dcp, Absolute),
            0xD3 => (Dcp, IndirectY),
            0xD7 => (Dcp, ZeroPageX),
            0xDB => (Dcp, AbsoluteY),
            0xDF => (Dcp, AbsoluteX),

            0xE3 => (Isc, IndirectX),
            0xE7 => (Isc, ZeroPage),
            0xEF => (Isc, Absolute),
            0xF3 => (Isc, IndirectY),
            0xF7 => (Isc, ZeroPageX),
            0xFB => (Isc, AbsoluteY),
            0xFF => (Isc, AbsoluteX),

            0x0B => (Anc, Immediate),
            0x2B => (Anc, Immediate),
            0x4B => (Alr, Immediate),
            0x6B => (Arr, Immediate),
            0xCB => (Sbx, Immediate),
            0xBB => (Las, AbsoluteY),
            0x8B => (Xaa, Immediate),
            0x93 => (Ahx, IndirectY),
            0x9F => (Ahx, AbsoluteY),
            0x9E => (Shx, AbsoluteY),
            0x9C => (Shy, AbsoluteX),
            0x9B => (Tas, AbsoluteY),
            0xEB => (Sbc, Immediate),

            0x02 => (Jam, Implied),
            0x12 => (Jam, Implied),
            0x22 => (Jam, Implied),
            0x32 => (Jam, Implied),
            0x42 => (Jam, Implied),
            0x52 => (Jam, Implied),
            0x62 => (Jam, Implied),
            0x72 => (Jam, Implied),
            0x92 => (Jam, Implied),
            0xB2 => (Jam, Implied),
            0xD2 => (Jam, Implied),
            0xF2 => (Jam, Implied),

            0x1A => (Nop, Implied),
            0x3A => (Nop, Implied),
            0x5A => (Nop, Implied),
            0x7A => (Nop, Implied),
            0xDA => (Nop, Implied),
            0xFA => (Nop, Implied),
            0x80 => (Nop, Immediate),
            0x82 => (Nop, Immediate),
            0x89 => (Nop, Immediate),
            0xC2 => (Nop, Immediate),
            0xE2 => (Nop, Immediate),
            0x04 => (Nop, ZeroPage),
            0x44 => (Nop, ZeroPage),
            0x64 => (Nop, ZeroPage),
            0x14 => (Nop, ZeroPageX),
            0x34 => (Nop, ZeroPageX),
            0x54 => (Nop, ZeroPageX),
            0x74 => (Nop, ZeroPageX),
            0xD4 => (Nop, ZeroPageX),
            0xF4 => (Nop, ZeroPageX),
            0x0C => (Nop, Absolute),
            0x1C => (Nop, AbsoluteX),
            0x3C => (Nop, AbsoluteX),
            0x5C => (Nop, AbsoluteX),
            0x7C => (Nop, AbsoluteX),
            0xDC => (Nop, AbsoluteX),
            0xFC => (Nop, AbsoluteX),

            0xAA => (Tax, Implied),
            0x8A => (Txa, Implied),
            0xA8 => (Tay, Implied),
            0x98 => (Tya, Implied),
            0xBA => (Tsx, Implied),
            0x9A => (Txs, Implied),

            0x48 => (Pha, StackPush),
            0x08 => (Php, StackPush),
            0x68 => (Pla, StackPull),
            0x28 => (Plp, StackPull),

            0xE8 => (Inx, Implied),
            0xC8 => (Iny, Implied),
            0xCA => (Dex, Implied),
            0x88 => (Dey, Implied),

            0x10 => (Bpl, Relative),
            0x30 => (Bmi, Relative),
            0x50 => (Bvc, Relative),
            0x70 => (Bvs, Relative),
            0x90 => (Bcc, Relative),
            0xB0 => (Bcs, Relative),
            0xD0 => (Bne, Relative),
            0xF0 => (Beq, Relative),

            0x4C => (Jmp, Absolute),
            0x6C => (Jmp, Indirect),
            0x20 => (Jsr, JumpSubroutine),
            0x60 => (Rts, ReturnSubroutine),
            0x00 => (Brk, Break),
            0x40 => (Rti, ReturnInterrupt),

            0xEA => (Nop, Implied),
        }
    }

    fn step(&mut self, bus: &mut impl Bus) {
        use Mode::*;

        let op = self.op.expect("шаг без инструкции");
        let finished = match self.mode {
            Implied => {
                self.apply_implied(op);
                true
            }
            Accumulator => {
                self.apply_rmw_accumulator(op);
                true
            }
            Immediate => {
                let value = self.read(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.apply_read(op, value);
                true
            }
            ZeroPage => {
                if op.is_rmw() {
                    match self.phase {
                        0 => {
                            self.addr = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.phase = 1;
                            false
                        }
                        1 => {
                            self.temp = self.read(bus, self.addr);
                            self.phase = 2;
                            false
                        }
                        2 => {
                            self.write(bus, self.addr, self.temp);
                            self.phase = 3;
                            false
                        }
                        _ => {
                            let new_value = self.rmw_new(op, self.temp);
                            self.write(bus, self.addr, new_value);
                            true
                        }
                    }
                } else {
                    match self.phase {
                        0 => {
                            self.addr = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.phase = 1;
                            false
                        }
                        _ => {
                            self.access(bus, op);
                            true
                        }
                    }
                }
            }
            ZeroPageX => self.step_zero_page_indexed(bus, op, self.x),
            ZeroPageY => self.step_zero_page_indexed(bus, op, self.y),
            Absolute => {
                if op.is_rmw() {
                    match self.phase {
                        0 => {
                            self.addr = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.phase = 1;
                            false
                        }
                        1 => {
                            let hi = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.addr |= hi << 8;
                            self.phase = 2;
                            false
                        }
                        2 => {
                            self.temp = self.read(bus, self.addr);
                            self.phase = 3;
                            false
                        }
                        3 => {
                            self.write(bus, self.addr, self.temp);
                            self.phase = 4;
                            false
                        }
                        _ => {
                            let new_value = self.rmw_new(op, self.temp);
                            self.write(bus, self.addr, new_value);
                            true
                        }
                    }
                } else {
                    match self.phase {
                        0 => {
                            self.addr = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.phase = 1;
                            false
                        }
                        1 => {
                            let hi = self.read(bus, self.pc) as u16;
                            self.pc = self.pc.wrapping_add(1);
                            self.addr |= hi << 8;
                            if op == Op::Jmp {
                                self.pc = self.addr;
                                true
                            } else {
                                self.phase = 2;
                                false
                            }
                        }
                        _ => {
                            if op == Op::Jmp {
                                self.pc = self.addr;
                            } else {
                                self.access(bus, op);
                            }
                            true
                        }
                    }
                }
            }
            AbsoluteX => self.step_absolute_indexed(bus, op, self.x),
            AbsoluteY => self.step_absolute_indexed(bus, op, self.y),
            IndirectX => match self.phase {
                0 => {
                    self.ptr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    let _ = self.read(bus, self.ptr);
                    self.phase = 2;
                    false
                }
                2 => {
                    let pointer = self.ptr.wrapping_add(self.x as u16) & 0xFF;
                    self.addr = self.read(bus, pointer) as u16;
                    self.phase = 3;
                    false
                }
                3 => {
                    let pointer = self.ptr.wrapping_add(self.x as u16).wrapping_add(1) & 0xFF;
                    self.addr |= (self.read(bus, pointer) as u16) << 8;
                    self.phase = 4;
                    false
                }
                4 => {
                    if op.is_rmw() {
                        self.temp = self.read(bus, self.addr);
                        self.phase = 5;
                        false
                    } else {
                        self.access(bus, op);
                        true
                    }
                }
                5 => {
                    self.write(bus, self.addr, self.temp);
                    self.phase = 6;
                    false
                }
                _ => {
                    let new_value = self.rmw_new(op, self.temp);
                    self.write(bus, self.addr, new_value);
                    true
                }
            },
            IndirectY => match self.phase {
                0 => {
                    self.ptr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    self.addr = self.read(bus, self.ptr) as u16;
                    self.phase = 2;
                    false
                }
                2 => {
                    let hi = self.read(bus, self.ptr.wrapping_add(1) & 0xFF) as u16;
                    self.addr |= hi << 8;
                    self.phase = 3;
                    false
                }
                3 => {
                    let index = self.y as u16;
                    let effective = self.addr.wrapping_add(index);
                    let dummy = (self.addr & 0xFF00) | (effective & 0xFF);
                    let cross = (self.addr & 0x00FF) + index > 0xFF;
                    if op.is_rmw() || op.is_store() {
                        let _ = self.read(bus, dummy);
                        self.addr = effective;
                        self.phase = 4;
                        false
                    } else {
                        let value = self.read(bus, dummy);
                        if cross {
                            self.addr = effective;
                            self.phase = 4;
                            false
                        } else {
                            self.apply_read(op, value);
                            true
                        }
                    }
                }
                4 => {
                    if op.is_rmw() {
                        self.temp = self.read(bus, self.addr);
                        self.phase = 5;
                        false
                    } else if op.is_store() {
                        let value = self.store_value_at(self.addr, op);
                        self.write(bus, self.addr, value);
                        true
                    } else {
                        let value = self.read(bus, self.addr);
                        self.apply_read(op, value);
                        true
                    }
                }
                5 => {
                    self.write(bus, self.addr, self.temp);
                    self.phase = 6;
                    false
                }
                _ => {
                    let new_value = self.rmw_new(op, self.temp);
                    self.write(bus, self.addr, new_value);
                    true
                }
            },
            Indirect => match self.phase {
                0 => {
                    self.ptr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    let hi = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.ptr |= hi << 8;
                    self.phase = 2;
                    false
                }
                2 => {
                    self.addr = self.read(bus, self.ptr) as u16;
                    self.phase = 3;
                    false
                }
                _ => {
                    let high_addr = (self.ptr & 0xFF00) | (self.ptr.wrapping_add(1) & 0x00FF);
                    let hi = self.read(bus, high_addr) as u16;
                    self.pc = (hi << 8) | (self.addr & 0xFF);
                    true
                }
            },
            Relative => match self.phase {
                0 => {
                    let offset = self.read(bus, self.pc) as i8;
                    self.pc = self.pc.wrapping_add(1);
                    if !self.branch_taken(op) {
                        true
                    } else {
                        let target = self.pc.wrapping_add(offset as u16);
                        self.addr = target;
                        self.phase = if (self.pc & 0xFF00) != (target & 0xFF00) {
                            2
                        } else {
                            1
                        };
                        false
                    }
                }
                1 => {
                    self.pc = self.addr;
                    true
                }
                2 => {
                    // Внутренний такт при переходе через границу страницы.
                    self.phase = 3;
                    false
                }
                _ => {
                    self.pc = self.addr;
                    true
                }
            },
            StackPush => match self.phase {
                0 => {
                    let _ = self.read(bus, self.pc);
                    self.phase = 1;
                    false
                }
                _ => {
                    let value = if op == Op::Php {
                        self.p | FLAG_B | FLAG_U
                    } else {
                        self.a
                    };
                    self.push(bus, value);
                    true
                }
            },
            StackPull => match self.phase {
                0 => {
                    let _ = self.read(bus, self.pc);
                    self.phase = 1;
                    false
                }
                1 => {
                    let _ = self.read(bus, stack_addr(self.sp));
                    self.phase = 2;
                    false
                }
                _ => {
                    self.sp = self.sp.wrapping_add(1);
                    let value = self.read(bus, stack_addr(self.sp));
                    if op == Op::Plp {
                        self.p = (value & !(FLAG_B | FLAG_U)) | FLAG_U;
                    } else {
                        self.a = value;
                        self.set_nz(value);
                    }
                    true
                }
            },
            JumpSubroutine => match self.phase {
                0 => {
                    self.addr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    self.phase = 2;
                    false
                }
                2 => {
                    self.push(bus, (self.pc >> 8) as u8);
                    self.phase = 3;
                    false
                }
                3 => {
                    self.push(bus, self.pc as u8);
                    self.phase = 4;
                    false
                }
                _ => {
                    let hi = self.read(bus, self.pc) as u16;
                    self.pc = (hi << 8) | (self.addr & 0xFF);
                    true
                }
            },
            ReturnSubroutine => match self.phase {
                0 => {
                    let _ = self.read(bus, self.pc);
                    self.phase = 1;
                    false
                }
                1 => {
                    self.phase = 2;
                    false
                }
                2 => {
                    self.sp = self.sp.wrapping_add(1);
                    self.addr = self.read(bus, stack_addr(self.sp)) as u16;
                    self.phase = 3;
                    false
                }
                3 => {
                    self.sp = self.sp.wrapping_add(1);
                    let hi = self.read(bus, stack_addr(self.sp)) as u16;
                    self.addr |= hi << 8;
                    self.phase = 4;
                    false
                }
                _ => {
                    self.pc = self.addr.wrapping_add(1);
                    true
                }
            },
            Break => match self.phase {
                0 => {
                    let _ = self.read(bus, self.pc);
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    self.push(bus, (self.pc >> 8) as u8);
                    self.phase = 2;
                    false
                }
                2 => {
                    self.push(bus, self.pc as u8);
                    self.phase = 3;
                    false
                }
                3 => {
                    self.push(bus, self.p | FLAG_B | FLAG_U);
                    self.p |= FLAG_I;
                    self.phase = 4;
                    false
                }
                4 => {
                    self.addr = self.read(bus, 0xFFFE) as u16;
                    self.phase = 5;
                    false
                }
                _ => {
                    let hi = self.read(bus, 0xFFFF) as u16;
                    self.pc = (hi << 8) | (self.addr & 0xFF);
                    true
                }
            },
            ReturnInterrupt => match self.phase {
                0 => {
                    let _ = self.read(bus, self.pc);
                    self.phase = 1;
                    false
                }
                1 => {
                    self.sp = self.sp.wrapping_add(1);
                    let status = self.read(bus, stack_addr(self.sp));
                    self.p = (status & !(FLAG_B | FLAG_U)) | FLAG_U;
                    self.phase = 2;
                    false
                }
                2 => {
                    self.sp = self.sp.wrapping_add(1);
                    self.addr = self.read(bus, stack_addr(self.sp)) as u16;
                    self.phase = 3;
                    false
                }
                3 => {
                    self.sp = self.sp.wrapping_add(1);
                    let hi = self.read(bus, stack_addr(self.sp)) as u16;
                    self.addr |= hi << 8;
                    self.phase = 4;
                    false
                }
                _ => {
                    self.pc = self.addr;
                    true
                }
            },
        };

        if finished {
            self.op = None;
            self.instructions += 1;
        }
    }

    fn step_interrupt(&mut self, bus: &mut impl Bus) {
        let kind = self
            .interrupt
            .expect("такт прерывания без активного прерывания");
        let vector = match kind {
            InterruptKind::Irq => 0xFFFE,
            InterruptKind::Nmi => 0xFFFA,
        };

        match self.int_phase {
            0 => self.int_phase = 1,
            1 => self.int_phase = 2,
            2 => {
                self.push(bus, (self.pc >> 8) as u8);
                self.int_phase = 3;
            }
            3 => {
                self.push(bus, self.pc as u8);
                self.int_phase = 4;
            }
            4 => {
                // B сбрасывается, U ставится; I выставляется после записи P.
                self.push(bus, (self.p & !FLAG_B) | FLAG_U);
                self.p |= FLAG_I;
                self.int_phase = 5;
            }
            5 => {
                self.addr = self.read(bus, vector) as u16;
                self.int_phase = 6;
            }
            _ => {
                let hi = self.read(bus, vector + 1) as u16;
                self.pc = (hi << 8) | (self.addr & 0xFF);
                self.interrupt = None;
                self.int_phase = 0;
            }
        }
    }

    fn step_zero_page_indexed(
        &mut self,
        bus: &mut impl Bus,
        op: Op,
        index: u8,
    ) -> bool {
        if op.is_rmw() {
            match self.phase {
                0 => {
                    self.addr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    let _ = self.read(bus, self.addr);
                    self.addr = self.addr.wrapping_add(index as u16) & 0xFF;
                    self.phase = 2;
                    false
                }
                2 => {
                    self.temp = self.read(bus, self.addr);
                    self.phase = 3;
                    false
                }
                3 => {
                    self.write(bus, self.addr, self.temp);
                    self.phase = 4;
                    false
                }
                _ => {
                    let new_value = self.rmw_new(op, self.temp);
                    self.write(bus, self.addr, new_value);
                    true
                }
            }
        } else {
            match self.phase {
                0 => {
                    self.addr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                }
                1 => {
                    let _ = self.read(bus, self.addr);
                    self.addr = self.addr.wrapping_add(index as u16) & 0xFF;
                    self.phase = 2;
                    false
                }
                _ => {
                    self.access(bus, op);
                    true
                }
            }
        }
    }

    fn step_absolute_indexed(&mut self, bus: &mut impl Bus, op: Op, index: u8) -> bool {
        match self.phase {
            0 => {
                self.addr = self.read(bus, self.pc) as u16;
                self.pc = self.pc.wrapping_add(1);
                self.phase = 1;
                false
            }
            1 => {
                let hi = self.read(bus, self.pc) as u16;
                self.pc = self.pc.wrapping_add(1);
                self.addr |= hi << 8;
                self.phase = 2;
                false
            }
            2 => {
                let index = index as u16;
                let effective = self.addr.wrapping_add(index);
                let dummy = (self.addr & 0xFF00) | (effective & 0xFF);
                let cross = (self.addr & 0x00FF) + index > 0xFF;

                if op.is_rmw() || op.is_store() {
                    let _ = self.read(bus, dummy);
                    self.addr = effective;
                    self.phase = 3;
                    false
                } else {
                    let value = self.read(bus, dummy);
                    if cross {
                        self.addr = effective;
                        self.phase = 3;
                        false
                    } else {
                        self.apply_read(op, value);
                        true
                    }
                }
            }
            3 => {
                if op.is_rmw() {
                    self.temp = self.read(bus, self.addr);
                    self.phase = 4;
                    false
                } else if op.is_store() {
                    let value = self.store_value_at(self.addr, op);
                    self.write(bus, self.addr, value);
                    true
                } else {
                    let value = self.read(bus, self.addr);
                    self.apply_read(op, value);
                    true
                }
            }
            4 => {
                self.write(bus, self.addr, self.temp);
                self.phase = 5;
                false
            }
            _ => {
                let new_value = self.rmw_new(op, self.temp);
                self.write(bus, self.addr, new_value);
                true
            }
        }
    }

    fn access(&mut self, bus: &mut impl Bus, op: Op) {
        if op.is_store() {
            let value = self.store_value_at(self.addr, op);
            self.write(bus, self.addr, value);
        } else {
            let value = self.read(bus, self.addr);
            self.apply_read(op, value);
        }
    }

    fn apply_implied(&mut self, op: Op) {
        match op {
            Op::Nop => {}
            Op::Tax => {
                self.x = self.a;
                self.set_nz(self.x);
            }
            Op::Txa => {
                self.a = self.x;
                self.set_nz(self.a);
            }
            Op::Tay => {
                self.y = self.a;
                self.set_nz(self.y);
            }
            Op::Tya => {
                self.a = self.y;
                self.set_nz(self.a);
            }
            Op::Tsx => {
                self.x = self.sp;
                self.set_nz(self.x);
            }
            Op::Txs => {
                self.sp = self.x;
            }
            Op::Inx => {
                self.x = self.x.wrapping_add(1);
                self.set_nz(self.x);
            }
            Op::Iny => {
                self.y = self.y.wrapping_add(1);
                self.set_nz(self.y);
            }
            Op::Dex => {
                self.x = self.x.wrapping_sub(1);
                self.set_nz(self.x);
            }
            Op::Dey => {
                self.y = self.y.wrapping_sub(1);
                self.set_nz(self.y);
            }
            Op::Clc => self.p &= !FLAG_C,
            Op::Sec => self.p |= FLAG_C,
            Op::Cli => self.p &= !FLAG_I,
            Op::Sei => self.p |= FLAG_I,
            Op::Cld => self.p &= !FLAG_D,
            Op::Sed => self.p |= FLAG_D,
            Op::Clv => self.p &= !FLAG_V,
            Op::Jam => self.jammed = true,
            _ => unreachable!("Implied не поддерживает {op:?}"),
        }
    }

    fn apply_read(&mut self, op: Op, value: u8) {
        match op {
            Op::Lda => {
                self.a = value;
                self.set_nz(value);
            }
            Op::Ldx => {
                self.x = value;
                self.set_nz(value);
            }
            Op::Ldy => {
                self.y = value;
                self.set_nz(value);
            }
            Op::Nop => {}
            Op::Adc => self.adc(value),
            Op::Sbc => self.sbc(value),
            Op::And => {
                self.a &= value;
                self.set_nz(self.a);
            }
            Op::Ora => {
                self.a |= value;
                self.set_nz(self.a);
            }
            Op::Eor => {
                self.a ^= value;
                self.set_nz(self.a);
            }
            Op::Cmp => self.compare(self.a, value),
            Op::Cpx => self.compare(self.x, value),
            Op::Cpy => self.compare(self.y, value),
            Op::Bit => {
                self.p &= !(FLAG_N | FLAG_V | FLAG_Z);
                if self.a & value == 0 {
                    self.p |= FLAG_Z;
                }
                if value & 0x80 != 0 {
                    self.p |= FLAG_N;
                }
                if value & 0x40 != 0 {
                    self.p |= FLAG_V;
                }
            }
            Op::Lax => {
                self.a = value;
                self.x = value;
                self.set_nz(value);
            }
            Op::Anc => {
                self.a &= value;
                self.set_nz(self.a);
                self.set_carry(self.a & 0x80 != 0);
            }
            Op::Alr => {
                self.a &= value;
                let carry = self.a & 1 != 0;
                self.a >>= 1;
                self.set_carry(carry);
                self.set_nz(self.a);
            }
            Op::Arr => {
                self.a &= value;
                let carry_in = (self.p & FLAG_C != 0) as u8;
                self.a = (self.a >> 1) | (carry_in << 7);
                let carry = self.a & 0x40 != 0;
                self.set_carry(carry);
                let overflow = (self.a & 0x40 != 0) ^ (self.a & 0x20 != 0);
                if overflow {
                    self.p |= FLAG_V;
                } else {
                    self.p &= !FLAG_V;
                }
                self.set_nz(self.a);
            }
            Op::Sbx => {
                let base = self.a & self.x;
                let result = base.wrapping_sub(value);
                self.x = result;
                self.p &= !(FLAG_C | FLAG_N | FLAG_Z);
                if base >= value {
                    self.p |= FLAG_C;
                }
                self.set_nz(result);
            }
            Op::Xaa => {
                // Нестабильный на реальном железе; детерминированная модель.
                self.a = self.x & value;
                self.set_nz(self.a);
            }
            Op::Las => {
                let result = self.sp & value;
                self.a = result;
                self.x = result;
                self.set_nz(result);
            }
            _ => unreachable!("чтение не поддерживает {op:?}"),
        }
    }

    fn store_value_at(&mut self, addr: u16, op: Op) -> u8 {
        let high = ((addr >> 8) as u8).wrapping_add(1);
        match op {
            Op::Sta => self.a,
            Op::Stx => self.x,
            Op::Sty => self.y,
            Op::Sax => self.a & self.x,
            // AHX/SHX/SHY/TAS нестабильны на реальном железе; здесь
            // детерминированная модель, совместимая с VICE.
            Op::Ahx => (self.a & self.x) & high,
            Op::Shx => self.x & high,
            Op::Shy => self.y & high,
            Op::Tas => {
                self.sp = self.a & self.x;
                self.sp & high
            }
            _ => unreachable!("запись не поддерживает {op:?}"),
        }
    }

    fn branch_taken(&self, op: Op) -> bool {
        match op {
            Op::Bpl => self.p & FLAG_N == 0,
            Op::Bmi => self.p & FLAG_N != 0,
            Op::Bvc => self.p & FLAG_V == 0,
            Op::Bvs => self.p & FLAG_V != 0,
            Op::Bcc => self.p & FLAG_C == 0,
            Op::Bcs => self.p & FLAG_C != 0,
            Op::Bne => self.p & FLAG_Z == 0,
            Op::Beq => self.p & FLAG_Z != 0,
            _ => unreachable!("не ветвление: {op:?}"),
        }
    }

    fn set_nz(&mut self, value: u8) {
        self.p &= !(FLAG_N | FLAG_Z);
        if value == 0 {
            self.p |= FLAG_Z;
        }
        if value & 0x80 != 0 {
            self.p |= FLAG_N;
        }
    }

    fn set_carry(&mut self, set: bool) {
        if set {
            self.p |= FLAG_C;
        } else {
            self.p &= !FLAG_C;
        }
    }

    fn compare(&mut self, register: u8, value: u8) {
        let result = register.wrapping_sub(value);
        self.p &= !(FLAG_C | FLAG_N | FLAG_Z);
        if register >= value {
            self.p |= FLAG_C;
        }
        self.set_nz(result);
    }

    fn adc(&mut self, value: u8) {
        let carry_in = (self.p & FLAG_C != 0) as u16;
        let binary_sum = self.a as u16 + value as u16 + carry_in;
        let binary_result = binary_sum as u8;
        let overflow = (!(self.a ^ value) & (self.a ^ binary_result) & 0x80) != 0;

        if self.p & FLAG_D != 0 {
            let mut lo = (self.a & 0x0F) as u16 + (value & 0x0F) as u16 + carry_in;
            if lo > 0x09 {
                lo += 0x06;
            }
            let mut hi = (self.a >> 4) as u16 + (value >> 4) as u16;
            if lo > 0x0F {
                hi += 1;
            }
            let carry_out = hi > 0x09;
            // На NMOS N/V десятичного ADC берутся не из двоичного
            // результата: N — из старшей полуцифры до adjust,
            // V — из суммы до добавления $60. Так же считают VICE и MAME.
            let negative = (hi & 0x08) != 0;
            let adjusted_high = ((hi << 4) & 0xFF) as u8;
            let decimal_overflow =
                (!(self.a ^ value) & (self.a ^ adjusted_high) & 0x80) != 0;
            if carry_out {
                hi += 0x06;
            }
            self.a = (((hi & 0x0F) as u8) << 4) | ((lo & 0x0F) as u8);
            self.p &= !(FLAG_C | FLAG_V | FLAG_N | FLAG_Z);
            if carry_out {
                self.p |= FLAG_C;
            }
            if decimal_overflow {
                self.p |= FLAG_V;
            }
            if binary_result == 0 {
                self.p |= FLAG_Z;
            }
            if negative {
                self.p |= FLAG_N;
            }
        } else {
            self.a = binary_result;
            self.p &= !(FLAG_C | FLAG_V);
            if binary_sum > 0xFF {
                self.p |= FLAG_C;
            }
            if overflow {
                self.p |= FLAG_V;
            }
            self.set_nz(binary_result);
        }
    }

    fn sbc(&mut self, value: u8) {
        let borrow = if self.p & FLAG_C != 0 { 0i16 } else { 1i16 };
        let binary_diff = self.a as i16 - value as i16 - borrow;
        let binary_result = binary_diff as u8;
        let overflow = ((self.a ^ value) & (self.a ^ binary_result) & 0x80) != 0;

        if self.p & FLAG_D != 0 {
            let mut lo = (self.a & 0x0F) as i16 - (value & 0x0F) as i16 - borrow;
            let mut hi = (self.a >> 4) as i16 - (value >> 4) as i16;
            if lo < 0 {
                lo -= 0x06;
                hi -= 1;
            }
            if hi < 0 {
                hi -= 0x06;
            }
            self.a = (((hi & 0x0F) as u8) << 4) | ((lo & 0x0F) as u8);
            self.p &= !(FLAG_C | FLAG_V);
            if binary_diff >= 0 {
                self.p |= FLAG_C;
            }
            if overflow {
                self.p |= FLAG_V;
            }
            self.set_nz(binary_result);
        } else {
            self.a = binary_result;
            self.p &= !(FLAG_C | FLAG_V);
            if binary_diff >= 0 {
                self.p |= FLAG_C;
            }
            if overflow {
                self.p |= FLAG_V;
            }
            self.set_nz(binary_result);
        }
    }

    fn apply_rmw_accumulator(&mut self, op: Op) {
        let new_value = self.rmw_new(op, self.a);
        self.a = new_value;
    }

    fn rmw_new(&mut self, op: Op, value: u8) -> u8 {
        let result = match op {
            Op::Asl | Op::Slo => {
                self.set_carry(value & 0x80 != 0);
                value << 1
            }
            Op::Lsr | Op::Sre => {
                self.set_carry(value & 1 != 0);
                value >> 1
            }
            Op::Rol | Op::Rla => {
                let carry_out = value & 0x80 != 0;
                let carry_in = (self.p & FLAG_C != 0) as u8;
                self.set_carry(carry_out);
                (value << 1) | carry_in
            }
            Op::Ror | Op::Rra => {
                let carry_out = value & 1 != 0;
                let carry_in = (self.p & FLAG_C != 0) as u8;
                self.set_carry(carry_out);
                (value >> 1) | (carry_in << 7)
            }
            Op::Inc | Op::Isc => value.wrapping_add(1),
            Op::Dec | Op::Dcp => value.wrapping_sub(1),
            _ => unreachable!("RMW не поддерживает {op:?}"),
        };

        // Для недокументированных RMW вторая операция использует уже
        // изменённое значение памяти.
        match op {
            Op::Slo => {
                self.a |= result;
                self.set_nz(self.a);
            }
            Op::Rla => {
                self.a &= result;
                self.set_nz(self.a);
            }
            Op::Sre => {
                self.a ^= result;
                self.set_nz(self.a);
            }
            Op::Rra => self.adc(result),
            Op::Dcp => self.compare(self.a, result),
            Op::Isc => self.sbc(result),
            _ => self.set_nz(result),
        }

        result
    }

    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        self.write(bus, stack_addr(self.sp), value);
        self.sp = self.sp.wrapping_sub(1);
    }

    /// Чтение с учётом порта 6510 в $00/$01.
    fn read(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        if self.port_enabled {
            match addr {
                0x0000 => return self.port_ddr,
                0x0001 => {
                    if self.opcode == 0x24 && self.a == 0x10 {
                        self.port_sense_probes = self.port_sense_probes.wrapping_add(1);
                    }
                    return self.port_pins();
                }
                _ => {}
            }
        }
        bus.read(addr)
    }

    /// Запись с учётом порта 6510 в $00/$01.
    fn write(&mut self, bus: &mut impl Bus, addr: u16, value: u8) {
        if self.port_enabled {
            match addr {
                0x0000 => {
                    self.port_ddr = value;
                    return;
                }
                0x0001 => {
                    // Биты, настроенные на вход, сохраняют прежнее значение.
                    self.port_data =
                        (self.port_data & !self.port_ddr) | (value & self.port_ddr);
                    return;
                }
                _ => {}
            }
        }
        bus.write(addr, value);
    }

    fn record_trace(&mut self, pc: u16, opcode: u8) {
        let entry = TraceEntry {
            pc,
            opcode,
            a: self.a,
            x: self.x,
            y: self.y,
            sp: self.sp,
            p: self.p,
        };
        if let Some(trace) = &mut self.trace {
            if trace.capacity == 0 {
                return;
            }
            if trace.entries.len() == trace.capacity {
                trace.entries.pop_front();
            }
            trace.entries.push_back(entry);
        }
    }
}

fn stack_addr(sp: u8) -> u16 {
    0x0100 | sp as u16
}

impl Default for Cpu6510 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod decimal_reference_tests {
    use super::*;

    fn cpu_for_decimal(a: u8, carry: bool) -> Cpu6510 {
        let mut cpu = Cpu6510::new();
        cpu.a = a;
        cpu.p = FLAG_D | FLAG_U;
        if carry {
            cpu.p |= FLAG_C;
        }
        cpu
    }

    /// Эталон VICE/MAME: результат, N, Z, V, C десятичного ADC.
    fn reference_adc(a: u8, b: u8, carry: bool) -> (u8, bool, bool, bool, bool) {
        let c = carry as u16;
        let mut tmp = (a as u16 & 0x0F) + (b as u16 & 0x0F) + c;
        if tmp > 0x09 {
            tmp += 0x06;
        }
        if tmp <= 0x0F {
            tmp = (tmp & 0x0F) + (a as u16 & 0xF0) + (b as u16 & 0xF0);
        } else {
            tmp = (tmp & 0x0F) + (a as u16 & 0xF0) + (b as u16 & 0xF0) + 0x10;
        }
        let zero = ((a as u16 + b as u16 + c) & 0xFF) == 0;
        let negative = (tmp & 0x80) != 0;
        let overflow = ((a ^ tmp as u8) & 0x80) != 0 && ((a ^ b) & 0x80) == 0;
        if (tmp & 0x1F0) > 0x90 {
            tmp += 0x60;
        }
        let carry_out = (tmp & 0xFF0) > 0xF0;
        (tmp as u8, negative, zero, overflow, carry_out)
    }

    /// Эталон VICE/MAME: результат, N, Z, V, C десятичного SBC.
    fn reference_sbc(a: u8, b: u8, carry: bool) -> (u8, bool, bool, bool, bool) {
        let borrow = if carry { 0i16 } else { 1i16 };
        let diff = a as i16 - b as i16 - borrow;
        let mut tmp_a = (a & 0x0F) as i16 - (b & 0x0F) as i16 - borrow;
        if tmp_a & 0x10 != 0 {
            tmp_a = ((tmp_a - 6) & 0x0F)
                | ((a & 0xF0) as i16 - (b & 0xF0) as i16 - 0x10);
        } else {
            tmp_a = (tmp_a & 0x0F) | ((a & 0xF0) as i16 - (b & 0xF0) as i16);
        }
        if tmp_a & 0x100 != 0 {
            tmp_a -= 0x60;
        }
        let result = tmp_a as u8;
        let binary = diff as u8;
        let negative = binary & 0x80 != 0;
        let zero = binary == 0;
        let overflow = ((a ^ b) & (a ^ binary) & 0x80) != 0;
        let carry_out = diff >= 0;
        (result, negative, zero, overflow, carry_out)
    }

    #[test]
    fn decimal_adc_matches_nmos_reference() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for carry in [false, true] {
                    let mut cpu = cpu_for_decimal(a, carry);
                    cpu.adc(b);
                    let (result, n, z, v, c) = reference_adc(a, b, carry);
                    assert_eq!(
                        (cpu.a, cpu.p & FLAG_N != 0, cpu.p & FLAG_Z != 0, cpu.p & FLAG_V != 0, cpu.p & FLAG_C != 0),
                        (result, n, z, v, c),
                        "ADC {a:02X} + {b:02X} + {carry}"
                    );
                }
            }
        }
    }

    #[test]
    fn decimal_sbc_matches_nmos_reference() {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for carry in [false, true] {
                    let mut cpu = cpu_for_decimal(a, carry);
                    cpu.sbc(b);
                    let (result, n, z, v, c) = reference_sbc(a, b, carry);
                    assert_eq!(
                        (cpu.a, cpu.p & FLAG_N != 0, cpu.p & FLAG_Z != 0, cpu.p & FLAG_V != 0, cpu.p & FLAG_C != 0),
                        (result, n, z, v, c),
                        "SBC {a:02X} - {b:02X} - {carry}"
                    );
                }
            }
        }
    }
}
