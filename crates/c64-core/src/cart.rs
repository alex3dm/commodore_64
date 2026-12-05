//! Картриджи CRT: Normal 8K/16K и Ultimax.
//!
//! Формат CRT хранит 8K-банки и линии GAME/EXROM. Мы поддерживаем только
//! обычные ROM-картриджи без банкования: два 8K-окна и Ultimax-режим.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

pub const CART_BANK_SIZE: usize = 0x2000;
const HEADER_SIZE: usize = 0x40;
const MAGIC: &[u8; 16] = b"C64 CARTRIDGE   ";

/// Режим картриджа, заданный линиями GAME/EXROM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CartMode {
    Normal8K,
    Normal16K,
    Ultimax,
}

/// Разобранный картридж: до двух 8K-банок и состояние линий.
pub struct Cart {
    mode: CartMode,
    game: bool,
    exrom: bool,
    name: String,
    low: Option<Box<[u8; CART_BANK_SIZE]>>,
    high: Option<Box<[u8; CART_BANK_SIZE]>>,
}

impl fmt::Debug for Cart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cart")
            .field("mode", &self.mode)
            .field("name", &self.name)
            .field("low", &self.low.is_some())
            .field("high", &self.high.is_some())
            .finish()
    }
}

impl Cart {
    pub fn from_crt(bytes: &[u8]) -> Result<Self, CartError> {
        if bytes.len() < HEADER_SIZE {
            return Err(CartError::invalid("файл короче 64-байтного заголовка"));
        }
        if &bytes[..16] != MAGIC {
            return Err(CartError::invalid("нет сигнатуры C64 CARTRIDGE"));
        }

        let header_len = read_u32(bytes, 16) as usize;
        if header_len != HEADER_SIZE {
            return Err(CartError::invalid(format!(
                "длина заголовка {header_len}, ожидалась 64"
            )));
        }

        let hardware = read_u16(bytes, 22);
        if hardware != 0 {
            return Err(CartError::invalid(format!(
                "hardware type {hardware} не поддерживается"
            )));
        }

        let exrom = bytes[24] != 0;
        let game = bytes[25] != 0;
        let mode = match (exrom, game) {
            (false, true) => CartMode::Normal8K,
            (false, false) => CartMode::Normal16K,
            (true, false) => CartMode::Ultimax,
            (true, true) => {
                return Err(CartError::invalid(
                    "линии GAME/EXROM не активированы — это не загрузочный картридж",
                ));
            }
        };

        let name_bytes = &bytes[0x20..0x40];
        let name_end = name_bytes
            .iter()
            .rposition(|&byte| byte != 0 && byte != b' ')
            .map_or(0, |index| index + 1);
        let name = String::from_utf8_lossy(&name_bytes[..name_end]).into_owned();

        let mut low = None;
        let mut high = None;
        let mut offset = header_len;
        while offset < bytes.len() {
            if bytes.len() - offset < 16 {
                return Err(CartError::invalid("обрезанный заголовок CHIP"));
            }
            if &bytes[offset..offset + 4] != b"CHIP" {
                return Err(CartError::invalid(format!(
                    "ожидался CHIP по смещению {offset:#X}"
                )));
            }

            let packet_len = read_u32(bytes, offset + 4) as usize;
            if packet_len < 16 || offset + packet_len > bytes.len() {
                return Err(CartError::invalid(format!(
                    "неверная длина CHIP-пакета {packet_len}"
                )));
            }
            let chip_type = read_u16(bytes, offset + 8);
            if chip_type != 0 {
                return Err(CartError::invalid(format!(
                    "тип чипа {chip_type} не поддерживается (только ROM)"
                )));
            }
            let bank = read_u16(bytes, offset + 10);
            if bank != 0 {
                return Err(CartError::invalid(format!(
                    "банк {bank} не поддерживается"
                )));
            }

            let load = read_u16(bytes, offset + 12);
            let size = read_u16(bytes, offset + 14) as usize;
            if packet_len != 16 + size {
                return Err(CartError::invalid(format!(
                    "длина пакета {packet_len} не совпадает с размером данных {size}"
                )));
            }
            if size != CART_BANK_SIZE && size != CART_BANK_SIZE * 2 {
                return Err(CartError::invalid(format!(
                    "размер банка {size} байт не поддерживается"
                )));
            }

            let data = &bytes[offset + 16..offset + 16 + size];
            match (load, size) {
                (0x8000, CART_BANK_SIZE) => {
                    set_bank(&mut low, data, "ROML")?;
                }
                (0x8000, size) if size == CART_BANK_SIZE * 2 => {
                    if mode != CartMode::Normal16K {
                        return Err(CartError::invalid(
                            "16K-пакет $8000 допустим только в Normal 16K",
                        ));
                    }
                    set_bank(&mut low, &data[..CART_BANK_SIZE], "ROML")?;
                    set_bank(&mut high, &data[CART_BANK_SIZE..], "ROMH")?;
                }
                (0xA000, CART_BANK_SIZE) if mode == CartMode::Normal16K => {
                    set_bank(&mut high, data, "ROMH")?;
                }
                (0xE000, CART_BANK_SIZE) if mode == CartMode::Ultimax => {
                    set_bank(&mut high, data, "ROMH")?;
                }
                _ => {
                    return Err(CartError::invalid(format!(
                        "банк ${load:04X} размером {size} не подходит для режима {mode:?}"
                    )));
                }
            }

            offset += packet_len;
        }

        match mode {
            CartMode::Normal8K => {
                if low.is_none() {
                    return Err(CartError::invalid("Normal 8K без банки $8000"));
                }
                if high.is_some() {
                    return Err(CartError::invalid("Normal 8K не должен иметь ROMH"));
                }
            }
            CartMode::Normal16K => {
                if low.is_none() || high.is_none() {
                    return Err(CartError::invalid("Normal 16K требует обе банки"));
                }
            }
            CartMode::Ultimax => {
                if high.is_none() {
                    return Err(CartError::invalid("Ultimax без банки $E000"));
                }
            }
        }

        Ok(Self {
            mode,
            game,
            exrom,
            name,
            low,
            high,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, CartError> {
        let bytes = std::fs::read(path).map_err(|source| CartError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_crt(&bytes)
    }

    pub fn mode(&self) -> CartMode {
        self.mode
    }

    pub fn game(&self) -> bool {
        self.game
    }

    pub fn exrom(&self) -> bool {
        self.exrom
    }

    pub fn is_ultimax(&self) -> bool {
        self.mode == CartMode::Ultimax
    }

    pub fn read_low(&self, addr: u16) -> u8 {
        if !(0x8000..0xA000).contains(&addr) {
            return 0xFF;
        }
        self.low
            .as_ref()
            .map_or(0xFF, |bank| bank[(addr - 0x8000) as usize])
    }

    pub fn read_high(&self, addr: u16) -> u8 {
        let base: u16 = match self.mode {
            CartMode::Normal16K => 0xA000,
            CartMode::Ultimax => 0xE000,
            CartMode::Normal8K => return 0xFF,
        };
        if addr < base || (addr - base) as usize >= CART_BANK_SIZE {
            return 0xFF;
        }
        self.high
            .as_ref()
            .map_or(0xFF, |bank| bank[(addr - base) as usize])
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

fn set_bank(
    bank: &mut Option<Box<[u8; CART_BANK_SIZE]>>,
    data: &[u8],
    which: &str,
) -> Result<(), CartError> {
    if bank.is_some() {
        return Err(CartError::invalid(format!("дублирующая банка {which}")));
    }
    let mut image = Box::new([0u8; CART_BANK_SIZE]);
    image.copy_from_slice(data);
    *bank = Some(image);
    Ok(())
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Ошибка разбора или чтения CRT.
#[derive(Debug)]
pub enum CartError {
    Read { path: PathBuf, source: io::Error },
    Invalid(String),
}

impl CartError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

impl fmt::Display for CartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            Self::Invalid(message) => write!(f, "некорректный CRT: {message}"),
        }
    }
}

impl std::error::Error for CartError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Invalid(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crt(exrom: u8, game: u8, chips: &[(u16, &[u8])], name: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"C64 CARTRIDGE   ");
        out.extend_from_slice(&0x40u32.to_be_bytes());
        out.extend_from_slice(&0x0100u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // hardware type 0
        out.push(exrom);
        out.push(game);
        out.extend_from_slice(&[0u8; 6]);
        let mut padded = [0u8; 32];
        padded[..name.len()].copy_from_slice(name);
        out.extend_from_slice(&padded);
        for (load, data) in chips {
            out.extend_from_slice(b"CHIP");
            out.extend_from_slice(&((16 + data.len()) as u32).to_be_bytes());
            out.extend_from_slice(&0u16.to_be_bytes()); // ROM
            out.extend_from_slice(&0u16.to_be_bytes()); // bank 0
            out.extend_from_slice(&load.to_be_bytes());
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn parses_normal_8k() {
        let mut bank = [0xEA; 0x2000];
        bank[0] = 0x42;
        let cart = Cart::from_crt(&crt(0, 1, &[(0x8000, &bank)], b"DEMO8")).unwrap();
        assert_eq!(cart.mode(), CartMode::Normal8K);
        assert_eq!(cart.game(), true);
        assert_eq!(cart.exrom(), false);
        assert_eq!(cart.read_low(0x8000), 0x42);
        assert_eq!(cart.read_low(0x9FFF), 0xEA);
        assert_eq!(cart.name(), "DEMO8");
    }

    #[test]
    fn parses_normal_16k_from_one_16k_packet() {
        let mut image = [0xEA; 0x4000];
        image[0] = 0x11;
        image[0x2000] = 0x22;
        let cart = Cart::from_crt(&crt(0, 0, &[(0x8000, &image)], b"DEMO16")).unwrap();
        assert_eq!(cart.mode(), CartMode::Normal16K);
        assert_eq!(cart.read_low(0x8000), 0x11);
        assert_eq!(cart.read_high(0xA000), 0x22);
    }

    #[test]
    fn parses_normal_16k_from_two_8k_packets() {
        let low = [0x33; 0x2000];
        let high = [0x44; 0x2000];
        let cart =
            Cart::from_crt(&crt(0, 0, &[(0x8000, &low), (0xA000, &high)], b"DEMO16")).unwrap();
        assert_eq!(cart.read_low(0x9000), 0x33);
        assert_eq!(cart.read_high(0xB000), 0x44);
    }

    #[test]
    fn parses_ultimax_with_optional_low_bank() {
        let low = [0x55; 0x2000];
        let high = [0x66; 0x2000];
        let cart =
            Cart::from_crt(&crt(1, 0, &[(0x8000, &low), (0xE000, &high)], b"UMAX")).unwrap();
        assert_eq!(cart.mode(), CartMode::Ultimax);
        assert!(cart.is_ultimax());
        assert_eq!(cart.read_low(0x8000), 0x55);
        assert_eq!(cart.read_high(0xE000), 0x66);

        let only_high = Cart::from_crt(&crt(1, 0, &[(0xE000, &high)], b"UMAX8")).unwrap();
        assert_eq!(only_high.read_low(0x8000), 0xFF);
        assert_eq!(only_high.read_high(0xFFFF), 0x66);
    }

    #[test]
    fn reads_cart_from_file() {
        let path = std::env::temp_dir().join(format!(
            "c64_cart_{}.crt",
            std::process::id()
        ));
        std::fs::write(&path, crt(0, 1, &[(0x8000, &[0x7A; 0x2000])], b"FILE")).unwrap();
        let cart = Cart::from_file(&path).unwrap();
        assert_eq!(cart.read_low(0x8000), 0x7A);
        std::fs::remove_file(&path).ok();

        let missing = path.with_extension("missing");
        assert!(Cart::from_file(&missing).is_err());
    }

    #[test]
    fn rejects_broken_or_unsupported_crt() {
        let error = Cart::from_crt(b"not a crt").unwrap_err();
        assert!(error.to_string().contains("64"));

        let good = crt(0, 1, &[(0x8000, &[0xEA; 0x2000])], b"BAD");
        let mut bad_magic = good.clone();
        bad_magic[0] = b'X';
        assert!(Cart::from_crt(&bad_magic).is_err());

        let mut bad_len = good.clone();
        bad_len[0x47] = 0x01;
        assert!(Cart::from_crt(&bad_len).is_err());

        let mut bad_bank = good.clone();
        bad_bank[0x4A] = 0x01;
        assert!(Cart::from_crt(&bad_bank).is_err());

        let mut bad_hw = good.clone();
        bad_hw[0x17] = 0x01;
        assert!(Cart::from_crt(&bad_hw).is_err());

        assert!(Cart::from_crt(&crt(0, 1, &[(0xA000, &[0xEA; 0x2000])], b"MISS")).is_err());
    }
}
