# Tape Loading Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Добавить в эмулятор C64 загрузку с ленты через datasette для TAP, T64 и WAV, включая штатный KERNAL и турбозагрузчики, с CLI `--tape` и автоматическим warp.

**Architecture:** В `c64-core` появляется модуль `tape`: парсеры сводят TAP, WAV и синтезированный из T64 стандартный сигнал CBM к одному списку импульсов (задержки до падений линии в тактах CPU). `System::tick` проигрывает импульсы при включённом моторе, подаёт линию чтения на `/FLAG` CIA1 и читает SENSE/MOTOR через порт `$01` 6510. Фронтенд добавляет `--tape` и считает мотор ленты поводом для warp.

**Tech Stack:** Rust workspace (`c64-core` без внешних крейтов, `c64-app` на winit/softbuffer/cpal), PAL 985 248 Гц.

**Spec:** `docs/superpowers/specs/2026-12-19-c64-tape-loading-design.md`

## Global Constraints

- `c64-core` без внешних крейтов; `#![forbid(unsafe_code)]`; комментарии и документация по-русски, идентификаторы по-английски.
- Не менять KERNAL ROM и не обходить ленточный порт: только реальные точки `$01`/`/FLAG`.
- Поддерживаемые форматы: TAP v0/v1, T64 с обычными PRG-файлами, WAV PCM 8/16 бит моно/стерео; определение по сигнатуре файла.
- Константы CBM: short/medium/long = `$30/$42/$56` = 384/528/688 тактов CPU; бит 0 — S/M, бит 1 — M/S, маркер байта — L/M, конец данных — L/S.
- TAP v1: байт `1..=255` — `byte * 8` тактов, `$00` + 3 байта LE — точные такты; TAP v0: `$00` = `$100 * 8` тактов. Все байты TAP становятся периодами между падениями; `Tape::pulses()` начинается с ведущего `0` (падение при старте), затем периоды.
- Мотор/PLAY/SENSE: бит 4 `$01` — SENSE (`0` при подключённой ленте, `1` без неё); бит 5 — MOTOR (`0` включён); `/FLAG` CIA1 срабатывает по переходу высокий→низкий и ставит ICR bit 4 (`$10`).
- Запись на ленту, звук кассеты, перемотка и горячая замена не делаются.
- `--no-warp` отключает warp для диска и ленты; headless не ускоряется.
- `cargo test --locked` должен проходить; ROM/игровые образы в git не попадают (`.gitignore` уже игнорирует `*.tap`, `*.t64`, `games/*`, `roms/*`; временные WAV не коммитить).

## Review Focus

- Битые/обрезанные TAP/T64/WAV (неверный размер, обрыв расширенного импульса, плохой offset/length, не-PCM WAV) должны возвращать `TapeError` с понятным текстом, а не паникать: тесты Tasks 1–3.
- Тишина/постоянка WAV и валидные 8-битные/стерео WAV: отсутствие сигнала — ошибка, стерео сводится в моно, длительности сохраняются: тест Task 2.
- Турбоимпульсы (нестандартные длительности вроде 96–112 тактов) и дробный перевод WAV в такты не должны округляться поштучно или сдвигаться: тесты Tasks 1, 2, 5.
- Выключение мотора, пауза и `reset()` посреди ленты не должны давать ложных фронтов `/FLAG`, терять позицию или оставлять линию низкой: тест Task 5.
- Ошибка чтения `--tape` и отсутствие значения `--tape`: `TapeError::Read` в Task 1, `MissingValue` в Task 7, ручная проверка кода выхода 2 в Task 8.

---

### Task 1: Модуль `tape`, импульсы и TAP

**Files:**
- Create: `crates/c64-core/src/tape/mod.rs`
- Create: `crates/c64-core/src/tape/tap.rs`
- Modify: `crates/c64-core/src/lib.rs` (добавить `pub mod tape;`)
- Test: `crates/c64-core/src/tape/mod.rs`, `crates/c64-core/src/tape/tap.rs`

**Interfaces:**
- Produces:
  - `pub const PAL_CPU_HZ: f64 = 985_248.0;`
  - `pub enum TapeError { Read { path: PathBuf, source: std::io::Error }, UnknownFormat, InvalidTape(String), InvalidTap(String), InvalidT64(String), InvalidWav(String) }` с `Display` (русские сообщения) и `std::error::Error`.
  - `pub struct Tape { pulses: Vec<u32> }` с методами:
    - `pub fn from_file(path: &Path) -> Result<Self, TapeError>`
    - `pub fn from_bytes(bytes: &[u8]) -> Result<Self, TapeError>`
    - `pub fn from_pulses(pulses: Vec<u32>) -> Result<Self, TapeError>`
    - `pub fn pulses(&self) -> &[u32]`
    - `pub fn total_cycles(&self) -> u64`
  - `tap::parse(bytes: &[u8]) -> Result<Tape, TapeError>` (`pub(super)`), `wav::decode`/`t64::decode` подключаются в `Tape::from_bytes` в следующих задачах.
- Семантика `pulses`: задержки в тактах CPU до очередного падения линии; `pulses[0]` — задержка от старта мотора (у всех парсеров 0), `pulses[i]` при `i>0` — полный период между двумя падениями. `from_pulses` отвергает пустой вектор и нули среди `pulses[1..]`.

- [ ] **Step 1: Написать падающие тесты**

В `tape/tap.rs` (`#[cfg(test)] mod tests`) добавьте тесты с вспомогательной функцией, собирающей 20-байтный заголовок TAP (`C64-TAPE-RAW`, версия, 3 нуля, размер LE, данные):

```rust
#[test]
fn tap_v1_expands_standard_and_overflow_pulses() {
    let tap = make_tap(1, &[0x30, 0x00, 0x34, 0x12, 0x00]);
    let tape = Tape::from_bytes(&tap).unwrap();
    assert_eq!(tape.pulses(), &[0, 384, 0x1234]);
}

#[test]
fn tap_v0_zero_is_256_units() {
    let tap = make_tap(0, &[0x30, 0x00, 0x42]);
    let tape = Tape::from_bytes(&tap).unwrap();
    assert_eq!(tape.pulses(), &[0, 384, 2048, 528]);
}

#[test]
fn tap_preserves_turbo_pulses_exactly() {
    let tap = make_tap(1, &[13, 12, 14]);
    let tape = Tape::from_bytes(&tap).unwrap();
    assert_eq!(tape.pulses(), &[0, 104, 96, 112]);
}

#[test]
fn rejects_bad_tap_and_unknown_format() {
    assert!(matches!(Tape::from_bytes(b"NOPE").unwrap_err(), TapeError::UnknownFormat));
    let mut bad_size = make_tap(1, &[0x30, 0x42]);
    bad_size[16..20].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(Tape::from_bytes(&bad_size).unwrap_err(), TapeError::InvalidTap(_)));
    let mut v2 = make_tap(1, &[0x30]);
    v2[12] = 2;
    assert!(matches!(Tape::from_bytes(&v2).unwrap_err(), TapeError::InvalidTap(_)));
    let truncated = make_tap(1, &[0x30, 0x00, 0x01]);
    assert!(matches!(Tape::from_bytes(&truncated).unwrap_err(), TapeError::InvalidTap(_)));
    let missing = Tape::from_file(Path::new("/nonexistent/tape.tap")).unwrap_err();
    assert!(matches!(missing, TapeError::Read { .. }));
}
```

И в `tape/mod.rs`:

```rust
#[test]
fn from_pulses_validates_intervals_and_sums_total() {
    assert!(Tape::from_pulses(vec![]).is_err());
    assert!(Tape::from_pulses(vec![0, 10, 0]).is_err());
    let tape = Tape::from_pulses(vec![0, 10, 20]).unwrap();
    assert_eq!(tape.total_cycles(), 30);
}
```

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core tape:: -- --nocapture`
Expected: ошибка компиляции — модуля/API ещё нет.

- [ ] **Step 3: Реализовать `Tape`, `TapeError`, определение формата и `tap::parse`**

- Заголовок TAP — 20 байт: сигнатура `0..12`, версия `12`, резерв `13..16`, размер LE `16..20`; требовать `version` 0/1 и чтобы размер совпадал с длиной данных после заголовка.
- В v0 байт `0x00` даёт `256 * 8 = 2048` тактов; в v1 после `0x00` читать 3 байта little-endian как точное число тактов; обрыв — `InvalidTap`; нулевой импульс — `InvalidTap`.
- `tap::parse` возвращает `Tape::from_pulses` с ведущим `0`, затем всеми байтами/overflow как периодами.
- В `Tape::from_bytes` определять TAP по префиксу `C64-TAPE-RAW`; на этом шаге остальные сигнатуры возвращают `UnknownFormat` (ветки WAV по `RIFF`/`WAVE` и T64 по первым 32 байтам добавляются в задачах 2 и 3). `from_file` читает файл и оборачивает ошибку в `TapeError::Read`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core tape::`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/lib.rs crates/c64-core/src/tape/mod.rs crates/c64-core/src/tape/tap.rs
git commit -m "feat(tape): add pulse model and TAP parser"
```

---

### Task 2: Декодер WAV

**Files:**
- Create: `crates/c64-core/src/tape/wav.rs`
- Modify: `crates/c64-core/src/tape/mod.rs` (вызов `wav::decode`, `mod wav;`)
- Test: `crates/c64-core/src/tape/wav.rs`

**Interfaces:**
- Consumes: `Tape::from_pulses`, `TapeError`, `PAL_CPU_HZ`.
- Produces: `pub(super) fn decode(bytes: &[u8]) -> Result<Tape, TapeError>`.

- [ ] **Step 1: Написать падающие тесты**

В `wav.rs` тесты с локальными хелперами: `make_wav(tag, channels, rate, bits, samples)` собирает RIFF/WAVE; `square_wave(periods: &[u32], rate: u32) -> Vec<f32>` рисует меандр с падениями в моменты `0, p0, p0+p1, ...` (включая финальное падение в конце суммы периодов и короткий низкий хвост), чтобы между падениями были ровно `periods[0], periods[1], ...`.

```rust
#[test]
fn decodes_mono_16bit_square_wave() {
    let periods = [384u32, 528, 688, 384];
    let wav = wav_from_f32(1, 44_100, 16, &square_wave(&periods, 44_100));
    let tape = Tape::from_bytes(&wav).unwrap();
    assert_eq!(tape.pulses().len(), periods.len() + 1);
    assert_eq!(tape.pulses()[0], 0);
    for (got, expected) in tape.pulses()[1..].iter().zip(periods) {
        assert!((*got as i64 - expected as i64).abs() <= 30, "{got} vs {expected}");
    }
}

#[test]
fn decodes_stereo_8bit_turbo_pulses() {
    let periods = [104u32, 96, 112];
    let wav = wav_from_f32(2, 96_000, 8, &square_wave(&periods, 96_000));
    let tape = Tape::from_bytes(&wav).unwrap();
    assert_eq!(tape.pulses().len(), 4);
    for (got, expected) in tape.pulses()[1..].iter().zip(periods) {
        assert!((*got as i64 - expected as i64).abs() <= 15, "{got} vs {expected}");
    }
}

#[test]
fn trims_silence_and_rejects_flat_or_bad_wav() {
    let mut samples = vec![0.0; 500];
    samples.extend(square_wave(&[384, 528], 44_100));
    samples.extend(vec![0.0; 700]);
    let tape = Tape::from_bytes(&wav_from_f32(1, 44_100, 16, &samples)).unwrap();
    assert_eq!(tape.pulses()[0], 0);
    assert_eq!(tape.pulses().len(), 3);
    let flat = wav_from_f32(1, 44_100, 16, &vec![0.0; 1000]);
    assert!(matches!(Tape::from_bytes(&flat).unwrap_err(), TapeError::InvalidWav(_)));
    let float_tag = make_wav(3, 1, 44_100, 32, &[0u8; 16]);
    assert!(matches!(Tape::from_bytes(&float_tag).unwrap_err(), TapeError::InvalidWav(_)));
    assert!(matches!(Tape::from_bytes(b"RIFF\x04\x00\x00\x00WAVE").unwrap_err(), TapeError::InvalidWav(_)));
}
```

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core tape::wav -- --nocapture`
Expected: ошибка компиляции (`wav::decode`/модуль отсутствуют).

- [ ] **Step 3: Реализовать разбор RIFF/WAVE и декодер**

- Проверить `RIFF`/`WAVE`, пройти чанки (8-байтный заголовок id+size, пропускать неизвестные, учитывать padding до чётного размера), найти `fmt ` и `data`; проверить границы.
- `fmt `: PCM tag 1, channels 1 или 2, bits 8 или 16, `sample_rate > 0`, корректный `block_align`; иначе `InvalidWav`.
- Свести стерео в моно средним; 8 бит преобразовать `(byte as f32 - 128.0) / 128.0`, 16 бит `i16 / 32768.0`; вычесть среднее (DC), найти `amplitude = max |sample|`; ноль — `InvalidWav("нет сигнала")`.
- Гистерезис: пороги `±0.25 * amplitude`; состояние «высоко» при `sample > +порог`, «низко» при `sample < -порог`; при переходе из высоко в низко искать пересечение нуля линейной интерполяцией между предыдущим и текущим отсчётом и запоминать время фронта в долях отсчёта. Требовать минимум 2 падения; иначе `InvalidWav`.
- Игнорировать время до первого падения; интервалы между соседними падениями перевести в такты: `delta_samples * PAL_CPU_HZ / sample_rate as f64`, копить в `f64` и округлять абсолютные накопленные такты, чтобы разности не дрейфовали; вернуть `Tape::from_pulses([0, интервалы...])`, отклоняя нулевой интервал через `TapeError::InvalidWav`.
- `Tape::from_bytes` направляет `RIFF`/`WAVE` в `wav::decode`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core tape::wav`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/tape/wav.rs crates/c64-core/src/tape/mod.rs
git commit -m "feat(tape): decode PCM WAV into tape pulses"
```

---

### Task 3: T64 и сборка стандартной записи CBM

**Files:**
- Create: `crates/c64-core/src/tape/t64.rs`
- Modify: `crates/c64-core/src/tape/mod.rs` (вызов `t64::decode`, `mod t64;`)
- Test: `crates/c64-core/src/tape/t64.rs`

**Interfaces:**
- Consumes: `Tape`, `TapeError`.
- Produces: `pub(super) fn decode(bytes: &[u8]) -> Result<Tape, TapeError>`; внутри `struct T64Entry { name: [u8; 16], start: u16, end: u16, data: Vec<u8> }`, `fn parse_entries(bytes: &[u8]) -> Result<Vec<T64Entry>, TapeError>`, `fn synthesize(entries: &[T64Entry]) -> Result<Tape, TapeError>`.
- Константы кодирования в `t64.rs`: `SHORT = 384`, `MEDIUM = 528`, `LONG = 688`, `HEADER_PILOT = 0x6A00` коротких импульсов, `DATA_PILOT = 0x1A00`, `REPEAT_PILOT = 0x4F`, `TRAILER = 0x4E` коротких импульсов в конце.

- [ ] **Step 1: Написать падающие тесты**

В `t64.rs` тесты с хелперами `make_t64(entries: &[(name, start, data)])` (64-байтный заголовок: сигнатура `C64 tape image file` + нули до 32, версия `[0, 1]`, max/used u16 LE в `34..38`, записи с 64 по 32 байта: `[0]=1`, `[1]=0x82`, start LE `2..4`, end LE `4..6`, offset LE `8..12`, имя `16..32`, данные после каталога) и декодером байтов из `pulses()[1..]` по парам S/M/L.

```rust
#[test]
fn parses_single_prg_entry() {
    let bytes = make_t64(&[(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44])]);
    let entries = parse_entries(&bytes).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, *b"TEST            ");
    assert_eq!((entries[0].start, entries[0].end), (0xC000, 0xC003));
    assert_eq!(entries[0].data, vec![0x42, 0x43, 0x44]);
}

#[test]
fn rejects_bad_t64_entries() {
    let mut bad_type = make_t64(&[(b"TEST            ", 0xC000, &[1])]);
    bad_type[64] = 3;
    assert!(matches!(Tape::from_bytes(&bad_type).unwrap_err(), TapeError::InvalidT64(_)));
    let mut bad_bounds = make_t64(&[(b"TEST            ", 0xC000, &[1, 2])]);
    bad_bounds[72..76].copy_from_slice(&9999u32.to_le_bytes());
    assert!(matches!(Tape::from_bytes(&bad_bounds).unwrap_err(), TapeError::InvalidT64(_)));
    assert!(matches!(Tape::from_bytes(b"C64 tape image file").unwrap_err(), TapeError::InvalidT64(_)));
}

#[test]
fn synthesizes_kernal_blocks_with_both_copies() {
    let bytes = make_t64(&[(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44])]);
    let tape = Tape::from_bytes(&bytes).unwrap();
    let periods = &tape.pulses()[1..];
    assert_eq!(tape.pulses()[0], 0);
    assert!(periods[..HEADER_PILOT as usize].iter().all(|&p| p == SHORT));
    let mut rest = &periods[HEADER_PILOT as usize..];
    let (countdown, payload, checksum) = decode_block_after_pilot(&mut rest);
    assert_eq!(countdown, vec![0x89, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81]);
    assert_eq!(payload.len(), 192);
    assert_eq!(payload[0], 3);
    assert_eq!(&payload[1..5], &[0x00, 0xC0, 0x03, 0xC0]);
    assert_eq!(&payload[5..21], b"TEST            ");
    assert!(payload[21..].iter().all(|&b| b == 0x20));
    assert_eq!(checksum, payload.iter().fold(0u8, |a, b| a ^ b));
}
```

Хелпер `decode_block_after_pilot` должен читать 9 байт, затем 192 байта заголовка, затем checksum и проверять маркер конца; второй тест/продолжение проверяет повторный заголовок с countdown `$09..$01`, блок данных с 3 байтами и checksum, и повтор данных; после финального трейлера коротких импульсов убедиться, что лишних байтов нет.

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core tape::t64 -- --nocapture`
Expected: ошибка компиляции/`InvalidT64`.

- [ ] **Step 3: Реализовать парсер T64 и синтезатор импульсов**

- Заголовок: 64 байта; сигнатура уже проверена детектором, версия/счётчики читать LE из `34..38`; `used <= max`, `64 + used * 32 <= bytes.len()`.
- Запись 32 байта: `[0]==0` пропустить; `[0]==1` и `[1]==0x82` поддерживаются; иное — `InvalidT64("неподдерживаемая запись")`. `start = u16 LE [2..4]`, `end = u16 LE [4..6]`, `offset = u32 LE [8..12]`, имя `[16..32]`; проверить `start <= end`, `offset >= 64`, `offset + (end - start) <= bytes.len()`, иначе `InvalidT64`.
- Синтез: `pulses = [0]` (первое падение при старте), затем для каждого файла в порядке каталога:
  - header payload 192 байта: `[0]=3`, start LE, end LE, имя 16 байт, остальное `0x20`;
  - header блок: пилот `HEADER_PILOT` × SHORT, затем закодировать countdown `$89..$81` (9 байт), payload, XOR checksum, маркер L/S; повторить блок с пилотом `REPEAT_PILOT` и countdown `$09..$01`;
  - data блок: пилот `DATA_PILOT` × SHORT, countdown `$89..$81`, все байты файла, XOR checksum, L/S; повторить с пилотом `REPEAT_PILOT` и countdown `$09..$01`;
  - после последнего блока добавить `TRAILER` × SHORT.
- Кодирование байта: L,M затем для каждого из 8 бит (LSB first) S,M для 0 / M,S для 1, затем parity = `1 ^ bit0 ^ ... ^ bit7` той же парой; checksum тоже кодируется как обычный байт. Проверять, что в итоге нет нулевых периодов.
- `Tape::from_bytes` направляет T64 в `t64::decode`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core tape::t64`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/tape/t64.rs crates/c64-core/src/tape/mod.rs
git commit -m "feat(tape): convert T64 PRG images to CBM tape pulses"
```

---

### Task 4: CIA1 `/FLAG` и порт `$01` 6510

**Files:**
- Modify: `crates/c64-core/src/cia.rs`
- Modify: `crates/c64-core/src/cpu.rs`
- Test: `crates/c64-core/src/cia.rs`, `crates/c64-core/tests/cpu.rs`

**Interfaces:**
- Produces:
  - `Cia::set_flag(&mut self, high: bool)`; поле `flag_high: bool`, при сбросе `true`; падение `true -> false` выставляет `icr_flags |= 0x10`.
  - `Cpu6510::set_port_input(&mut self, input: u8)` (значим бит 4; по сбросу `0x10`), `Cpu6510::port_ddr(&self) -> u8`, `Cpu6510::port_pins(&self) -> u8`; чтение `$0001` возвращает `port_pins()`, существующий `port_value()` по-прежнему возвращает latch `port_data`.

- [ ] **Step 1: Написать падающие тесты**

В `cia.rs` tests:

```rust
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
```

В `crates/c64-core/tests/cpu.rs`:

```rust
#[test]
fn port_sense_input_overrides_bit4_on_read() {
    let mut bus = TestBus::new();
    let mut cpu = Cpu6510::new();
    cpu.set_port_input(0x00); // PLAY нажата: SENSE=0
    // LDA #$37 ; STA $01 ; LDA $01
    bus.load(0x0200, &[0xA9, 0x37, 0x85, 0x01, 0xA5, 0x01]);
    bus.start(&mut cpu, 0x0200);
    for _ in 0..3 {
        run_one(&mut cpu, &mut bus);
    }
    assert_eq!(cpu.a(), 0x27, "банкинг сохраняется, bit4 читается с входа");
    assert_eq!(cpu.port_ddr(), 0x2F);
}
```

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core flag_ -- --nocapture` и `cargo test -p c64-core --test cpu port_sense`
Expected: ошибка компиляции — новых методов нет.

- [ ] **Step 3: Реализовать**

- В `Cia` добавить `flag_high: bool` (в `new` — `true`); в `set_flag` при `self.flag_high && !high` ставить `self.icr_flags |= 0x10`, затем обновлять `flag_high`. `reset` через `Self::new` уже вернёт `true`.
- В `Cpu6510` добавить `port_input: u8`, в `with_port`/`reset` — `0x10`. `port_pins`: `(port_data & port_ddr) | (port_data & !port_ddr & !0x10) | (port_input & !port_ddr & 0x10)`; `read(0x0001)` возвращает `port_pins()`; `port_value()` оставить `port_data`; добавить геттеры `port_ddr()`, `port_pins()`, сеттер `set_port_input()`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core flag_` и `cargo test -p c64-core --test cpu`
Expected: PASS (включая старый `port_latch_intercepts_zero_page_io`).

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/cia.rs crates/c64-core/src/cpu.rs crates/c64-core/tests/cpu.rs
git commit -m "feat(cpu): wire CIA1 FLAG and 6510 cassette port"
```

---

### Task 5: Плеер datasette в `System`

**Files:**
- Modify: `crates/c64-core/src/tape/mod.rs` (`TapeDeck` и его unit-тесты)
- Modify: `crates/c64-core/src/system.rs`
- Test: `crates/c64-core/src/tape/mod.rs`, `crates/c64-core/tests/tape_playback.rs`

**Interfaces:**
- Consumes: `Tape`, `Cia::set_flag`, `Cpu6510::{set_port_input, port_ddr, port_value}`.
- Produces:
  - `pub(crate) struct TapeDeck` с `new(tape: Tape) -> Self`, `tape(&self) -> &Tape`, `tick(&mut self, motor_on: bool) -> bool` (возвращает высокий ли уровень линии), `halt(&mut self)`.
  - `System::{attach_tape(&mut self, tape: Tape), tape(&self) -> Option<&Tape>, tape_motor_on(&self) -> bool}`.
  - Поведение: на первом такте с `motor_on=true` срабатывает фронт `pulses[0]`; следующие фронты — через `pulses[1]`, `pulses[2]`, ...; после фронта линия низкая половину следующего периода и высокие остаток; после последнего фронта — короткий низкий импульс, затем высокий уровень и остановка. Без мотора счётчики не меняются, линия принудительно высокая. `System::tick` в начале каждого такта выставляет CPU SENSE (`0x00`, если лента подключена, иначе `0x10`), вычисляет `motor_on` по DDR/data `$01`, вызывает `deck.tick(motor_on)` и `cia1.set_flag(line_high)`. `attach_tape` начинает с начала и поднимает линию; `reset()` вызывает `deck.halt()`, оставляет ленту подключённой и позицию сохранённой, поднимает линию и SENSE.

- [ ] **Step 1: Написать падающие тесты**

В `tape/mod.rs` (tests) добавить тест `TapeDeck`:

```rust
#[test]
fn deck_emits_edges_on_pulses_and_pauses() {
    let tape = Tape::from_pulses(vec![0, 10, 20]).unwrap();
    let mut deck = TapeDeck::new(tape);
    assert!(deck.tick(false), "без мотора линия высокая");
    let mut falls = Vec::new();
    let mut high = deck.tick(true);
    if !high { falls.push(0); }
    for cycle in 1..=40 {
        let next = deck.tick(true);
        if high && !next { falls.push(cycle); }
        high = next;
    }
    assert_eq!(falls, vec![0, 10, 30]);
    assert!(deck.tick(false));
    assert!(deck.tick(true), "после конца ленты линия остаётся высокой");
}
```

В `crates/c64-core/tests/tape_playback.rs` с `dummy_roms()` (нулевые `Roms`, `dos1541: None`):

```rust
#[test]
fn system_wires_sense_motor_and_flag() {
    let mut system = System::new(dummy_roms());
    assert!(system.tape().is_none());
    system.attach_tape(Tape::from_pulses(vec![0, 100, 100]).unwrap());
    // LDA $01 ; STA $0200 ; LDA #$17 ; STA $01 ; JMP $020A
    system.load_program(0x0200, &[0xAD, 0x01, 0x00, 0x8D, 0x00, 0x02,
                                   0xA9, 0x17, 0x85, 0x01, 0x4C, 0x0A, 0x02]).unwrap();
    system.run_cycles(30);
    assert_eq!(system.ram()[0x0200] & 0x10, 0, "PLAY/SENSE тянет bit4 в 0");
    assert!(system.tape_motor_on());
    assert_ne!(system.cia1().debug_state().icr_flags & 0x10, 0);
    system.reset();
    assert!(system.tape().is_some());
    assert!(!system.tape_motor_on());
    assert_eq!(system.cia1().debug_state().icr_flags & 0x10, 0);
}

#[test]
fn no_tape_keeps_sense_high_and_motor_off() {
    let mut system = System::new(dummy_roms());
    system.load_program(0x0200, &[0xAD, 0x01, 0x00, 0x8D, 0x00, 0x02,
                                   0xA9, 0x17, 0x85, 0x01, 0x4C, 0x0A, 0x02]).unwrap();
    system.run_cycles(30);
    assert_ne!(system.ram()[0x0200] & 0x10, 0);
    assert!(!system.tape_motor_on());
}
```

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core deck_ -- --nocapture` и `cargo test -p c64-core --test tape_playback`
Expected: ошибка компиляции — `TapeDeck`/методов `System` нет.

- [ ] **Step 3: Реализовать `TapeDeck` и интеграцию в `System`**

- Реализовать `TapeDeck` с состоянием `next_edge: usize`, `wait: u32` (тактов до следующего падения), `low_left: u32`, `line_high: bool`, `done: bool`; в `new` `wait=pulses[0]`, `line_high=true`. В `tick(false)`: `low_left=0; line_high=true; return true` без изменения `wait`/`next_edge`/`done`. В `tick(true)`: уменьшить `wait`/`low_left` (если >0), поднять линию при `low_left==0`; когда `wait==0` и не `done` — опустить линию, увеличить `next_edge`; если есть следующий импульс, `wait=pulses[next_edge]`, `low_left=max(1, wait/2)`, иначе `done=true`, `low_left=1` и потом линия поднимется на следующем такте. `halt` не трогает позицию/счётчики, только поднимает линию и `low_left=0`.
- В `System` добавить поле `tape: Option<TapeDeck>`, инициализировать `None`; в `tick` в самом начале синхронизировать SENSE и вызвать `deck.tick(motor_on)` + `cia1.set_flag(line)`; в `reset` после `cpu.reset` вызвать `deck.halt()`, `cia1.set_flag(true)`, повторно выставить SENSE через `cpu.set_port_input`. `tape_motor_on` = лента есть && DDR bit5 выход && latch bit5 == 0. `attach_tape` создаёт `TapeDeck::new` и `cia1.set_flag(true)`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core deck_` и `cargo test -p c64-core --test tape_playback`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/tape/mod.rs crates/c64-core/src/system.rs crates/c64-core/tests/tape_playback.rs
git commit -m "feat(system): play tape pulses through datasette and CIA1 FLAG"
```

---

### Task 6: Интеграция с настоящим KERNAL (T64, TAP, WAV)

**Files:**
- Create: `crates/c64-core/tests/tape_load.rs`

**Interfaces:**
- Consumes: `Tape::from_bytes`, `Tape::pulses`, `System::attach_tape`, существующие `Roms`, `Key`, `System::keyboard_mut`.
- Helper-ы теста: `build_t64(name, start, data)`, `tap_from_tape(&Tape)`, `wav_from_tape(&Tape)`, `type_load_test(system)`, `wait_loaded(system) -> bool`.

- [ ] **Step 1: Написать падающие тесты**

Собрать `crates/c64-core/tests/tape_load.rs` по образцу `disk_load.rs`/`keyboard_basic.rs`:

- ROM из `../../roms` (как в других тестах).
- `build_t64`: 64-байтный заголовок T64 (`C64 tape image file` + нули, версия `[0,1]`, max=used=1, запись на 64: `[0]=1`, `[1]=0x82`, start/end LE, offset 96 LE, имя 16 байт, данные с 96).
- `tap_from_tape`: для каждого `tape.pulses()[1..]` проверить `p % 8 == 0 && p / 8 <= 255`, сформировать 20-байтный TAP v1: `C64-TAPE-RAW`, версия 1, 3 нуля, длина LE, байты `p/8`.
- `wav_from_tape`: 16-bit PCM mono, sample rate 96 000; нарисовать меандр по `tape.pulses()[1..]`: линия низкая первую половину каждого периода и высокая вторую, в конце добавить финальное падение и низкий хвост, амплитуда ±12000; записать RIFF/WAVE.
- `type_load_test`: напечатать `LOAD"TEST",1` + Return (`L,O,A,D`, Shift+`2` = `"`, `T,E,S,T`, Shift+`2`, `,`, `1`, Return), как в `disk_load.rs`.
- `wait_loaded`: крутить `run_frame` до 2000 кадров, пока `ram[0xC000..0xC003] == [0x42,0x43,0x44]`, вернуть успех.

Тесты:

```rust
#[test]
fn kernal_loads_t64_program_from_tape() {
    let t64 = build_t64(b"TEST            ", 0xC000, &[0x42, 0x43, 0x44]);
    let mut system = System::new(load_roms());
    system.attach_tape(Tape::from_bytes(&t64).unwrap());
    for _ in 0..250 { system.run_frame(); }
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
    for _ in 0..250 { system.run_frame(); }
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
    for _ in 0..250 { system.run_frame(); }
    type_load_test(&mut system);
    assert!(wait_loaded(&mut system), "WAV не загрузился");
}
```

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-core --test tape_load -- --nocapture`
Expected: FAIL — программы отсутствуют/лента не подключена (после Tasks 1–5 компиляция должна быть, падение на `assert!(wait_loaded)`).

- [ ] **Step 3: Добиться прохождения интеграции**

- Если KERNAL не находит блок, сверить длительности/пилоты/порядок байт с форматом из Task 3 (header 192 байта, data — все байты программы, checksum XOR payload, L/S маркер, обе копии, countdown `$89..$81`/`$09..$01`); исправлять синтезатор/плеер, не тест и не ROM.
- Проверить, что после `LOAD"TEST",1` KERNAL печатает `FOUND TEST`, `LOADING` и `READY.` без `?LOAD ERROR` (можно временно вывести экран при отладке).

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core --test tape_load`
Expected: PASS; все три формата загружают байты в `$C000`.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/tests/tape_load.rs
git commit -m "test(tape): load T64 TAP and WAV through KERNAL"
```

---

### Task 7: CLI `--tape` и warp при моторе ленты

**Files:**
- Modify: `crates/c64-app/src/cli.rs`
- Modify: `crates/c64-app/src/main.rs`
- Modify: `crates/c64-app/src/window.rs`
- Modify: `crates/c64-app/src/headless.rs` (три литерала `CliConfig` в тестах)
- Test: `crates/c64-app/src/cli.rs`, `crates/c64-app/src/window.rs`

**Interfaces:**
- Produces: `CliConfig.tape: Option<PathBuf>`; `fn any_motor_active(drive_motor: bool, tape_motor: bool) -> bool` (для теста warp).
- Consumes: `Tape::from_file`, `System::{attach_tape, tape_motor_on}`.

- [ ] **Step 1: Написать падающие тесты**

В `cli.rs`: в `defaults_...` добавить `assert_eq!(cfg.tape, None);`, добавить:

```rust
#[test]
fn tape_path_is_parsed() {
    let cfg = parse_args([String::from("--tape"), String::from("game.tap")]).unwrap();
    assert_eq!(cfg.tape, Some(PathBuf::from("game.tap")));
}

#[test]
fn missing_value_for_tape_is_an_error() {
    let err = parse_args([String::from("--tape")]).unwrap_err();
    assert_eq!(err, CliError::MissingValue("--tape".into()));
}
```

В `window.rs`:

```rust
#[test]
fn any_motor_active_includes_tape() {
    assert!(any_motor_active(true, false));
    assert!(any_motor_active(false, true));
    assert!(any_motor_active(true, true));
    assert!(!any_motor_active(false, false));
}
```

В `headless.rs` в три `CliConfig`-литерала добавить `tape: None,`.

- [ ] **Step 2: Запустить тесты и убедиться, что они падают**

Run: `cargo test -p c64-app cli -- --nocapture`
Expected: ошибка компиляции (`tape`/`any_motor_active` отсутствуют).

- [ ] **Step 3: Реализовать**

- `CliConfig`: `pub tape: Option<PathBuf>`, default `None`; arm `"--tape" => { ... config.tape = Some(PathBuf::from(value)); }` с `MissingValue("--tape")`. `--tape` не конфликтует с `--disk`/`--cart`.
- `main.rs`: в usage добавить `[--tape FILE]`; после `system.sid_mut().set_model(...)` (до дисков) загрузить:
  ```rust
  if let Some(path) = &config.tape {
      let tape = match c64_core::tape::Tape::from_file(path) {
          Ok(tape) => tape,
          Err(error) => {
              eprintln!("лента: {error}");
              return ExitCode::from(2);
          }
      };
      system.attach_tape(tape);
  }
  ```
- `window.rs`: добавить `fn any_motor_active(drive_motor: bool, tape_motor: bool) -> bool { drive_motor || tape_motor }` и в `about_to_wait` заменить вычисление `motor` на `any_motor_active(self.system.drive().is_some_and(|drive| drive.motor()), self.system.tape_motor_on())`; остальной warp/`--no-warp`/звук не менять.
- `headless.rs`: добавить `tape: None` в три тестовых литерала.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-app`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-app/src/cli.rs crates/c64-app/src/main.rs crates/c64-app/src/window.rs crates/c64-app/src/headless.rs
git commit -m "feat(app): add --tape and warp while tape motor runs"
```

---

### Task 8: Документация и приёмка на игре с ленты и WAV

**Files:**
- Modify: `README.md`
- Modify: `games/README.md`

**Interfaces:**
- Consumes: CLI `--tape`, форматы и ограничения из спецификации.
- Produces: документация и подтверждённый прогон; временные файлы проб и скачанные образы не коммитятся.

- [ ] **Step 1: Обновить документацию**

- В `README.md` добавить раздел `## Лента`: пример
  `cargo run --release -p c64-app -- --roms roms --tape games/WIZBALL.T64`,
  команды в окне `LOAD"*",1` и `RUN`, поддерживаемые форматы (TAP v0/v1, T64 с PRG, WAV PCM 8/16 бит моно/стерео), что WAV — только источник импульсов, турбозагрузчики работают с TAP/WAV, T64 собирается в стандартную запись KERNAL и потому грузится медленнее, автоматический warp при моторе ленты и `--no-warp` для диска и ленты, запись на ленту не поддерживается. Добавить `--tape FILE` в описание запуска/usage.
- В `games/README.md` обновить строку Wizball: `WIZBALL.T64` теперь грузится через `--tape`; заменить фразу «эмулятор её не грузит» на пример запуска `--tape games/WIZBALL.T64` и `LOAD"*",1` / `RUN`. Примеры для остальных игр не трогать.

- [ ] **Step 2: Прогнать полный набор тестов**

Run: `cargo test --locked`
Expected: PASS (нужны ROM в `roms/`; новые тесты `tape_*` и `tape_load` зелёные).

- [ ] **Step 3: Проверить обработку ошибок CLI**

Run:
```bash
cargo run -p c64-app -- --roms roms --tape /tmp/no-such-tape.tap --headless --frames 1
```
Expected: сообщение с префиксом `лента:` и код выхода 2 (без паники и без открытия окна); `echo $?` → `2`.

- [ ] **Step 4: Приёмка WIZBALL.T64**

Создать временный (не коммитить, удалить после) ignored-тест `crates/c64-core/tests/tape_probe.rs` по образцу `crates/c64-core/tests/game_probe.rs`: читает `TAPE_FILE` из env, `Tape::from_file`, `System::attach_tape`, 250 кадров до READY, печатает/набирает `LOAD"*",1` + Return, ждёт до 60000 кадров до `READY.` после загрузки (печатать прогресс экрана каждые 5000 кадров), сохраняет `/tmp/tape_probe.ppm`, затем набирает `RUN` + Return, ждёт 1500–3000 кадров, сохраняет `/tmp/tape_title.ppm` и печатает экран.

Run:
```bash
TAPE_FILE="$PWD/games/WIZBALL.T64" cargo test --release -p c64-core --test tape_probe -- --ignored --nocapture
```
Expected: `LOAD` завершается без `?LOAD ERROR`, после `RUN` на `/tmp/tape_title.ppm` титульный экран Wizball (не READY/пустой экран), процесс не зависает. Зафиксировать число кадров загрузки в отчёте.

- [ ] **Step 5: Приёмка турбозагрузчика на свободной TAP-игре из интернета**

Скачать свободно распространяемую TAP-игру с турбозагрузчиком (основной кандидат — Storm Chase, Richard of TND, `richard-tnd.itch.io/stormchase`, в описании заявлен турбо-загрузчик Martin Piper; при недоступности скачивания взять другой свободный TAP с The New Dimension/itch.io) в `games/` (каталог игнорируется git) или `/tmp`, не коммитить. Прогнать тот же временный `tape_probe` с `TAPE_FILE=<путь>.tap`; команду загрузки взять с экрана/инструкции релиза (обычно `LOAD"",1` или `LOAD"*",1` + Return, затем `RUN`). Убедиться, что полосатый экран турбозагрузчика/титул появляется и загрузка заметно быстрее штатной (турбо-импульсы не сглаживаются), сохранить скриншот и записать результат.

- [ ] **Step 6: Проверить WAV-путь и GUI-условия**

- WAV end-to-end уже покрыт `kernal_loads_wav_program_from_tape` (Task 6); при желании дополнительно сконвертировать короткий TAP/T64 во временный WAV вне репозитория (Python `wave` + генератор меандра) и прогнать через `tape_probe`, убедиться в том же результате.
- Ручная GUI-проверка (если доступен экран): `cargo run --release -p c64-app -- --roms roms --tape <образ>`: при моторе ленты экран ускоряется, после загрузки возвращается 50 fps и звук, Esc работает; с `--no-warp` загрузка идёт в реальном времени. Записать результат.

- [ ] **Step 7: Убрать временные файлы и закоммитить документацию**

```bash
rm -f crates/c64-core/tests/tape_probe.rs
git status --short   # не должно быть скачанных образов/WAV/временных тестов
git add README.md games/README.md
git commit -m "docs: document tape loading with TAP T64 and WAV"
```
