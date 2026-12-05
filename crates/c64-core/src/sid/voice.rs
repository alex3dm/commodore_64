//! Один голос SID: осциллятор, шум и ADSR.

/// Состояние огибающей ADSR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EnvState {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Периоды шага ADSR в тактах CPU для значений 0..15.
const ADSR_PERIOD: [u32; 16] = [
    9, 32, 63, 95, 149, 220, 267, 313, 392, 977, 1954, 3126, 3907, 11720, 19532, 31251,
];

pub(super) struct Voice {
    pub(super) frequency: u16,
    pub(super) pulse_width: u16,
    pub(super) control: u8,
    pub(super) attack_decay: u8,
    pub(super) sustain_release: u8,
    pub(super) phase: u32,
    pub(super) noise: u32,
    pub(super) noise_bit19: bool,
    pub(super) envelope: u8,
    pub(super) env_state: EnvState,
    pub(super) env_counter: u32,
    prev_gate: bool,
}

impl Voice {
    pub(super) fn new() -> Self {
        let mut voice = Self {
            frequency: 0,
            pulse_width: 0,
            control: 0,
            attack_decay: 0,
            sustain_release: 0,
            phase: 0,
            noise: 0x7F_FFFF,
            noise_bit19: false,
            envelope: 0,
            env_state: EnvState::Idle,
            env_counter: 0,
            prev_gate: false,
        };
        voice.reset();
        voice
    }

    pub(super) fn reset(&mut self) {
        self.frequency = 0;
        self.pulse_width = 0;
        self.control = 0;
        self.attack_decay = 0;
        self.sustain_release = 0;
        self.phase = 0;
        self.noise = 0x7F_FFFF;
        self.noise_bit19 = false;
        self.envelope = 0;
        self.env_state = EnvState::Idle;
        self.env_counter = 0;
        self.prev_gate = false;
    }

    /// Продвигает голос на один такт CPU. Возвращает фронт бита 23:
    /// по нему SID сбрасывает фазу следующего голоса при включённом sync.
    pub(super) fn tick(&mut self, _prev_msb: bool) -> bool {
        let test = self.control & 0x08 != 0;
        let old_msb = self.phase & 0x80_0000 != 0;

        if test {
            self.phase = 0;
        } else {
            self.phase = self.phase.wrapping_add(self.frequency as u32) & 0xFF_FFFF;
        }

        let bit19 = self.phase & 0x08_0000 != 0;
        if bit19 && !self.noise_bit19 && !test {
            let feedback = ((self.noise >> 22) ^ (self.noise >> 17)) & 1;
            self.noise = ((self.noise << 1) | feedback) & 0x7F_FFFF;
            if self.noise == 0 {
                self.noise = 0x7F_FFFF;
            }
        }
        self.noise_bit19 = bit19;

        self.update_envelope();

        !old_msb && self.phase & 0x80_0000 != 0
    }

    /// Восемь бит выбранной формы. Комбинация форм считается как побитовое И.
    pub(super) fn waveform(&self, prev_msb: bool) -> u8 {
        if self.control & 0x08 != 0 {
            return 0;
        }

        let saw = (self.phase >> 16) as u8;
        let mut triangle = (self.phase >> 16) as u8;
        if self.phase & 0x80_0000 != 0 {
            triangle ^= 0xFF;
        }
        // Кольцевая модуляция для треугольника: инверсия от старшего бита
        // предыдущего голоса.
        if self.control & 0x04 != 0 && prev_msb {
            triangle ^= 0xFF;
        }

        let pulse = if ((self.phase >> 12) & 0x0FFF) >= self.pulse_width as u32 {
            0xFF
        } else {
            0
        };
        let noise = ((self.noise >> 15) & 0xFF) as u8;

        let mut value = 0xFF;
        let mut selected = false;
        if self.control & 0x10 != 0 {
            value &= triangle;
            selected = true;
        }
        if self.control & 0x20 != 0 {
            value &= saw;
            selected = true;
        }
        if self.control & 0x40 != 0 {
            value &= pulse;
            selected = true;
        }
        if self.control & 0x80 != 0 {
            value &= noise;
            selected = true;
        }

        if selected { value } else { 0 }
    }

    /// Выход голоса в диапазоне примерно −0.5..0.5.
    pub(super) fn output(&self, prev_msb: bool) -> f32 {
        let level = self.envelope as f32 / 255.0;
        ((self.waveform(prev_msb) as f32 / 255.0) - 0.5) * level
    }

    fn update_envelope(&mut self) {
        let gate = self.control & 0x01 != 0;
        if gate && !self.prev_gate {
            self.env_state = EnvState::Attack;
            self.env_counter = 0;
        } else if !gate && self.prev_gate {
            self.env_state = EnvState::Release;
            self.env_counter = 0;
        }
        self.prev_gate = gate;

        let rate = match self.env_state {
            EnvState::Attack => (self.attack_decay >> 4) as usize,
            EnvState::Decay | EnvState::Release => (self.sustain_release & 0x0F) as usize,
            EnvState::Idle | EnvState::Sustain => return,
        };
        let period = ADSR_PERIOD[rate];

        self.env_counter += 1;
        if self.env_counter < period {
            return;
        }
        self.env_counter = 0;

        match self.env_state {
            EnvState::Attack => {
                self.envelope = self.envelope.saturating_add(1);
                if self.envelope == 255 {
                    self.env_state = EnvState::Decay;
                }
            }
            EnvState::Decay => {
                let sustain = (self.sustain_release >> 4) * 17;
                if self.envelope > sustain {
                    self.envelope -= 1;
                } else {
                    self.envelope = sustain;
                    self.env_state = EnvState::Sustain;
                }
            }
            EnvState::Release => {
                if self.envelope > 0 {
                    self.envelope -= 1;
                } else {
                    self.env_state = EnvState::Idle;
                }
            }
            EnvState::Idle | EnvState::Sustain => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combined_waveforms_are_anded() {
        let mut voice = Voice::new();
        voice.phase = 0x40_0000;
        voice.control = 0x60; // pulse + saw, без gate
        voice.pulse_width = 0x400;
        assert_eq!(
            voice.waveform(false),
            (voice.phase >> 16) as u8 & 0xFF
        );
    }

    #[test]
    fn sync_reports_msb_edge() {
        let mut voice = Voice::new();
        voice.frequency = 0xFFFF;
        voice.phase = 0x7F_FFFF;
        assert!(voice.tick(false));
    }

    #[test]
    fn ring_mod_inverts_triangle() {
        let mut voice = Voice::new();
        voice.phase = 0x40_0000;
        voice.control = 0x14; // triangle + ring
        assert_eq!(voice.waveform(false) ^ voice.waveform(true), 0xFF);
    }
}
