//! Встроенный 8K-картридж для ручной проверки M5.
//!
//! Это настоящий CBM80-картридж: KERNAL находит сигнатуру и прыгает на
//! программу, которая заполняет экран символом `A` и ставит цвета.

use c64_core::cart::{Cart, CartError};

/// Код с адреса $8009: VIC text mode, заполнение экрана и цвета.
const CODE: &[u8] = &[
    0x78, 0xA9, 0x06, 0x8D, 0x21, 0xD0, 0xA9, 0x0E, 0x8D, 0x20, 0xD0, 0xA9, 0x1B, 0x8D, 0x11, 0xD0,
    0xA9, 0x08, 0x8D, 0x16, 0xD0, 0xA9, 0x14, 0x8D, 0x18, 0xD0, 0xA2, 0x00, 0xA9, 0x01, 0x9D, 0x00,
    0x04, 0x9D, 0x00, 0x05, 0x9D, 0x00, 0x06, 0x9D, 0x00, 0x07, 0xA9, 0x01, 0x9D, 0x00, 0xD8, 0x9D,
    0x00, 0xD9, 0x9D, 0x00, 0xDA, 0x9D, 0x00, 0xDB, 0xE8, 0xD0, 0xE1, 0x4C, 0x25, 0x80,
];

pub fn cart() -> Result<Cart, CartError> {
    let mut bank = Box::new([0xEA; 0x2000]);
    bank[0..2].copy_from_slice(&0x8009u16.to_le_bytes()); // cold start
    bank[2..4].copy_from_slice(&0x8009u16.to_le_bytes()); // warm start
    bank[4..9].copy_from_slice(&[0xC3, 0xC2, 0xCD, 0x38, 0x30]); // CBM80
    bank[9..9 + CODE.len()].copy_from_slice(CODE);

    let mut crt = Vec::new();
    crt.extend_from_slice(b"C64 CARTRIDGE   ");
    crt.extend_from_slice(&0x40u32.to_be_bytes());
    crt.extend_from_slice(&0x0100u16.to_be_bytes());
    crt.extend_from_slice(&0u16.to_be_bytes()); // normal cartridge
    crt.push(0); // EXROM active
    crt.push(1); // GAME high -> 8K
    crt.extend_from_slice(&[0u8; 6]);
    let mut name = [0u8; 32];
    name[..5].copy_from_slice(b"DEMO8");
    crt.extend_from_slice(&name);

    crt.extend_from_slice(b"CHIP");
    crt.extend_from_slice(&(16 + bank.len() as u32).to_be_bytes());
    crt.extend_from_slice(&0u16.to_be_bytes()); // ROM
    crt.extend_from_slice(&0u16.to_be_bytes()); // bank 0
    crt.extend_from_slice(&0x8000u16.to_be_bytes());
    crt.extend_from_slice(&(bank.len() as u16).to_be_bytes());
    crt.extend_from_slice(bank.as_slice());

    Cart::from_crt(&crt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::roms::Roms;
    use c64_core::system::System;
    use std::path::Path;

    #[test]
    fn demo_cart_boots_and_draws() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
        let roms = Roms::load_from_dir(&dir).unwrap_or_else(|error| {
            panic!("demo-cart-тест требует ROM в roms/: {error}")
        });
        let mut system = System::new_with_cart(roms, Some(cart().unwrap()));
        for _ in 0..3 {
            system.run_frame();
        }
        assert!(
            system.ram()[0x0400..0x07E8].iter().all(|&byte| byte == 0x01),
            "экран должен быть заполнен символом A"
        );
    }
}
