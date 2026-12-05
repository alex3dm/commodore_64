//! Запись моно-PCM в WAV для headless-проверки звука.

use std::io::{self, Write};

/// Пишет WAV: RIFF/WAVE, PCM, 1 канал, 16 бит.
pub fn write_wav<W: Write>(
    writer: &mut W,
    samples: &[i16],
    sample_rate: u32,
) -> io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let riff_len = 36 + data_len;

    writer.write_all(b"RIFF")?;
    writer.write_all(&riff_len.to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16u32.to_le_bytes())?;
    writer.write_all(&1u16.to_le_bytes())?; // PCM
    writer.write_all(&1u16.to_le_bytes())?; // mono
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&(sample_rate * 2).to_le_bytes())?; // byte rate
    writer.write_all(&2u16.to_le_bytes())?; // block align
    writer.write_all(&16u16.to_le_bytes())?; // bits per sample
    writer.write_all(b"data")?;
    writer.write_all(&data_len.to_le_bytes())?;

    for &sample in samples {
        writer.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_has_riff_header_and_pcm_data() {
        let samples = [0i16, 1000, -1000];
        let mut out = Vec::new();
        write_wav(&mut out, &samples, 48_000).unwrap();

        assert_eq!(&out[0..4], b"RIFF");
        assert_eq!(&out[8..12], b"WAVE");
        assert_eq!(&out[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes(out[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(out[22..24].try_into().unwrap()), 1); // mono
        assert_eq!(
            u32::from_le_bytes(out[24..28].try_into().unwrap()),
            48_000
        );
        assert_eq!(u16::from_le_bytes(out[34..36].try_into().unwrap()), 16);
        assert_eq!(&out[36..40], b"data");
        assert_eq!(&out[44..], &[0, 0, 0xE8, 0x03, 0x18, 0xFC]);
    }
}
