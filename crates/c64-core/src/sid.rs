//! SID 6581/8580: заглушка регистров для M2.
//!
//! На этом этапе SID только принимает и отдаёт значения регистров, чтобы
//! KERNAL мог инициализировать чип. Звук появится в M4.

pub struct Sid {
    regs: [u8; 0x20],
}

impl Sid {
    pub fn new() -> Self {
        Self { regs: [0; 0x20] }
    }

    pub fn reset(&mut self) {
        self.regs = [0; 0x20];
    }

    pub fn read(&mut self, offset: u8) -> u8 {
        self.regs[(offset & 0x1F) as usize]
    }

    pub fn write(&mut self, offset: u8, value: u8) {
        self.regs[(offset & 0x1F) as usize] = value;
    }
}

impl Default for Sid {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_are_masked_and_mirrored() {
        let mut sid = Sid::new();
        sid.write(0x04, 0x42);
        assert_eq!(sid.read(0x04), 0x42);
        sid.write(0x24 & 0x1F, 0x7F);
        assert_eq!(sid.read(0x04), 0x7F);
    }
}
