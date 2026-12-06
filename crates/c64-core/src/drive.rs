//! Эмуляция 1541: собственный 6502, RAM, DOS ROM, два VIA и вращение диска.

use crate::bus::Bus;
use crate::cpu::Cpu6510;
use crate::d64::{D64, D64Error};
use crate::gcr::{commit_track, encode_track};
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
    image: Option<D64>,
    dirty: [bool; 35],
    write_latch: Option<u8>,
    write_byte: u8,
    write_bits: u8,
    write_active: bool,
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
            image: None,
            dirty: [false; 35],
            write_latch: None,
            write_byte: 0,
            write_bits: 0,
            write_active: false,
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
        self.image = Some(disk.clone());
        self.dirty = [false; 35];
        self.write_latch = None;
        self.write_byte = 0;
        self.write_bits = 0;
        self.write_active = false;
        let bam = disk.sector(18, 0).copied().unwrap_or([0u8; 256]);
        let id1 = if bam[0xA2] == 0 { 0x41 } else { bam[0xA2] };
        let id2 = if bam[0xA3] == 0 { 0x42 } else { bam[0xA3] };
        let tracks = (1..=35)
            .map(|track| encode_track(&disk, track, id1, id2))
            .collect();
        self.disk = Some(Disk { tracks });
        // Головка, фаза шагового двигателя и мотор принадлежат
        // дисководу, а не носителю: смена диска не должна сбивать
        // текущую дорожку, которую помнит DOS.
        self.bit_position = 0;
        self.bit_accumulator = 0;
        self.shift = 0;
        self.bits = 0;
        self.ones = 0;
        self.sync = false;
        self.so_pending = 0;
    }

    pub fn reset(&mut self) {
        self.write_latch = None;
        self.write_byte = 0;
        self.write_bits = 0;
        self.write_active = false;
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
            write_latch: &mut self.write_latch,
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
                write_latch: &mut self.write_latch,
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

    /// Идёт ли запись на носитель (PCR/DDRA в режиме записи).
    pub fn is_writing(&self) -> bool {
        self.write_mode()
    }

    pub fn image(&self) -> Option<&D64> {
        self.image.as_ref()
    }

    pub fn image_mut(&mut self) -> Option<&mut D64> {
        self.image.as_mut()
    }

    pub fn commit(&mut self) -> Result<usize, D64Error> {
        let Some(image) = &mut self.image else {
            return Ok(0);
        };
        let Some(disk) = &self.disk else {
            return Ok(0);
        };
        let mut total = 0;
        for index in 0..35 {
            if self.dirty[index] {
                let track = (index + 1) as u8;
                let count = commit_track(image, &disk.tracks[index], track)?;
                let expected = D64::sectors_on_track(track);
                if count != expected {
                    return Err(D64Error::Invalid(format!(
                        "дорожка {track}: декодировано {count} из {expected} секторов"
                    )));
                }
                total += count;
                self.dirty[index] = false;
            }
        }
        Ok(total)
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
            0x1C00..=0x1FFF => {
                let reg = (addr & 0x0F) as u8;
                self.via2.write(reg, value);
                if reg == 0x01 && self.write_mode() {
                    self.write_latch = Some(value);
                }
            }
            0xC000..=0xFFFF => {}
            _ => {}
        }
    }

    fn write_mode(&self) -> bool {
        self.via2.pcr() & 0xE0 == 0xC0 && self.via2.ddr_a() == 0xFF
    }

    fn update_mechanisms(&mut self) {
        let write_mode = self.write_mode();
        if write_mode && !self.write_active {
            // Переход в режим записи: головка должна начать писать
            // с границы байта, иначе GCR-поток окажется сдвинут на
            // несколько бит и каталог не прочитается после SAVE.
            self.write_active = true;
            self.bit_position = (self.bit_position + 7) & !7;
            self.bit_accumulator = 0;
            self.write_bits = 0;
            self.write_byte = 0;
            self.write_latch = None;
        } else if !write_mode {
            self.write_active = false;
        }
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
        if write_mode {
            let Some(byte) = self.write_latch else {
                return;
            };
            let byte_cycles = match track {
                1..=17 => 32,
                18..=24 => 30,
                25..=30 => 28,
                _ => 26,
            };
            self.bit_accumulator += 8;
            if self.bit_accumulator < byte_cycles {
                return;
            }
            self.bit_accumulator -= byte_cycles;
            if self.write_bits == 0 {
                // Сдвиговый регистр 1541 перезагружается из PA на каждой
                // границе байта, поэтому последний записанный байт
                // повторяется, пока CPU не запишет новый. DOS пользуется
                // этим, записывая один $FF и ожидая пять импульсов
                // byte-ready для пяти sync-байт.
                self.write_byte = byte;
            }
            let bit = (self.write_byte >> (7 - self.write_bits)) & 1 != 0;
            let track_data = &mut self.disk.as_mut().unwrap().tracks[track - 1];
            let index = (self.bit_position / 8) % track_data.len();
            if bit {
                track_data[index] |= 1 << (7 - (self.bit_position % 8));
            } else {
                track_data[index] &= !(1 << (7 - (self.bit_position % 8)));
            }
            self.bit_position = (self.bit_position + 1) % (track_data.len() * 8);
            self.dirty[track - 1] = true;
            self.write_bits += 1;
            if self.write_bits == 8 {
                self.write_bits = 0;
                self.via2.set_ca1(true);
                self.so_pending = 4;
            }
            return;
        }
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

struct DriveBus<'a> {
    ram: &'a mut [u8; RAM_SIZE],
    rom: &'a [u8; ROM_SIZE],
    via1: &'a mut Via6522,
    via2: &'a mut Via6522,
    write_latch: &'a mut Option<u8>,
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
            0x1C00..=0x1FFF => {
                let reg = (addr & 0x0F) as u8;
                self.via2.write(reg, value);
                if reg == 0x01
                    && self.via2.pcr() & 0xE0 == 0xC0
                    && self.via2.ddr_a() == 0xFF
                {
                    *self.write_latch = Some(value);
                }
            }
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

    fn drive_with_disk() -> Drive {
        let mut drive = Drive::new(test_rom());
        drive.insert(D64::from_bytes(&vec![0u8; 174_848]).unwrap());
        drive.reset();
        drive
    }

    #[test]
    fn drive_keeps_image_and_commits() {
        let mut drive = drive_with_disk();
        assert!(drive.image().is_some());
        assert_eq!(drive.commit().unwrap(), 0);
    }

    #[test]
    fn commit_rejects_undecodable_dirty_track() {
        let mut drive = drive_with_disk();
        drive.disk.as_mut().unwrap().tracks[0].fill(0);
        drive.dirty[0] = true;
        assert!(drive.commit().is_err(), "пустая дорожка — это ошибка");
        assert!(drive.dirty[0], "dirty не должен сбрасываться при ошибке");
    }

    #[test]
    fn commit_rejects_partial_dirty_track() {
        let mut drive = drive_with_disk();
        // Байт 40 — в data-блоке сектора 0 дорожки 1; портим checksum.
        drive.disk.as_mut().unwrap().tracks[0][40] ^= 0x01;
        drive.dirty[0] = true;
        assert!(
            drive.commit().is_err(),
            "частичная дорожка не должна молча коммититься"
        );
        assert!(drive.dirty[0], "dirty не должен сбрасываться при ошибке");
    }

    #[test]
    fn insert_preserves_head_position() {
        let mut drive = drive_with_disk();
        drive.write(0x1C02, 0x07); // PB0/PB1/PB2 — выходы
        drive.write(0x1C00, 0x07); // фаза 3 + мотор
        drive.tick();
        assert_eq!(drive.head_track(), 19);
        assert!(drive.motor());
        drive.write(0x0000, 0x42); // RAM дисковода
        let phase = drive.phase;
        let pc = drive.pc();

        drive.insert(D64::from_bytes(&vec![0u8; 174_848]).unwrap());
        assert_eq!(drive.head_track(), 19, "смена диска не двигает головку");
        assert_eq!(drive.phase, phase, "фаза шагового двигателя сохраняется");
        assert!(drive.motor(), "мотор остаётся включённым");
        assert_eq!(drive.read(0x0000), 0x42, "RAM DOS не сбрасывается");
        assert_eq!(drive.pc(), pc, "CPU DOS не сбрасывается");
    }

    #[test]
    fn insert_discards_in_flight_write() {
        let mut drive = drive_with_disk();
        drive.via2.write(0x0C, 0xC0);
        drive.via2.write(0x03, 0xFF);
        drive.via2.write(0x02, 0x04);
        drive.via2.write(0x00, 0x04);
        drive.tick();
        drive.write(0x1C01, 0xAA);
        assert!(drive.write_latch.is_some());

        drive.insert(D64::from_bytes(&vec![0u8; 174_848]).unwrap());
        assert!(drive.write_latch.is_none());
        assert!(!drive.write_active);
        assert!(drive.dirty.iter().all(|dirty| !dirty));
        assert!(
            drive.is_writing(),
            "PCR/DDRA остаются в write-режиме; приложение должно отклонить F11"
        );
    }

    #[test]
    fn write_mode_latches_byte_and_marks_dirty() {
        let mut drive = drive_with_disk();
        drive.via2.write(0x0C, 0xC0); // CB2 manual low: write
        drive.via2.write(0x03, 0xFF); // PA outputs
        drive.via2.write(0x02, 0x04); // PB2 motor output
        drive.via2.write(0x00, 0x04); // motor on
        // Первый tick фиксирует переход в режим записи и сбрасывает
        // состояние прошлого блока; DOS пишет первый байт уже после него.
        drive.tick();
        drive.write(0x1C01, 0xAA);
        assert_eq!(drive.write_latch, Some(0xAA));

        for _ in 0..30 {
            drive.tick();
        }
        assert!(drive.dirty[17], "дорожка 18 должна стать dirty");
        assert_eq!(
            drive.disk.as_ref().unwrap().tracks[17][0],
            0xAA,
            "первый байт должен быть записан"
        );
        for _ in 0..30 {
            drive.tick();
        }
        assert_eq!(
            drive.disk.as_ref().unwrap().tracks[17][1],
            0xAA,
            "последний байт должен повторяться сдвиговым регистром"
        );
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
