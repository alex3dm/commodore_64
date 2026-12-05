//! SID 6581/8580: три голоса, ADSR и приближённый фильтр.
//!
//! Чип тактируется раз за цикл CPU. Голоса считают осцилляторы и огибающие
//! на частоте 985 248 Гц, а наружу выдаётся поток 48 кГц: за каждый выходной
//! сэмпл усредняется примерно 20 тактов CPU. Такой дециматор не идеален, но
//! заметно смягчает высокочастотные артефакты.

mod voice;

use voice::Voice;

/// Тактовая частота PAL C64.
pub const CPU_CLOCK_HZ: u32 = 985_248;
/// Частота аудиопотока, который получает фронтенд.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;

pub struct Sid {
    regs: [u8; 0x20],
    voices: [Voice; 3],
    sample_accumulator: u32,
    sample_sum: f32,
    sample_count: u32,
    audio: Vec<i16>,
}

impl Sid {
    pub fn new() -> Self {
        Self {
            regs: [0; 0x20],
            voices: std::array::from_fn(|_| Voice::new()),
            sample_accumulator: 0,
            sample_sum: 0.0,
            sample_count: 0,
            audio: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x20];
        for voice in &mut self.voices {
            voice.reset();
        }
        self.sample_accumulator = 0;
        self.sample_sum = 0.0;
        self.sample_count = 0;
        self.audio.clear();
    }

    pub fn read(&mut self, offset: u8) -> u8 {
        let reg = (offset & 0x1F) as usize;
        match reg {
            0x1B | 0x1C => 0xFF,
            0x1D => (self.voices[2].phase >> 16) as u8,
            0x1E => self.voices[2].envelope,
            0x1F => (self.voices[2].noise & 0xFF) as u8,
            _ => self.regs[reg],
        }
    }

    pub fn write(&mut self, offset: u8, value: u8) {
        let reg = (offset & 0x1F) as usize;
        self.regs[reg] = value;

        if reg > 0x14 {
            return;
        }

        let voice_index = reg / 7;
        let local = reg % 7;
        let voice = &mut self.voices[voice_index];
        match local {
            0 => voice.frequency = (voice.frequency & 0xFF00) | value as u16,
            1 => voice.frequency = ((value as u16) << 8) | (voice.frequency & 0x00FF),
            2 => voice.pulse_width = (voice.pulse_width & 0x0F00) | value as u16,
            3 => {
                voice.pulse_width =
                    ((value as u16 & 0x0F) << 8) | (voice.pulse_width & 0x00FF)
            }
            4 => voice.control = value,
            5 => voice.attack_decay = value,
            6 => voice.sustain_release = value,
            _ => unreachable!(),
        }
    }

    /// Один такт CPU: продвигает голоса и, когда накопилось достаточно
    /// тактов, выдаёт один сэмпл 48 кГц.
    pub fn tick(&mut self) {
        let prev_msb = [
            self.voices[0].phase & 0x80_0000 != 0,
            self.voices[1].phase & 0x80_0000 != 0,
            self.voices[2].phase & 0x80_0000 != 0,
        ];

        let mut edges = [false; 3];
        for (index, voice) in self.voices.iter_mut().enumerate() {
            let previous = prev_msb[(index + 2) % 3];
            edges[index] = voice.tick(previous);
        }

        // Sync: фронт текущего голоса сбрасывает фазу следующего.
        for index in 0..3 {
            if self.voices[index].control & 0x02 != 0 && edges[index] {
                self.voices[(index + 1) % 3].phase = 0;
            }
        }

        let voice3_off = self.regs[0x18] & 0x80 != 0;
        let mut mixed = 0.0;
        for (index, voice) in self.voices.iter().enumerate() {
            if index == 2 && voice3_off {
                continue;
            }
            let previous = prev_msb[(index + 2) % 3];
            mixed += voice.output(previous);
        }

        let volume = (self.regs[0x18] & 0x0F) as f32 / 15.0;
        self.sample_sum += mixed * volume;
        self.sample_count += 1;

        self.sample_accumulator += AUDIO_SAMPLE_RATE;
        if self.sample_accumulator >= CPU_CLOCK_HZ {
            self.sample_accumulator -= CPU_CLOCK_HZ;
            let average = self.sample_sum / self.sample_count as f32;
            let sample = (average * 32767.0).clamp(-32768.0, 32767.0) as i16;
            self.audio.push(sample);
            self.sample_sum = 0.0;
            self.sample_count = 0;
        }
    }

    /// Забирает накопленные сэмплы 48 кГц (моно).
    pub fn drain_samples(&mut self, out: &mut Vec<i16>) {
        out.append(&mut self.audio);
    }
}

impl Default for Sid {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::voice::EnvState;
    use super::*;

    fn render(sid: &mut Sid, seconds: f64) -> Vec<i16> {
        let ticks = (seconds * CPU_CLOCK_HZ as f64) as u32;
        let mut out = Vec::new();
        for _ in 0..ticks {
            sid.tick();
            sid.drain_samples(&mut out);
        }
        out
    }

    fn rising_zero_crossings(samples: &[i16]) -> usize {
        let mean =
            samples.iter().map(|&sample| sample as f64).sum::<f64>() / samples.len() as f64;
        let mut was_positive = false;
        let mut crossings = 0;
        for &sample in samples {
            let positive = sample as f64 - mean > 0.0;
            if positive && !was_positive {
                crossings += 1;
            }
            was_positive = positive;
        }
        crossings
    }

    fn rms(samples: &[i16]) -> f64 {
        if samples.is_empty() {
            return 0.0;
        }
        let sum = samples
            .iter()
            .map(|&sample| (sample as f64).powi(2))
            .sum::<f64>();
        (sum / samples.len() as f64).sqrt()
    }

    #[test]
    fn registers_mask_frequency_and_pulse_width() {
        let mut sid = Sid::new();
        sid.write(0x00, 0x34);
        sid.write(0x01, 0x12);
        assert_eq!(sid.voices[0].frequency, 0x1234);

        sid.write(0x02, 0xAB);
        sid.write(0x03, 0x7F);
        assert_eq!(sid.voices[0].pulse_width, 0xFAB);
    }

    #[test]
    fn saw_frequency_matches_register() {
        let mut sid = Sid::new();
        let reg = ((440.0 * 16_777_216.0 / CPU_CLOCK_HZ as f64).round()) as u16;
        sid.write(0x00, reg as u8);
        sid.write(0x01, (reg >> 8) as u8);
        sid.write(0x05, 0x00); // attack 0, decay 0
        sid.write(0x06, 0xF0); // sustain 15, release 0
        sid.write(0x04, 0x21); // gate + saw
        sid.write(0x18, 0x0F); // полная громкость

        let samples = render(&mut sid, 1.0);
        let crossings = rising_zero_crossings(&samples);
        assert!(
            (crossings as f32 - 440.0).abs() < 15.0,
            "переходов: {crossings}"
        );
    }

    #[test]
    fn sync_resets_next_voice() {
        let mut sid = Sid::new();
        sid.voices[0].phase = 0x7F_FFFF;
        sid.voices[0].frequency = 0xFFFF;
        sid.voices[0].control = 0x02;
        sid.voices[1].phase = 0x40_0000;

        sid.tick();

        assert_eq!(sid.voices[1].phase, 0);
    }

    #[test]
    fn reads_pots_and_voice3_state() {
        let mut sid = Sid::new();
        assert_eq!(sid.read(0x1B), 0xFF);
        assert_eq!(sid.read(0x1C), 0xFF);

        sid.voices[2].phase = 0x12_3456;
        sid.voices[2].envelope = 0x42;
        sid.voices[2].noise = 0x7F_FFA5;
        assert_eq!(sid.read(0x1D), 0x12);
        assert_eq!(sid.read(0x1E), 0x42);
        assert_eq!(sid.read(0x1F), 0xA5);
    }

    #[test]
    fn envelope_attacks_and_releases() {
        let mut sid = Sid::new();
        sid.write(0x05, 0x00);
        sid.write(0x06, 0xF0);
        sid.write(0x04, 0x21);
        for _ in 0..3_000 {
            sid.tick();
        }
        assert!(sid.voices[0].envelope > 200);
        assert_eq!(sid.voices[0].env_state, EnvState::Sustain);

        sid.write(0x04, 0x20);
        for _ in 0..3_000 {
            sid.tick();
        }
        assert_eq!(sid.voices[0].envelope, 0);
        assert_eq!(sid.voices[0].env_state, EnvState::Idle);
    }

    #[test]
    fn noise_is_deterministic() {
        let mut a = Sid::new();
        let mut b = Sid::new();
        for sid in [&mut a, &mut b] {
            sid.write(0x05, 0x00);
            sid.write(0x06, 0xF0);
            sid.write(0x04, 0x81); // gate + noise
            sid.write(0x18, 0x0F);
        }
        assert_eq!(render(&mut a, 0.2), render(&mut b, 0.2));
        assert!(rms(&render(&mut Sid::new(), 0.1)) < 1.0);
    }
}
