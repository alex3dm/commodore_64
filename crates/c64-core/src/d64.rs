//! Образ диска D64: 35 дорожек по 17–21 сектору.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const D64_SIZE: usize = 174_848;
const D64_SIZE_40: usize = 196_608;

/// Счётчик для уникальных имён временных файлов при атомарной записи.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Одна запись каталога.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub name: String,
    pub file_type: u8,
    pub track: u8,
    pub sector: u8,
    pub blocks: u16,
}

#[derive(Clone)]
pub struct D64 {
    bytes: Vec<u8>,
    tracks: u8,
}

impl D64 {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, D64Error> {
        let tracks = match bytes.len() {
            D64_SIZE => 35,
            D64_SIZE_40 => 40,
            _ => {
                return Err(D64Error::WrongSize {
                    actual: bytes.len(),
                });
            }
        };
        let disk = Self {
            bytes: bytes.to_vec(),
            tracks,
        };
        disk.validate()?;
        Ok(disk)
    }

    /// Проверяет каталог и цепочки файлов на выход за диск и циклы.
    pub fn validate(&self) -> Result<(), D64Error> {
        // Защищённые/нестандартные образы (например, вторая сторона
        // Maniac Mansion) не имеют обычной BAM и каталога DOS. Для них
        // секторы читает сама 1541 (в том числе командами прямого доступа),
        // поэтому проверять файловую систему хоста нечего.
        if !self.has_standard_bam() {
            return Ok(());
        }
        let mut track = 18u8;
        let mut sector = 1u8;
        let mut visited = 0;
        loop {
            let data = self.sector(track, sector).ok_or_else(|| {
                D64Error::Invalid(format!("каталог ссылается на {track}/{sector}"))
            })?;
            for index in 0..8 {
                let entry = &data[index * 32..index * 32 + 32];
                // Стёртые/удалённые файлы (младший ниббл 0) могут
                // ссылаться на 0/0; цепочку у них проверять нечего.
                if entry[2] & 0x0F != 0 {
                    self.validate_chain(entry[3], entry[4])?;
                }
            }
            let next_track = data[0];
            let next_sector = data[1];
            if next_track == 0 || next_sector == 0xFF {
                return Ok(());
            }
            track = next_track;
            sector = next_sector;
            visited += 1;
            if visited > 64 {
                return Err(D64Error::Invalid("цикл каталога".into()));
            }
        }
    }

    fn has_standard_bam(&self) -> bool {
        self.sector(18, 0)
            .is_some_and(|bam| bam[0] == 18 && bam[1] == 1)
    }

    fn validate_chain(&self, mut track: u8, mut sector: u8) -> Result<(), D64Error> {
        let mut visited = 0;
        loop {
            let data = self.sector(track, sector).ok_or_else(|| {
                D64Error::Invalid(format!("файл ссылается на {track}/{sector}"))
            })?;
            if data[0] == 0 {
                return Ok(());
            }
            track = data[0];
            sector = data[1];
            visited += 1;
            if visited > 683 {
                return Err(D64Error::Invalid("цикл файла".into()));
            }
        }
    }

    pub fn from_file(path: &Path) -> Result<Self, D64Error> {
        let bytes = std::fs::read(path).map_err(|source| D64Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_bytes(&bytes)
    }

    pub fn write_sector(
        &mut self,
        track: u8,
        sector: u8,
        data: &[u8; 256],
    ) -> Result<(), D64Error> {
        if track == 0
            || track > self.tracks
            || sector as usize >= Self::sectors_on_track(track)
        {
            return Err(D64Error::Invalid(format!(
                "сектор {track}/{sector} вне диска"
            )));
        }
        let offset = Self::track_offset(track) + sector as usize * 256;
        self.bytes[offset..offset + 256].copy_from_slice(data);
        Ok(())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Атомарно записывает образ: сначала во временный файл рядом,
    /// затем rename поверх целевого. При сбое старый D64 остаётся цел.
    ///
    /// Существующий симлинк обновляет свою цель, сам симлинк
    /// сохраняется. Висячий симлинк и хардлинк заменяются новым файлом
    /// (так работает rename). Права существующего файла переносятся.
    pub fn write_file(&self, path: &Path) -> Result<(), D64Error> {
        let destination = if path.exists() {
            std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        } else {
            path.to_path_buf()
        };
        let file_name = destination
            .file_name()
            .ok_or_else(|| D64Error::Invalid("у пути нет имени файла".into()))?;

        let mut attempts = 0;
        let (temp, mut file) = loop {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let temp_name = format!(
                ".{}.{}.{}.tmp",
                file_name.to_string_lossy(),
                std::process::id(),
                counter
            );
            let temp = destination.with_file_name(temp_name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => break (temp, file),
                Err(source)
                    if source.kind() == std::io::ErrorKind::AlreadyExists && attempts < 16 =>
                {
                    attempts += 1;
                    continue;
                }
                Err(source) => return Err(D64Error::Write { path: temp, source }),
            }
        };

        if let Err(source) = file
            .write_all(&self.bytes)
            .and_then(|()| file.sync_all())
        {
            drop(file);
            let _ = std::fs::remove_file(&temp);
            return Err(D64Error::Write { path: temp, source });
        }
        drop(file);

        if let Ok(metadata) = std::fs::metadata(&destination) {
            if let Err(source) = std::fs::set_permissions(&temp, metadata.permissions()) {
                let _ = std::fs::remove_file(&temp);
                return Err(D64Error::Write { path: temp, source });
            }
        }
        if let Err(source) = std::fs::rename(&temp, &destination) {
            let _ = std::fs::remove_file(&temp);
            return Err(D64Error::Write {
                path: destination,
                source,
            });
        }
        Ok(())
    }

    /// Пустой отформатированный 35-дорожечный диск.
    pub fn blank(name: &[u8; 16], id1: u8, id2: u8) -> Self {
        let mut bytes = vec![0u8; D64_SIZE];
        let bam = 17 * 21 * 256;
        bytes[bam] = 18;
        bytes[bam + 1] = 1;
        bytes[bam + 2] = 0x41; // DOS version
        let mut disk_name = *name;
        for byte in disk_name.iter_mut().rev() {
            if *byte == b' ' {
                *byte = 0xA0;
            } else {
                break;
            }
        }
        bytes[bam + 0x90..bam + 0xA0].copy_from_slice(&disk_name);
        bytes[bam + 0xA0] = 0xA0;
        bytes[bam + 0xA1] = 0xA0;
        bytes[bam + 0xA2] = id1;
        bytes[bam + 0xA3] = id2;
        bytes[bam + 0xA4] = 0xA0;
        bytes[bam + 0xA5] = b'2';
        bytes[bam + 0xA6] = b'A';
        bytes[bam + 0xA7..bam + 0xAB].fill(0xA0);

        for track in 1..=35u8 {
            let entry = bam + 4 + (track as usize - 1) * 4;
            let sectors = Self::sectors_on_track(track);
            // Битовая карта занимает 3 байта (24 бита), но на дорожке
            // бывает меньше 24 секторов. Несуществующие биты обязаны
            // быть нулями: DOS сверяет число единичных битов со счётчиком
            // свободных секторов и иначе выдаёт 71,DIR ERROR.
            let mut bitmap = [0xFFu8; 3];
            for (index, byte) in bitmap.iter_mut().enumerate() {
                let bits = (sectors as isize - index as isize * 8).clamp(0, 8) as u8;
                *byte = if bits == 8 { 0xFF } else { (1u16 << bits) as u8 - 1 };
            }
            let mut free = sectors as u8;
            if track == 18 {
                // Секторы 18/0 (BAM) и 18/1 (каталог) заняты.
                bitmap[0] &= !0x03;
                free -= 2;
            }
            bytes[entry] = free;
            bytes[entry + 1..entry + 4].copy_from_slice(&bitmap);
        }

        let dir = bam + 256;
        bytes[dir] = 0;
        bytes[dir + 1] = 0xFF;

        Self {
            bytes,
            tracks: 35,
        }
    }

    pub fn sectors_on_track(track: u8) -> usize {
        match track {
            1..=17 => 21,
            18..=24 => 19,
            25..=30 => 18,
            31..=35 => 17,
            36..=40 => 17,
            _ => 0,
        }
    }

    pub fn sector(&self, track: u8, sector: u8) -> Option<&[u8; 256]> {
        if track == 0 || track > self.tracks || sector as usize >= Self::sectors_on_track(track)
        {
            return None;
        }
        let offset = Self::track_offset(track) + sector as usize * 256;
        self.bytes
            .get(offset..offset + 256)
            .and_then(|bytes| bytes.try_into().ok())
    }

    pub fn directory(&self) -> Vec<DirectoryEntry> {
        let mut entries = Vec::new();
        let mut track = 18;
        let mut sector = 1;
        let mut visited = 0;
        while visited < 64 {
            let Some(data) = self.sector(track, sector) else {
                break;
            };
            for index in 0..8 {
                let offset = index * 32;
                let entry = &data[offset..offset + 32];
                let file_type = entry[2];
                if file_type & 0x0F == 0 {
                    // Стёртая запись ($00) или DEL ($80): KERNAL их не
                    // загружает; host-список отдаёт только файлы.
                    continue;
                }
                entries.push(DirectoryEntry {
                    name: petscii_name(&entry[5..21]),
                    file_type,
                    track: entry[3],
                    sector: entry[4],
                    blocks: u16::from_le_bytes([entry[30], entry[31]]),
                });
            }
            let next_track = data[0];
            let next_sector = data[1];
            if next_track == 0 || next_sector == 0xFF {
                break;
            }
            track = next_track;
            sector = next_sector;
            visited += 1;
        }
        entries
    }

    pub fn file(&self, name: &str) -> Option<Vec<u8>> {
        let wanted = name.trim().to_ascii_uppercase();
        let entry = self
            .directory()
            .into_iter()
            .find(|entry| entry.name.trim().eq_ignore_ascii_case(&wanted))?;
        self.read_chain(entry.track, entry.sector)
    }

    fn read_chain(&self, mut track: u8, mut sector: u8) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut visited = 0;
        while visited < 683 {
            let data = self.sector(track, sector)?;
            let next_track = data[0];
            let next_sector = data[1];
            out.extend_from_slice(&data[2..]);
            if next_track == 0 {
                return Some(out);
            }
            track = next_track;
            sector = next_sector;
            visited += 1;
        }
        None
    }

    fn track_offset(track: u8) -> usize {
        (1..track)
            .map(|index| Self::sectors_on_track(index) * 256)
            .sum()
    }
}

fn petscii_name(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .rposition(|&byte| byte != 0xA0 && byte != 0)
        .map_or(0, |index| index + 1);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[derive(Debug)]
pub enum D64Error {
    Read { path: PathBuf, source: std::io::Error },
    Write { path: PathBuf, source: std::io::Error },
    WrongSize { actual: usize },
    Invalid(String),
}

impl fmt::Display for D64Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            Self::Write { path, source } => {
                write!(f, "не удалось записать {}: {source}", path.display())
            }
            Self::WrongSize { actual } => {
                write!(f, "размер D64 {actual} байт не поддерживается")
            }
            Self::Invalid(message) => write!(f, "некорректный D64: {message}"),
        }
    }
}

impl std::error::Error for D64Error {}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_d64() -> D64 {
        let mut bytes = vec![0u8; D64_SIZE];
        // Каталог: track 18, sector 1; entry 0 — TEST, track 1, sector 0.
        let dir = D64::track_offset(18) + 256;
        bytes[dir] = 0; // нет следующего сектора каталога
        bytes[dir + 1] = 0xFF;
        let entry = dir + 2;
        bytes[entry] = 0x82; // closed PRG
        bytes[entry + 1] = 1;
        bytes[entry + 2] = 0;
        bytes[entry + 3..entry + 3 + 4].copy_from_slice(b"TEST");
        bytes[entry + 30] = 1;

        let file = D64::track_offset(1);
        bytes[file] = 0; // конец цепочки
        bytes[file + 1] = 0;
        bytes[file + 2..file + 2 + 5].copy_from_slice(&[0x01, 0x08, 0x42, 0xEA, 0x60]);
        D64::from_bytes(&bytes).unwrap()
    }

    #[test]
    fn d64_has_standard_track_sector_counts() {
        assert_eq!(D64::sectors_on_track(1), 21);
        assert_eq!(D64::sectors_on_track(17), 21);
        assert_eq!(D64::sectors_on_track(18), 19);
        assert_eq!(D64::sectors_on_track(25), 18);
        assert_eq!(D64::sectors_on_track(35), 17);
    }

    #[test]
    fn d64_rejects_wrong_size() {
        assert!(D64::from_bytes(&[0u8; 100]).is_err());
        assert!(D64::from_bytes(&vec![0u8; 175_531]).is_err());
    }

    #[test]
    fn d64_supports_40_tracks() {
        let disk = D64::from_bytes(&vec![0u8; 196_608]).unwrap();
        assert!(disk.sector(40, 16).is_some());
    }

    #[test]
    fn write_sector_changes_only_target() {
        let mut disk = test_d64();
        let before = disk.sector(1, 0).copied().unwrap();
        let data = [0x5Au8; 256];
        disk.write_sector(1, 1, &data).unwrap();
        assert_eq!(disk.sector(1, 1), Some(&data));
        assert_eq!(disk.sector(1, 0), Some(&before));
        assert_eq!(disk.to_bytes().len(), 174_848);
    }

    #[test]
    fn blank_disk_has_bam_and_empty_directory() {
        let disk = D64::blank(b"NEWDISK         ", b'A', b'B');
        assert!(disk.directory().is_empty());
        assert_eq!(disk.sector(18, 0).unwrap()[0], 18);
        assert_eq!(disk.sector(18, 0).unwrap()[1], 1);
        assert_eq!(disk.sector(18, 0).unwrap()[0xA2], b'A');
        assert_eq!(disk.sector(18, 0).unwrap()[0xA3], b'B');
        assert_eq!(&disk.sector(18, 0).unwrap()[0xA5..0xA7], b"2A");
        assert_eq!(disk.sector(18, 0).unwrap()[0xA0], 0xA0);
    }

    #[test]
    fn write_file_replaces_existing_atomically() {
        let dir = std::env::temp_dir().join(format!("c64_d64_atomic_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.d64");

        let first = D64::blank(b"FIRST           ", b'A', b'B');
        first.write_file(&path).unwrap();
        let mut second = first.clone();
        second.write_sector(1, 0, &[0x42; 256]).unwrap();
        second.write_file(&path).unwrap();

        let read = D64::from_file(&path).unwrap();
        assert_eq!(read.sector(1, 0), Some(&[0x42; 256]));
        let temp_left = std::fs::read_dir(&dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")
        });
        assert!(!temp_left, "временный файл должен быть удалён");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blank_disk_bam_counts_match_bitmaps() {
        let disk = D64::blank(b"NEWDISK         ", b'A', b'B');
        let bam = disk.sector(18, 0).unwrap();
        for track in 1..=35u8 {
            let entry = &bam[4 + (track as usize - 1) * 4..][..4];
            let bits: u32 = entry[1..4].iter().map(|byte| byte.count_ones()).sum();
            assert_eq!(entry[0] as u32, bits, "дорожка {track}");
            for sector in D64::sectors_on_track(track)..24 {
                assert_eq!(
                    entry[1 + sector / 8] & (1 << (sector % 8)),
                    0,
                    "несуществующий сектор {track}/{sector} помечен свободным"
                );
            }
        }
        // 18/0 и 18/1 заняты.
        assert_eq!(bam[4 + 17 * 4 + 1] & 0x03, 0);
    }

    #[cfg(unix)]
    #[test]
    fn write_file_preserves_symlink_and_mode() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("c64_d64_symlink_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target.d64");
        let link = dir.join("link.d64");

        let mut first = D64::blank(b"TARGET          ", b'A', b'B');
        first.write_file(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        first.write_sector(1, 0, &[0x42; 256]).unwrap();
        first.write_file(&link).unwrap();

        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "симлинк должен остаться симлинком"
        );
        let mode = std::fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "права целевого файла должны сохраниться");
        assert_eq!(
            D64::from_file(&target).unwrap().sector(1, 0),
            Some(&[0x42; 256])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn write_file_failure_keeps_old_file() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("c64_d64_fail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.d64");
        let first = D64::blank(b"FIRST           ", b'A', b'B');
        first.write_file(&path).unwrap();
        let before = std::fs::read(&path).unwrap();

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let mut second = first.clone();
        second.write_sector(1, 0, &[0x42; 256]).unwrap();
        let result = second.write_file(&path);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(result.is_err(), "запись в каталог без прав должна падать");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_sector_rejects_bad_address() {
        let mut disk = test_d64();
        assert!(disk.write_sector(99, 0, &[0; 256]).is_err());
        assert!(disk.write_sector(1, 99, &[0; 256]).is_err());
    }

    fn set_standard_bam(bytes: &mut [u8]) {
        let bam = D64::track_offset(18);
        bytes[bam] = 18;
        bytes[bam + 1] = 1;
        bytes[bam + 2] = b'A';
    }

    #[test]
    fn d64_rejects_broken_chains_in_standard_images() {
        let mut bytes = vec![0u8; D64_SIZE];
        set_standard_bam(&mut bytes);
        let dir = D64::track_offset(18) + 256;
        bytes[dir] = 0;
        bytes[dir + 1] = 0xFF;
        bytes[dir + 2] = 0x82;
        bytes[dir + 3] = 99; // нет такой дорожки
        bytes[dir + 4] = 0;
        assert!(D64::from_bytes(&bytes).is_err());
    }

    #[test]
    fn d64_accepts_protected_image_without_standard_bam() {
        let mut bytes = vec![0u8; D64_SIZE];
        let bam = D64::track_offset(18);
        bytes[bam..bam + 4].copy_from_slice(&[0x25, 0x01, 0x8A, 0xFF]);
        let dir = D64::track_offset(18) + 256;
        bytes[dir..dir + 8].copy_from_slice(&[0x81, 0x14, 0x81, 0xFF, 0x82, 0x14, 0x82, 0xFF]);
        let disk = D64::from_bytes(&bytes).unwrap();
        assert_eq!(&disk.sector(18, 0).unwrap()[..2], &[0x25, 0x01]);
    }

    fn set_entry(
        bytes: &mut [u8],
        index: usize,
        file_type: u8,
        track: u8,
        sector: u8,
        name: &[u8],
    ) {
        let dir = D64::track_offset(18) + 256;
        let entry = dir + index * 32;
        bytes[entry + 2] = file_type;
        bytes[entry + 3] = track;
        bytes[entry + 4] = sector;
        bytes[entry + 5..entry + 5 + name.len()].copy_from_slice(name);
        bytes[entry + 30] = 1;
    }

    #[test]
    fn deleted_directory_entry_is_ignored() {
        let mut bytes = vec![0u8; D64_SIZE];
        let dir = D64::track_offset(18) + 256;
        bytes[dir] = 0;
        bytes[dir + 1] = 0xFF;
        bytes[dir + 2] = 0x80; // DEL
        bytes[dir + 3] = 0;
        bytes[dir + 4] = 0;
        let disk = D64::from_bytes(&bytes).unwrap();
        assert!(disk.directory().is_empty());
    }

    #[test]
    fn directory_skips_scratch_and_del_holes() {
        let mut bytes = vec![0u8; D64_SIZE];
        let dir = D64::track_offset(18) + 256;
        bytes[dir] = 0;
        bytes[dir + 1] = 0xFF;
        set_entry(&mut bytes, 0, 0x82, 1, 0, b"FIRST");
        set_entry(&mut bytes, 1, 0x00, 0, 0, b"SCRATCH");
        set_entry(&mut bytes, 2, 0x82, 1, 1, b"SECOND");
        set_entry(&mut bytes, 3, 0x80, 99, 0, b"DELETED");
        set_entry(&mut bytes, 4, 0x82, 1, 2, b"THIRD");
        for (sector, value) in [(0u8, 0x10u8), (1, 0x11), (2, 0x12)] {
            let offset = D64::track_offset(1) + sector as usize * 256;
            bytes[offset] = 0;
            bytes[offset + 1] = 0;
            bytes[offset + 2] = value;
        }

        let disk = D64::from_bytes(&bytes).unwrap();
        let entries = disk.directory();
        let names: Vec<_> = entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, ["FIRST", "SECOND", "THIRD"]);
        assert_eq!(disk.file("FIRST").unwrap()[0], 0x10);
        assert_eq!(disk.file("SECOND").unwrap()[0], 0x11);
        assert_eq!(disk.file("THIRD").unwrap()[0], 0x12);
    }

    #[test]
    fn deleted_entry_does_not_hide_broken_live_chain() {
        let mut bytes = vec![0u8; D64_SIZE];
        set_standard_bam(&mut bytes);
        let dir = D64::track_offset(18) + 256;
        bytes[dir] = 0;
        bytes[dir + 1] = 0xFF;
        set_entry(&mut bytes, 0, 0x80, 0, 0, b"DELETED");
        set_entry(&mut bytes, 1, 0x82, 99, 0, b"BROKEN");
        assert!(D64::from_bytes(&bytes).is_err());
    }

    #[test]
    fn d64_reads_directory_and_file() {
        let disk = test_d64();
        let entries = disk.directory();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "TEST");
        let file = disk.file("TEST").unwrap();
        assert_eq!(&file[..5], &[0x01, 0x08, 0x42, 0xEA, 0x60]);
        assert_eq!(file.len(), 254, "хвост сектора входит в цепочку");
    }
}
