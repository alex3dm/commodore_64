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
    Absolute,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Lda,
    Sta,
    Jmp,
    Nop,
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
        match opcode {
            0xEA => (Op::Nop, Mode::Implied),
            0xA9 => (Op::Lda, Mode::Immediate),
            0xA5 => (Op::Lda, Mode::ZeroPage),
            0x85 => (Op::Sta, Mode::ZeroPage),
            0x8D => (Op::Sta, Mode::Absolute),
            0x4C => (Op::Jmp, Mode::Absolute),
            _ => unimplemented!("опкод {opcode:02X} ещё не реализован"),
        }
    }

    fn step(&mut self, bus: &mut impl Bus) {
        let op = self.op.expect("шаг без инструкции");
        let finished = match self.mode {
            Mode::Implied => {
                self.apply_implied(op);
                true
            }
            Mode::Immediate => {
                let value = self.read(bus, self.pc);
                self.pc = self.pc.wrapping_add(1);
                self.apply_read(op, value);
                true
            }
            Mode::ZeroPage => {
                if self.phase == 0 {
                    self.addr = self.read(bus, self.pc) as u16;
                    self.pc = self.pc.wrapping_add(1);
                    self.phase = 1;
                    false
                } else {
                    match op {
                        Op::Lda => {
                            let value = self.read(bus, self.addr);
                            self.apply_read(op, value);
                        }
                        Op::Sta => self.write(bus, self.addr, self.a),
                        _ => unreachable!("режим ZeroPage не поддерживает {op:?}"),
                    }
                    true
                }
            }
            Mode::Absolute => match self.phase {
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
                        // JMP ставит PC уже на такте чтения старшего байта.
                        self.pc = self.addr;
                        true
                    } else {
                        self.phase = 2;
                        false
                    }
                }
                _ => {
                    match op {
                        Op::Lda => {
                            let value = self.read(bus, self.addr);
                            self.apply_read(op, value);
                        }
                        Op::Sta => self.write(bus, self.addr, self.a),
                        Op::Jmp => self.pc = self.addr,
                        _ => unreachable!("режим Absolute не поддерживает {op:?}"),
                    }
                    true
                }
            },
        };

        if finished {
            self.op = None;
            self.instructions += 1;
        }
    }

    fn apply_implied(&mut self, op: Op) {
        match op {
            Op::Nop => {}
            _ => unreachable!("Implied не поддерживает {op:?}"),
        }
    }

    fn apply_read(&mut self, op: Op, value: u8) {
        match op {
            Op::Lda => {
                self.a = value;
                self.set_nz(value);
            }
            Op::Nop => {}
            _ => unreachable!("чтение не поддерживает {op:?}"),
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

impl Default for Cpu6510 {
    fn default() -> Self {
        Self::new()
    }
}
