use std::path::Path;

use c64_core::keyboard::Key;
use c64_core::roms::Roms;
use c64_core::system::System;
use c64_core::tape::{Tape, PAL_CPU_HZ};

fn load_roms() -> Roms {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir)
        .unwrap_or_else(|error| panic!("tape-тест требует ROM в roms/: {error}"))
}

fn build_t64(name: &[u8; 16], start: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 96 + data.len()];
    let signature = b"C64 tape image file";
    bytes[..signature.len()].copy_from_slice(signature);
    bytes[32..34].copy_from_slice(&[0, 1]);
    bytes[34..36].copy_from_slice(&1u16.to_le_bytes());
    bytes[36..38].copy_from_slice(&1u16.to_le_bytes());
    let entry = &mut bytes[64..96];
    entry[0] = 1;
    entry[1] = 0x82;
    entry[2..4].copy_from_slice(&start.to_le_bytes());
    let end = start + data.len() as u16;
    entry[4..6].copy_from_slice(&end.to_le_bytes());
    entry[8..12].copy_from_slice(&96u32.to_le_bytes());
    entry[16..32].copy_from_slice(name);
    bytes[96..].copy_from_slice(data);
    bytes
}

fn tap_from_tape(tape: &Tape) -> Vec<u8> {
    let mut data = Vec::new();
    for &pulse in &tape.pulses()[1..] {
        assert_eq!(pulse % 8, 0, "TAP не может представить {pulse} тактов");
        let byte = pulse / 8;
        assert!(byte <= 255, "TAP-байт вне диапазона: {byte}");
        data.push(byte as u8);
    }
    let mut tap = Vec::with_capacity(20 + data.len());
    tap.extend_from_slice(b"C64-TAPE-RAW");
    tap.push(1);
    tap.extend_from_slice(&[0, 0, 0]);
    tap.extend_from_slice(&(data.len() as u32).to_le_bytes());
    tap.extend_from_slice(&data);
    tap
}

fn wav_from_tape(tape: &Tape) -> Vec<u8> {
    let periods = &tape.pulses()[1..];
    let sample_rate = 96_000u32;
    let total: u64 = periods.iter().map(|&p| u64::from(p)).sum();
    let tail = 64u64;
    let samples_count =
        ((total + tail) as f64 * sample_rate as f64 / PAL_CPU_HZ).ceil() as usize + 2;
    let mut pcm = Vec::with_capacity(samples_count * 2);

    let mut period_index = 0usize;
    let mut period_start = 0u64;
    let mut period_end = u64::from(periods[0]);
    for index in 0..samples_count {
        let t = index as f64 * PAL_CPU_HZ / sample_rate as f64;
        let sample: i16 = if t < total as f64 {
            let rounded = t as u64;
            while rounded >= period_end && period_index + 1 < periods.len() {
                period_start = period_end;
                period_index += 1;
                period_end += u64::from(periods[period_index]);
            }
            let period = f64::from(periods[period_index]);
            let offset = t - period_start as f64;
            if offset < period / 2.0 { -12_000 } else { 12_000 }
        } else if t < (total + tail) as f64 {
            -12_000
        } else {
            0
        };
        pcm.extend_from_slice(&sample.to_le_bytes());
    }

    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}

fn press(system: &mut System, key: Key) {
    system.keyboard_mut().set_key(key, true);
    system.run_frame();
    system.run_frame();
    system.keyboard_mut().set_key(key, false);
    system.run_frame();
    system.run_frame();
}

fn press_shifted(system: &mut System, key: Key) {
    system.keyboard_mut().set_key(Key::ShiftLeft, true);
    system.keyboard_mut().set_key(key, true);
    system.run_frame();
    system.run_frame();
    system.keyboard_mut().set_key(key, false);
    system.keyboard_mut().set_key(Key::ShiftLeft, false);
    system.run_frame();
    system.run_frame();
}

fn type_load_test(system: &mut System) {
    for key in [Key::L, Key::O, Key::A, Key::D] {
        press(system, key);
    }
    press_shifted(system, Key::Num2);
    for key in [Key::T, Key::E, Key::S, Key::T] {
        press(system, key);
    }
    press_shifted(system, Key::Num2);
    for key in [Key::Comma, Key::Num1, Key::Return] {
        press(system, key);
    }
}

fn wait_loaded(system: &mut System) -> bool {
    for _ in 0..2000 {
        system.run_frame();
        if system.ram()[0xC000..0xC003] == [0x42, 0x43, 0x44] {
            return true;
        }
    }
    false
}

#[test]
fn attached_tape_does_not_start_motor_before_load() {
    let t64 = build_t64(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44]);
    let mut system = System::new(load_roms());
    system.attach_tape(Tape::from_bytes(&t64).unwrap());
    for _ in 0..250 {
        system.run_frame();
    }
    assert!(!system.tape_motor_on(), "лента не должна крутиться сама до LOAD");
}

#[test]
fn kernal_loads_t64_program_from_tape() {
    let t64 = build_t64(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44]);
    let mut system = System::new(load_roms());
    system.attach_tape(Tape::from_bytes(&t64).unwrap());
    for _ in 0..250 {
        system.run_frame();
    }
    type_load_test(&mut system);
    assert!(wait_loaded(&mut system), "T64 не загрузился");
}

#[test]
fn kernal_loads_tap_program_from_tape() {
    let t64 = build_t64(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44]);
    let synth = Tape::from_bytes(&t64).unwrap();
    let tap = tap_from_tape(&synth);
    let mut system = System::new(load_roms());
    system.attach_tape(Tape::from_bytes(&tap).unwrap());
    for _ in 0..250 {
        system.run_frame();
    }
    type_load_test(&mut system);
    assert!(wait_loaded(&mut system), "TAP не загрузился");
}

#[test]
fn kernal_loads_wav_program_from_tape() {
    let t64 = build_t64(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44]);
    let synth = Tape::from_bytes(&t64).unwrap();
    let wav = wav_from_tape(&synth);
    let mut system = System::new(load_roms());
    system.attach_tape(Tape::from_bytes(&wav).unwrap());
    for _ in 0..250 {
        system.run_frame();
    }
    type_load_test(&mut system);
    assert!(wait_loaded(&mut system), "WAV не загрузился");
}
