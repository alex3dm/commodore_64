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

/// Проигрыватель datasette поверх импульсов образа.
pub(crate) struct TapeDeck {
    tape: Tape,
    next_edge: usize,
    wait: u32,
    low_left: u32,
    line_high: bool,
    done: bool,
}

impl TapeDeck {
    pub(crate) fn new(tape: Tape) -> Self {
        let wait = tape.pulses()[0];
        Self {
            tape,
            next_edge: 0,
            wait,
            low_left: 0,
            line_high: true,
            done: false,
        }
    }

    pub(crate) fn tape(&self) -> &Tape {
        &self.tape
    }

    /// Один такт CPU. Возвращает высокий ли уровень на линии чтения.
    pub(crate) fn tick(&mut self, motor_on: bool) -> bool {
        if !motor_on {
            self.low_left = 0;
            self.line_high = true;
            return true;
        }
        if self.done {
            if self.low_left > 0 {
                self.low_left -= 1;
                if self.low_left == 0 {
                    self.line_high = true;
                }
            }
            return self.line_high;
        }

        if self.wait > 0 {
            self.wait -= 1;
        }
        if self.low_left > 0 {
            self.low_left -= 1;
            if self.low_left == 0 {
                self.line_high = true;
            }
        }

        if self.wait == 0 {
            self.line_high = false;
            self.next_edge += 1;
            if self.next_edge < self.tape.pulses().len() {
                let next = self.tape.pulses()[self.next_edge];
                self.wait = next;
                self.low_left = (next / 2).max(1);
            } else {
                self.done = true;
                self.wait = 0;
                self.low_left = 1;
            }
        }
        self.line_high
    }

    /// Останавливает мотор, не сдвигая позицию на ленте.
    pub(crate) fn halt(&mut self) {
        self.low_left = 0;
        self.line_high = true;
    }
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

    #[test]
    fn deck_emits_edges_on_pulses_and_pauses() {
        let tape = Tape::from_pulses(vec![0, 10, 20]).unwrap();
        let mut deck = TapeDeck::new(tape);
        assert!(deck.tick(false), "без мотора линия высокая");
        let mut falls = Vec::new();
        let mut high = deck.tick(true);
        if !high {
            falls.push(0);
        }
        for cycle in 1..=40 {
            let next = deck.tick(true);
            if high && !next {
                falls.push(cycle);
            }
            high = next;
        }
        assert_eq!(falls, vec![0, 10, 30]);
        assert!(deck.tick(false));
        assert!(deck.tick(true), "после конца ленты линия остаётся высокой");
    }
}
