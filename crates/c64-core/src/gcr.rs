//! GCR-кодирование дорожек 1541.

use crate::d64::{D64, D64Error};

const GCR: [u8; 16] = [
    0x0A, 0x0B, 0x12, 0x13, 0x0E, 0x0F, 0x16, 0x17, 0x09, 0x19, 0x1A, 0x1B, 0x0D, 0x1D,
    0x1E, 0x15,
];

pub fn gcr_encode_nibble(nibble: u8) -> u8 {
    GCR[(nibble & 0x0F) as usize]
}

pub fn gcr_decode_byte(byte: u8) -> Option<u8> {
    GCR.iter().position(|&code| code == byte).map(|index| index as u8)
}

pub fn encode_track(d64: &D64, track: u8, id1: u8, id2: u8) -> Vec<u8> {
    let sectors = D64::sectors_on_track(track);
    let mut writer = BitWriter::new();

    for sector in 0..sectors as u8 {
        // Header sync: 40 единиц; затем заголовок 08, checksum, sector, track, id2, id1, 0F, 0F.
        for _ in 0..5 {
            writer.push_byte(0xFF);
        }
        let checksum = sector ^ track ^ id2 ^ id1;
        for byte in [0x08, checksum, sector, track, id2, id1, 0x0F, 0x0F] {
            writer.push_gcr(byte);
        }
        for _ in 0..9 {
            writer.push_byte(0x00);
        }

        // Data sync и блок 07 + 256 байт + checksum + 2 pad.
        for _ in 0..5 {
            writer.push_byte(0xFF);
        }
        writer.push_gcr(0x07);
        let data = d64.sector(track, sector).copied().unwrap_or([0u8; 256]);
        let mut data_checksum = 0u8;
        for byte in data {
            writer.push_gcr(byte);
            data_checksum ^= byte;
        }
        writer.push_gcr(data_checksum);
        writer.push_gcr(0);
        writer.push_gcr(0);

        // Межсекторный gap.
        for _ in 0..8 {
            writer.push_byte(0x55);
        }
    }

    let target = track_len(track);
    while writer.bytes.len() < target {
        writer.push_byte(0x55);
    }
    writer.bytes.truncate(target);
    writer.bytes
}

fn track_len(track: u8) -> usize {
    match track {
        1..=17 => 7_692,
        18..=24 => 7_142,
        25..=30 => 6_666,
        _ => 6_250,
    }
}

/// Разбирает записанную GCR-дорожку и возвращает валидные секторы.
///
/// Стандартная раскладка 1541: 5 sync-байт, 10 байт заголовка, 9 байт
/// gap, 5 sync, 325 байт data-блока, 8 байт gap. Сканируем по байтам,
/// потому что синхронизация в GCR-потоке выровнена по байту.
///
/// Дорожка круглая: блок может пересекать границу массива. Поэтому
/// сканируем удвоенный буфер (начало дублируется) и останавливаемся,
/// когда sync снова попадает в дубликат. Битые блоки пропускаем, а не
/// прекращаем разбор всей дорожки.
pub fn decode_track(stream: &[u8], track: u8) -> Vec<(u8, [u8; 256])> {
    let mut sectors = Vec::new();
    let mut seen = [false; 24];
    // Полная (или более длинная) дорожка круглая. Обрезанный поток
    // нельзя замыкать: иначе его начало «продолжит» конец и декодер
    // выдумает сектор из обрывка.
    let circular = if stream.len() >= track_len(track) {
        // Дублируем всю дорожку: блок с длинным sync может пересечь
        // границу в любом месте, а не только в фиксированном префиксе.
        let mut doubled = Vec::with_capacity(stream.len() * 2);
        doubled.extend_from_slice(stream);
        doubled.extend_from_slice(stream);
        doubled
    } else {
        stream.to_vec()
    };

    let mut position = 0;
    while let Some(sync) = find_sync_bytes(&circular, position) {
        if sync >= stream.len() {
            break;
        }
        if let Some((sector, data, next)) = decode_block(&circular, sync, track) {
            let index = sector as usize;
            if index < seen.len() && !seen[index] {
                seen[index] = true;
                sectors.push((sector, data));
            }
            position = next;
        } else {
            // Ложный sync или битый блок: идём дальше по одному байту.
            position = sync + 1;
        }
    }

    sectors
}

fn decode_block(stream: &[u8], sync: usize, track: u8) -> Option<(u8, [u8; 256], usize)> {
    // Синхропоследовательность может быть длиннее стандартных 5
    // байт: DOS при записи добавляет к ним ведущие $FF из буфера.
    let header_start = skip_sync_bytes(stream, sync);
    let mut header = BitReader::at(stream, header_start * 8);
    let marker = header.read_gcr_byte()?;
    let header_checksum = header.read_gcr_byte()?;
    let sector = header.read_gcr_byte()?;
    let header_track = header.read_gcr_byte()?;
    let id2 = header.read_gcr_byte()?;
    let id1 = header.read_gcr_byte()?;
    let _ = header.read_gcr_byte();
    let _ = header.read_gcr_byte();

    if marker != 0x08
        || header_track != track
        || sector ^ track ^ id2 ^ id1 != header_checksum
        || sector as usize >= D64::sectors_on_track(track)
    {
        return None;
    }

    let data_sync = find_sync_bytes(stream, header_start + 10 + 9)?;
    let data_start = skip_sync_bytes(stream, data_sync);
    let mut data_reader = BitReader::at(stream, data_start * 8);
    let data_marker = data_reader.read_gcr_byte()?;
    let mut data = [0u8; 256];
    let mut data_checksum = 0u8;
    for byte in &mut data {
        *byte = data_reader.read_gcr_byte()?;
        data_checksum ^= *byte;
    }
    let checksum = data_reader.read_gcr_byte()?;
    // Хвостовые байты не входят в контрольную сумму; DOS может
    // оставить там не-GCR значения. Их чтение не должно рушить блок.
    let _ = data_reader.read_gcr_byte();
    let _ = data_reader.read_gcr_byte();

    if data_marker != 0x07 || checksum != data_checksum {
        return None;
    }

    // Следующий заголовок ищем сразу после 325-байтового data-блока
    // (маркер + 256 данных + checksum + 2 pad). Длину gap не фиксируем:
    // реальный DOS-формат использует другую раскладку, чем encode_track,
    // и фиксированные 8 байт пропускали каждый второй заголовок.
    Some((sector, data, data_start + 325))
}

fn find_sync_bytes(stream: &[u8], from: usize) -> Option<usize> {
    if from + 5 > stream.len() {
        return None;
    }
    (from..=stream.len() - 5).find(|&index| stream[index..index + 5] == [0xFF; 5])
}

fn skip_sync_bytes(stream: &[u8], mut index: usize) -> usize {
    while index < stream.len() && stream[index] == 0xFF {
        index += 1;
    }
    index
}

pub fn commit_track(
    d64: &mut D64,
    stream: &[u8],
    track: u8,
) -> Result<usize, D64Error> {
    let sectors = decode_track(stream, track);
    let mut count = 0;
    for (sector, data) in sectors {
        d64.write_sector(track, sector, &data)?;
        count += 1;
    }
    Ok(count)
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn at(data: &'a [u8], bit: usize) -> Self {
        Self { data, bit }
    }

    fn read_bit(&mut self) -> Option<bool> {
        if self.bit >= self.data.len() * 8 {
            return None;
        }
        let value = (self.data[self.bit / 8] >> (7 - (self.bit % 8))) & 1 != 0;
        self.bit += 1;
        Some(value)
    }

    fn read_bits(&mut self, count: u8) -> Option<u8> {
        let mut value = 0u8;
        for _ in 0..count {
            value = (value << 1) | self.read_bit()? as u8;
        }
        Some(value)
    }

    fn read_gcr_byte(&mut self) -> Option<u8> {
        let high = gcr_decode_byte(self.read_bits(5)?)?;
        let low = gcr_decode_byte(self.read_bits(5)?)?;
        Some((high << 4) | low)
    }

}

struct BitWriter {
    bytes: Vec<u8>,
    current: u8,
    bits: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            current: 0,
            bits: 0,
        }
    }

    fn push_bit(&mut self, bit: bool) {
        self.current = (self.current << 1) | bit as u8;
        self.bits += 1;
        if self.bits == 8 {
            self.bytes.push(self.current);
            self.current = 0;
            self.bits = 0;
        }
    }

    fn push_bits(&mut self, value: u8, count: u8) {
        for index in (0..count).rev() {
            self.push_bit((value >> index) & 1 != 0);
        }
    }

    fn push_byte(&mut self, byte: u8) {
        self.push_bits(byte, 8);
    }

    fn push_gcr(&mut self, byte: u8) {
        self.push_bits(gcr_encode_nibble(byte >> 4), 5);
        self.push_bits(gcr_encode_nibble(byte & 0x0F), 5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_d64() -> D64 {
        D64::from_bytes(&vec![0u8; 174_848]).unwrap()
    }

    #[test]
    fn gcr_nibble_round_trip() {
        for nibble in 0..16 {
            let encoded = gcr_encode_nibble(nibble);
            assert_eq!(gcr_decode_byte(encoded), Some(nibble));
        }
    }

    #[test]
    fn gcr_track_contains_sync_and_header() {
        let track = encode_track(&empty_d64(), 18, 0x41, 0x42);
        assert!(track.windows(5).any(|window| window == [0xFF; 5]));
        assert!(track.windows(4).any(|window| window == [0xFF; 4]));
    }

    #[test]
    fn gcr_round_trip_returns_same_sectors() {
        let mut disk = empty_d64();
        let data = [0x5Au8; 256];
        disk.write_sector(1, 0, &data).unwrap();
        let stream = encode_track(&disk, 1, 0x41, 0x42);
        let sectors = decode_track(&stream, 1);
        assert_eq!(sectors.len(), 21);
        let first = sectors.iter().find(|(sector, _)| *sector == 0).unwrap();
        assert_eq!(first.1, data);
    }

    #[test]
    fn gcr_decoder_accepts_long_sync_runs() {
        let mut disk = empty_d64();
        let data = [0x5Au8; 256];
        disk.write_sector(1, 0, &data).unwrap();
        let stream = encode_track(&disk, 1, 0x41, 0x42);

        // 5 sync + 10 header + 9 gap = 24 байта до data-sync.
        let data_sync = 24;
        let mut long = Vec::with_capacity(stream.len() + 2);
        long.extend_from_slice(&stream[..data_sync]);
        long.extend_from_slice(&[0xFF, 0xFF]);
        long.extend_from_slice(&stream[data_sync..]);

        let sectors = decode_track(&long, 1);
        let first = sectors.iter().find(|(sector, _)| *sector == 0).unwrap();
        assert_eq!(first.1, data);
    }

    #[test]
    fn gcr_decoder_handles_wrapped_track() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let stream = encode_track(&disk, 1, 0x41, 0x42);
        for shift in [1usize, 50, 100, 1000] {
            let mut rotated = Vec::with_capacity(stream.len());
            rotated.extend_from_slice(&stream[shift..]);
            rotated.extend_from_slice(&stream[..shift]);
            let sectors = decode_track(&rotated, 1);
            assert_eq!(sectors.len(), 21, "сдвиг {shift}");
            for (sector, data) in sectors {
                assert_eq!(data, [sector; 256], "сдвиг {shift}, сектор {sector}");
            }
        }
    }

    #[test]
    fn gcr_decoder_handles_wrapped_long_sync() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let stream = encode_track(&disk, 1, 0x41, 0x42);
        for extra in [174usize, 300] {
            let mut long = Vec::with_capacity(stream.len() + extra);
            long.extend_from_slice(&stream[..24]);
            long.extend(std::iter::repeat(0xFF).take(extra));
            long.extend_from_slice(&stream[24..]);
            for shift in [1usize, 50] {
                let mut rotated = Vec::with_capacity(long.len());
                rotated.extend_from_slice(&long[shift..]);
                rotated.extend_from_slice(&long[..shift]);
                let sectors = decode_track(&rotated, 1);
                assert_eq!(sectors.len(), 21, "extra={extra}, shift={shift}");
                for (sector, data) in sectors {
                    assert_eq!(data, [sector; 256], "extra={extra}, shift={shift}");
                }
            }
        }
    }

    #[test]
    fn gcr_decoder_skips_bad_header_checksum() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let mut stream = encode_track(&disk, 1, 0x41, 0x42);
        // Байт 6 — в GCR-заголовке сектора 0.
        stream[6] ^= 0x01;

        let sectors = decode_track(&stream, 1);
        assert_eq!(sectors.len(), 20);
        assert!(!sectors.iter().any(|(sector, _)| *sector == 0));
        assert!(sectors.iter().any(|(sector, _)| *sector == 1));
    }

    fn push_data_block(
        writer: &mut BitWriter,
        sector: u8,
        track: u8,
        id2: u8,
        id1: u8,
        data: &[u8; 256],
    ) {
        for _ in 0..5 {
            writer.push_byte(0xFF);
        }
        let checksum = sector ^ track ^ id2 ^ id1;
        for byte in [0x08, checksum, sector, track, id2, id1, 0x0F, 0x0F] {
            writer.push_gcr(byte);
        }
        for _ in 0..9 {
            writer.push_byte(0);
        }
        for _ in 0..5 {
            writer.push_byte(0xFF);
        }
        writer.push_gcr(0x07);
        let mut data_checksum = 0u8;
        for &byte in data {
            writer.push_gcr(byte);
            data_checksum ^= byte;
        }
        writer.push_gcr(data_checksum);
        writer.push_gcr(0);
        writer.push_gcr(0);
    }

    #[test]
    fn gcr_decoder_rejects_out_of_range_sector() {
        let mut writer = BitWriter::new();
        push_data_block(&mut writer, 22, 1, 0x42, 0x41, &[0x42; 256]);
        assert!(
            decode_track(&writer.bytes, 1).is_empty(),
            "сектор 22 не существует на дорожке 1"
        );
    }

    #[test]
    fn gcr_decoder_skips_out_of_range_block_in_track() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let valid = encode_track(&disk, 1, 0x41, 0x42);

        let mut writer = BitWriter::new();
        push_data_block(&mut writer, 22, 1, 0x42, 0x41, &[0xEE; 256]);
        writer.bytes.extend_from_slice(&valid);

        let sectors = decode_track(&writer.bytes, 1);
        assert_eq!(sectors.len(), 21);
        assert!(!sectors.iter().any(|(sector, _)| *sector == 22));
        for (sector, data) in sectors {
            assert_eq!(data, [sector; 256]);
        }
    }

    #[test]
    fn gcr_decoder_handles_empty_stream() {
        assert!(decode_track(&[], 1).is_empty());
    }

    #[test]
    fn gcr_decoder_skips_false_sync() {
        let stream = encode_track(&empty_d64(), 1, 0x41, 0x42);
        let mut with_false_sync = vec![0xFF; 5];
        with_false_sync.extend_from_slice(&stream);
        let sectors = decode_track(&with_false_sync, 1);
        assert_eq!(sectors.len(), 21);
    }

    #[test]
    fn gcr_decoder_skips_bad_data_checksum() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let mut stream = encode_track(&disk, 1, 0x41, 0x42);
        // Байт 40 — в data-блоке сектора 0 (данные начинаются с 30).
        stream[40] ^= 0x01;

        let sectors = decode_track(&stream, 1);
        assert_eq!(sectors.len(), 20);
        assert!(!sectors.iter().any(|(sector, _)| *sector == 0));
        assert!(sectors.iter().any(|(sector, _)| *sector == 1));
    }

    #[test]
    fn gcr_decoder_handles_truncated_stream() {
        let mut disk = empty_d64();
        for sector in 0..21u8 {
            disk.write_sector(1, sector, &[sector; 256]).unwrap();
        }
        let stream = encode_track(&disk, 1, 0x41, 0x42);
        for length in [0, 10, 100, 200, 300, 375, 500, 700, 1000, 2000, stream.len() - 1] {
            let sectors = decode_track(&stream[..length], 1);
            assert!(sectors.len() <= 21);
            for (sector, data) in sectors {
                assert_eq!(
                    data, [sector; 256],
                    "обрезанный поток length={length} дал ложные данные сектора {sector}"
                );
            }
        }
    }

    #[test]
    fn commit_track_restores_sector_data() {
        let mut disk = empty_d64();
        let data = [0x33u8; 256];
        disk.write_sector(1, 1, &data).unwrap();
        let stream = encode_track(&disk, 1, 0x41, 0x42);
        disk.write_sector(1, 1, &[0u8; 256]).unwrap();

        let count = commit_track(&mut disk, &stream, 1).unwrap();
        assert_eq!(count, 21);
        assert_eq!(disk.sector(1, 1), Some(&data));
    }

    #[test]
    fn commit_track_leaves_bad_sector_unchanged() {
        let mut disk = empty_d64();
        disk.write_sector(1, 0, &[0xAA; 256]).unwrap();

        let mut written = disk.clone();
        written.write_sector(1, 0, &[0x11; 256]).unwrap();
        written.write_sector(1, 1, &[0x55; 256]).unwrap();
        let mut stream = encode_track(&written, 1, 0x41, 0x42);
        stream[40] ^= 0x01; // портим data-блок сектора 0

        let count = commit_track(&mut disk, &stream, 1).unwrap();
        assert_eq!(count, 20);
        assert_eq!(disk.sector(1, 0), Some(&[0xAA; 256]));
        assert_eq!(disk.sector(1, 1), Some(&[0x55; 256]));
    }
}
