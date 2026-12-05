use c64_core::cart::Cart;
use c64_core::roms::Roms;
use c64_core::system::System;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("cart-тест требует ROM в roms/: {error}")
    })
}

fn fake_roms() -> Roms {
    let mut kernal = Box::new([0xEA; 8192]);
    // Вектор KERNAL намеренно отличается от картриджного $E000:
    // так тест доказывает, что при reset читается именно ROMH.
    kernal[0x1FFC] = 0x00;
    kernal[0x1FFD] = 0xC0;
    Roms {
        kernal,
        basic: Box::new([0u8; 8192]),
        chargen: Box::new([0u8; 4096]),
        dos1541: None,
    }
}

fn crt(exrom: u8, game: u8, chips: &[(u16, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"C64 CARTRIDGE   ");
    out.extend_from_slice(&0x40u32.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.push(exrom);
    out.push(game);
    out.extend_from_slice(&[0u8; 6]);
    out.extend_from_slice(&[0u8; 32]);
    for (load, data) in chips {
        out.extend_from_slice(b"CHIP");
        out.extend_from_slice(&((16 + data.len()) as u32).to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes());
        out.extend_from_slice(&load.to_be_bytes());
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    out
}

fn image_with_cbm80(code: &[u8]) -> [u8; 0x2000] {
    let mut bank = [0xEA; 0x2000];
    bank[0] = 0x09;
    bank[1] = 0x80;
    bank[2] = 0x09;
    bank[3] = 0x80;
    bank[4..9].copy_from_slice(&[0xC3, 0xC2, 0xCD, 0x38, 0x30]);
    bank[9..9 + code.len()].copy_from_slice(code);
    bank
}

#[test]
fn boots_normal_8k_cart() {
    let code = [0xA9, 0x42, 0x8D, 0x00, 0x04, 0x4C, 0x09, 0x80];
    let bank = image_with_cbm80(&code);
    let cart = Cart::from_crt(&crt(0, 1, &[(0x8000, &bank)])).unwrap();
    let mut system = System::new_with_cart(load_roms(), Some(cart));
    for _ in 0..3 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x42);
}

#[test]
fn boots_normal_16k_cart() {
    let code = [0xA9, 0x43, 0x8D, 0x00, 0x04, 0x4C, 0x09, 0x80];
    let low = image_with_cbm80(&code);
    let high = [0xEA; 0x2000];
    let cart = Cart::from_crt(&crt(0, 0, &[(0x8000, &low), (0xA000, &high)])).unwrap();
    let mut system = System::new_with_cart(load_roms(), Some(cart));
    for _ in 0..3 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x43);
}

#[test]
fn boots_ultimax_cart_from_romh_vector() {
    let mut high = [0xEA; 0x2000];
    let code = [0xA9, 0x44, 0x8D, 0x00, 0x04, 0x4C, 0x00, 0xE0];
    high[..code.len()].copy_from_slice(&code);
    high[0x1FFC] = 0x00;
    high[0x1FFD] = 0xE0;
    let cart = Cart::from_crt(&crt(1, 0, &[(0xE000, &high)])).unwrap();
    let mut system = System::new_with_cart(fake_roms(), Some(cart));
    assert_eq!(
        system.cpu_pc(),
        0xE000,
        "reset должен взять вектор из картриджа, а не из KERNAL"
    );
    system.run_cycles(50);
    assert_eq!(system.ram()[0x0400], 0x44);
}
