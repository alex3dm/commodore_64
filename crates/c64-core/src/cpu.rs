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
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Lda,
    Ldx,
    Ldy,
    Sta,
    Stx,
    Sty,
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
    Nop,
}

impl Op {
    fn is_store(self) -> bool {
        matches!(self, Op::Sta | Op::Stx | Op::Sty)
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

    cycles: u64,
    instructions: u64,

    #[allow(dead_code)] // используется в Task 5 (прерывания)
    irq_line: bool,
    #[allow(dead_code)] // используется в Task 5 (прерывания)
    nmi_pending: bool,
    rdy_low: bool,
    jammed: bool,

    opcode: u8,
    op: Option<Op>,
    mode: Mode,
    phase: u8,
    addr: u16,
    ptr: u16,

    trace: Option<TraceRing>,
}

impl Cpu6510 {
    pub fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            p: FLAG_I | FLAG_U,
            port_ddr: 0x2F,
            port_data: 0x37,
            cycles: 0,
            instructions: 0,
            irq_line: false,
            nmi_pending: false,
            rdy_low: false,
            jammed: false,
            opcode: 0,
            op: None,
            mode: Mode::Implied,
            phase: 0,
            addr: 0,
            ptr: 0,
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

        let lo = self.read(bus, 0xFFFC) as u16;
        let hi = self.read(bus, 0xFFFD) as u16;
        self.pc = (hi << 8) | lo;

        self.cycles = 0;
        self.instructions = 0;
        self.irq_line = false;
        self.nmi_pending = false;
        self.rdy_low = false;
        self.jammed = false;
        self.op = None;
        self.phase = 0;
        self.addr = 0;
        self.ptr = 0;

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

        if self.op.is_none() {
            if self.rdy_low {
                return false;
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

    pub fn set_irq(&mut self, level: bool) {
        self.irq_line = level;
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

            0xEA => (Nop, Implied),

            _ => unimplemented!("опкод {opcode:02X} ещё не реализован"),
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
            Immediate => {
                let value = self.read(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.apply_read(op, value);
                true
            }
            ZeroPage => match self.phase {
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
            },
            ZeroPageX => self.step_zero_page_indexed(bus, op, self.x),
            ZeroPageY => self.step_zero_page_indexed(bus, op, self.y),
            Absolute => match self.phase {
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
            },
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
                _ => {
                    self.access(bus, op);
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
                    if op.is_store() {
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
                _ => {
                    if op.is_store() {
                        let value = self.store_value(op);
                        self.write(bus, self.addr, value);
                    } else {
                        let value = self.read(bus, self.addr);
                        self.apply_read(op, value);
                    }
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
        };

        if finished {
            self.op = None;
            self.instructions += 1;
        }
    }

    fn step_zero_page_indexed(
        &mut self,
        bus: &mut impl Bus,
        op: Op,
        index: u8,
    ) -> bool {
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

                if op.is_store() {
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
            _ => {
                if op.is_store() {
                    let value = self.store_value(op);
                    self.write(bus, self.addr, value);
                } else {
                    let value = self.read(bus, self.addr);
                    self.apply_read(op, value);
                }
                true
            }
        }
    }

    fn access(&mut self, bus: &mut impl Bus, op: Op) {
        if op.is_store() {
            let value = self.store_value(op);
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
            _ => unreachable!("чтение не поддерживает {op:?}"),
        }
    }

    fn store_value(&self, op: Op) -> u8 {
        match op {
            Op::Sta => self.a,
            Op::Stx => self.x,
            Op::Sty => self.y,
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

    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        self.write(bus, stack_addr(self.sp), value);
        self.sp = self.sp.wrapping_sub(1);
    }

    /// Чтение с учётом порта 6510 в $00/$01.
    fn read(&mut self, bus: &mut impl Bus, addr: u16) -> u8 {
        match addr {
            0x0000 => self.port_ddr,
            0x0001 => self.port_data,
            _ => bus.read(addr),
        }
    }

    /// Запись с учётом порта 6510 в $00/$01.
    fn write(&mut self, bus: &mut impl Bus, addr: u16, value: u8) {
        match addr {
            0x0000 => self.port_ddr = value,
            0x0001 => {
                // Биты, настроенные на вход, сохраняют прежнее значение.
                self.port_data = (self.port_data & !self.port_ddr) | (value & self.port_ddr);
            }
            _ => bus.write(addr, value),
        }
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
