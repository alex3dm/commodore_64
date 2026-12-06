//! Эмуляция 1541: собственный 6502, RAM, DOS ROM, два VIA и вращение диска.

use crate::bus::Bus;
use crate::cpu::Cpu6510;
use crate::d64::D64;
use crate::gcr::encode_track;
use crate::via6522::Via6522;

const RAM_SIZE: usize = 0x0800;
const ROM_SIZE: usize = 0x4000;

struct Disk {
    tracks: Vec<Vec<u8>>,
}

pub struct Drive {
    cpu: Cpu6510,
    ram: Box<[u8; RAM_SIZE]>,
    rom: Box<[u8; ROM_SIZE]>,
    via1: Via6522,
    via2: Via6522,
    disk: Option<Disk>,
    half_track: i16,
    phase: u8,
    motor: bool,
    bit_position: usize,
    bit_accumulator: u32,
    shift: u8,
    bits: u8,
    ones: u8,
    sync: bool,
    so_pending: u8,
}

impl Drive {
    pub fn new(rom: Box<[u8; ROM_SIZE]>) -> Self {
        Self {
            cpu: Cpu6510::new_6502(),
            ram: Box::new([0u8; RAM_SIZE]),
            rom,
            via1: Via6522::new(),
            via2: Via6522::new(),
            disk: None,
            half_track: 36,
            phase: 2,
            motor: false,
            bit_position: 0,
            bit_accumulator: 0,
            shift: 0,
            bits: 0,
            ones: 0,
            sync: false,
            so_pending: 0,
        }
    }

    pub fn insert(&mut self, disk: D64) {
        let bam = disk.sector(18, 0).copied().unwrap_or([0u8; 256]);
        let id1 = if bam[0xA2] == 0 { 0x41 } else { bam[0xA2] };
        let id2 = if bam[0xA3] == 0 { 0x42 } else { bam[0xA3] };
        let tracks = (1..=35)
            .map(|track| encode_track(&disk, track, id1, id2))
            .collect();
        self.disk = Some(Disk { tracks });
        self.half_track = 36;
        self.bit_position = 0;
        self.bit_accumulator = 0;
        self.sync = false;
        self.so_pending = 0;
    }

    pub fn reset(&mut self) {
        self.ram.fill(0);
        self.via1.reset();
        self.via2.reset();
        self.half_track = 36;
        self.phase = 2;
        self.motor = false;
        self.bit_position = 0;
        self.bit_accumulator = 0;
        self.shift = 0;
        self.bits = 0;
        self.ones = 0;
        self.sync = false;
        self.so_pending = 0;

        let mut bus = DriveBus {
            ram: &mut *self.ram,
            rom: &self.rom,
            via1: &mut self.via1,
            via2: &mut self.via2,
        };
        self.cpu.reset(&mut bus);
    }

    pub fn tick(&mut self) {
        if self.so_pending > 0 {
            self.so_pending -= 1;
            if self.so_pending == 0 {
                self.cpu.set_overflow(true);
            }
        }
        self.via1.tick();
        self.via2.tick();
        self.update_mechanisms();

        let irq = self.via1.irq() || self.via2.irq();
        self.cpu.set_irq(irq);
        {
            let mut bus = DriveBus {
                ram: &mut *self.ram,
                rom: &self.rom,
                via1: &mut self.via1,
                via2: &mut self.via2,
            };
            self.cpu.tick(&mut bus);
        }
        self.via2.set_ca1(false);
    }

    pub fn via1(&self) -> &Via6522 {
        &self.via1
    }

    pub fn via1_mut(&mut self) -> &mut Via6522 {
        &mut self.via1
    }

    pub fn via2(&self) -> &Via6522 {
        &self.via2
    }

    pub fn via2_mut(&mut self) -> &mut Via6522 {
        &mut self.via2
    }

    pub fn head_track(&self) -> u8 {
        ((self.half_track + 1) / 2).clamp(1, 35) as u8
    }

    pub fn motor(&self) -> bool {
        self.motor
    }

    pub fn pc(&self) -> u16 {
        self.cpu.pc()
    }

    pub fn read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x0FFF => self.ram[(addr as usize) & 0x07FF],
            0x1800..=0x1BFF => self.via1.read((addr & 0x0F) as u8),
            0x1C00..=0x1FFF => self.via2.read((addr & 0x0F) as u8),
            0xC000..=0xFFFF => self.rom[(addr - 0xC000) as usize],
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x0FFF => self.ram[(addr as usize) & 0x07FF] = value,
            0x1800..=0x1BFF => self.via1.write((addr & 0x0F) as u8, value),
            0x1C00..=0x1FFF => self.via2.write((addr & 0x0F) as u8, value),
            0xC000..=0xFFFF => {}
            _ => {}
        }
    }

    fn update_mechanisms(&mut self) {
        let port_b = self.via2.port_b_output();
        let phase = port_b & 0x03;
        if phase != self.phase {
            // Низкие 2 бита — номер фазы 0..3; внешний драйвер шагового
            // двигателя сам переводит его в Gray-последовательность
            // 0 -> 1 -> 3 -> 2. Для модели важна разность номеров.
            match (self.phase, phase) {
                (0, 1) | (1, 2) | (2, 3) | (3, 0) => {
                    self.half_track = (self.half_track + 1).min(70)
                }
                (1, 0) | (2, 1) | (3, 2) | (0, 3) => {
                    self.half_track = (self.half_track - 1).max(2)
                }
                _ => {}
            }
            self.phase = phase;
            self.bit_position = 0;
            self.bit_accumulator = 0;
            self.sync = false;
        }

        let motor = port_b & 0x04 != 0;
        if motor && !self.motor {
            self.bit_position = 0;
            self.bit_accumulator = 0;
        }
        self.motor = motor;
        self.via2
            .set_input_b(0x10 | if self.sync { 0x00 } else { 0x80 });

        if !motor || self.disk.is_none() {
            return;
        }

        let track = (((self.half_track + 1) / 2).clamp(1, 35)) as usize;
        let cycles_per_byte = match track {
            1..=17 => 32,
            18..=24 => 30,
            25..=30 => 28,
            _ => 26,
        };
        self.bit_accumulator += 8;
        if self.bit_accumulator < cycles_per_byte {
            return;
        }
        self.bit_accumulator -= cycles_per_byte;

        let track_data = &self.disk.as_ref().unwrap().tracks[track - 1];
        if track_data.is_empty() {
            return;
        }
        let byte = track_data[(self.bit_position / 8) % track_data.len()];
        let bit = (byte >> (7 - (self.bit_position % 8))) & 1 != 0;
        self.bit_position = (self.bit_position + 1) % (track_data.len() * 8);

        if self.sync {
            if bit {
                self.via2.set_input_b(0x10);
                return;
            }
            self.sync = false;
            self.shift = 0;
            self.bits = 0;
            self.ones = 0;
        }

        if bit {
            self.ones = self.ones.saturating_add(1).min(10);
            if self.ones >= 10 {
                self.sync = true;
                self.via2.set_input_b(0x10);
                return;
            }
        } else {
            self.ones = 0;
        }

        self.shift = (self.shift << 1) | bit as u8;
        self.bits += 1;
        if self.bits == 8 {
            self.bits = 0;
            self.via2.set_input_a(self.shift);
            self.via2.set_ca1(true);
            if self.via2.pcr() & 0xE0 == 0xE0 {
                self.so_pending = 4;
            }
            self.shift = 0;
        }
        self.via2
            .set_input_b(0x10 | if self.sync { 0x00 } else { 0x80 });
    }
}

fn sequence_index(phase: u8) -> u8 {
    match phase {
        0 => 0,
        1 => 1,
        3 => 2,
        2 => 3,
        _ => 0,
    }
}

struct DriveBus<'a> {
    ram: &'a mut [u8; RAM_SIZE],
    rom: &'a [u8; ROM_SIZE],
    via1: &'a mut Via6522,
    via2: &'a mut Via6522,
}

impl Bus for DriveBus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x0FFF => self.ram[(addr as usize) & 0x07FF],
            0x1800..=0x1BFF => self.via1.read((addr & 0x0F) as u8),
            0x1C00..=0x1FFF => self.via2.read((addr & 0x0F) as u8),
            0xC000..=0xFFFF => self.rom[(addr - 0xC000) as usize],
            _ => 0xFF,
        }
    }

    fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x0FFF => self.ram[(addr as usize) & 0x07FF] = value,
            0x1800..=0x1BFF => self.via1.write((addr & 0x0F) as u8, value),
            0x1C00..=0x1FFF => self.via2.write((addr & 0x0F) as u8, value),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rom() -> Box<[u8; 16384]> {
        let mut rom = Box::new([0xEA; 16384]);
        rom[0x3FFC] = 0x00;
        rom[0x3FFD] = 0xC0;
        rom
    }

    #[test]
    fn drive_boots_from_dos_rom_vector() {
        let mut drive = Drive::new(test_rom());
        drive.reset();
        assert_eq!(drive.pc(), 0xC000);
    }

    #[test]
    fn drive_ram_and_via_are_mapped() {
        let mut drive = Drive::new(test_rom());
        drive.write(0x0000, 0x42);
        assert_eq!(drive.read(0x0000), 0x42);

        drive.write(0x1802, 0xFF); // DDRB
        drive.write(0x1800, 0x55);
        assert_eq!(drive.read(0x1800), 0x55);
    }

    #[test]
    fn stepper_follows_gray_phase_direction() {
        let mut drive = Drive::new(test_rom());
        drive.reset();
        assert_eq!(drive.head_track(), 18);

        drive.write(0x1C02, 0x03);
        drive.write(0x1C00, 0x03);
        drive.tick();
        assert_eq!(drive.head_track(), 19);

        drive.write(0x1C00, 0x00);
        drive.tick();
        assert_eq!(drive.head_track(), 19);

        drive.write(0x1C00, 0x03);
        drive.tick();
        drive.write(0x1C00, 0x02);
        drive.tick();
        assert_eq!(drive.head_track(), 18);
    }
}
