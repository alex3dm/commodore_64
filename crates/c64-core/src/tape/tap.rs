//! Разбор TAP-образов (v0/v1).

use super::{Tape, TapeError};

const HEADER_LEN: usize = 20;
const MAGIC: &[u8; 12] = b"C64-TAPE-RAW";

pub(super) fn parse(bytes: &[u8]) -> Result<Tape, TapeError> {
    if bytes.len() < HEADER_LEN {
        return Err(TapeError::InvalidTap("слишком короткий заголовок".into()));
    }
    if &bytes[..12] != MAGIC {
        return Err(TapeError::InvalidTap("нет сигнатуры C64-TAPE-RAW".into()));
    }
    let version = bytes[12];
    if version > 1 {
        return Err(TapeError::InvalidTap(format!(
            "версия {version} не поддерживается"
        )));
    }
    let declared = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
    let data = &bytes[HEADER_LEN..];
    if declared != data.len() {
        return Err(TapeError::InvalidTap(format!(
            "размер данных {declared} не совпадает с файлом ({})",
            data.len()
        )));
    }
    if data.is_empty() {
        return Err(TapeError::InvalidTap("нет импульсов".into()));
    }

    let mut pulses = Vec::with_capacity(data.len() + 1);
    pulses.push(0);
    let mut index = 0;
    while index < data.len() {
        let byte = data[index];
        index += 1;
        let cycles = if byte != 0 {
            u32::from(byte) * 8
        } else if version == 0 {
            256 * 8
        } else {
            if index + 3 > data.len() {
                return Err(TapeError::InvalidTap(
                    "обрыв расширенного импульса".into(),
                ));
            }
            let value = u32::from_le_bytes([
                data[index],
                data[index + 1],
                data[index + 2],
                0,
            ]);
            index += 3;
            value
        };
        if cycles == 0 {
            return Err(TapeError::InvalidTap("нулевой импульс".into()));
        }
        pulses.push(cycles);
    }
    Tape::from_pulses(pulses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tape::Tape;
    use std::path::Path;

    fn make_tap(version: u8, data: &[u8]) -> Vec<u8> {
        let mut tap = Vec::with_capacity(20 + data.len());
        tap.extend_from_slice(b"C64-TAPE-RAW");
        tap.push(version);
        tap.extend_from_slice(&[0, 0, 0]);
        tap.extend_from_slice(&(data.len() as u32).to_le_bytes());
        tap.extend_from_slice(data);
        tap
    }

    #[test]
    fn tap_v1_expands_standard_and_overflow_pulses() {
        let tap = make_tap(1, &[0x30, 0x00, 0x34, 0x12, 0x00]);
        let tape = Tape::from_bytes(&tap).unwrap();
        assert_eq!(tape.pulses(), &[0, 384, 0x1234]);
    }

    #[test]
    fn tap_v0_zero_is_256_units() {
        let tap = make_tap(0, &[0x30, 0x00, 0x42]);
        let tape = Tape::from_bytes(&tap).unwrap();
        assert_eq!(tape.pulses(), &[0, 384, 2048, 528]);
    }

    #[test]
    fn tap_preserves_turbo_pulses_exactly() {
        let tap = make_tap(1, &[13, 12, 14]);
        let tape = Tape::from_bytes(&tap).unwrap();
        assert_eq!(tape.pulses(), &[0, 104, 96, 112]);
    }

    #[test]
    fn rejects_bad_tap_and_unknown_format() {
        assert!(matches!(
            Tape::from_bytes(b"NOPE").unwrap_err(),
            TapeError::UnknownFormat
        ));
        let mut bad_size = make_tap(1, &[0x30, 0x42]);
        bad_size[16..20].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(
            Tape::from_bytes(&bad_size).unwrap_err(),
            TapeError::InvalidTap(_)
        ));
        let mut v2 = make_tap(1, &[0x30]);
        v2[12] = 2;
        assert!(matches!(
            Tape::from_bytes(&v2).unwrap_err(),
            TapeError::InvalidTap(_)
        ));
        let truncated = make_tap(1, &[0x30, 0x00, 0x01]);
        assert!(matches!(
            Tape::from_bytes(&truncated).unwrap_err(),
            TapeError::InvalidTap(_)
        ));
        let missing = Tape::from_file(Path::new("/nonexistent/tape.tap")).unwrap_err();
        assert!(matches!(missing, TapeError::Read { .. }));
    }
}
