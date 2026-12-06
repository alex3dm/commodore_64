//! MOS 6522 VIA: порты, таймеры и прерывания для 1541.

pub struct Via6522 {
    ora: u8,
    orb: u8,
    ddra: u8,
    ddrb: u8,
    input_a: u8,
    input_b: u8,

    t1_counter: u16,
    t1_latch: u16,
    t1_running: bool,
    t2_counter: u16,
    t2_latch: u16,
    t2_running: bool,

    sr: u8,
    sr_count: u8,
    acr: u8,
    pcr: u8,
    ifr: u8,
    ier: u8,
    ca1_level: bool,
    ca2_level: bool,
}

impl Via6522 {
    pub fn new() -> Self {
        Self {
            ora: 0,
            orb: 0,
            ddra: 0,
            ddrb: 0,
            input_a: 0xFF,
            input_b: 0xFF,
            t1_counter: 0,
            t1_latch: 0,
            t1_running: false,
            t2_counter: 0,
            t2_latch: 0,
            t2_running: false,
            sr: 0,
            sr_count: 0,
            acr: 0,
            pcr: 0,
            ifr: 0,
            ier: 0,
            ca1_level: false,
            ca2_level: false,
        }
    }

    pub fn reset(&mut self) {
        let input_a = self.input_a;
        let input_b = self.input_b;
        *self = Self::new();
        self.input_a = input_a;
        self.input_b = input_b;
    }

    pub fn read(&mut self, reg: u8) -> u8 {
        match reg & 0x0F {
            0x00 => self.port_b(),
            0x01 => self.port_a(),
            0x02 => self.ddrb,
            0x03 => self.ddra,
            0x04 => {
                self.ifr &= !0x40;
                self.t1_counter as u8
            }
            0x05 => (self.t1_counter >> 8) as u8,
            0x06 => self.t1_latch as u8,
            0x07 => (self.t1_latch >> 8) as u8,
            0x08 => {
                self.ifr &= !0x20;
                self.t2_counter as u8
            }
            0x09 => (self.t2_counter >> 8) as u8,
            0x0A => self.sr,
            0x0B => self.acr,
            0x0C => self.pcr,
            0x0D => {
                // 6522: чтение IFR очищает все флаги; запись 1 в IFR
                // очищает выбранные.
                let value = self.ifr | if self.irq() { 0x80 } else { 0 };
                self.ifr = 0;
                value
            }
            0x0E => self.ier | 0x80,
            0x0F => self.port_a(),
            _ => unreachable!(),
        }
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        match reg & 0x0F {
            0x00 => self.orb = value,
            0x01 => self.ora = value,
            0x02 => self.ddrb = value,
            0x03 => self.ddra = value,
            0x04 => self.t1_latch = (self.t1_latch & 0xFF00) | value as u16,
            0x05 => {
                self.t1_latch = ((value as u16) << 8) | (self.t1_latch & 0x00FF);
                self.t1_counter = self.t1_latch;
                self.t1_running = true;
                self.ifr &= !0x40;
            }
            0x06 => self.t1_latch = (self.t1_latch & 0xFF00) | value as u16,
            0x07 => {
                self.t1_latch = ((value as u16) << 8) | (self.t1_latch & 0x00FF);
            }
            0x08 => self.t2_latch = (self.t2_latch & 0xFF00) | value as u16,
            0x09 => {
                self.t2_latch = ((value as u16) << 8) | (self.t2_latch & 0x00FF);
                self.t2_counter = self.t2_latch;
                self.t2_running = true;
                self.ifr &= !0x20;
            }
            0x0A => self.sr = value,
            0x0B => self.acr = value,
            0x0C => self.pcr = value,
            0x0D => {
                if value & 0x80 != 0 {
                    self.ifr &= !(value & 0x7F);
                }
            }
            0x0E => {
                if value & 0x80 != 0 {
                    self.ier |= value & 0x7F;
                } else {
                    self.ier &= !(value & 0x7F);
                }
            }
            0x0F => self.ora = value,
            _ => unreachable!(),
        }
    }

    pub fn tick(&mut self) {
        if self.t1_running {
            if self.t1_counter == 0 || self.t1_counter == 1 {
                self.t1_counter = self.t1_latch;
                self.ifr |= 0x40;
                if self.acr & 0x40 == 0 {
                    self.t1_running = false;
                }
            } else {
                self.t1_counter -= 1;
            }
        }

        if self.t2_running {
            if self.t2_counter == 0 || self.t2_counter == 1 {
                self.t2_counter = self.t2_latch;
                self.ifr |= 0x20;
                let shift = self.acr & 0x1C;
                if shift != 0 {
                    if shift & 0x10 != 0 {
                        self.sr <<= 1;
                    } else {
                        self.sr >>= 1;
                    }
                    self.sr_count += 1;
                    if self.sr_count == 8 {
                        self.sr_count = 0;
                        self.ifr |= 0x04;
                    }
                }
                if self.acr & 0x20 == 0 && shift == 0 {
                    self.t2_running = false;
                }
            } else {
                self.t2_counter -= 1;
            }
        }
    }

    pub fn irq(&self) -> bool {
        self.ifr & self.ier & 0x7F != 0
    }

    pub fn set_input_a(&mut self, value: u8) {
        self.input_a = value;
    }

    pub fn set_input_b(&mut self, value: u8) {
        self.input_b = value;
    }

    pub fn port_a(&self) -> u8 {
        (self.ora & self.ddra) | (self.input_a & !self.ddra)
    }

    pub fn port_b(&self) -> u8 {
        (self.orb & self.ddrb) | (self.input_b & !self.ddrb)
    }

    pub fn port_b_output(&self) -> u8 {
        self.orb & self.ddrb
    }

    pub fn ddr_a(&self) -> u8 {
        self.ddra
    }

    pub fn ddr_b(&self) -> u8 {
        self.ddrb
    }

    pub fn set_ca1(&mut self, level: bool) {
        let positive = self.pcr & 0x01 != 0;
        let edge = if positive {
            level && !self.ca1_level
        } else {
            !level && self.ca1_level
        };
        if edge {
            self.ifr |= 0x02;
        }
        self.ca1_level = level;
    }

    /// CA2: активный фронт выставляет IFR bit 0.
    pub fn set_ca2(&mut self, level: bool) {
        let positive = self.pcr & 0x10 != 0;
        let edge = if positive {
            level && !self.ca2_level
        } else {
            !level && self.ca2_level
        };
        if edge {
            self.ifr |= 0x01;
        }
        self.ca2_level = level;
    }

    pub fn pcr(&self) -> u8 {
        self.pcr
    }

    pub fn ifr(&self) -> u8 {
        self.ifr
    }

    pub fn ier(&self) -> u8 {
        self.ier
    }

}

impl Default for Via6522 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_respect_ddr_and_inputs() {
        let mut via = Via6522::new();
        via.write(0x02, 0x0F); // DDRB: младшие 4 — выходы
        via.write(0x00, 0xAA);
        via.set_input_b(0xF5);
        assert_eq!(via.port_b(), 0xFA);
    }

    #[test]
    fn timer1_one_shot_sets_irq_once() {
        let mut via = Via6522::new();
        via.write(0x0B, 0x00); // ACR: T1 one-shot
        via.write(0x04, 0x02);
        via.write(0x05, 0x00);
        via.write(0x0E, 0xC0); // IER: T1
        via.write(0x0D, 0x80); // снять флаги
        for _ in 0..2 {
            via.tick();
        }
        assert!(via.irq());
        let flags = via.read(0x0D);
        assert_eq!(flags & 0x40, 0x40);
        via.write(0x0D, 0x40);
        assert!(!via.irq());
    }

    #[test]
    fn timer2_counts_down_and_sets_irq() {
        let mut via = Via6522::new();
        via.write(0x08, 0x03);
        via.write(0x09, 0x00);
        via.write(0x0E, 0xA0); // IER: T2
        via.write(0x0D, 0x80);
        for _ in 0..4 {
            via.tick();
        }
        assert_eq!(via.read(0x0D) & 0x20, 0x20);
    }

    #[test]
    fn shift_register_shifts_on_t2_underflow() {
        let mut via = Via6522::new();
        via.write(0x0B, 0x10); // ACR: shift out, T2 rate
        via.write(0x0A, 0xA5);
        via.write(0x08, 0x01);
        via.write(0x09, 0x00);
        for _ in 0..8 {
            via.tick();
        }
        assert_eq!(via.read(0x0A), 0x00);
        assert_eq!(via.ifr() & 0x04, 0x04, "SR завершает 8 бит");
    }

    #[test]
    fn control_line_flags_use_project_ca_bits() {
        let mut via = Via6522::new();
        via.write(0x0C, 0x01);
        via.set_ca1(true);
        assert_eq!(via.read(0x0D) & 0x02, 0x02);
        via.write(0x0C, 0x10);
        via.set_ca2(true);
        assert_eq!(via.read(0x0D) & 0x01, 0x01);
    }
}
