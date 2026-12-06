//! Машина C64: CPU, память, VIC, SID и CIA на общем такте.

use crate::bus::CpuBus;
use crate::cart::Cart;
use crate::cia::Cia;
use crate::cpu::Cpu6510;
use crate::framebuffer::Framebuffer;
use crate::joystick::{Joystick, JoystickPort};
use crate::keyboard::Keyboard;
use crate::roms::Roms;
use crate::sid::Sid;
use crate::vic::{Vic, VicBus};

/// Полный PAL-кадр: 63 цикла × 312 строк.
pub const FRAME_CYCLES: u64 = 19_656;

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
    cycles: u64,
    prev_cia2_irq: bool,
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
            cycles: 0,
            prev_cia2_irq: false,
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
        self.cycles = 0;
        self.prev_cia2_irq = false;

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
    }

    pub fn tick(&mut self) {
        let irq = self.vic.irq() || self.cia1.irq();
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

        let bank_base = ((!self.cia2.port_a() & 0x03) as u16) << 14;
        {
            let mut vic_bus = VicBus {
                ram: &self.ram,
                color_ram: &self.color_ram,
                chargen: &self.roms.chargen,
                bank_base,
            };
            self.vic.tick(&mut vic_bus);
        }

        self.cia1.tick();
        self.cia2.tick();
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

    pub fn framebuffer(&self) -> &Framebuffer {
        self.vic.framebuffer()
    }

    pub fn cpu_pc(&self) -> u16 {
        self.cpu.pc()
    }

    pub fn cpu_cycles(&self) -> u64 {
        self.cpu.cycles()
    }

    pub fn vic(&self) -> &Vic {
        &self.vic
    }

    pub fn vic_mut(&mut self) -> &mut Vic {
        &mut self.vic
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

    pub fn cia1(&self) -> &Cia {
        &self.cia1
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
