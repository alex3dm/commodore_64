//! SID 6581/8580: три голоса, ADSR и приближённый фильтр.
//!
//! Чип тактируется раз за цикл CPU. Голоса считают осцилляторы и огибающие
//! на частоте 985 248 Гц, а наружу выдаётся поток 48 кГц: за каждый выходной
//! сэмпл усредняется примерно 20 тактов CPU. Такой дециматор не идеален, но
//! заметно смягчает высокочастотные артефакты.

mod filter;
mod voice;

use filter::{cutoff_hz, Filter};
use voice::Voice;

/// Тактовая частота PAL C64.
pub const CPU_CLOCK_HZ: u32 = 985_248;
/// Частота аудиопотока, который получает фронтенд.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;

/// Модель SID, влияющая на кривую фильтра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidModel {
    Mos6581,
    Mos8580,
}

pub struct Sid {
    model: SidModel,
    regs: [u8; 0x20],
    voices: [Voice; 3],
    filter: Filter,
    sample_accumulator: u32,
    direct_sum: f32,
    filter_sum: f32,
    sample_count: u32,
    audio: Vec<i16>,
}

impl Sid {
    pub fn new() -> Self {
        Self {
            model: SidModel::Mos6581,
            regs: [0; 0x20],
            voices: std::array::from_fn(|_| Voice::new()),
            filter: Filter::new(),
            sample_accumulator: 0,
            direct_sum: 0.0,
            filter_sum: 0.0,
            sample_count: 0,
            audio: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x20];
        for voice in &mut self.voices {
            voice.reset();
        }
        self.filter.reset();
        self.sample_accumulator = 0;
        self.direct_sum = 0.0;
        self.filter_sum = 0.0;
        self.sample_count = 0;
        self.audio.clear();
    }

    pub fn set_model(&mut self, model: SidModel) {
        self.model = model;
    }

    pub fn model(&self) -> SidModel {
        self.model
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
        let routing = self.regs[0x17];
        for (index, voice) in self.voices.iter().enumerate() {
            if index == 2 && voice3_off {
                continue;
            }
            let previous = prev_msb[(index + 2) % 3];
            let output = voice.output(previous);
            if routing & (1 << index) != 0 {
                self.filter_sum += output;
            } else {
                self.direct_sum += output;
            }
        }
        self.sample_count += 1;

        self.sample_accumulator += AUDIO_SAMPLE_RATE;
        if self.sample_accumulator >= CPU_CLOCK_HZ {
            self.sample_accumulator -= CPU_CLOCK_HZ;

            let count = self.sample_count as f32;
            let direct = self.direct_sum / count;
            let filter_input = self.filter_sum / count;
            let cutoff = ((self.regs[0x16] as u16) << 3)
                | (self.regs[0x15] & 0x07) as u16;
            let filtered = self.filter.process(
                filter_input,
                cutoff_hz(cutoff, self.model),
                self.regs[0x17] >> 4,
                self.regs[0x18] & 0x70,
            );

            let volume = (self.regs[0x18] & 0x0F) as f32 / 15.0;
            let average = (direct + filtered) * volume;
            let sample = (average * 32767.0).clamp(-32768.0, 32767.0) as i16;
            self.audio.push(sample);
            self.direct_sum = 0.0;
            self.filter_sum = 0.0;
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

    fn filtered_noise_rms(cutoff: u16) -> f64 {
        let mut sid = Sid::new();
        sid.write(0x00, 0x00);
        sid.write(0x01, 0x40);
        sid.write(0x05, 0x00);
        sid.write(0x06, 0xF0);
        sid.write(0x04, 0x81); // gate + noise
        sid.write(0x15, (cutoff & 0x07) as u8);
        sid.write(0x16, (cutoff >> 3) as u8);
        sid.write(0x17, 0x01); // voice1 через фильтр
        sid.write(0x18, 0x1F); // lowpass + volume 15
        rms(&render(&mut sid, 0.2))
    }

    #[test]
    fn lowpass_reduces_high_frequency_noise() {
        let low = filtered_noise_rms(0x040);
        let high = filtered_noise_rms(0x7FF);
        assert!(low < high * 0.6, "low={low}, high={high}");
    }

    #[test]
    fn voice3_off_silences_voice3() {
        let mut sid = Sid::new();
        sid.write(0x0E, 0x00);
        sid.write(0x0F, 0x10);
        sid.write(0x12, 0x21);
        sid.write(0x18, 0x0F);
        let on = render(&mut sid, 0.1);
        sid.write(0x18, 0x8F);
        let off = render(&mut sid, 0.1);
        assert!(rms(&off) < rms(&on) * 0.1);
    }

    #[test]
    fn volume_zero_is_silent() {
        let mut sid = Sid::new();
        sid.write(0x00, 0x00);
        sid.write(0x01, 0x10);
        sid.write(0x04, 0x21);
        sid.write(0x18, 0x00);
        assert!(rms(&render(&mut sid, 0.1)) < 1.0);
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
    fn model_switch_is_stored() {
        let mut sid = Sid::new();
        assert_eq!(sid.model(), SidModel::Mos6581);
        sid.set_model(SidModel::Mos8580);
        assert_eq!(sid.model(), SidModel::Mos8580);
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
