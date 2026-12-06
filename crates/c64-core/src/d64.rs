//! Образ диска D64: 35 дорожек по 17–21 сектору.

use std::fmt;
use std::path::{Path, PathBuf};

const D64_SIZE: usize = 174_848;
const D64_SIZE_40: usize = 175_531;

/// Одна запись каталога.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub name: String,
    pub file_type: u8,
    pub track: u8,
    pub sector: u8,
    pub blocks: u16,
}

pub struct D64 {
    bytes: Vec<u8>,
    tracks: u8,
}

impl D64 {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, D64Error> {
        let tracks = match bytes.len() {
            D64_SIZE => 35,
            D64_SIZE_40 => 35,
            _ => {
                return Err(D64Error::WrongSize {
                    actual: bytes.len(),
                });
            }
        };
        Ok(Self {
            bytes: bytes.to_vec(),
            tracks,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, D64Error> {
        let bytes = std::fs::read(path).map_err(|source| D64Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_bytes(&bytes)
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
                let offset = 2 + index * 32;
                let entry = &data[offset..offset + 32];
                let file_type = entry[0];
                if file_type == 0 {
                    return entries;
                }
                entries.push(DirectoryEntry {
                    name: petscii_name(&entry[3..19]),
                    file_type,
                    track: entry[1],
                    sector: entry[2],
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
    WrongSize { actual: usize },
}

impl fmt::Display for D64Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            Self::WrongSize { actual } => {
                write!(f, "размер D64 {actual} байт не поддерживается")
            }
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
