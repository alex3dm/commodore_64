//! Декодер WAV в импульсы ленты.

use super::{Tape, TapeError, PAL_CPU_HZ};

#[derive(Clone, Copy)]
struct Fmt {
    channels: u16,
    sample_rate: u32,
    bits: u16,
    block_align: u16,
}

pub(super) fn decode(bytes: &[u8]) -> Result<Tape, TapeError> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(TapeError::InvalidWav("нет заголовка RIFF/WAVE".into()));
    }

    let mut offset = 12usize;
    let mut fmt: Option<Fmt> = None;
    let mut data: Option<&[u8]> = None;
    while offset < bytes.len() {
        if offset + 8 > bytes.len() {
            return Err(TapeError::InvalidWav("обрыв чанка".into()));
        }
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let start = offset + 8;
        let end = start
            .checked_add(size)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| TapeError::InvalidWav("чанк выходит за файл".into()))?;
        match id {
            b"fmt " => fmt = Some(parse_fmt(&bytes[start..end])?),
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        offset = end + (size & 1);
        if offset > bytes.len() {
            return Err(TapeError::InvalidWav("обрыв padding".into()));
        }
    }

    let fmt = fmt.ok_or_else(|| TapeError::InvalidWav("нет чанка fmt".into()))?;
    let data = data.ok_or_else(|| TapeError::InvalidWav("нет чанка data".into()))?;
    let frames = decode_samples(fmt, data)?;
    let mut mean = 0.0f64;
    for &sample in &frames {
        mean += f64::from(sample);
    }
    mean /= frames.len() as f64;
    let centered: Vec<f32> = frames
        .iter()
        .map(|&sample| (f64::from(sample) - mean) as f32)
        .collect();
    let amplitude = centered
        .iter()
        .map(|sample| sample.abs())
        .fold(0.0f32, f32::max);
    if !(amplitude > 1e-6) {
        return Err(TapeError::InvalidWav("нет сигнала".into()));
    }
    let high_threshold = amplitude * 0.25;
    let low_threshold = -amplitude * 0.25;

    let mut edges = Vec::new();
    let mut state_high = true;
    let mut prev: Option<f32> = None;
    let mut falling_zero: Option<f64> = None;
    for (index, &sample) in centered.iter().enumerate() {
        if let Some(previous) = prev {
            if state_high && previous >= 0.0 && sample < 0.0 {
                let fraction = if previous > 0.0 {
                    f64::from(previous) / f64::from(previous - sample)
                } else {
                    0.0
                };
                falling_zero = Some((index - 1) as f64 + fraction);
            }
        }
        if sample > high_threshold {
            state_high = true;
            falling_zero = None;
        } else if sample < low_threshold && state_high {
            let time = if let Some(zero) = falling_zero.take() {
                zero
            } else if prev.is_none() {
                0.0
            } else {
                index as f64
            };
            edges.push(time);
            state_high = false;
        }
        prev = Some(sample);
    }
    if edges.len() < 2 {
        return Err(TapeError::InvalidWav(
            "слишком мало фронтов сигнала".into(),
        ));
    }

    let base = edges[0];
    let mut pulses = Vec::with_capacity(edges.len());
    pulses.push(0);
    let mut prev_cycle = 0i64;
    let cycles_per_sample = PAL_CPU_HZ / f64::from(fmt.sample_rate);
    for &edge in &edges[1..] {
        let target = ((edge - base) * cycles_per_sample).round() as i64;
        let delta = target - prev_cycle;
        if delta <= 0 {
            return Err(TapeError::InvalidWav("нулевой интервал импульса".into()));
        }
        pulses.push(delta as u32);
        prev_cycle = target;
    }
    Tape::from_pulses(pulses)
        .map_err(|error| TapeError::InvalidWav(error.to_string()))
}

fn parse_fmt(bytes: &[u8]) -> Result<Fmt, TapeError> {
    if bytes.len() < 16 {
        return Err(TapeError::InvalidWav("короткий чанк fmt".into()));
    }
    let tag = u16::from_le_bytes(bytes[0..2].try_into().unwrap());
    let channels = u16::from_le_bytes(bytes[2..4].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let block_align = u16::from_le_bytes(bytes[12..14].try_into().unwrap());
    let bits = u16::from_le_bytes(bytes[14..16].try_into().unwrap());
    if tag != 1 {
        return Err(TapeError::InvalidWav(format!(
            "поддерживается только PCM, тег {tag}"
        )));
    }
    if channels != 1 && channels != 2 {
        return Err(TapeError::InvalidWav(format!(
            "поддерживается 1 или 2 канала, получено {channels}"
        )));
    }
    if bits != 8 && bits != 16 {
        return Err(TapeError::InvalidWav(format!(
            "поддерживается 8 или 16 бит, получено {bits}"
        )));
    }
    if sample_rate == 0 {
        return Err(TapeError::InvalidWav("нулевая частота дискретизации".into()));
    }
    let expected_align = channels * (bits / 8);
    if block_align != expected_align {
        return Err(TapeError::InvalidWav("неверный block align".into()));
    }
    Ok(Fmt {
        channels,
        sample_rate,
        bits,
        block_align,
    })
}

fn decode_samples(fmt: Fmt, data: &[u8]) -> Result<Vec<f32>, TapeError> {
    let frame_size = fmt.block_align as usize;
    if frame_size == 0 || data.len() % frame_size != 0 {
        return Err(TapeError::InvalidWav("неполный отсчёт в data".into()));
    }
    let channels = fmt.channels as usize;
    let mut samples = Vec::with_capacity(data.len() / frame_size);
    for frame in data.chunks_exact(frame_size) {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            let value = if fmt.bits == 8 {
                (f32::from(frame[channel]) - 128.0) / 128.0
            } else {
                let raw = i16::from_le_bytes([
                    frame[channel * 2],
                    frame[channel * 2 + 1],
                ]);
                f32::from(raw) / 32768.0
            };
            sum += value;
        }
        samples.push(sum / channels as f32);
    }
    if samples.len() < 2 {
        return Err(TapeError::InvalidWav("слишком мало отсчётов".into()));
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use crate::tape::{Tape, TapeError, PAL_CPU_HZ};

    fn make_wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block_align = channels * (bits / 8);
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&tag.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(data);
        wav
    }

    fn wav_from_f32(channels: u16, rate: u32, bits: u16, samples: &[f32]) -> Vec<u8> {
        let mut data = Vec::new();
        for &sample in samples {
            for _ in 0..channels {
                match bits {
                    8 => {
                        let value = (sample.clamp(-1.0, 1.0) * 127.0 + 128.0).round() as u8;
                        data.push(value);
                    }
                    16 => {
                        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        data.extend_from_slice(&value.to_le_bytes());
                    }
                    _ => unreachable!(),
                }
            }
        }
        make_wav(1, channels, rate, bits, &data)
    }

    fn square_wave(periods: &[u32], rate: u32) -> Vec<f32> {
        let total: u64 = periods.iter().map(|&p| u64::from(p)).sum();
        let tail = 64u64;
        let samples_count =
            ((total + tail) as f64 * rate as f64 / PAL_CPU_HZ).ceil() as usize + 2;
        let mut samples = Vec::with_capacity(samples_count);
        for index in 0..samples_count {
            let t = index as f64 * PAL_CPU_HZ / rate as f64;
            let level = if t < total as f64 {
                let mut current = 0;
                for idx in 0..periods.len() {
                    let end: u64 = periods[..=idx].iter().map(|&p| u64::from(p)).sum();
                    if (t as u64) < end {
                        current = idx;
                        break;
                    }
                }
                let start: u64 = periods[..current].iter().map(|&p| u64::from(p)).sum();
                let period = periods[current] as f64;
                let offset = t - start as f64;
                if offset < period / 2.0 { -1.0 } else { 1.0 }
            } else if t < (total + tail) as f64 {
                -1.0
            } else {
                0.0
            };
            samples.push(level);
        }
        samples
    }

    #[test]
    fn decodes_mono_16bit_square_wave() {
        let periods = [384u32, 528, 688, 384];
        let wav = wav_from_f32(1, 44_100, 16, &square_wave(&periods, 44_100));
        let tape = Tape::from_bytes(&wav).unwrap();
        assert_eq!(tape.pulses().len(), periods.len() + 1);
        assert_eq!(tape.pulses()[0], 0);
        for (got, expected) in tape.pulses()[1..].iter().zip(periods) {
            assert!(
                (*got as i64 - expected as i64).abs() <= 30,
                "{got} vs {expected}"
            );
        }
    }

    #[test]
    fn decodes_stereo_8bit_turbo_pulses() {
        let periods = [104u32, 96, 112];
        let wav = wav_from_f32(2, 96_000, 8, &square_wave(&periods, 96_000));
        let tape = Tape::from_bytes(&wav).unwrap();
        assert_eq!(tape.pulses().len(), 4);
        for (got, expected) in tape.pulses()[1..].iter().zip(periods) {
            assert!(
                (*got as i64 - expected as i64).abs() <= 15,
                "{got} vs {expected}"
            );
        }
    }

    fn smooth(samples: &[f32]) -> Vec<f32> {
        let mut out = samples.to_vec();
        for index in 1..samples.len() - 1 {
            out[index] =
                0.25 * samples[index - 1] + 0.5 * samples[index] + 0.25 * samples[index + 1];
        }
        out
    }

    #[test]
    fn interpolates_zero_crossings_of_smoothed_wave() {
        let periods = [384u32, 528, 160, 128, 192];
        let mut raw = square_wave(&periods, 48_000);
        for _ in 0..4 {
            raw = smooth(&raw);
        }
        let wav = wav_from_f32(1, 48_000, 16, &raw);
        let tape = Tape::from_bytes(&wav).unwrap();
        assert_eq!(tape.pulses().len(), periods.len() + 1);
        for (got, expected) in tape.pulses()[1..].iter().zip(periods) {
            assert!(
                (*got as i64 - expected as i64).abs() <= 12,
                "{got} vs {expected}"
            );
        }
    }

    #[test]
    fn trims_silence_and_rejects_flat_or_bad_wav() {
        let mut samples = vec![0.0; 500];
        samples.extend(square_wave(&[384, 528], 44_100));
        samples.extend(vec![0.0; 700]);
        let tape = Tape::from_bytes(&wav_from_f32(1, 44_100, 16, &samples)).unwrap();
        assert_eq!(tape.pulses()[0], 0);
        assert_eq!(tape.pulses().len(), 3);
        let flat = wav_from_f32(1, 44_100, 16, &vec![0.0; 1000]);
        assert!(matches!(
            Tape::from_bytes(&flat).unwrap_err(),
            TapeError::InvalidWav(_)
        ));
        let float_tag = make_wav(3, 1, 44_100, 32, &[0u8; 16]);
        assert!(matches!(
            Tape::from_bytes(&float_tag).unwrap_err(),
            TapeError::InvalidWav(_)
        ));
        assert!(matches!(
            Tape::from_bytes(b"RIFF\x04\x00\x00\x00WAVE").unwrap_err(),
            TapeError::InvalidWav(_)
        ));
    }
}
