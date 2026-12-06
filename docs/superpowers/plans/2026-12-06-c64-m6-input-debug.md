# M6: Джойстик и инструменты отладки — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Добавить джойстики через CIA1, режим джойстика с клавиатуры, дампы памяти/регистров/трассировки, точки останова, пошаговый монитор и подтвердить устойчивые 50 fps в release-сборке.

**Architecture:** `Joystick` хранит активные низкие биты двух портов; `System` каждый такт смешивает их с клавиатурной матрицей в `CIA1 PA/PB`. Debug-API `System` отдаёт регистры, кольцевую трассировку CPU, точки останова PC/растр и пошаговое выполнение. `c64-app` получает режим джойстика по F12, headless-дампы `--dump-dir`, трассировку `--trace` и интерактивный `--monitor`.

**Tech Stack:** Rust 2021, `c64-core` без зависимостей, `c64-app` без новых крейтов.

**Spec:** `docs/superpowers/specs/2026-12-05-c64-emulator-design.md` (разделы 8.8, 8.12, 9).

## Global Constraints

- `c64-core` не получает внешних зависимостей; `#![forbid(unsafe_code)]` сохраняется.
- Комментарии и документация — по-русски, идентификаторы — по-английски.
- Джойстики — только клавиатура; геймпад остаётся опцией позже.
- Debug-инструменты не должны менять поведение машины, когда выключены.
- Лицензия MIT.
- Каждый коммит оставляет `cargo test` зелёным.

## Review Focus

- **Активные низкие линии джойстика:** idle = `0xFF`; несколько кнопок одновременно; порт 2 на PA, порт 1 на PB; клавиатурный скан не ломается при отпущенном джойстике. Тесты Task 1.
- **F12-режим:** переключение не оставляет зажатых клавиш/джойстика; в обычном режиме BASIC печатается как раньше. Тесты Task 2.
- **Точки останова и шаг:** jammed CPU и недостижимый breakpoint завершаются по лимиту, а не зависают. Тесты Task 3.
- **Дампы:** `ram.bin` ровно 64 КБ, `regs.txt` содержит PC/циклы, `trace.txt` ограничен запрошенной ёмкостью. Тесты Task 4.
- **Монитор:** неверная команда/адрес даёт сообщение и не роняет процесс; `q` выходит. Тесты Task 5.
- **50 fps:** release-прогон 1000 кадров заметно быстрее реального времени; окно не теряет кадры из-за отладочных аллокаций. Ручная проверка Task 6.

---

### Task 1: Ядро джойстика и CIA1

**Files:**
- Create: `crates/c64-core/src/joystick.rs`
- Modify: `crates/c64-core/src/lib.rs`, `crates/c64-core/src/system.rs`
- Test: unit-тесты в `joystick.rs`, `tests/system.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickPort { One, Two }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickButton { Up, Down, Left, Right, Fire }

pub struct Joystick { /* два активных низких байта */ }

impl Joystick {
    pub fn new() -> Self;
    pub fn reset(&mut self);
    pub fn set(&mut self, port: JoystickPort, button: JoystickButton, pressed: bool);
    pub fn state(&self, port: JoystickPort) -> u8;
}

impl System {
    pub fn joystick(&self) -> &Joystick;
    pub fn joystick_mut(&mut self) -> &mut Joystick;
}
```

- [ ] **Step 1: Написать падающие тесты**

В `joystick.rs`:
```rust
#[test]
fn idle_is_active_low_ff() {
    let joystick = Joystick::new();
    assert_eq!(joystick.state(JoystickPort::One), 0xFF);
    assert_eq!(joystick.state(JoystickPort::Two), 0xFF);
}

#[test]
fn buttons_clear_their_bits_and_combine() {
    let mut joystick = Joystick::new();
    joystick.set(JoystickPort::Two, JoystickButton::Up, true);
    joystick.set(JoystickPort::Two, JoystickButton::Left, true);
    joystick.set(JoystickPort::Two, JoystickButton::Fire, true);
    assert_eq!(joystick.state(JoystickPort::Two), 0b1110_1010);

    joystick.set(JoystickPort::Two, JoystickButton::Up, false);
    assert_eq!(joystick.state(JoystickPort::Two), 0b1110_1011);
    assert_eq!(joystick.state(JoystickPort::One), 0xFF);
}

#[test]
fn reset_releases_all_buttons() {
    let mut joystick = Joystick::new();
    joystick.set(JoystickPort::One, JoystickButton::Down, true);
    joystick.reset();
    assert_eq!(joystick.state(JoystickPort::One), 0xFF);
}
```
В `tests/system.rs`:
```rust
#[test]
fn joystick_two_appears_on_cia1_port_a() {
    let mut system = System::new(fake_roms());
    system.joystick_mut().set(JoystickPort::Two, JoystickButton::Up, true);
    system.cia1_mut().write(0x02, 0x00); // DDRA: входы
    system.tick();
    assert_eq!(system.cia1().port_a() & 0x01, 0);
    assert_eq!(system.cia1().port_a() & 0x02, 0x02);
}

#[test]
fn joystick_one_appears_on_cia1_port_b() {
    let mut system = System::new(fake_roms());
    system.joystick_mut().set(JoystickPort::One, JoystickButton::Fire, true);
    system.cia1_mut().write(0x03, 0x00); // DDRB: входы
    system.tick();
    assert_eq!(system.cia1().port_b() & 0x10, 0);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core joystick system`
Expected: FAIL — нет `Joystick`, полей и методов.

- [ ] **Step 3: Реализовать `joystick.rs`**

- Биты: Up=0, Down=1, Left=2, Right=3, Fire=4; `0` = нажато.
- `set` очищает/ставит бит; `reset` возвращает оба порта в `0xFF`.
- `System` владеет `Joystick`, `reset` сбрасывает его.
- В `System::tick` перед `cia1.tick()`:
```rust
self.cia1.set_input_a(self.joystick.state(JoystickPort::Two));
self.cia1.set_input_b(
    self.keyboard.rows(selected) & self.joystick.state(JoystickPort::One),
);
```
- `selected` уже вычисляется для клавиатуры; не менять логику колонок.
- Добавить `pub mod joystick;` в `lib.rs`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core joystick system`
Expected: PASS.

- [ ] **Step 5: Проверить клавиатуру**

Run: `cargo test -p c64-core --test keyboard --test keyboard_basic`
Expected: PASS; джойстик в покое не мешает скану.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-core/src/joystick.rs crates/c64-core/src/lib.rs crates/c64-core/src/system.rs crates/c64-core/tests/system.rs
git commit -m "feat(input): joystick state through CIA1"
```

---

### Task 2: Режим джойстика в приложении

**Files:**
- Modify: `crates/c64-app/src/input.rs`, `crates/c64-app/src/window.rs`
- Test: unit-тесты в `input.rs`

**Interfaces:**
- Consumes: `JoystickPort`, `JoystickButton`, `System::joystick_mut`.
- Produces:
```rust
pub fn joystick_button(code: KeyCode) -> Option<(JoystickPort, JoystickButton)>;
impl KeyTracker {
    pub fn release_all(&mut self, keyboard: &mut Keyboard);
}
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn joystick_mapping_covers_both_ports() {
    assert_eq!(
        joystick_button(KeyCode::ArrowUp),
        Some((JoystickPort::Two, JoystickButton::Up))
    );
    assert_eq!(
        joystick_button(KeyCode::Space),
        Some((JoystickPort::Two, JoystickButton::Fire))
    );
    assert_eq!(
        joystick_button(KeyCode::KeyW),
        Some((JoystickPort::One, JoystickButton::Up))
    );
    assert_eq!(
        joystick_button(KeyCode::Tab),
        Some((JoystickPort::One, JoystickButton::Fire))
    );
    assert_eq!(joystick_button(KeyCode::KeyQ), None);
}

#[test]
fn release_all_clears_held_keys() {
    let mut tracker = KeyTracker::new();
    let mut keyboard = Keyboard::new();
    tracker.press(KeyCode::KeyA, false, &mut keyboard);
    tracker.release_all(&mut keyboard);
    assert_eq!(keyboard.rows(0xFF), 0xFF);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-app input`
Expected: FAIL — нет `joystick_button`, `release_all`.

- [ ] **Step 3: Реализовать маппинг и переключение**

- `joystick_button`: порт 2 — стрелки + Space (fire); порт 1 — W/A/S/D + Tab (fire).
- `KeyTracker::release_all`: пройти по `held`, снять все клавиши, очистить `held`/`counts`.
- `window.rs`:
  - поле `joystick_mode: bool` (по умолчанию `false`);
  - на нажатие F12: переключить режим, вызвать `tracker.release_all(...)`, `system.joystick_mut().reset()`, не передавать F12 в клавиатуру;
  - если режим включён и `joystick_button(code)` вернул пару — `system.joystick_mut().set(port, button, pressed)`, клавиатурный маппинг для этой клавиши не применять;
  - иначе — прежний `KeyTracker`.
- README: F12 — режим джойстика; порт 2 — стрелки + Space, порт 1 — WASD + Tab; в обычном режиме стрелки остаются курсором C64.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-app input`
Expected: PASS.

- [ ] **Step 5: Ручная проверка**

Run: `cargo run -p c64-app -- --roms roms --demo-cart`
Expected: F12 включает режим; в headless/core тестах джойстик читается через CIA1; обычный ввод не сломан.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-app/src/input.rs crates/c64-app/src/window.rs README.md
git commit -m "feat(input): keyboard joystick mode"
```

---

### Task 3: Debug-API System

**Files:**
- Modify: `crates/c64-core/src/system.rs`
- Test: `tests/debug.rs` (новый), unit-тесты в `system.rs`

**Interfaces:**
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuRegisters {
    pub a: u8, pub x: u8, pub y: u8, pub sp: u8, pub p: u8,
    pub pc: u16, pub cycles: u64, pub instructions: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakReason {
    Pc(u16),
    Raster(u16),
    CycleLimit,
}

impl System {
    pub fn registers(&self) -> CpuRegisters;
    pub fn enable_trace(&mut self, capacity: usize);
    pub fn trace(&self) -> Vec<crate::cpu::TraceEntry>;
    pub fn set_pc_breakpoint(&mut self, pc: Option<u16>);
    pub fn set_raster_breakpoint(&mut self, raster: Option<u16>);
    pub fn run_until_break(&mut self, max_cycles: u64) -> BreakReason;
    pub fn step_instruction(&mut self) -> bool;
}
```

- [ ] **Step 1: Написать падающие тесты**

`tests/debug.rs`:
```rust
#[test]
fn registers_and_trace_are_exposed() {
    let mut system = System::new(fake_roms_with_program(&[
        0xA9, 0x42, 0xEA, 0x4C, 0x02, 0xE0,
    ]));
    system.enable_trace(8);
    system.run_cycles(10);
    let regs = system.registers();
    assert_eq!(regs.a, 0x42);
    assert!(regs.instructions >= 1);
    assert!(!system.trace().is_empty());
}

#[test]
fn pc_breakpoint_stops_execution() {
    let mut system = System::new(fake_roms_with_program(&[
        0xEA, 0xEA, 0xEA, 0xEA, 0x4C, 0x00, 0xE0,
    ]));
    system.set_pc_breakpoint(Some(0xE002));
    assert_eq!(system.run_until_break(100), BreakReason::Pc(0xE002));
    assert_eq!(system.cpu_pc(), 0xE002);
}

#[test]
fn raster_breakpoint_and_cycle_limit_work() {
    let mut system = System::new(fake_roms_with_program(&[0x4C, 0x00, 0xE0]));
    system.set_raster_breakpoint(Some(5));
    assert!(matches!(
        system.run_until_break(50_000),
        BreakReason::Raster(5)
    ));
    system.set_raster_breakpoint(None);
    assert_eq!(system.run_until_break(10), BreakReason::CycleLimit);
}

#[test]
fn step_executes_one_instruction() {
    let mut system = System::new(fake_roms_with_program(&[0xEA, 0xEA]));
    let before = system.registers().instructions;
    assert!(system.step_instruction());
    assert_eq!(system.registers().instructions, before + 1);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --test debug`
Expected: FAIL — нет debug-API.

- [ ] **Step 3: Реализовать**

- `registers()` собирает поля CPU + `cycles`.
- `enable_trace`/`trace` делегируют CPU.
- Поля `pc_breakpoint`, `raster_breakpoint`.
- `run_until_break`:
  - запомнить стартовые циклы; первый такт выполнить без проверки, чтобы не застрять на текущем PC;
  - после каждого такта проверять PC и растровую строку; при совпадении вернуть причину;
  - по исчерпанию лимита — `CycleLimit`.
- `step_instruction`:
  - запомнить `instructions_executed`; тикать до +1;
  - ограничить 1000 тактов, чтобы jammed CPU не повесил монитор; вернуть `false` при исчерпании.
- Сброс машины очищает breakpoints? Оставить breakpoints — это инструмент сессии; документировать. `System::new` инициализирует `None`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core --test debug`
Expected: PASS.

- [ ] **Step 5: Полный core-suite**

Run: `cargo test -p c64-core`
Expected: PASS.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-core/src/system.rs crates/c64-core/tests/debug.rs
git commit -m "feat(debug): registers, trace and breakpoints"
```

---

### Task 4: Headless-дампы и трассировка

**Files:**
- Modify: `crates/c64-app/src/cli.rs`, `crates/c64-app/src/headless.rs`
- Test: `headless.rs`, `cli.rs`

**Interfaces:**
- Produces:
```rust
// cli.rs
pub dump_dir: Option<PathBuf>,
pub trace: Option<usize>,
```
- `--dump-dir DIR` пишет `screen.ppm`, `ram.bin`, `regs.txt`, опционально `trace.txt`.
- `--trace N` требует `--dump-dir`; иначе `CliError::TraceNeedsDump`.

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn dump_dir_and_trace_are_parsed() {
    let args = ["--dump-dir", "out", "--trace", "128"].map(String::from);
    let cfg = parse_args(args).unwrap();
    assert_eq!(cfg.dump_dir, Some(PathBuf::from("out")));
    assert_eq!(cfg.trace, Some(128));
}

#[test]
fn trace_without_dump_dir_is_an_error() {
    assert_eq!(
        parse_args([String::from("--trace"), String::from("10")]).unwrap_err(),
        CliError::TraceNeedsDump
    );
}
```
В `headless.rs`:
```rust
#[test]
fn headless_writes_debug_dump() {
    let dir = temp_roms("dump");
    let out = std::env::temp_dir().join(format!("c64_dump_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let roms = Roms::load_from_dir(&dir).unwrap();
    let mut system = System::new(roms);
    let config = CliConfig {
        headless: true, frames: 1, screenshot: None, scale: 1,
        roms: dir.clone(), demo_tune: false,
        sid_model: c64_core::sid::SidModel::Mos6581,
        wav: None, cart: None, demo_cart: false,
        dump_dir: Some(out.clone()), trace: Some(32),
    };
    run_headless(config, system).unwrap();
    assert_eq!(std::fs::read(out.join("ram.bin")).unwrap().len(), 65536);
    assert!(std::fs::read_to_string(out.join("regs.txt")).unwrap().contains("PC="));
    assert!(out.join("trace.txt").exists());
    std::fs::remove_dir_all(&out).ok();
    std::fs::remove_dir_all(&dir).ok();
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-app dump`
Expected: FAIL — нет полей/файлов.

- [ ] **Step 3: Реализовать**

- `CliConfig` поля `dump_dir`, `trace`; разбор `--dump-dir`, `--trace`; проверка `trace.is_some() && dump_dir.is_none()` → `TraceNeedsDump`.
- `run_headless`: до цикла `if let Some(capacity)=config.trace { system.enable_trace(capacity); }`.
- После кадров, если `dump_dir`:
  - `create_dir_all`;
  - `screen.ppm` — `write_ppm`;
  - `ram.bin` — `system.ram()`;
  - `regs.txt` — формат `PC=%04X A=%02X X=%02X Y=%02X SP=%02X P=%02X CYCLES=%d INSTRUCTIONS=%d RASTER=%d`;
  - `trace.txt` — по строке `%04X %02X A=%02X X=%02X Y=%02X SP=%02X P=%02X`.
- Обновить все `CliConfig` литералы в тестах.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-app`
Expected: PASS.

- [ ] **Step 5: Ручная проверка**

Run:
```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 --dump-dir /tmp/c64dump --trace 256
ls -l /tmp/c64dump
```
Expected: четыре файла; `ram.bin` 65536 байт.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-app/src/cli.rs crates/c64-app/src/headless.rs
git commit -m "feat(debug): headless dumps and CPU trace"
```

---

### Task 5: Интерактивный монитор

**Files:**
- Create: `crates/c64-app/src/monitor.rs`
- Modify: `crates/c64-app/src/main.rs`, `crates/c64-app/src/cli.rs`
- Test: unit-тесты в `monitor.rs`, `cli.rs`

**Interfaces:**
- Consumes: debug-API Task 3.
- Produces:
```rust
pub enum Action { Continue, Quit }
pub fn run(system: System) -> std::io::Result<()>;
pub fn execute<W: std::io::Write>(
    system: &mut System,
    line: &str,
    out: &mut W,
) -> std::io::Result<Action>;
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn monitor_prints_registers_memory_and_steps() {
    let mut system = System::new(fake_roms());
    let mut out = Vec::new();
    assert_eq!(execute(&mut system, "r", &mut out).unwrap(), Action::Continue);
    assert!(String::from_utf8_lossy(&out).contains("PC="));

    out.clear();
    execute(&mut system, "m E000 4", &mut out).unwrap();
    assert!(String::from_utf8_lossy(&out).contains("E000"));

    out.clear();
    execute(&mut system, "s 2", &mut out).unwrap();
    assert!(system.registers().instructions >= 2);

    out.clear();
    execute(&mut system, "bogus", &mut out).unwrap();
    assert!(String::from_utf8_lossy(&out).contains("неизвестная команда"));
}

#[test]
fn monitor_quit_returns_quit() {
    let mut system = System::new(fake_roms());
    let mut out = Vec::new();
    assert_eq!(execute(&mut system, "q", &mut out).unwrap(), Action::Quit);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-app monitor`
Expected: FAIL.

- [ ] **Step 3: Реализовать**

- `main.rs`: `--monitor`; если включён, после ROM/cart/demo-настройки вызвать `monitor::run(system)` и выйти; `--monitor` конфликтует с `--headless` (`CliError::ConflictingMode`).
- `monitor::execute`:
  - `r` — регистры, raster, cycles;
  - `m ADDR [LEN]` — hex-дамп, `$`/`0x` допустимы, LEN по умолчанию 64, максимум 256;
  - `b ADDR` — PC-breakpoint; `b off` — снять; `b` — показать;
  - `s [N]` — шаг N инструкций (по умолчанию 1), печатать регистры;
  - `c [CYCLES]` — `run_until_break` с лимитом по умолчанию 1_000_000; печатать причину и регистры;
  - `q` — выход;
  - неизвестное — «неизвестная команда».
- `run` читает stdin построчно, пишет `> ` и результат, `q`/EOF завершают.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-app monitor`
Expected: PASS.

- [ ] **Step 5: Ручная проверка**

Run: `cargo run -p c64-app -- --roms roms --monitor`
Expected: `r`, `m 0400 40`, `s 10`, `b E000`, `c`, `q` работают.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-app/src/monitor.rs crates/c64-app/src/main.rs crates/c64-app/src/cli.rs
git commit -m "feat(debug): interactive monitor"
```

---

### Task 6: Производительность и приёмка M6

**Files:**
- Modify: `README.md`

**Interfaces:**
- Consumes: всё предыдущее.
- Produces: инструкции по джойстику, отладке и проверке 50 fps.

- [ ] **Step 1: README**

- F12 — режим джойстика: порт 2 — стрелки + Space, порт 1 — WASD + Tab; в обычном режиме стрелки — курсор C64.
- `--dump-dir`, `--trace`, `--monitor` с примерами.
- Release-сборка и бенчмарк:
```bash
cargo build --release
time cargo run --release -p c64-app -- --roms roms --headless --frames 1000
```
- Ограничения: геймпад, VIC-чтение ROMH Ultimax, банкованные карты — вне M6.

- [ ] **Step 2: Полный suite**

Run: `cargo test --locked`
Expected: PASS.

- [ ] **Step 3: Проверка 50 fps**

Run:
```bash
cargo run --release -p c64-app -- --roms roms --headless --frames 1000
```
Expected: 1000 кадров (20 секунд эмуляции) заметно быстрее 20 секунд; зафиксировать время в README/отчёте.

- [ ] **Step 4: Ручная проверка**

Run: `cargo run --release -p c64-app -- --roms roms --demo-cart`
Expected: F12, стрелки/Space меняют состояние джойстика; окно стабильно, звук не рвётся.

- [ ] **Step 5: Коммит**

```bash
git add README.md
git commit -m "docs: M6 joystick and debug tools"
```

---

## Итог плана

- Джойстики 1/2 читаются через CIA1 как на реальной машине.
- F12 включает джойстик с клавиатуры, не ломая обычный ввод.
- Debug-API: регистры, трассировка, PC/растровые breakpoints, шаг.
- Headless-дампы и интерактивный монитор для отладки игр.
- Release-прогон подтверждает запас по скорости для 50 fps.
