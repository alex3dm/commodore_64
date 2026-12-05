//! Приближённый фильтр SID: Chamberlin state-variable filter.
//!
//! Точная топология 6581 не воспроизводится: важны узнаваемая окраска
//! и устойчивость на частоте 48 кГц. Фильтр обрабатывает уже усреднённый
//! сигнал, поэтому считается один раз на выходной сэмпл, а не на такт CPU.

use super::{SidModel, AUDIO_SAMPLE_RATE};

pub(super) struct Filter {
    ic1: f32,
    ic2: f32,
}

impl Filter {
    pub(super) fn new() -> Self {
        Self {
            ic1: 0.0,
            ic2: 0.0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// `mode` — биты 4/5/6 регистра `$D418`: low/band/high.
    ///
    /// TPT-версия state-variable filter (Simper) устойчива на любой
    /// отсечке ниже Найквиста, в отличие от простого Chamberlin.
    pub(super) fn process(
        &mut self,
        input: f32,
        cutoff_hz: f32,
        resonance: u8,
        mode: u8,
    ) -> f32 {
        let cutoff = cutoff_hz.clamp(30.0, 15_000.0);
        let g = (std::f32::consts::PI * cutoff / AUDIO_SAMPLE_RATE as f32).tan();
        let k = 2.0 - 1.8 * (resonance as f32 / 15.0);

        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;

        let v3 = input - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;

        let low = v2;
        let band = v1;
        let high = input - k * v1 - v2;

        let mut output = 0.0;
        if mode & 0x10 != 0 {
            output += low;
        }
        if mode & 0x20 != 0 {
            output += band;
        }
        if mode & 0x40 != 0 {
            output += high;
        }
        output
    }
}

/// Переводит 11-битный код отсечки в герцы. Кривые 6581 и 8580 разные;
/// значения приближённые.
pub(super) fn cutoff_hz(cutoff: u16, model: SidModel) -> f32 {
    let max = match model {
        SidModel::Mos6581 => 12_000.0,
        SidModel::Mos8580 => 20_000.0,
    };
    let code = cutoff.min(0x7FF) as f32 / 0x7FF as f32;
    30.0 + code * (max - 30.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_rms(frequency: f32, cutoff: f32) -> f32 {
        let mut filter = Filter::new();
        let mut sum = 0.0;
        let count = 4_800;
        for index in 0..count {
            let input =
                (2.0 * std::f32::consts::PI * frequency * index as f32 / 48_000.0).sin();
            let output = filter.process(input, cutoff, 0, 0x10);
            sum += output * output;
        }
        (sum / count as f32).sqrt()
    }

    #[test]
    fn cutoff_mapping_differs_between_models() {
        let cutoff = 0x400;
        assert!(cutoff_hz(cutoff, SidModel::Mos6581) < cutoff_hz(cutoff, SidModel::Mos8580));
    }

    #[test]
    fn lowpass_reduces_high_frequency_signal() {
        let low = sine_rms(10_000.0, 500.0);
        let high = sine_rms(10_000.0, 12_000.0);
        assert!(low < high * 0.5, "low={low}, high={high}");
    }
}
