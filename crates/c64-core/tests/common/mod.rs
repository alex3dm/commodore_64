//! Общие хелперы интеграционных тестов CPU.

#![allow(dead_code)]

use c64_core::bus::Bus;
use c64_core::cpu::Cpu6510;

/// Одно обращение к тестовой шине.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusAccess {
    pub addr: u16,
    pub write: bool,
    pub value: u8,
}

/// Простая 64K-память для тестов.
pub struct TestBus {
    pub ram: Box<[u8; 0x10000]>,
    recording: bool,
    pub accesses: Vec<BusAccess>,
}

impl TestBus {
    pub fn new() -> Self {
        Self {
            ram: Box::new([0; 0x10000]),
            recording: false,
            accesses: Vec::new(),
        }
    }

    pub fn load(&mut self, addr: u16, bytes: &[u8]) {
        let start = addr as usize;
        self.ram[start..start + bytes.len()].copy_from_slice(bytes);
    }

    /// Пишет reset-вектор и сбрасывает процессор.
    pub fn start(&mut self, cpu: &mut Cpu6510, addr: u16) {
        self.ram[0xFFFC] = addr as u8;
        self.ram[0xFFFD] = (addr >> 8) as u8;
        cpu.reset(self);
    }

    /// Начинает записывать обращения к шине.
    pub fn start_recording(&mut self) {
        self.accesses.clear();
        self.recording = true;
    }

    pub fn stop_recording(&mut self) {
        self.recording = false;
    }

    fn log(&mut self, addr: u16, write: bool, value: u8) {
        if self.recording {
            self.accesses.push(BusAccess { addr, write, value });
        }
    }
}

/// Загружает 64K-образ Klaus-теста и проверяет размер.
pub fn load_klaus_image(path: &std::path::Path) -> Result<Box<[u8; 65536]>, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("не удалось прочитать {}: {error}", path.display()))?;
    let len = bytes.len();
    if len != 65536 {
        return Err(format!(
            "ожидался образ 65536 байт, получено {len}; запустите scripts/fetch-klaus-tests.sh"
        ));
    }
    let mut image = Box::new([0u8; 65536]);
    image.copy_from_slice(&bytes);
    Ok(image)
}

impl Bus for TestBus {
    fn read(&mut self, addr: u16) -> u8 {
        let value = self.ram[addr as usize];
        self.log(addr, false, value);
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.log(addr, true, value);
        self.ram[addr as usize] = value;
    }
}

/// Выполняет одну инструкцию и возвращает число израсходованных тактов.
pub fn run_one(cpu: &mut Cpu6510, bus: &mut TestBus) -> u64 {
    let before = cpu.instructions_executed();
    let mut ticks = 0;
    while cpu.instructions_executed() == before {
        if cpu.tick(bus) {
            ticks += 1;
        }
        assert!(ticks < 100, "инструкция не завершилась за 100 тактов");
    }
    ticks
}
