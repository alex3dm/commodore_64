//! Комплексный интерфейсный адаптер MOS 6526.

use std::sync::atomic::{AtomicU32, Ordering};

/// Делитель тактов TOD: 10 Гц при 985 248 Гц.
const TOD_DIVIDER: u32 = 98_525;

/// Ограничитель диагностического лога чтений порта A.
static CIA_DEBUG_LOGS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Timer {
    counter: u16,
    latch: u16,
    running: bool,
    one_shot: bool,
}

impl Default for Timer {
    fn default() -> Self {
        // 6526 после сброса: счётчик и защёлка равны $FFFF.
        Self {
            counter: 0xFFFF,
            latch: 0xFFFF,
            running: false,
            one_shot: false,
        }
    }
}

impl Timer {
    /// Один такт; `true` — счётчик переполнился.
    ///
    /// 6526 считает от latch до нуля и выставляет underflow на следующем
    /// такте, поэтому период равен `latch + 1` (при latch=0 — каждый такт).
    fn tick(&mut self) -> bool {
        if !self.running {
            return false;
        }

        if self.counter == 0 {
            self.counter = self.latch;
            if self.one_shot {
                self.running = false;
            }
            return true;
        }

        self.counter -= 1;
        false
    }
}

/// Снимок состояния CIA для отладочных дампов.
#[derive(Clone, Copy, Debug)]
pub struct CiaDebug {
    pub pra: u8,
    pub prb: u8,
    pub ddra: u8,
    pub ddrb: u8,
    pub cra: u8,
    pub crb: u8,
    pub input_a: u8,
    pub input_b: u8,
    pub icr_flags: u8,
    pub icr_mask: u8,
    pub timer_a_counter: u16,
    pub timer_a_latch: u16,
    pub timer_a_running: bool,
    pub timer_a_one_shot: bool,
    pub timer_b_counter: u16,
    pub timer_b_latch: u16,
    pub timer_b_running: bool,
    pub timer_b_one_shot: bool,
    pub timer_b_inmode: u8,
    pub sdr: u8,
    pub tod_tenths: u8,
    pub tod_sec: u8,
    pub tod_min: u8,
    pub tod_hr: u8,
}

/// Один CIA 6526.
pub struct Cia {
    pra: u8,
    prb: u8,
    ddra: u8,
    ddrb: u8,
    cra: u8,
    crb: u8,

    timer_a: Timer,
    timer_b: Timer,
    timer_b_inmode: u8,

    icr_flags: u8,
    icr_mask: u8,

    tod_tenths: u8,
    tod_sec: u8,
    tod_min: u8,
    tod_hr: u8,
    tod_divider: u32,
    tod_latched: Option<[u8; 4]>,

    sdr: u8,
    input_a: u8,
    input_b: u8,
    flag_high: bool,
}

impl Cia {
    pub fn new() -> Self {
        Self {
            pra: 0,
            prb: 0,
            ddra: 0,
            ddrb: 0,
            cra: 0,
            crb: 0,
            timer_a: Timer::default(),
            timer_b: Timer::default(),
            timer_b_inmode: 0,
            icr_flags: 0,
            icr_mask: 0,
            tod_tenths: 0,
            tod_sec: 0,
            tod_min: 0,
            tod_hr: 0,
            tod_divider: 0,
            tod_latched: None,
            sdr: 0,
            input_a: 0xFF,
            input_b: 0xFF,
            flag_high: true,
        }
    }

    pub fn reset(&mut self) {
        let input_a = self.input_a;
        let input_b = self.input_b;
        *self = Self::new();
        self.input_a = input_a;
        self.input_b = input_b;
    }

    pub fn read(&mut self, reg: u8) -> u8 {
        match reg & 0x0F {
            0x00 => {
                let value = self.port_value(self.pra, self.ddra, self.input_a);
                if self.input_a & 0xE0 == 0xE0
                    && self.input_a & 0x1F != 0x1F
                    && std::env::var_os("C64_DEBUG_CIA").is_some()
                    && CIA_DEBUG_LOGS.fetch_add(1, Ordering::Relaxed) < 200
                {
                    eprintln!(
                        "CIA PA read: input={:02X} ddra={:02X} pra={:02X} -> {:02X}",
                        self.input_a, self.ddra, self.pra, value
                    );
                }
                value
            }
            0x01 => self.port_value(self.prb, self.ddrb, self.input_b),
            0x02 => self.ddra,
            0x03 => self.ddrb,
            0x04 => self.timer_a.counter as u8,
            0x05 => (self.timer_a.counter >> 8) as u8,
            0x06 => self.timer_b.counter as u8,
            0x07 => (self.timer_b.counter >> 8) as u8,
            0x08 => {
                if let Some(latched) = self.tod_latched.take() {
                    latched[0]
                } else {
                    to_bcd(self.tod_tenths)
                }
            }
            0x09 => self.tod_latched.map_or(to_bcd(self.tod_sec), |l| l[1]),
            0x0A => self.tod_latched.map_or(to_bcd(self.tod_min), |l| l[2]),
            0x0B => {
                let current = [
                    to_bcd(self.tod_tenths),
                    to_bcd(self.tod_sec),
                    to_bcd(self.tod_min),
                    to_bcd(self.tod_hr),
                ];
                self.tod_latched = Some(current);
                current[3]
            }
            0x0C => self.sdr,
            0x0D => {
                let value = self.icr_flags | if self.irq() { 0x80 } else { 0 };
                self.icr_flags = 0;
                value
            }
            0x0E => self.cra,
            0x0F => self.crb,
            _ => 0,
        }
    }

    pub fn write(&mut self, reg: u8, value: u8) {
        match reg & 0x0F {
            0x00 => self.pra = value,
            0x01 => self.prb = value,
            0x02 => self.ddra = value,
            0x03 => self.ddrb = value,
            0x04 => write_latch_low(&mut self.timer_a, value),
            0x05 => write_latch_high(&mut self.timer_a, value),
            0x06 => write_latch_low(&mut self.timer_b, value),
            0x07 => write_latch_high(&mut self.timer_b, value),
            0x08 => self.tod_tenths = from_bcd(value) % 10,
            0x09 => self.tod_sec = from_bcd(value) % 60,
            0x0A => self.tod_min = from_bcd(value) % 60,
            0x0B => self.tod_hr = from_bcd(value) % 24,
            0x0C => self.sdr = value,
            0x0D => {
                if value & 0x80 != 0 {
                    self.icr_mask |= value & 0x1F;
                } else {
                    self.icr_mask &= !(value & 0x1F);
                }
            }
            0x0E => self.write_cra(value),
            0x0F => self.write_crb(value),
            _ => {}
        }
    }

    pub fn tick(&mut self) {
        // TOD идёт независимо от таймеров.
        self.tod_divider += 1;
        if self.tod_divider >= TOD_DIVIDER {
            self.tod_divider = 0;
            self.tick_tod();
        }

        let a_underflow = self.timer_a.tick();
        let b_underflow = match self.timer_b_inmode {
            0 => self.timer_b.tick(),
            // CNT не моделируется на M2; детерминированный fallback — такты CPU.
            1 => self.timer_b.tick(),
            2 => a_underflow && self.timer_b.tick(),
            // CNT + Timer A: без CNT считаем underflow Timer A.
            _ => a_underflow && self.timer_b.tick(),
        };

        if a_underflow {
            self.icr_flags |= 0x01;
        }
        if b_underflow {
            self.icr_flags |= 0x02;
        }
    }

    pub fn irq(&self) -> bool {
        (self.icr_flags & self.icr_mask & 0x1F) != 0
    }

    pub fn port_a(&self) -> u8 {
        self.port_value(self.pra, self.ddra, self.input_a)
    }

    pub fn port_a_output(&self) -> u8 {
        (self.pra & self.ddra) | (!self.ddra)
    }

    pub fn port_b(&self) -> u8 {
        self.port_value(self.prb, self.ddrb, self.input_b)
    }

    pub fn set_input_a(&mut self, value: u8) {
        self.input_a = value;
    }

    pub fn set_input_b(&mut self, value: u8) {
        self.input_b = value;
    }

    /// Вход `/FLAG`: срабатывает по переходу высокий→низкий.
    pub fn set_flag(&mut self, high: bool) {
        if self.flag_high && !high {
            self.icr_flags |= 0x10;
        }
        self.flag_high = high;
    }

    pub fn debug_state(&self) -> CiaDebug {
        CiaDebug {
            pra: self.pra,
            prb: self.prb,
            ddra: self.ddra,
            ddrb: self.ddrb,
            cra: self.cra,
            crb: self.crb,
            input_a: self.input_a,
            input_b: self.input_b,
            icr_flags: self.icr_flags,
            icr_mask: self.icr_mask,
            timer_a_counter: self.timer_a.counter,
            timer_a_latch: self.timer_a.latch,
            timer_a_running: self.timer_a.running,
            timer_a_one_shot: self.timer_a.one_shot,
            timer_b_counter: self.timer_b.counter,
            timer_b_latch: self.timer_b.latch,
            timer_b_running: self.timer_b.running,
            timer_b_one_shot: self.timer_b.one_shot,
            timer_b_inmode: self.timer_b_inmode,
            sdr: self.sdr,
            tod_tenths: self.tod_tenths,
            tod_sec: self.tod_sec,
            tod_min: self.tod_min,
            tod_hr: self.tod_hr,
        }
    }

    fn write_cra(&mut self, value: u8) {
        self.cra = value & !0x10;
        self.timer_a.running = value & 0x01 != 0;
        self.timer_a.one_shot = value & 0x08 != 0;
        if value & 0x10 != 0 {
            self.timer_a.counter = self.timer_a.latch;
        }
    }

    fn write_crb(&mut self, value: u8) {
        self.crb = value & !0x10;
        self.timer_b.running = value & 0x01 != 0;
        self.timer_b.one_shot = value & 0x08 != 0;
        self.timer_b_inmode = (value >> 5) & 0x03;
        if value & 0x10 != 0 {
            self.timer_b.counter = self.timer_b.latch;
        }
    }

    fn tick_tod(&mut self) {
        self.tod_tenths += 1;
        if self.tod_tenths < 10 {
            return;
        }
        self.tod_tenths = 0;

        self.tod_sec += 1;
        if self.tod_sec < 60 {
            return;
        }
        self.tod_sec = 0;

        self.tod_min += 1;
        if self.tod_min < 60 {
            return;
        }
        self.tod_min = 0;

        self.tod_hr = (self.tod_hr + 1) % 24;
    }

    fn port_value(&self, data: u8, ddr: u8, input: u8) -> u8 {
        // 6526: чтение PR возвращает состояние самих выводов, а не только
        // выходной регистр. Внешняя нагрузка (джойстик, клавиатура, шина)
        // может притянуть выходной вывод к нулю.
        input & (data | !ddr)
    }
}

impl Default for Cia {
    fn default() -> Self {
        Self::new()
    }
}

fn write_latch_low(timer: &mut Timer, value: u8) {
    timer.latch = (timer.latch & 0xFF00) | value as u16;
}

fn write_latch_high(timer: &mut Timer, value: u8) {
    timer.latch = (timer.latch & 0x00FF) | ((value as u16) << 8);
    // 6526: при остановленном таймере запись старшего байта защёлки
    // загружает счётчик целиком (как в VICE ciat_set_latchhi).
    if !timer.running {
        timer.counter = timer.latch;
    }
}

fn to_bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

fn from_bcd(value: u8) -> u8 {
    ((value >> 4) & 0x0F) * 10 + (value & 0x0F)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_timer_a(cia: &mut Cia, latch: u16, cra: u8) {
        cia.write(0x04, latch as u8);
        cia.write(0x05, (latch >> 8) as u8);
        cia.write(0x0E, cra);
    }

    fn set_timer_b(cia: &mut Cia, latch: u16, crb: u8) {
        cia.write(0x06, latch as u8);
        cia.write(0x07, (latch >> 8) as u8);
        cia.write(0x0F, crb);
    }

    #[test]
    fn timer_a_sets_irq_only_when_masked() {
        let mut cia = Cia::new();
        set_timer_a(&mut cia, 2, 0x11); // start + force load
        for _ in 0..3 {
            cia.tick();
        }
        assert!(!cia.irq(), "без маски IRQ быть не должно");

        cia.write(0x0D, 0x81); // маска timer A
        assert!(cia.irq());
    }

    #[test]
    fn reading_icr_acknowledges_irq() {
        let mut cia = Cia::new();
        set_timer_a(&mut cia, 1, 0x11);
        cia.write(0x0D, 0x81);
        cia.tick();
        cia.tick();
        assert!(cia.irq());

        let value = cia.read(0x0D);
        assert_ne!(value & 0x01, 0, "флаг timer A: {value:02X}");
        assert_ne!(value & 0x80, 0, "бит 7 должен показывать IRQ: {value:02X}");
        assert!(!cia.irq());

        let value = cia.read(0x0D);
        assert_eq!(value & 0x80, 0, "после подтверждения IRQ нет");
    }

    #[test]
    fn one_shot_timer_stops_after_underflow() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x81);
        set_timer_a(&mut cia, 1, 0x19); // start + force load + one-shot
        cia.tick();
        assert!(!cia.irq());
        cia.tick();
        assert!(cia.irq());
        cia.read(0x0D);
        assert!(!cia.irq());

        for _ in 0..10 {
            cia.tick();
        }
        assert!(!cia.irq(), "one-shot не должен перезапускаться");
    }

    #[test]
    fn timer_b_counts_mode0_cycles() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x82); // маска timer B
        set_timer_b(&mut cia, 2, 0x11);
        cia.tick();
        cia.tick();
        assert!(!cia.irq());
        cia.tick();
        assert!(cia.irq());
        let value = cia.read(0x0D);
        assert_ne!(value & 0x02, 0, "флаг timer B: {value:02X}");
    }

    #[test]
    fn timer_b_mode2_counts_timer_a_underflows() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x83); // маска A+B
        set_timer_a(&mut cia, 1, 0x11);
        set_timer_b(&mut cia, 1, 0x51); // start + load + INMODE=2 (Timer A)

        for _ in 0..4 {
            cia.tick();
        }
        let value = cia.read(0x0D);
        assert_ne!(value & 0x01, 0, "A underflow: {value:02X}");
        assert_ne!(value & 0x02, 0, "B underflow: {value:02X}");
    }

    #[test]
    fn timer_reads_return_current_counter() {
        let mut cia = Cia::new();
        set_timer_a(&mut cia, 0x1234, 0x11);
        cia.tick();

        assert_eq!(cia.read(0x04), 0x33, "TALO — текущий счётчик");
        assert_eq!(cia.read(0x05), 0x12, "TAHI — текущий счётчик");
    }

    #[test]
    fn latch_high_write_loads_counter_while_stopped() {
        let mut cia = Cia::new();
        assert_eq!(cia.read(0x04), 0xFF, "сброс: TALO=$FF");
        assert_eq!(cia.read(0x05), 0xFF, "сброс: TAHI=$FF");

        cia.write(0x05, 0x4C); // TAHI при остановленном таймере
        assert_eq!(cia.read(0x05), 0x4C);
        assert_eq!(cia.read(0x04), 0xFF);

        cia.write(0x04, 0xC7); // TALO меняет защёлку, но не счётчик
        assert_eq!(cia.read(0x04), 0xFF);
        assert_eq!(cia.read(0x05), 0x4C);
    }

    #[test]
    fn force_load_reloads_latch() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x81);
        set_timer_a(&mut cia, 5, 0x11);
        for _ in 0..4 {
            cia.tick();
        }
        assert!(!cia.irq(), "до underflow ещё далеко");

        set_timer_a(&mut cia, 5, 0x11); // перезагрузка из latch
        for _ in 0..5 {
            cia.tick();
        }
        assert!(!cia.irq());
        cia.tick();
        assert!(cia.irq(), "после reload должен быть underflow на 6-м такте");
    }

    #[test]
    fn timer_a_period_is_latch_plus_one() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x81);
        set_timer_a(&mut cia, 2, 0x11); // start + force load

        cia.tick();
        cia.tick();
        assert!(!cia.irq(), "latch=2: underflow должен быть на 3-м такте");
        cia.tick();
        assert!(cia.irq());
        cia.read(0x0D);

        for _ in 0..2 {
            cia.tick();
        }
        assert!(!cia.irq());
        cia.tick();
        assert!(cia.irq());
    }

    #[test]
    fn timer_a_period_matches_pal_frame_with_latch_19655() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x81);
        set_timer_a(&mut cia, 19655, 0x11);

        for _ in 0..19655 {
            cia.tick();
            assert!(
                !cia.irq(),
                "под PAL-кадр таймер не должен срабатывать раньше"
            );
        }
        cia.tick();
        assert!(cia.irq(), "период 19655+1 = 19656 тактов PAL-кадра");
        cia.read(0x0D);

        for _ in 0..19655 {
            cia.tick();
            assert!(!cia.irq(), "следующий период тоже 19656 тактов");
        }
        cia.tick();
        assert!(cia.irq());
    }

    #[test]
    fn port_direction_and_inputs() {
        let mut cia = Cia::new();

        cia.write(0x02, 0xFF); // DDRA: все выходы
        cia.write(0x00, 0xAA);
        assert_eq!(cia.read(0x00), 0xAA);
        assert_eq!(cia.port_a(), 0xAA);

        cia.write(0x02, 0x00); // DDRA: все входы
        cia.set_input_a(0x55);
        assert_eq!(cia.read(0x00), 0x55);

        cia.write(0x03, 0xFF); // DDRB: все выходы
        cia.write(0x01, 0x0F);
        assert_eq!(cia.port_b(), 0x0F);

        cia.write(0x03, 0x00);
        cia.set_input_b(0x3C);
        assert_eq!(cia.read(0x01), 0x3C);
    }

    #[test]
    fn output_pins_reflect_external_low() {
        let mut cia = Cia::new();
        cia.write(0x02, 0xFF); // DDRA: все выходы
        cia.write(0x00, 0xFF); // выходной регистр: высокий уровень
        cia.set_input_a(0xFE); // джойстик тянет PA0 к земле
        assert_eq!(cia.read(0x00), 0xFE);

        cia.write(0x00, 0x00); // выходной регистр: низкий уровень
        cia.set_input_a(0xFF);
        assert_eq!(cia.read(0x00), 0x00);
    }

    #[test]
    fn tod_counts_tenths_and_seconds() {
        let mut cia = Cia::new();
        for _ in 0..98_525 {
            cia.tick();
        }
        assert_eq!(cia.read(0x08), 0x01, "десятые");

        for _ in 0..(98_525 * 9) {
            cia.tick();
        }
        assert_eq!(cia.read(0x09), 0x01, "секунды");
        assert_eq!(cia.read(0x08), 0x00, "десятые обнулились");
    }

    #[test]
    fn irq_uses_bits_from_the_mask() {
        let mut cia = Cia::new();
        set_timer_a(&mut cia, 1, 0x11);
        cia.tick();
        cia.tick();

        cia.write(0x0D, 0x84); // бит 7=1: включить только TOD
        assert!(!cia.irq());

        cia.write(0x0D, 0x81); // включить timer A
        assert!(cia.irq());
        let value = cia.read(0x0D);
        assert_ne!(value & 0x01, 0);
        assert!(!cia.irq());
    }

    #[test]
    fn icr_write_clears_mask_when_bit7_is_clear() {
        let mut cia = Cia::new();
        set_timer_a(&mut cia, 1, 0x11);
        cia.tick();
        cia.tick();

        cia.write(0x0D, 0x81); // включить timer A
        assert!(cia.irq());

        cia.write(0x0D, 0x01); // бит 7=0: выключить timer A
        assert!(!cia.irq(), "маска timer A должна сброситься");
    }

    #[test]
    fn flag_falling_edge_sets_icr_bit4_once() {
        let mut cia = Cia::new();
        cia.set_flag(false);
        assert_ne!(cia.read(0x0D) & 0x10, 0);
        assert_eq!(cia.read(0x0D) & 0x10, 0);
        cia.set_flag(false);
        assert_eq!(cia.read(0x0D) & 0x10, 0, "hold low не даёт новый флаг");
        cia.set_flag(true);
        cia.set_flag(false);
        assert_ne!(cia.read(0x0D) & 0x10, 0);
    }

    #[test]
    fn flag_irq_is_masked_by_bit4() {
        let mut cia = Cia::new();
        cia.write(0x0D, 0x90);
        cia.set_flag(false);
        assert!(cia.irq());
        let value = cia.read(0x0D);
        assert_ne!(value & 0x10, 0);
        assert_ne!(value & 0x80, 0);
        assert!(!cia.irq());
    }
}
