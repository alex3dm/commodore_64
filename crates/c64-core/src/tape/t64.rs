//! Разбор T64 и сборка стандартной записи CBM.

use super::{Tape, TapeError};

const SHORT: u32 = 384;
const MEDIUM: u32 = 528;
const LONG: u32 = 688;
const HEADER_PILOT: u32 = 0x6A00;
const DATA_PILOT: u32 = 0x1A00;
const REPEAT_PILOT: u32 = 0x4F;
const TRAILER: u32 = 0x4E;

#[derive(Debug, PartialEq, Eq)]
struct T64Entry {
    name: [u8; 16],
    start: u16,
    end: u16,
    data: Vec<u8>,
}

pub(super) fn decode(bytes: &[u8]) -> Result<Tape, TapeError> {
    let entries = parse_entries(bytes)?;
    synthesize(&entries)
}

fn parse_entries(bytes: &[u8]) -> Result<Vec<T64Entry>, TapeError> {
    if bytes.len() < 64 {
        return Err(TapeError::InvalidT64("короткий заголовок".into()));
    }
    let max_entries = u16::from_le_bytes(bytes[34..36].try_into().unwrap()) as usize;
    let used_entries = u16::from_le_bytes(bytes[36..38].try_into().unwrap()) as usize;
    if used_entries > max_entries {
        return Err(TapeError::InvalidT64(format!(
            "записей {used_entries} больше максимума {max_entries}"
        )));
    }
    let directory_end = 64usize
        .checked_add(used_entries * 32)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| TapeError::InvalidT64("каталог выходит за файл".into()))?;

    let mut entries = Vec::new();
    for index in 0..used_entries {
        let entry = &bytes[64 + index * 32..64 + (index + 1) * 32];
        if entry[0] == 0 {
            continue;
        }
        if entry[0] != 1 {
            return Err(TapeError::InvalidT64("неподдерживаемая запись".into()));
        }
        if entry[1] != 0x82 {
            return Err(TapeError::InvalidT64(format!(
                "неподдерживаемый тип файла ${:02X}",
                entry[1]
            )));
        }
        let start = u16::from_le_bytes(entry[2..4].try_into().unwrap());
        let end = u16::from_le_bytes(entry[4..6].try_into().unwrap());
        if start > end {
            return Err(TapeError::InvalidT64("конец файла раньше начала".into()));
        }
        let offset = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let len = usize::from(end - start);
        let data_end = offset
            .checked_add(len)
            .filter(|&data_end| offset >= directory_end && data_end <= bytes.len())
            .ok_or_else(|| TapeError::InvalidT64("данные записи вне файла".into()))?;
        let mut name = [0u8; 16];
        name.copy_from_slice(&entry[16..32]);
        entries.push(T64Entry {
            name,
            start,
            end,
            data: bytes[offset..data_end].to_vec(),
        });
    }
    if entries.is_empty() {
        return Err(TapeError::InvalidT64("нет пригодных записей".into()));
    }
    Ok(entries)
}

fn synthesize(entries: &[T64Entry]) -> Result<Tape, TapeError> {
    let mut pulses = vec![0u32];
    for entry in entries {
        if needs_bootstrap(entry) {
            let loader = build_bootstrap_loader(entry.start);
            let loader_end = 0x0801u16 + loader.len() as u16;
            push_file(&mut pulses, &entry.name, 0x0801, loader_end, &loader);
        }
        push_file(&mut pulses, &entry.name, entry.start, entry.end, &entry.data);
    }
    for _ in 0..TRAILER {
        pulses.push(SHORT);
    }
    Tape::from_pulses(pulses).map_err(|error| TapeError::InvalidT64(error.to_string()))
}

/// Штатный KERNAL читает память под BASIC ROM при проверке контрольной
/// суммы и видит там ROM, поэтому PRG, заходящий в `$A000..$BFFF`,
/// грузится через маленький загрузчик: он выключает BASIC ROM и повторяет
/// `LOAD` с устройства 1.
fn needs_bootstrap(entry: &T64Entry) -> bool {
    entry.start < 0xA000 && entry.end > 0xA000 && entry.end <= 0xC000
}

fn build_bootstrap_loader(start_addr: u16) -> Vec<u8> {
    let loader_addr = 0xC000u16;
    let source_addr = 0x081Du16;
    let root = vec![
        0xAD, 0x01, 0x00, // LDA $0001
        0x29, 0xFE, // AND #$FE (BASIC ROM off)
        0x8D, 0x01, 0x00, // STA $0001
        0xA9, 0x00, // LDA #0
        0x85, 0xB7, // STA $B7 (FNLEN=0: любой файл)
        0xA9, 0x01, // LDA #1
        0x85, 0xBA, // STA $BA (устройство 1)
        0x85, 0xB9, // STA $B9 (SA=1)
        0xA9, 0x00, // LDA #0 (загрузка)
        0xA2, 0x00, // LDX #0
        0xA0, 0x00, // LDY #0
        0x20, 0xD5, 0xFF, // JSR $FFD5 (KERNAL LOAD)
        0xA9, 0x37, // LDA #$37 (вернуть BASIC/KERNAL/IO)
        0x85, 0x01, // STA $01
        0x4C, start_addr as u8, (start_addr >> 8) as u8, // JMP start
    ];
    debug_assert_eq!(root.len(), 34);
    let mut prg = vec![
        0x0B, 0x08, // ссылка на конец строки
        0x0A, 0x00, // номер строки 10
        0x9E, b'2', b'0', b'6', b'1', 0x00, // SYS 2061
        0x00, 0x00, // конец BASIC-программы
    ];
    prg.extend_from_slice(&[
        0xA2, 0x00, // LDX #0
        0xBD, source_addr as u8, (source_addr >> 8) as u8, // LDA source,X
        0x9D, loader_addr as u8, (loader_addr >> 8) as u8, // STA loader,X
        0xE8, // INX
        0xE0, root.len() as u8, // CPX #32
        0xD0, 0xF5, // BNE copy (на 0x080F)
        0x4C, loader_addr as u8, (loader_addr >> 8) as u8, // JMP loader
    ]);
    prg.extend_from_slice(&root);
    prg
}

fn push_file(
    pulses: &mut Vec<u32>,
    name: &[u8; 16],
    start: u16,
    end: u16,
    data: &[u8],
) {
    let mut header = [0x20u8; 192];
    header[0] = 3;
    header[1..3].copy_from_slice(&start.to_le_bytes());
    header[3..5].copy_from_slice(&end.to_le_bytes());
    header[5..21].copy_from_slice(name);

    push_block(pulses, HEADER_PILOT as usize, 0x80, &header);
    push_block(pulses, REPEAT_PILOT as usize, 0x00, &header);
    push_block(pulses, DATA_PILOT as usize, 0x80, data);
    push_block(pulses, REPEAT_PILOT as usize, 0x00, data);
}

fn push_block(pulses: &mut Vec<u32>, pilot: usize, countdown_base: u8, payload: &[u8]) {
    for _ in 0..pilot {
        pulses.push(SHORT);
    }
    for value in (1..=9u8).rev() {
        encode_byte(pulses, countdown_base | value);
    }
    let checksum = payload.iter().fold(0u8, |acc, &byte| acc ^ byte);
    for &byte in payload {
        encode_byte(pulses, byte);
    }
    encode_byte(pulses, checksum);
    pulses.push(LONG);
    pulses.push(SHORT);
}

fn encode_byte(pulses: &mut Vec<u32>, value: u8) {
    pulses.push(LONG);
    pulses.push(MEDIUM);
    for bit in 0..8 {
        if value & (1 << bit) == 0 {
            pulses.push(SHORT);
            pulses.push(MEDIUM);
        } else {
            pulses.push(MEDIUM);
            pulses.push(SHORT);
        }
    }
    let parity = 1 ^ (value.count_ones() as u8 & 1);
    if parity == 0 {
        pulses.push(SHORT);
        pulses.push(MEDIUM);
    } else {
        pulses.push(MEDIUM);
        pulses.push(SHORT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tape::{Tape, TapeError};

    fn make_t64(entries: &[(&[u8; 16], u16, &[u8])]) -> Vec<u8> {
        let count = entries.len() as u16;
        let directory_end = 64 + entries.len() * 32;
        let total_data: usize = entries.iter().map(|(_, _, data)| data.len()).sum();
        let mut bytes = vec![0u8; directory_end + total_data];
        let signature = b"C64 tape image file";
        bytes[..signature.len()].copy_from_slice(signature);
        bytes[32..34].copy_from_slice(&[0, 1]);
        bytes[34..36].copy_from_slice(&count.to_le_bytes());
        bytes[36..38].copy_from_slice(&count.to_le_bytes());
        let mut data_offset = directory_end;
        for (index, (name, start, data)) in entries.iter().enumerate() {
            let entry = &mut bytes[64 + index * 32..64 + (index + 1) * 32];
            entry[0] = 1;
            entry[1] = 0x82;
            entry[2..4].copy_from_slice(&start.to_le_bytes());
            let end = *start + data.len() as u16;
            entry[4..6].copy_from_slice(&end.to_le_bytes());
            entry[8..12].copy_from_slice(&(data_offset as u32).to_le_bytes());
            entry[16..32].copy_from_slice(*name);
            bytes[data_offset..data_offset + data.len()].copy_from_slice(data);
            data_offset += data.len();
        }
        bytes
    }

    fn read_pair(periods: &mut &[u32]) -> (u32, u32) {
        let pair = (periods[0], periods[1]);
        *periods = &periods[2..];
        pair
    }

    fn read_bit(periods: &mut &[u32]) -> u8 {
        match read_pair(periods) {
            (SHORT, MEDIUM) => 0,
            (MEDIUM, SHORT) => 1,
            other => panic!("неизвестная пара бита: {other:?}"),
        }
    }

    fn read_byte(periods: &mut &[u32]) -> u8 {
        assert_eq!(read_pair(periods), (LONG, MEDIUM), "ожидался маркер байта");
        let mut value = 0u8;
        for bit in 0..8 {
            value |= read_bit(periods) << bit;
        }
        let parity = read_bit(periods);
        assert_eq!(
            parity ^ (value.count_ones() as u8 & 1),
            1,
            "неверная чётность байта {value:02X}"
        );
        value
    }

    fn read_end_marker(periods: &mut &[u32]) {
        assert_eq!(read_pair(periods), (LONG, SHORT), "ожидался конец блока");
    }

    fn skip_short(periods: &mut &[u32], count: usize) {
        assert!(periods.len() >= count, "не хватает пилота");
        assert!(
            periods[..count].iter().all(|&p| p == SHORT),
            "в пилоте не только short"
        );
        *periods = &periods[count..];
    }

    fn decode_block(
        periods: &mut &[u32],
        payload_len: usize,
    ) -> (Vec<u8>, Vec<u8>, u8) {
        let countdown: Vec<u8> = (0..9).map(|_| read_byte(periods)).collect();
        let payload: Vec<u8> = (0..payload_len).map(|_| read_byte(periods)).collect();
        let checksum = read_byte(periods);
        read_end_marker(periods);
        (countdown, payload, checksum)
    }

    fn decode_block_after_pilot(
        periods: &mut &[u32],
    ) -> (Vec<u8>, Vec<u8>, u8) {
        decode_block(periods, 192)
    }

    #[test]
    fn parses_single_prg_entry() {
        let bytes = make_t64(&[(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44])]);
        let entries = parse_entries(&bytes).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, *b"TEST            ");
        assert_eq!((entries[0].start, entries[0].end), (0xC000, 0xC003));
        assert_eq!(entries[0].data, vec![0x42, 0x43, 0x44]);
    }

    #[test]
    fn rejects_bad_t64_entries() {
        let mut bad_type = make_t64(&[(b"TEST            ", 0xC000, &[1])]);
        bad_type[64] = 3;
        assert!(matches!(
            Tape::from_bytes(&bad_type).unwrap_err(),
            TapeError::InvalidT64(_)
        ));
        let mut bad_bounds = make_t64(&[(b"TEST            ", 0xC000, &[1, 2])]);
        bad_bounds[72..76].copy_from_slice(&9999u32.to_le_bytes());
        assert!(matches!(
            Tape::from_bytes(&bad_bounds).unwrap_err(),
            TapeError::InvalidT64(_)
        ));
        assert!(matches!(
            Tape::from_bytes(b"C64 tape image file").unwrap_err(),
            TapeError::InvalidT64(_)
        ));
    }

    #[test]
    fn synthesizes_kernal_blocks_with_both_copies() {
        let bytes = make_t64(&[(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44])]);
        let tape = Tape::from_bytes(&bytes).unwrap();
        let periods = &tape.pulses()[1..];
        assert_eq!(tape.pulses()[0], 0);
        assert!(periods[..HEADER_PILOT as usize].iter().all(|&p| p == SHORT));
        let mut rest = &periods[HEADER_PILOT as usize..];
        let (countdown, payload, checksum) = decode_block_after_pilot(&mut rest);
        assert_eq!(
            countdown,
            vec![0x89, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81]
        );
        assert_eq!(payload.len(), 192);
        assert_eq!(payload[0], 3);
        assert_eq!(&payload[1..5], &[0x00, 0xC0, 0x03, 0xC0]);
        assert_eq!(&payload[5..21], b"TEST            ");
        assert!(payload[21..].iter().all(|&b| b == 0x20));
        assert_eq!(checksum, payload.iter().fold(0u8, |a, b| a ^ b));

        skip_short(&mut rest, REPEAT_PILOT as usize);
        let (countdown, repeat_payload, checksum) = decode_block_after_pilot(&mut rest);
        assert_eq!(
            countdown,
            vec![0x09, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01]
        );
        assert_eq!(repeat_payload, payload);
        assert_eq!(checksum, payload.iter().fold(0u8, |a, b| a ^ b));

        skip_short(&mut rest, DATA_PILOT as usize);
        let (countdown, data, checksum) = decode_block(&mut rest, 3);
        assert_eq!(
            countdown,
            vec![0x89, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81]
        );
        assert_eq!(data, vec![0x42, 0x43, 0x44]);
        assert_eq!(checksum, 0x42 ^ 0x43 ^ 0x44);

        skip_short(&mut rest, REPEAT_PILOT as usize);
        let (countdown, repeat_data, checksum) = decode_block(&mut rest, 3);
        assert_eq!(
            countdown,
            vec![0x09, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01]
        );
        assert_eq!(repeat_data, data);
        assert_eq!(checksum, 0x42 ^ 0x43 ^ 0x44);

        skip_short(&mut rest, TRAILER as usize);
        assert!(rest.is_empty(), "лишние импульсы после трейлера");
    }

    #[test]
    fn synthesizes_bootstrap_for_program_over_basic_rom() {
        let bytes = make_t64(&[(b"GAME            ", 0x9FFC, &[1, 2, 3, 4, 5, 6, 7, 8])]);
        let tape = Tape::from_bytes(&bytes).unwrap();
        let periods = &tape.pulses()[1..];
        let mut rest = &periods[HEADER_PILOT as usize..];
        let (_, payload, _) = decode_block_after_pilot(&mut rest);
        assert_eq!(payload[0], 3);
        assert_eq!(&payload[1..5], &[0x01, 0x08, 0x3F, 0x08]);
        assert_eq!(&payload[5..21], b"GAME            ");
    }
}
