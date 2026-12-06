//! IEC-шина: открытый коллектор, активные низкие линии.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IecBus {
    atn: bool,
    clock: bool,
    data: bool,
}

impl IecBus {
    pub fn new() -> Self {
        Self {
            atn: true,
            clock: true,
            data: true,
        }
    }

    /// `true` = линия отпущена (высокая); низкая побеждает.
    pub fn resolve(
        c64_atn: bool,
        c64_clock: bool,
        c64_data: bool,
        drive_atn: bool,
        drive_clock: bool,
        drive_data: bool,
    ) -> Self {
        Self {
            atn: c64_atn && drive_atn,
            clock: c64_clock && drive_clock,
            data: c64_data && drive_data,
        }
    }

    pub fn atn(&self) -> bool {
        self.atn
    }

    pub fn clock(&self) -> bool {
        self.clock
    }

    pub fn data(&self) -> bool {
        self.data
    }
}

impl Default for IecBus {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_collector_low_wins() {
        let bus = IecBus::resolve(true, true, true, false, true, true);
        assert!(!bus.atn(), "ATN низкий, если его тянет хотя бы один конец");
        let bus = IecBus::resolve(true, true, false, true, true, true);
        assert!(!bus.data());
        let bus = IecBus::resolve(true, true, true, true, false, true);
        assert!(!bus.clock());
    }
}
