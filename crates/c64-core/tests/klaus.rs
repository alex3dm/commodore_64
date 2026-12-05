mod common;

use c64_core::cpu::Cpu6510;
use common::{TestBus, load_klaus_image};

#[test]
fn klaus_6502_functional_test_passes() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/data/6502_functional_test.bin");
    let image = load_klaus_image(&path)
        .unwrap_or_else(|error| panic!("{error}; запустите scripts/fetch-klaus-tests.sh"));

    let mut bus = TestBus::new();
    bus.ram.copy_from_slice(&*image);
    bus.ram[0xFFFC] = 0x00; // reset → $0400
    bus.ram[0xFFFD] = 0x04;

    let mut cpu = Cpu6510::new();
    cpu.enable_trace(256);
    cpu.reset(&mut bus);

    let mut last_pc = cpu.pc();
    let mut seen = cpu.instructions_executed();
    for _ in 0..300_000_000u64 {
        cpu.tick(&mut bus);
        if cpu.instructions_executed() != seen {
            seen = cpu.instructions_executed();
            let pc = cpu.pc();
            if pc == last_pc {
                if pc == 0x3469 {
                    assert!(
                        cpu.instructions_executed() > 1_000_000,
                        "Klaus завершился подозрительно рано: {} инструкций",
                        cpu.instructions_executed()
                    );
                    return;
                }
                let trace = cpu.trace();
                let tail: Vec<_> = trace.iter().rev().take(8).rev().cloned().collect();
                panic!(
                    "тест остановился на PC=0x{pc:04X}; успех — 0x3469; последние: {tail:?}"
                );
            }
            last_pc = pc;
        }
    }
    panic!("таймаут Klaus-теста: PC=0x{:04X}", cpu.pc());
}

#[test]
fn klaus_loader_rejects_truncated_image() {
    let mut path = std::env::temp_dir();
    path.push(format!("klaus_truncated_{}.bin", std::process::id()));
    std::fs::write(&path, [0u8; 10]).unwrap();
    let error = load_klaus_image(&path).unwrap_err();
    assert!(error.contains("65536"));
    std::fs::remove_file(&path).ok();
}
