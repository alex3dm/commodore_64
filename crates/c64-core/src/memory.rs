//! Карта адресов C64: PLA-банкинг и I/O-регионы.

/// Что видит процессор по адресу при текущем значении порта $01.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuRegion {
    Ram,
    BasicRom,
    KernalRom,
    CharRom,
    Io,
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

/// Банкинг PLA. Биты порта: LORAM=$01, HIRAM=$02, CHAREN=$04.
pub fn decode_cpu(addr: u16, port: u8) -> CpuRegion {
    let loran = port & 0x01 != 0;
    let hiram = port & 0x02 != 0;
    let charen = port & 0x04 != 0;

    match addr {
        0xA000..=0xBFFF if loran && hiram => CpuRegion::BasicRom,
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
            (0x34, CpuRegion::Ram, CpuRegion::Io, CpuRegion::Ram),
            (0x33, CpuRegion::BasicRom, CpuRegion::CharRom, CpuRegion::KernalRom),
            (0x32, CpuRegion::Ram, CpuRegion::CharRom, CpuRegion::KernalRom),
            (0x31, CpuRegion::Ram, CpuRegion::CharRom, CpuRegion::Ram),
            (0x30, CpuRegion::Ram, CpuRegion::CharRom, CpuRegion::Ram),
        ];

        for (port, a, d, e) in cases {
            assert_eq!(decode_cpu(0xA000, port), a, "A000 port {port:02X}");
            assert_eq!(decode_cpu(0xD000, port), d, "D000 port {port:02X}");
            assert_eq!(decode_cpu(0xE000, port), e, "E000 port {port:02X}");
        }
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
            assert_eq!(
                decode_cpu(0xDFFF, port),
                if port & 0x04 != 0 {
                    CpuRegion::Io
                } else {
                    CpuRegion::CharRom
                }
            );
        }
    }
}
