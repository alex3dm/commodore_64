//! Карта адресов C64: PLA-банкинг и I/O-регионы.

/// Что видит процессор по адресу при текущем значении порта $01.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuRegion {
    Ram,
    BasicRom,
    KernalRom,
    CharRom,
    Io,
    CartLow,
    CartHigh,
    OpenBus,
}

/// Устройство внутри видимого I/O-окна $D000–$DFFF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoRegion {
    Vic,
    Sid,
    ColorRam,
    Cia1,
    Cia2,
    Unmapped,
}

/// Банкинг PLA без картриджа. Биты порта: LORAM=$01, HIRAM=$02, CHAREN=$04.
pub fn decode_cpu(addr: u16, port: u8) -> CpuRegion {
    decode_cpu_lines(addr, port, true, true)
}

/// Банкинг PLA с учётом линий картриджа.
///
/// `game`/`exrom` — высокий уровень линии: `true` = неактивна. Активные
/// линии задают Normal 8K (EXROM низкая, GAME высокая), Normal 16K (обе
/// низкие) и Ultimax (EXROM высокая, GAME низкая).
pub fn decode_cpu_lines(addr: u16, port: u8, game: bool, exrom: bool) -> CpuRegion {
    let loran = port & 0x01 != 0;
    let hiram = port & 0x02 != 0;
    let charen = port & 0x04 != 0;

    if !game && exrom {
        // Ultimax: внутренняя RAM только $0000–$0FFF, остальное — ROM
        // картриджа, I/O или open bus.
        return match addr {
            0x0000..=0x0FFF => CpuRegion::Ram,
            0x8000..=0x9FFF => CpuRegion::CartLow,
            0xD000..=0xDFFF => CpuRegion::Io,
            0xE000..=0xFFFF => CpuRegion::CartHigh,
            _ => CpuRegion::OpenBus,
        };
    }

    if !exrom {
        let cart16 = !game;
        if (0x8000..=0x9FFF).contains(&addr) && loran && hiram {
            return CpuRegion::CartLow;
        }
        if cart16 && (0xA000..=0xBFFF).contains(&addr) && hiram {
            return CpuRegion::CartHigh;
        }
    }

    match addr {
        0xA000..=0xBFFF if loran && hiram => CpuRegion::BasicRom,
        // При LORAM=0 и HIRAM=0 CHAREN не влияет на $D000-$DFFF:
        // $30 и $34 открывают RAM, а не I/O или Character ROM.
        0xD000..=0xDFFF if !loran && !hiram => CpuRegion::Ram,
        // В 16K-режиме CHAROM зависит только от HIRAM и CHAREN:
        // при $01=$31 (HIRAM=0, CHAREN=0) там RAM.
        0xD000..=0xDFFF if !game && !exrom && !hiram && !charen => CpuRegion::Ram,
        0xD000..=0xDFFF if charen => CpuRegion::Io,
        0xD000..=0xDFFF => CpuRegion::CharRom,
        0xE000..=0xFFFF if hiram => CpuRegion::KernalRom,
        _ => CpuRegion::Ram,
    }
}

/// Разбор I/O-окна; имеет смысл только при `CpuRegion::Io`.
pub fn decode_io(addr: u16) -> IoRegion {
    match addr {
        0xD000..=0xD3FF => IoRegion::Vic,
        0xD400..=0xD7FF => IoRegion::Sid,
        0xD800..=0xDBFF => IoRegion::ColorRam,
        0xDC00..=0xDCFF => IoRegion::Cia1,
        0xDD00..=0xDDFF => IoRegion::Cia2,
        _ => IoRegion::Unmapped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pla_table_matches_c64_memory_map() {
        let cases = [
            (0x37, CpuRegion::BasicRom, CpuRegion::Io, CpuRegion::KernalRom),
            (0x36, CpuRegion::Ram, CpuRegion::Io, CpuRegion::KernalRom),
            (0x35, CpuRegion::Ram, CpuRegion::Io, CpuRegion::Ram),
            // При LORAM=0 и HIRAM=0 PLA игнорирует CHAREN: $30 и $34
            // открывают RAM, а не I/O или Character ROM.
            (0x34, CpuRegion::Ram, CpuRegion::Ram, CpuRegion::Ram),
            (0x33, CpuRegion::BasicRom, CpuRegion::CharRom, CpuRegion::KernalRom),
            (0x32, CpuRegion::Ram, CpuRegion::CharRom, CpuRegion::KernalRom),
            (0x31, CpuRegion::Ram, CpuRegion::CharRom, CpuRegion::Ram),
            (0x30, CpuRegion::Ram, CpuRegion::Ram, CpuRegion::Ram),
        ];

        for (port, a, d, e) in cases {
            assert_eq!(decode_cpu(0xA000, port), a, "A000 port {port:02X}");
            assert_eq!(decode_cpu(0xD000, port), d, "D000 port {port:02X}");
            assert_eq!(decode_cpu(0xE000, port), e, "E000 port {port:02X}");
        }
    }

    #[test]
    fn eight_k_cart_maps_roml_and_keeps_basic() {
        // GAME=1, EXROM=0
        assert_eq!(
            decode_cpu_lines(0x8000, 0x37, true, false),
            CpuRegion::CartLow
        );
        assert_eq!(
            decode_cpu_lines(0xA000, 0x37, true, false),
            CpuRegion::BasicRom
        );
        assert_eq!(
            decode_cpu_lines(0xE000, 0x37, true, false),
            CpuRegion::KernalRom
        );
        assert_eq!(
            decode_cpu_lines(0x8000, 0x30, true, false),
            CpuRegion::Ram
        );
    }

    #[test]
    fn sixteen_k_cart_replaces_basic() {
        // GAME=0, EXROM=0
        assert_eq!(
            decode_cpu_lines(0x8000, 0x37, false, false),
            CpuRegion::CartLow
        );
        assert_eq!(
            decode_cpu_lines(0xA000, 0x37, false, false),
            CpuRegion::CartHigh
        );
        assert_eq!(
            decode_cpu_lines(0xA000, 0x35, false, false),
            CpuRegion::Ram
        );
        assert_eq!(
            decode_cpu_lines(0xA000, 0x32, false, false),
            CpuRegion::CartHigh
        );
        // В 16K-режиме при $01=$31 нет ни CHARGEN, ни I/O — только RAM.
        assert_eq!(
            decode_cpu_lines(0xD000, 0x31, false, false),
            CpuRegion::Ram
        );
        assert_eq!(
            decode_cpu_lines(0xDFFF, 0x31, false, false),
            CpuRegion::Ram
        );
        assert_eq!(
            decode_cpu_lines(0xE000, 0x37, false, false),
            CpuRegion::KernalRom
        );
    }

    #[test]
    fn ultimax_maps_roml_romh_and_open_bus() {
        // GAME=0, EXROM=1
        assert_eq!(
            decode_cpu_lines(0x0400, 0x37, false, true),
            CpuRegion::Ram
        );
        assert_eq!(
            decode_cpu_lines(0x1000, 0x37, false, true),
            CpuRegion::OpenBus
        );
        assert_eq!(
            decode_cpu_lines(0x8000, 0x37, false, true),
            CpuRegion::CartLow
        );
        assert_eq!(
            decode_cpu_lines(0xA000, 0x37, false, true),
            CpuRegion::OpenBus
        );
        assert_eq!(
            decode_cpu_lines(0xD000, 0x33, false, true),
            CpuRegion::Io
        );
        assert_eq!(
            decode_cpu_lines(0xE000, 0x33, false, true),
            CpuRegion::CartHigh
        );
    }

    #[test]
    fn io_regions_dont_overlap() {
        assert_eq!(decode_io(0xD000), IoRegion::Vic);
        assert_eq!(decode_io(0xD3FF), IoRegion::Vic);
        assert_eq!(decode_io(0xD400), IoRegion::Sid);
        assert_eq!(decode_io(0xD7FF), IoRegion::Sid);
        assert_eq!(decode_io(0xD800), IoRegion::ColorRam);
        assert_eq!(decode_io(0xDBFF), IoRegion::ColorRam);
        assert_eq!(decode_io(0xDC00), IoRegion::Cia1);
        assert_eq!(decode_io(0xDCFF), IoRegion::Cia1);
        assert_eq!(decode_io(0xDD00), IoRegion::Cia2);
        assert_eq!(decode_io(0xDDFF), IoRegion::Cia2);
        assert_eq!(decode_io(0xDE00), IoRegion::Unmapped);
        assert_eq!(decode_io(0xDFFF), IoRegion::Unmapped);
    }

    #[test]
    fn everything_else_is_ram() {
        for port in [0x30, 0x34, 0x37] {
            assert_eq!(decode_cpu(0x0000, port), CpuRegion::Ram);
            assert_eq!(decode_cpu(0x9FFF, port), CpuRegion::Ram);
            assert_eq!(decode_cpu(0xC000, port), CpuRegion::Ram);
        }
        // $D000-$DFFF: I/O только когда хотя бы один ROM включён и
        // CHAREN=1; при LORAM=HIRAM=0 там всегда RAM.
        assert_eq!(decode_cpu(0xDFFF, 0x37), CpuRegion::Io);
        assert_eq!(decode_cpu(0xDFFF, 0x35), CpuRegion::Io);
        assert_eq!(decode_cpu(0xDFFF, 0x36), CpuRegion::Io);
        assert_eq!(decode_cpu(0xDFFF, 0x33), CpuRegion::CharRom);
        assert_eq!(decode_cpu(0xDFFF, 0x34), CpuRegion::Ram);
        assert_eq!(decode_cpu(0xDFFF, 0x30), CpuRegion::Ram);
    }
}
