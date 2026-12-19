//! Образы ленты и импульсная модель datasette.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

mod t64;
mod tap;
mod wav;

/// Частота PAL-такта CPU C64.
pub const PAL_CPU_HZ: f64 = 985_248.0;

/// Ошибка загрузки или разбора образа ленты.
#[derive(Debug)]
pub enum TapeError {
    Read {
        path: PathBuf,
        source: io::Error,
    },
    UnknownFormat,
    InvalidTape(String),
    InvalidTap(String),
    InvalidT64(String),
    InvalidWav(String),
}

impl fmt::Display for TapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapeError::Read { path, source } => {
                write!(f, "не удалось прочитать {}: {source}", path.display())
            }
            TapeError::UnknownFormat => write!(
                f,
                "неизвестный формат ленты (ожидается TAP, T64 или WAV)"
            ),
            TapeError::InvalidTape(message) => write!(f, "некорректный образ ленты: {message}"),
            TapeError::InvalidTap(message) => write!(f, "некорректный TAP: {message}"),
            TapeError::InvalidT64(message) => write!(f, "некорректный T64: {message}"),
            TapeError::InvalidWav(message) => write!(f, "некорректный WAV: {message}"),
        }
    }
}

impl std::error::Error for TapeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TapeError::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Поток импульсов ленты в тактах CPU.
///
/// `pulses[0]` — задержка от старта мотора до первого падения линии
/// (у разобранных образов всегда 0); каждый следующий элемент — полный
/// период между двумя соседними падениями.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tape {
    pulses: Vec<u32>,
}

impl Tape {
    pub fn from_file(path: &Path) -> Result<Self, TapeError> {
        let bytes = std::fs::read(path).map_err(|source| TapeError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TapeError> {
        if bytes.starts_with(b"C64-TAPE-RAW") {
            return tap::parse(bytes);
        }
        if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
            return wav::decode(bytes);
        }
        if bytes.starts_with(b"RIFF") {
            return Err(TapeError::InvalidWav("нет сигнатуры WAVE".into()));
        }
        let prefix = &bytes[..bytes.len().min(32)];
        if bytes.starts_with(b"C64")
            && prefix
                .windows(4)
                .any(|window| window.eq_ignore_ascii_case(b"tape"))
        {
            return t64::decode(bytes);
        }
        Err(TapeError::UnknownFormat)
    }

    pub fn from_pulses(pulses: Vec<u32>) -> Result<Self, TapeError> {
        if pulses.is_empty() {
            return Err(TapeError::InvalidTape("пустой поток импульсов".into()));
        }
        if pulses.iter().skip(1).any(|&pulse| pulse == 0) {
            return Err(TapeError::InvalidTape("нулевой период импульса".into()));
        }
        Ok(Self { pulses })
    }

    pub fn pulses(&self) -> &[u32] {
        &self.pulses
    }

    pub fn total_cycles(&self) -> u64 {
        self.pulses.iter().map(|&pulse| u64::from(pulse)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_pulses_validates_intervals_and_sums_total() {
        assert!(Tape::from_pulses(vec![]).is_err());
        assert!(Tape::from_pulses(vec![0, 10, 0]).is_err());
        let tape = Tape::from_pulses(vec![0, 10, 20]).unwrap();
        assert_eq!(tape.total_cycles(), 30);
    }
}
