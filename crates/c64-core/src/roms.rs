//! Загрузка ROM-файлов C64.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

pub const KERNAL_SIZE: usize = 8192;
pub const BASIC_SIZE: usize = 8192;
pub const CHARGEN_SIZE: usize = 4096;
pub const DOS1541_SIZE: usize = 16384;

/// Образы ROM, необходимые машине.
pub struct Roms {
    pub kernal: Box<[u8; KERNAL_SIZE]>,
    pub basic: Box<[u8; BASIC_SIZE]>,
    pub chargen: Box<[u8; CHARGEN_SIZE]>,
    pub dos1541: Option<Box<[u8; DOS1541_SIZE]>>,
}

impl fmt::Debug for Roms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Roms")
            .field("kernal", &format_args!("{} байт", self.kernal.len()))
            .field("basic", &format_args!("{} байт", self.basic.len()))
            .field("chargen", &format_args!("{} байт", self.chargen.len()))
            .field(
                "dos1541",
                &self.dos1541.as_ref().map(|rom| format!("{} байт", rom.len())),
            )
            .finish()
    }
}

impl Roms {
    /// Загружает `kernal.rom`, `basic.rom`, `chargen.rom` и опциональный
    /// `dos1541.rom` из каталога.
    pub fn load_from_dir(dir: &Path) -> Result<Self, RomError> {
        let kernal = load_exact::<KERNAL_SIZE>(&dir.join("kernal.rom"))?;
        let basic = load_exact::<BASIC_SIZE>(&dir.join("basic.rom"))?;
        let chargen = load_exact::<CHARGEN_SIZE>(&dir.join("chargen.rom"))?;
        let dos1541 = load_optional::<DOS1541_SIZE>(&dir.join("dos1541.rom"))?;
        Ok(Self {
            kernal,
            basic,
            chargen,
            dos1541,
        })
    }
}

/// Ошибки загрузки ROM.
#[derive(Debug)]
pub enum RomError {
    Missing { path: PathBuf },
    Read { path: PathBuf, source: io::Error },
    WrongSize {
        path: PathBuf,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for RomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RomError::Missing { path } => write!(f, "не найден ROM: {}", path.display()),
            RomError::Read { path, source } => {
                write!(f, "не удалось прочитать ROM {}: {source}", path.display())
            }
            RomError::WrongSize {
                path,
                expected,
                actual,
            } => write!(
                f,
                "ROM {} имеет размер {actual} байт, ожидался {expected}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for RomError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RomError::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, RomError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(RomError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn load_exact<const N: usize>(path: &Path) -> Result<Box<[u8; N]>, RomError> {
    let Some(bytes) = read_file(path)? else {
        return Err(RomError::Missing {
            path: path.to_path_buf(),
        });
    };
    if bytes.len() != N {
        return Err(RomError::WrongSize {
            path: path.to_path_buf(),
            expected: N,
            actual: bytes.len(),
        });
    }
    let mut rom = Box::new([0u8; N]);
    rom.copy_from_slice(&bytes);
    Ok(rom)
}

fn load_optional<const N: usize>(path: &Path) -> Result<Option<Box<[u8; N]>>, RomError> {
    let Some(bytes) = read_file(path)? else {
        return Ok(None);
    };
    if bytes.len() != N {
        return Err(RomError::WrongSize {
            path: path.to_path_buf(),
            expected: N,
            actual: bytes.len(),
        });
    }
    let mut rom = Box::new([0u8; N]);
    rom.copy_from_slice(&bytes);
    Ok(Some(rom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "c64_roms_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_sized(path: PathBuf, size: usize) {
        std::fs::write(path, vec![0u8; size]).unwrap();
    }

    #[test]
    fn loads_roms_with_expected_sizes() {
        let dir = temp_dir("loads");
        write_sized(dir.join("kernal.rom"), KERNAL_SIZE);
        write_sized(dir.join("basic.rom"), BASIC_SIZE);
        write_sized(dir.join("chargen.rom"), CHARGEN_SIZE);

        let roms = Roms::load_from_dir(&dir).unwrap();
        assert_eq!(roms.kernal.len(), KERNAL_SIZE);
        assert_eq!(roms.basic.len(), BASIC_SIZE);
        assert_eq!(roms.chargen.len(), CHARGEN_SIZE);
        assert!(roms.dos1541.is_none());
    }

    #[test]
    fn loads_optional_dos_rom() {
        let dir = temp_dir("dos");
        write_sized(dir.join("kernal.rom"), KERNAL_SIZE);
        write_sized(dir.join("basic.rom"), BASIC_SIZE);
        write_sized(dir.join("chargen.rom"), CHARGEN_SIZE);
        write_sized(dir.join("dos1541.rom"), DOS1541_SIZE);

        let roms = Roms::load_from_dir(&dir).unwrap();
        assert!(roms.dos1541.is_some());
        assert_eq!(roms.dos1541.as_ref().unwrap().len(), DOS1541_SIZE);
    }

    #[test]
    fn wrong_size_rom_reports_expected_size() {
        let dir = temp_dir("wrong_size");
        write_sized(dir.join("kernal.rom"), KERNAL_SIZE);
        write_sized(dir.join("basic.rom"), BASIC_SIZE);
        write_sized(dir.join("chargen.rom"), 100);

        let error = Roms::load_from_dir(&dir).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("4096"), "{message}");
        assert!(message.contains("chargen.rom"), "{message}");
    }

    #[test]
    fn missing_rom_reports_path() {
        let dir = temp_dir("missing");
        write_sized(dir.join("kernal.rom"), KERNAL_SIZE);
        write_sized(dir.join("chargen.rom"), CHARGEN_SIZE);

        let error = Roms::load_from_dir(&dir).unwrap_err();
        assert!(error.to_string().contains("basic.rom"));
    }
}
