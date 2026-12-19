//! Машина C64: CPU, память, VIC, SID и CIA на общем такте.

use std::collections::VecDeque;

use crate::bus::CpuBus;
use crate::cart::Cart;
use crate::cia::Cia;
use crate::cpu::{Cpu6510, TraceEntry};
use crate::d64::D64;
use crate::drive::Drive;
use crate::framebuffer::Framebuffer;
use crate::iec::IecBus;
use crate::joystick::{Joystick, JoystickPort};
use crate::keyboard::Keyboard;
use crate::roms::Roms;
use crate::sid::Sid;
use crate::tape::{Tape, TapeDeck};
use crate::vic::{Vic, VicBus};

/// Полный PAL-кадр: 63 цикла × 312 строк.
pub const FRAME_CYCLES: u64 = 19_656;



/// Снимок регистров для монитора и дампов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuRegisters {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
    pub pc: u16,
    pub cycles: u64,
    pub instructions: u64,
}

/// Смена VIC-банка через CIA2 PA с координатой растровой линии.
#[derive(Clone, Copy, Debug)]
pub struct BankChange {
    pub raster: u16,
    pub cycle: u8,
    pub bank: u8,
}

/// Первое выполнение горячей точки игры (для сравнения с VICE monitor).
#[derive(Clone, Copy, Debug)]
pub struct PcHit {
    pub raster: u16,
    pub cycle: u8,
    pub pc: u16,
}

/// Фронт линии IRQ: кто её выставил/снял и где был CPU.
#[derive(Clone, Copy, Debug)]
pub struct IrqEdge {
    pub raster: u16,
    pub cycle: u8,
    pub vic: bool,
    pub cia1: bool,
    pub pc: u16,
    pub level: bool,
}

/// Причина остановки `run_until_break`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakReason {
    Pc(u16),
    Raster(u16),
    CycleLimit,
}

pub struct System {
    cpu: Cpu6510,
    ram: Box<[u8; 65536]>,
    color_ram: Box<[u8; 1024]>,
    roms: Roms,
    vic: Vic,
    sid: Sid,
    cia1: Cia,
    cia2: Cia,
    keyboard: Keyboard,
    joystick: Joystick,
    cart: Option<Cart>,
    drive: Option<Drive>,
    tape: Option<TapeDeck>,
    tape_play_latched: bool,
    last_sense_probes: u64,
    drive_accumulator: u32,
    iec_drive_prev_clock: bool,
    iec_drive_prev_data: bool,
    iec_drive_visible_clock: bool,
    iec_drive_visible_data: bool,
    cycles: u64,
    prev_cia2_irq: bool,
    last_bank: u8,
    bank_log: VecDeque<BankChange>,
    last_irq_level: bool,
    last_vic_frame: u64,
    last_pc: u16,
    pc_hits: VecDeque<PcHit>,
    irq_log_current: Vec<IrqEdge>,
    irq_log_previous: Vec<IrqEdge>,
    pc_breakpoint: Option<u16>,
    raster_breakpoint: Option<u16>,
}

impl System {
    pub fn new(roms: Roms) -> Self {
        Self::new_with_cart(roms, None)
    }

    pub fn new_with_cart(roms: Roms, cart: Option<Cart>) -> Self {
        let mut ram = Box::new([0u8; 65536]);
        let mut seed = 0x1234_5678u32;
        for byte in ram.iter_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *byte = seed as u8;
        }

        let mut system = Self {
            cpu: Cpu6510::new(),
            ram,
            color_ram: Box::new([0u8; 1024]),
            roms,
            vic: Vic::new(),
            sid: Sid::new(),
            cia1: Cia::new(),
            cia2: Cia::new(),
            keyboard: Keyboard::new(),
            joystick: Joystick::new(),
            cart,
            drive: None,
            tape: None,
            tape_play_latched: false,
            last_sense_probes: 0,
            drive_accumulator: 0,
            iec_drive_prev_clock: true,
            iec_drive_prev_data: true,
            iec_drive_visible_clock: true,
            iec_drive_visible_data: true,
            cycles: 0,
            prev_cia2_irq: false,
            last_bank: 0,
            bank_log: VecDeque::with_capacity(256),
            last_irq_level: false,
            last_vic_frame: 0,
            last_pc: 0,
            pc_hits: VecDeque::with_capacity(256),
            irq_log_current: Vec::with_capacity(512),
            irq_log_previous: Vec::with_capacity(512),
            pc_breakpoint: None,
            raster_breakpoint: None,
        };
        system.reset();
        system
    }

    pub fn reset(&mut self) {
        self.vic.reset();
        self.sid.reset();
        self.cia1.reset();
        self.cia2.reset();
        self.keyboard.reset();
        self.joystick.reset();
        if let Some(drive) = &mut self.drive {
            drive.reset();
        }
        self.drive_accumulator = 0;
        self.iec_drive_prev_clock = true;
        self.iec_drive_prev_data = true;
        self.iec_drive_visible_clock = true;
        self.iec_drive_visible_data = true;
        self.cycles = 0;
        self.prev_cia2_irq = false;
        self.last_bank = 0;
        self.bank_log.clear();
        self.last_irq_level = false;
        self.last_vic_frame = 0;
        self.last_pc = 0;
        self.pc_hits.clear();
        self.irq_log_current.clear();
        self.irq_log_previous.clear();

        // На сбросе KERNAL должен быть виден независимо от прежнего банка.
        let mut bus = CpuBus {
            ram: &mut *self.ram,
            color_ram: &mut *self.color_ram,
            roms: &self.roms,
            vic: &mut self.vic,
            sid: &mut self.sid,
            cia1: &mut self.cia1,
            cia2: &mut self.cia2,
            cpu_port: 0x37,
            cart: self.cart.as_ref(),
        };
        self.cpu.reset(&mut bus);
        if let Some(deck) = &mut self.tape {
            deck.halt();
        }
        self.cia1.set_flag(true);
        self.tape_play_latched = false;
        self.last_sense_probes = 0;
        self.cpu.set_port_input(0x10);
    }

    pub fn tick(&mut self) {
        let sense_low = self.tape.is_some() && self.tape_play_latched;
        self.cpu
            .set_port_input(if sense_low { 0x00 } else { 0x10 });
        let tape_motor = self.tape_motor_on();
        let line_high = self
            .tape
            .as_mut()
            .map(|deck| deck.tick(tape_motor));
        if let Some(line_high) = line_high {
            self.cia1.set_flag(line_high);
        }

        let pc = self.cpu.pc();
        if pc != self.last_pc {
            self.last_pc = pc;
            if matches!(pc, 0x0A5F | 0x0A8F | 0x0C10 | 0x0C5E) {
                self.pc_hits.push_back(PcHit {
                    raster: self.vic.raster(),
                    cycle: self.vic.cycle_in_line(),
                    pc,
                });
                if self.pc_hits.len() > 256 {
                    self.pc_hits.pop_front();
                }
            }
        }

        // Таймеры CIA считают текущий phi2-такт; их флаги и IRQ должны
        // быть видны процессору в этом же такте.
        self.cia1.tick();
        self.cia2.tick();
        self.vic.begin_cycle();

        let vic_irq = self.vic.irq();
        let cia1_irq = self.cia1.irq();
        let irq = vic_irq || cia1_irq;
        if irq != self.last_irq_level {
            if self.irq_log_current.len() < 4096 {
                self.irq_log_current.push(IrqEdge {
                    raster: self.vic.raster(),
                    cycle: self.vic.cycle_in_line(),
                    vic: vic_irq,
                    cia1: cia1_irq,
                    pc: self.cpu.pc(),
                    level: irq,
                });
            }
            self.last_irq_level = irq;
        }
        self.cpu.set_irq(irq);

        let selected = !self.cia1.port_a_output() & 0xFF;
        self.cia1
            .set_input_a(self.joystick.state(JoystickPort::Two));
        self.cia1.set_input_b(
            self.keyboard.rows(selected) & self.joystick.state(JoystickPort::One),
        );
        if self.keyboard.take_restore() {
            self.cpu.pulse_nmi();
        }

        let cia2_irq = self.cia2.irq();
        if cia2_irq && !self.prev_cia2_irq {
            self.cpu.pulse_nmi();
        }
        self.prev_cia2_irq = cia2_irq;

        let cpu_port = self.cpu.port_value();
        self.cpu.set_rdy(self.vic.rdy());
        {
            let mut bus = CpuBus {
                ram: &mut *self.ram,
                color_ram: &mut *self.color_ram,
                roms: &self.roms,
                vic: &mut self.vic,
                sid: &mut self.sid,
                cia1: &mut self.cia1,
                cia2: &mut self.cia2,
                cpu_port,
                cart: self.cart.as_ref(),
            };
            self.cpu.tick(&mut bus);
        }

        let probes = self.cpu.port_sense_probes();
        if probes != self.last_sense_probes {
            self.last_sense_probes = probes;
            if self.tape.is_some() && !self.tape_play_latched {
                self.tape_play_latched = true;
            }
        }

        let bank = (!self.cia2.port_a() & 0x03) as u8;
        if bank != self.last_bank {
            self.bank_log.push_back(BankChange {
                raster: self.vic.raster(),
                cycle: self.vic.cycle_in_line(),
                bank,
            });
            if self.bank_log.len() > 256 {
                self.bank_log.pop_front();
            }
            self.last_bank = bank;
        }
        let bank_base = (bank as u16) << 14;
        {
            let mut vic_bus = VicBus {
                ram: &self.ram,
                color_ram: &self.color_ram,
                chargen: &self.roms.chargen,
                bank_base,
            };
            self.vic.tick(&mut vic_bus);
        }
        let frame = self.vic.frame_count();
        if frame != self.last_vic_frame {
            self.last_vic_frame = frame;
            self.irq_log_previous = std::mem::take(&mut self.irq_log_current);
        }

        if self.drive.is_some() {
            self.sync_iec();
            self.drive_accumulator += 1_000_000;
            while self.drive_accumulator >= 985_248 {
                self.drive_accumulator -= 985_248;
                if let Some(drive) = &mut self.drive {
                    drive.tick();
                }
                self.advance_iec_visibility();
                self.sync_iec();
            }
        }

        self.sid.tick();
        self.cycles += 1;
    }

    pub fn run_cycles(&mut self, n: u64) {
        for _ in 0..n {
            self.tick();
        }
    }

    pub fn run_frame(&mut self) {
        self.run_cycles(FRAME_CYCLES);
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    pub fn ram(&self) -> &[u8; 65536] {
        &self.ram
    }

    pub fn color_ram(&self) -> &[u8; 1024] {
        &self.color_ram
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        self.vic.framebuffer()
    }

    pub fn cpu_pc(&self) -> u16 {
        self.cpu.pc()
    }

    pub fn cpu_irq_line(&self) -> bool {
        self.cpu.irq_line()
    }

    pub fn cpu_cycles(&self) -> u64 {
        self.cpu.cycles()
    }

    pub fn registers(&self) -> CpuRegisters {
        CpuRegisters {
            a: self.cpu.a(),
            x: self.cpu.x(),
            y: self.cpu.y(),
            sp: self.cpu.sp(),
            p: self.cpu.p(),
            pc: self.cpu.pc(),
            cycles: self.cycles,
            instructions: self.cpu.instructions_executed(),
        }
    }

    pub fn enable_trace(&mut self, capacity: usize) {
        self.cpu.enable_trace(capacity);
    }

    pub fn trace(&self) -> Vec<TraceEntry> {
        self.cpu.trace()
    }

    pub fn set_pc_breakpoint(&mut self, pc: Option<u16>) {
        self.pc_breakpoint = pc;
    }

    pub fn pc_breakpoint(&self) -> Option<u16> {
        self.pc_breakpoint
    }

    pub fn set_raster_breakpoint(&mut self, raster: Option<u16>) {
        self.raster_breakpoint = raster;
    }

    /// Выполняет такты, пока не совпадёт PC/растр или не кончится лимит.
    /// Проверка идёт после каждого такта, включая последний разрешённый.
    pub fn run_until_break(&mut self, max_cycles: u64) -> BreakReason {
        let start = self.cycles;

        while self.cycles - start < max_cycles {
            self.tick();

            if let Some(pc) = self.pc_breakpoint {
                if self.cpu.pc() == pc {
                    return BreakReason::Pc(pc);
                }
            }
            if let Some(raster) = self.raster_breakpoint {
                if self.vic.raster() == raster {
                    return BreakReason::Raster(raster);
                }
            }
        }

        BreakReason::CycleLimit
    }

    /// Один шаг инструкции; `false`, если CPU застрял и не выполнил её.
    pub fn step_instruction(&mut self) -> bool {
        let target = self.cpu.instructions_executed() + 1;
        let mut guard = 0;
        while self.cpu.instructions_executed() < target {
            if guard >= 1000 {
                return false;
            }
            self.tick();
            guard += 1;
        }
        true
    }

    pub fn vic(&self) -> &Vic {
        &self.vic
    }

    pub fn vic_mut(&mut self) -> &mut Vic {
        &mut self.vic
    }

    pub fn bank_log(&self) -> &VecDeque<BankChange> {
        &self.bank_log
    }

    pub fn irq_log(&self) -> &[IrqEdge] {
        &self.irq_log_previous
    }

    pub fn pc_hits(&self) -> &VecDeque<PcHit> {
        &self.pc_hits
    }

    pub fn keyboard_mut(&mut self) -> &mut Keyboard {
        &mut self.keyboard
    }

    pub fn joystick(&self) -> &Joystick {
        &self.joystick
    }

    pub fn joystick_mut(&mut self) -> &mut Joystick {
        &mut self.joystick
    }

    /// Подключает 1541 с образом D64. Нужен dos1541.rom.
    pub fn attach_drive(&mut self, disk: D64) -> Result<(), String> {
        let Some(rom) = self.roms.dos1541.as_ref() else {
            return Err("нет dos1541.rom в roms/".into());
        };
        let mut copy = Box::new([0u8; 16384]);
        copy.copy_from_slice(&rom[..]);
        let mut drive = Drive::new(copy);
        drive.insert(disk);
        drive.reset();
        self.drive = Some(drive);
        self.drive_accumulator = 0;
        Ok(())
    }

    /// Заменяет носитель в подключённом дисководе, не сбрасывая его
    /// CPU, RAM, головку и фазу шагового двигателя.
    pub fn insert_disk(&mut self, disk: D64) -> Result<(), String> {
        let Some(drive) = self.drive.as_mut() else {
            return Err("дисковод не подключён".into());
        };
        drive.insert(disk);
        Ok(())
    }

    pub fn drive(&self) -> Option<&Drive> {
        self.drive.as_ref()
    }

    pub fn drive_mut(&mut self) -> Option<&mut Drive> {
        self.drive.as_mut()
    }

    /// Подключает образ ленты; воспроизведение начинается с начала.
    pub fn attach_tape(&mut self, tape: Tape) {
        self.tape = Some(TapeDeck::new(tape));
        self.cia1.set_flag(true);
        self.tape_play_latched = false;
        self.last_sense_probes = self.cpu.port_sense_probes();
        self.cpu.set_port_input(0x10);
    }

    pub fn tape(&self) -> Option<&Tape> {
        self.tape.as_ref().map(TapeDeck::tape)
    }

    /// Включён ли мотор datasette выходами порта `$01`.
    pub fn tape_motor_on(&self) -> bool {
        self.tape.is_some()
            && (self.cpu.port_ddr() & 0x20) != 0
            && (self.cpu.port_value() & 0x20) == 0
    }

    fn sync_iec(&mut self) {
        let Some(drive) = self.drive.as_mut() else {
            return;
        };
        let c64_out = self.cia2.port_a_output();
        // Все три выхода CIA2 проходят через инверторы 7406.
        let c64_atn = c64_out & 0x08 == 0;
        let c64_clock = c64_out & 0x10 == 0;
        let c64_data = c64_out & 0x20 == 0;

        let ddrb = drive.via1().ddr_b();
        let orb = drive.via1().port_b_output();
        // 7406/gate array: PB1=1 тянет DATA низко, PB4=0 подтверждает
        // активный ATN. Тянет только выход (DDR=1), вход подтянут вверх.
        let data_out = ddrb & 0x02 != 0 && orb & 0x02 != 0;
        let atn_ack = ddrb & 0x10 != 0 && orb & 0x10 == 0 && !c64_atn;
        let drive_data = !(data_out || atn_ack);
        let drive_clock = !(ddrb & 0x08 != 0 && orb & 0x08 != 0);
        // PB4 — ATNA, не линия ATN; ATN на шине тянет только C64.
        let drive_atn = true;

        let bus = IecBus::resolve(
            c64_atn,
            c64_clock,
            c64_data,
            drive_atn,
            drive_clock,
            drive_data,
        );
        let c64_view_clock = c64_clock && self.iec_drive_visible_clock;
        let c64_view_data = c64_data && self.iec_drive_visible_data;
        // Младшие 5 бит PA у CIA2 — не джойстик (он на CIA1 PA), а линии
        // пользовательского порта; в этой модели они не используются.
        let mut input_a = 0xE0 | 0x1F;
        if !c64_view_clock {
            input_a &= !0x40;
        }
        if !c64_view_data {
            input_a &= !0x80;
        }
        self.cia2.set_input_a(input_a);

        let mut input_b = 0xFF;
        // VIA1 получает DATA/CLOCK через инверторы: входной бит единичен
        // при низком уровне IEC.
        if bus.data() {
            input_b &= !0x01;
        }
        if bus.clock() {
            input_b &= !0x04;
        }
        // PB7 — инвертированный вход ATN.
        if bus.atn() {
            input_b &= !0x80;
        }
        input_b &= !0x60; // device 8: перемычки 00
        drive.via1_mut().set_input_b(input_b);
        // В этой модели ATN/CA1 выставляет IFR bit1, как ожидает DOS.
        drive.via1_mut().set_ca1(!bus.atn());
    }

    fn advance_iec_visibility(&mut self) {
        let Some(drive) = self.drive.as_ref() else {
            return;
        };
        self.iec_drive_visible_clock = self.iec_drive_prev_clock;
        self.iec_drive_visible_data = self.iec_drive_prev_data;
        let ddrb = drive.via1().ddr_b();
        let orb = drive.via1().port_b_output();
        let c64_atn = self.cia2.port_a_output() & 0x08 == 0;
        self.iec_drive_prev_data = !((ddrb & 0x02 != 0 && orb & 0x02 != 0)
            || (ddrb & 0x10 != 0 && orb & 0x10 == 0 && !c64_atn));
        self.iec_drive_prev_clock = !(ddrb & 0x08 != 0 && orb & 0x08 != 0);
    }

    pub fn cia1(&self) -> &Cia {
        &self.cia1
    }

    pub fn cia2(&self) -> &Cia {
        &self.cia2
    }

    pub fn cia1_mut(&mut self) -> &mut Cia {
        &mut self.cia1
    }

    pub fn cia2_mut(&mut self) -> &mut Cia {
        &mut self.cia2
    }

    pub fn cart(&self) -> Option<&Cart> {
        self.cart.as_ref()
    }

    pub fn sid(&self) -> &Sid {
        &self.sid
    }

    pub fn sid_mut(&mut self) -> &mut Sid {
        &mut self.sid
    }

    /// Забирает накопленный звук 48 кГц; возвращает число новых сэмплов.
    pub fn drain_audio(&mut self, out: &mut Vec<i16>) -> usize {
        let before = out.len();
        self.sid.drain_samples(out);
        out.len() - before
    }

    /// Загружает небольшую программу в RAM и переводит на неё CPU.
    ///
    /// Это отладочный/демонстрационный путь: он обходит KERNAL и не меняет
    /// банкирование. Программа должна лежать в обычной RAM.
    pub fn load_program(&mut self, origin: u16, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Err("пустая программа".into());
        }
        let start = origin as usize;
        let end = start
            .checked_add(bytes.len())
            .filter(|&end| end <= 0x1_0000)
            .ok_or_else(|| format!("программа не помещается в RAM: ${origin:04X}+{}", bytes.len()))?;

        self.ram[start..end].copy_from_slice(bytes);
        self.cpu.set_pc(origin);
        Ok(())
    }
}
