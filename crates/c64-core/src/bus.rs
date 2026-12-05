//! Шина памяти для процессора.
//!
//! Процессор не знает, что находится по адресу: RAM, ROM или регистры чипов.
//! Он просто делает одно обращение за такт, а маршрутизацией занимается
//! реализация шины.

use crate::cart::Cart;
use crate::cia::Cia;
use crate::memory::{decode_cpu_lines, decode_io, CpuRegion, IoRegion};
use crate::roms::Roms;
use crate::sid::Sid;
use crate::vic::Vic;

/// Доступ процессора к памяти и устройствам.
pub trait Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, value: u8);
}

/// Адресное пространство C64 для одного такта CPU.
pub struct CpuBus<'a> {
    pub ram: &'a mut [u8; 65536],
    pub color_ram: &'a mut [u8; 1024],
    pub roms: &'a Roms,
    pub vic: &'a mut Vic,
    pub sid: &'a mut Sid,
    pub cia1: &'a mut Cia,
    pub cia2: &'a mut Cia,
    pub cpu_port: u8,
    pub cart: Option<&'a Cart>,
}

impl Bus for CpuBus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        let (game, exrom) = self
            .cart
            .map(|cart| (cart.game(), cart.exrom()))
            .unwrap_or((true, true));
        match decode_cpu_lines(addr, self.cpu_port, game, exrom) {
            CpuRegion::Ram => self.ram[addr as usize],
            CpuRegion::BasicRom => self.roms.basic[(addr - 0xA000) as usize],
            CpuRegion::KernalRom => self.roms.kernal[(addr - 0xE000) as usize],
            CpuRegion::CharRom => self.roms.chargen[(addr - 0xD000) as usize],
            CpuRegion::CartLow => self.cart.map_or(0xFF, |cart| cart.read_low(addr)),
            CpuRegion::CartHigh => self.cart.map_or(0xFF, |cart| cart.read_high(addr)),
            CpuRegion::OpenBus => 0xFF,
            CpuRegion::Io => match decode_io(addr) {
                IoRegion::Vic => self.vic.read_register(addr),
                IoRegion::Sid => self.sid.read((addr & 0x1F) as u8),
                IoRegion::ColorRam => {
                    0xF0 | (self.color_ram[(addr - 0xD800) as usize] & 0x0F)
                }
                IoRegion::Cia1 => self.cia1.read((addr & 0x0F) as u8),
                IoRegion::Cia2 => self.cia2.read((addr & 0x0F) as u8),
                IoRegion::Unmapped => 0xFF,
            },
        }
    }

    fn write(&mut self, addr: u16, value: u8) {
        let (game, exrom) = self
            .cart
            .map(|cart| (cart.game(), cart.exrom()))
            .unwrap_or((true, true));
        match decode_cpu_lines(addr, self.cpu_port, game, exrom) {
            CpuRegion::Ram
            | CpuRegion::BasicRom
            | CpuRegion::KernalRom
            | CpuRegion::CharRom => {
                // Под ROM и CHARGEN всегда лежит RAM.
                self.ram[addr as usize] = value;
            }
            CpuRegion::CartLow | CpuRegion::CartHigh => {
                // В Normal 8K/16K под ROM лежит RAM; в Ultimax запись
                // уходит в картридж и внутреннюю RAM не трогает.
                if !self.cart.map(Cart::is_ultimax).unwrap_or(false) {
                    self.ram[addr as usize] = value;
                }
            }
            CpuRegion::OpenBus => {}
            CpuRegion::Io => match decode_io(addr) {
                IoRegion::Vic => self.vic.write_register(addr, value),
                IoRegion::Sid => self.sid.write((addr & 0x1F) as u8, value),
                IoRegion::ColorRam => {
                    self.color_ram[(addr - 0xD800) as usize] = value & 0x0F;
                }
                IoRegion::Cia1 => self.cia1.write((addr & 0x0F) as u8, value),
                IoRegion::Cia2 => self.cia2.write((addr & 0x0F) as u8, value),
                IoRegion::Unmapped => {}
            },
        }
    }
}
