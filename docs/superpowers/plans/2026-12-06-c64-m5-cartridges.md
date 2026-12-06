# M5: Картриджи CRT 8K/16K/Ultimax — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Научиться читать CRT-образы нормальных 8K/16K и Ultimax-картриджей, подключить их к PLA и шине C64 и получить загрузку картриджной программы при старте машины.

**Architecture:** Новый модуль `cart.rs` разбирает CRT в две 8K-банки и хранит линии GAME/EXROM. `memory.rs` расширяет PLA-декодер режимами `CartLow`/`CartHigh`/`OpenBus`; `CpuBus` читает банки и пишет под ROM в RAM. `System` владеет картриджем до сброса CPU, поэтому Ultimax-вектор сброса берётся прямо из ROMH. Фронтенд получает `--cart FILE` и встроенный `--demo-cart` для ручной приёмки.

**Tech Stack:** Rust 2021, `c64-core` без зависимостей, `c64-app` без новых крейтов.

**Spec:** `docs/superpowers/specs/2026-12-05-c64-emulator-design.md` (разделы 8.4, 8.9, 9).

## Global Constraints

- `c64-core` не получает внешних зависимостей; `#![forbid(unsafe_code)]` сохраняется.
- Комментарии и документация — по-русски, идентификаторы — по-английски.
- Поддерживаются только Normal 8K (`$8000–$9FFF`), Normal 16K (`$8000–$BFFF`), Ultimax (`$8000/$E000`); банкованные типы, RAM/Flash-чипы и G64 — не-цели.
- CRT-образы и игры не коммитятся; встроенный демо-картридж — собственные байты.
- Лицензия MIT.
- Каждый коммит оставляет `cargo test` зелёным.

## Review Focus

- **Битый или чужой CRT:** файл с плохой сигнатурой, неверной длиной пакета, ненулевым bank/hardware type или отсутствующей банкой должен давать понятную ошибку, а не панику. Тесты Task 1.
- **16K-банкинг:** ROML виден при LORAM=HIRAM=1, ROMH — при HIRAM=1 независимо от LORAM; BASIC исчезает. Тесты `decode_cpu_lines` в Task 2.
- **Ultimax:** RAM только `$0000–$0FFF`, ROML/ROMH из картриджа, `$D000–$DFFF` — I/O, остальное — open bus; reset-вектор читается из ROMH. Тест загрузки Task 2.
- **Запись под картридж:** в 8K/16K запись в `$8000–$BFFF` идёт в RAM под ROM; в Ultimax запись в ROML/ROMH не трогает внутреннюю RAM. Тест `normal_cart_write_goes_to_ram_under_rom` в Task 2.
- **CLI:** `--cart` с несуществующим файлом даёт ошибку запуска; `--cart` и `--demo-cart` вместе отклоняются. Тесты Task 3.

---

### Task 1: Парсер CRT

**Files:**
- Create: `crates/c64-core/src/cart.rs`
- Modify: `crates/c64-core/src/lib.rs`
- Test: unit-тесты в `cart.rs`

**Interfaces:**
- Produces:
```rust
pub const CART_BANK_SIZE: usize = 0x2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CartMode {
    Normal8K,
    Normal16K,
    Ultimax,
}

pub struct Cart { /* две банки, линии, имя */ }

impl Cart {
    pub fn from_crt(bytes: &[u8]) -> Result<Self, CartError>;
    pub fn from_file(path: &std::path::Path) -> Result<Self, CartError>;
    pub fn mode(&self) -> CartMode;
    pub fn game(&self) -> bool;   // true = линия GAME высокая
    pub fn exrom(&self) -> bool;  // true = линия EXROM высокая
    pub fn is_ultimax(&self) -> bool;
    pub fn read_low(&self, addr: u16) -> u8;   // $8000–$9FFF
    pub fn read_high(&self, addr: u16) -> u8;  // $A000–$BFFF или $E000–$FFFF
    pub fn name(&self) -> &str;
}

#[derive(Debug)]
pub enum CartError { /* Read { path, source }, Invalid(String) */ }
// Для CartError реализовать Display и std::error::Error.
```

- [ ] **Step 1: Написать падающие тесты парсера**

В `cart.rs` тестовый помощник собирает CRT из заголовка и одного-двух CHIP-пакетов.

```rust
fn crt(exrom: u8, game: u8, chips: &[(u16, &[u8])], name: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"C64 CARTRIDGE   ");
    out.extend_from_slice(&0x40u32.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // hardware type 0
    out.push(exrom);
    out.push(game);
    out.extend_from_slice(&[0u8; 6]);
    let mut padded = [0u8; 32];
    padded[..name.len()].copy_from_slice(name);
    out.extend_from_slice(&padded);
    for (load, data) in chips {
        out.extend_from_slice(b"CHIP");
        out.extend_from_slice(&((16 + data.len()) as u32).to_be_bytes());
        out.extend_from_slice(&0u16.to_be_bytes()); // ROM
        out.extend_from_slice(&0u16.to_be_bytes()); // bank 0
        out.extend_from_slice(&load.to_be_bytes());
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    out
}

#[test]
fn parses_normal_8k() {
    let mut bank = [0xEA; 0x2000];
    bank[0] = 0x42;
    let cart = Cart::from_crt(&crt(0, 1, &[(0x8000, &bank)], b"DEMO8")).unwrap();
    assert_eq!(cart.mode(), CartMode::Normal8K);
    assert_eq!(cart.game(), true);
    assert_eq!(cart.exrom(), false);
    assert_eq!(cart.read_low(0x8000), 0x42);
    assert_eq!(cart.read_low(0x9FFF), 0xEA);
    assert_eq!(cart.name(), "DEMO8");
}

#[test]
fn parses_normal_16k_from_one_16k_packet() {
    let mut image = [0xEA; 0x4000];
    image[0] = 0x11;
    image[0x2000] = 0x22;
    let cart = Cart::from_crt(&crt(0, 0, &[(0x8000, &image)], b"DEMO16")).unwrap();
    assert_eq!(cart.mode(), CartMode::Normal16K);
    assert_eq!(cart.read_low(0x8000), 0x11);
    assert_eq!(cart.read_high(0xA000), 0x22);
}

#[test]
fn parses_normal_16k_from_two_8k_packets() {
    let low = [0x33; 0x2000];
    let high = [0x44; 0x2000];
    let cart = Cart::from_crt(&crt(0, 0, &[(0x8000, &low), (0xA000, &high)], b"DEMO16")).unwrap();
    assert_eq!(cart.read_low(0x9000), 0x33);
    assert_eq!(cart.read_high(0xB000), 0x44);
}

#[test]
fn parses_ultimax_with_optional_low_bank() {
    let low = [0x55; 0x2000];
    let high = [0x66; 0x2000];
    let cart = Cart::from_crt(&crt(1, 0, &[(0x8000, &low), (0xE000, &high)], b"UMAX")).unwrap();
    assert_eq!(cart.mode(), CartMode::Ultimax);
    assert!(cart.is_ultimax());
    assert_eq!(cart.read_low(0x8000), 0x55);
    assert_eq!(cart.read_high(0xE000), 0x66);

    let only_high = Cart::from_crt(&crt(1, 0, &[(0xE000, &high)], b"UMAX8")).unwrap();
    assert_eq!(only_high.read_low(0x8000), 0xFF);
    assert_eq!(only_high.read_high(0xFFFF), 0x66);
}

#[test]
fn rejects_broken_or_unsupported_crt() {
    assert!(Cart::from_crt(b"not a crt").is_err());

    let good = crt(0, 1, &[(0x8000, &[0xEA; 0x2000])], b"BAD");
    let mut bad_magic = good.clone();
    bad_magic[0] = b'X';
    assert!(Cart::from_crt(&bad_magic).is_err());

    let mut bad_len = good.clone();
    bad_len[0x47] = 0x01;
    assert!(Cart::from_crt(&bad_len).is_err());

    let mut bad_bank = good.clone();
    bad_bank[0x4A] = 0x01;
    assert!(Cart::from_crt(&bad_bank).is_err());

    let mut bad_hw = good.clone();
    bad_hw[0x17] = 0x01;
    assert!(Cart::from_crt(&bad_hw).is_err());

    assert!(Cart::from_crt(&crt(0, 1, &[(0xA000, &[0xEA; 0x2000])], b"MISS")).is_err());
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core cart::tests`
Expected: FAIL — модуль `cart` не существует.

- [ ] **Step 3: Реализовать `cart.rs`**

- Заголовок: 64 байта, сигнатура `C64 CARTRIDGE   `, длина `0x40`, hardware type 0, EXROM/GAME — байты 0x18/0x19 (1 = высокая линия), имя — 32 байта.
- Режим: `(0,1)` → Normal8K, `(0,0)` → Normal16K, `(1,0)` → Ultimax, `(1,1)` → ошибка «линии не активированы».
- CHIP-пакеты: сигнатура `CHIP`, длина big-endian, тип 0 (ROM), bank 0, load/size big-endian; `packet_len == 16 + size`; размер 0x2000 или 0x4000.
- Раскладка: packet `$8000/8K` → low; `$8000/16K` → low+high; `$A000/8K` → high (16K); `$E000/8K` → high (Ultimax). Дубли и неподходящие адреса — ошибка.
- После разбора: Normal8K требует low и не допускает high; Normal16K требует обе; Ultimax требует high, low опционален.
- `read_low`/`read_high`: неверный адрес или отсутствующая банка → `0xFF`; без паники.
- `from_file` читает файл и вызывает `from_crt`; ошибка чтения — `CartError::Read`.
- Добавить `pub mod cart;` в `lib.rs`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core cart`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/cart.rs crates/c64-core/src/lib.rs
git commit -m "feat(cart): parse CRT 8K/16K/Ultimax images"
```

---

### Task 2: PLA, шина и загрузка картриджа

**Files:**
- Modify: `crates/c64-core/src/memory.rs`, `crates/c64-core/src/bus.rs`, `crates/c64-core/src/system.rs`
- Modify: `crates/c64-core/tests/system.rs`
- Create: `crates/c64-core/tests/cart_boot.rs`
- Test: `memory.rs`, `tests/system.rs`, `tests/cart_boot.rs`

**Interfaces:**
- Consumes: `Cart`, `CartMode` из Task 1.
- Produces:
```rust
pub enum CpuRegion {
    Ram, BasicRom, KernalRom, CharRom, Io, CartLow, CartHigh, OpenBus,
}

pub fn decode_cpu(addr: u16, port: u8) -> CpuRegion;
pub fn decode_cpu_lines(addr: u16, port: u8, game: bool, exrom: bool) -> CpuRegion;

// CpuBus gets:
pub cart: Option<&'a Cart>,

impl System {
    pub fn new(roms: Roms) -> Self;
    pub fn new_with_cart(roms: Roms, cart: Option<Cart>) -> Self;
    pub fn cart(&self) -> Option<&Cart>;
}
```

- [ ] **Step 1: Написать падающие тесты карты памяти**

В `memory.rs`:

```rust
#[test]
fn eight_k_cart_maps_roml_and_keeps_basic() {
    // GAME=1, EXROM=0
    assert_eq!(decode_cpu_lines(0x8000, 0x37, true, false), CpuRegion::CartLow);
    assert_eq!(decode_cpu_lines(0xA000, 0x37, true, false), CpuRegion::BasicRom);
    assert_eq!(decode_cpu_lines(0xE000, 0x37, true, false), CpuRegion::KernalRom);
    assert_eq!(decode_cpu_lines(0x8000, 0x30, true, false), CpuRegion::Ram);
}

#[test]
fn sixteen_k_cart_replaces_basic() {
    // GAME=0, EXROM=0
    assert_eq!(decode_cpu_lines(0x8000, 0x37, false, false), CpuRegion::CartLow);
    assert_eq!(decode_cpu_lines(0xA000, 0x37, false, false), CpuRegion::CartHigh);
    assert_eq!(decode_cpu_lines(0xA000, 0x35, false, false), CpuRegion::Ram); // HIRAM=0
    assert_eq!(decode_cpu_lines(0xA000, 0x32, false, false), CpuRegion::CartHigh); // LORAM=0, HIRAM=1
    assert_eq!(decode_cpu_lines(0xE000, 0x37, false, false), CpuRegion::KernalRom);
}

#[test]
fn ultimax_maps_roml_romh_and_open_bus() {
    // GAME=0, EXROM=1
    assert_eq!(decode_cpu_lines(0x0400, 0x37, false, true), CpuRegion::Ram);
    assert_eq!(decode_cpu_lines(0x1000, 0x37, false, true), CpuRegion::OpenBus);
    assert_eq!(decode_cpu_lines(0x8000, 0x37, false, true), CpuRegion::CartLow);
    assert_eq!(decode_cpu_lines(0xA000, 0x37, false, true), CpuRegion::OpenBus);
    assert_eq!(decode_cpu_lines(0xD000, 0x33, false, true), CpuRegion::Io);
    assert_eq!(decode_cpu_lines(0xE000, 0x33, false, true), CpuRegion::CartHigh);
}
```

В `tests/system.rs` добавить:

```rust
#[test]
fn normal_cart_write_goes_to_ram_under_rom() {
    let cart = /* Cart::from_crt(...) с байтом 0x99 по $8000 */;
    let roms = fake_roms();
    let mut ram = [0u8; 65536];
    // ... остальные устройства как в write_under_rom_hits_ram ...
    let mut bus = CpuBus { /* ..., */ cart: Some(&cart) };
    assert_eq!(bus.read(0x8000), 0x99);
    bus.write(0x8000, 0x5A);
    assert_eq!(ram[0x8000], 0x5A);
    assert_eq!(bus.read(0x8000), 0x99);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core memory system`
Expected: FAIL — нет `decode_cpu_lines`, `CartLow`, поля `cart`.

- [ ] **Step 3: Реализовать PLA и шину**

- `decode_cpu(addr, port)` делегирует `decode_cpu_lines(addr, port, true, true)`.
- `decode_cpu_lines`:
  - Ultimax (`!game && exrom`): `$0000–$0FFF` RAM, `$8000–$9FFF` CartLow, `$D000–$DFFF` I/O, `$E000–$FFFF` CartHigh, остальное OpenBus.
  - Normal 8K (`game && !exrom`): ROML при LORAM && HIRAM; остальное — обычная карта (BASIC/KERNAL/IO).
  - Normal 16K (`!game && !exrom`): ROML при LORAM && HIRAM; ROMH при HIRAM; остальное — обычная карта. Исключение: при `$01=$31` (HIRAM=0, CHAREN=0) в `$D000-$DFFF` RAM, а не CHARGEN.
  - Без картриджа — прежнее поведение.
- `CpuBus`: поле `cart: Option<&Cart>`; линии берутся из `cart.game()/exrom()`, без картриджа — `(true, true)`.
- Чтение `CartLow`/`CartHigh` — из банок; `OpenBus` — `0xFF`.
- Запись: `CartLow`/`CartHigh` пишут в RAM, если картридж не Ultimax; в Ultimax игнорируются. `OpenBus` игнорируется.
- `System` получает поле `cart`, `new_with_cart`, `cart()`; `new` делегирует с `None`; `reset` и `tick` передают `cart: self.cart.as_ref()` в `CpuBus`.
- Обновить существующие конструкции `CpuBus` в `tests/system.rs` полем `cart: None`.

- [ ] **Step 4: Написать падающие тесты загрузки картриджей**

`crates/c64-core/tests/cart_boot.rs`:

```rust
fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("cart-тест требует ROM в roms/: {error}")
    })
}

fn crt(exrom: u8, game: u8, chips: &[(u16, &[u8])]) -> Vec<u8> { /* как в Task 1 */ }

fn image_with_cbm80(code: &[u8]) -> [u8; 0x2000] {
    let mut bank = [0xEA; 0x2000];
    bank[0] = 0x09; // cold vector $8009
    bank[1] = 0x80;
    bank[2] = 0x09; // warm vector $8009
    bank[3] = 0x80;
    bank[4..9].copy_from_slice(&[0xC3, 0xC2, 0xCD, 0x38, 0x30]);
    bank[9..9 + code.len()].copy_from_slice(code);
    bank
}

#[test]
fn boots_normal_8k_cart() {
    let code = [0xA9, 0x42, 0x8D, 0x00, 0x04, 0x4C, 0x09, 0x80];
    let bank = image_with_cbm80(&code);
    let cart = Cart::from_crt(&crt(0, 1, &[(0x8000, &bank)])).unwrap();
    let mut system = System::new_with_cart(load_roms(), Some(cart));
    for _ in 0..3 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x42);
}

#[test]
fn boots_normal_16k_cart() {
    let code = [0xA9, 0x43, 0x8D, 0x00, 0x04, 0x4C, 0x09, 0x80];
    let low = image_with_cbm80(&code);
    let high = [0xEA; 0x2000];
    let cart = Cart::from_crt(&crt(0, 0, &[(0x8000, &low), (0xA000, &high)])).unwrap();
    let mut system = System::new_with_cart(load_roms(), Some(cart));
    for _ in 0..3 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x43);
}

#[test]
fn boots_ultimax_cart_from_romh_vector() {
    let mut high = [0xEA; 0x2000];
    let code = [0xA9, 0x44, 0x8D, 0x00, 0x04, 0x4C, 0x00, 0xE0];
    high[..code.len()].copy_from_slice(&code);
    high[0x1FFC] = 0x00; // reset vector $E000
    high[0x1FFD] = 0xE0;
    let cart = Cart::from_crt(&crt(1, 0, &[(0xE000, &high)])).unwrap();
    let mut system = System::new_with_cart(fake_roms(), Some(cart));
    system.run_cycles(50);
    assert_eq!(system.ram()[0x0400], 0x44);
}
```

`fake_roms()` — NOP-ядро с reset-вектором `$E000`, как в `tests/sid_audio.rs`.

- [ ] **Step 5: Запустить тесты загрузки**

Run: `cargo test -p c64-core --test cart_boot`
Expected: PASS.

- [ ] **Step 6: Проверить существующие тесты**

Run: `cargo test -p c64-core`
Expected: PASS; boot/BASIC/VIC/SID не сломаны.

- [ ] **Step 7: Коммит**

```bash
git add crates/c64-core/src/memory.rs crates/c64-core/src/bus.rs crates/c64-core/src/system.rs crates/c64-core/tests/system.rs crates/c64-core/tests/cart_boot.rs
git commit -m "feat(cart): map cartridge banks through PLA and boot them"
```

---

### Task 3: CLI, демо-картридж и документация

**Files:**
- Create: `crates/c64-app/src/demo_cart.rs`
- Modify: `crates/c64-app/src/cli.rs`, `crates/c64-app/src/main.rs`, `README.md`
- Test: unit-тесты в `demo_cart.rs`, `cli.rs`

**Interfaces:**
- Consumes: `Cart`, `CartError`, `System::new_with_cart`.
- Produces:
```rust
// cli.rs
pub cart: Option<PathBuf>,
pub demo_cart: bool,

// demo_cart.rs
pub fn cart() -> Result<Cart, CartError>;
```

- [ ] **Step 1: Написать падающие тесты CLI**

```rust
#[test]
fn cart_path_is_parsed() {
    let cfg = parse_args([String::from("--cart"), String::from("game.crt")]).unwrap();
    assert_eq!(cfg.cart, Some(std::path::PathBuf::from("game.crt")));
}

#[test]
fn demo_cart_is_parsed() {
    let cfg = parse_args([String::from("--demo-cart")]).unwrap();
    assert!(cfg.demo_cart);
}

#[test]
fn cart_and_demo_cart_conflict() {
    let args = ["--cart", "game.crt", "--demo-cart"].map(String::from);
    assert_eq!(parse_args(args).unwrap_err(), CliError::ConflictingProgram);
}

#[test]
fn cart_and_demo_tune_conflict() {
    let args = ["--cart", "game.crt", "--demo-tune"].map(String::from);
    assert_eq!(parse_args(args).unwrap_err(), CliError::ConflictingProgram);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-app cli`
Expected: FAIL — нет полей/варианта ошибки.

- [ ] **Step 3: Реализовать CLI**

- `CliConfig`: `cart: Option<PathBuf>`, `demo_cart: bool`.
- Разбор `--cart FILE`, `--demo-cart`; любая пара из `--cart`, `--demo-cart`, `--demo-tune` — `CliError::ConflictingProgram` (вариант с `Display`: «выберите что-то одно: --cart, --demo-cart или --demo-tune»).
- Обновить существующие `CliConfig { ... }` в тестах `headless.rs`.
- `main.rs`: загрузить картридж до `System` отдельной функцией:
```rust
fn load_cart(config: &CliConfig) -> Result<Option<Cart>, String> {
    if config.demo_cart {
        demo_cart::cart().map(Some).map_err(|error| format!("демо-картридж: {error}"))
    } else if let Some(path) = &config.cart {
        Cart::from_file(path)
            .map(Some)
            .map_err(|error| format!("картридж: {error}"))
    } else {
        Ok(None)
    }
}
```
В `main`:
```rust
let cart = match load_cart(&config) {
    Ok(cart) => cart,
    Err(error) => {
        eprintln!("{error}");
        return ExitCode::from(2);
    }
};
let mut system = System::new_with_cart(roms, cart);
```
- Обновить строку использования.

- [ ] **Step 4: Написать падающий тест демо-картриджа**

```rust
#[test]
fn demo_cart_boots_and_draws() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    let roms = Roms::load_from_dir(&dir).unwrap_or_else(|error| {
        panic!("demo-cart-тест требует ROM в roms/: {error}")
    });
    let mut system = System::new_with_cart(roms, Some(cart().unwrap()));
    for _ in 0..3 {
        system.run_frame();
    }
    assert_eq!(system.ram()[0x0400], 0x01);
}
```

- [ ] **Step 5: Реализовать `demo_cart.rs`**

- 8K-банка: cold/warm vector `$8009`, сигнатура `CBM80`, код с `$8009`:
  - `SEI`;
  - `$D021 = 6`, `$D020 = 14`;
  - `$D011 = 0x1B`, `$D016 = 0x08`, `$D018 = 0x14`;
  - цикл X=0..255: записать screen code `1` в `$0400,X/$0500,X/$0600,X/$0700,X`, цвет `1` в `$D800..$DBFF`;
  - `JMP` на цикл.
- Собрать CRT: заголовок EXROM=0, GAME=1, CHIP 8K `$8000`, имя `DEMO8`.
- `cart()` возвращает `Cart::from_crt`.
- Тест из Step 4 проверяет, что KERNAL нашёл CBM80 и программа заполнила экран.

- [ ] **Step 6: Запустить тесты**

Run: `cargo test -p c64-app`
Expected: PASS.

- [ ] **Step 7: Ручная проверка**

Run: `cargo run -p c64-app -- --roms roms --demo-cart`
Expected: экран заполнен символом `A` на синем фоне; окно закрывается Esc.

Run: `cargo run -p c64-app -- --roms roms --cart /path/to/game.crt`
Expected: картриджная игра стартует; при ошибке файла — понятное сообщение.

- [ ] **Step 8: README**

- `--cart FILE` — загрузка Normal 8K/16K/Ultimax CRT.
- `--demo-cart` — встроенный 8K-картридж для проверки.
- Ограничение M5: VIC-чтение ROMH в Ultimax и банкованные картриджи не поддерживаются; это M6/M8.

- [ ] **Step 9: Коммит**

```bash
git add crates/c64-app README.md
git commit -m "feat(cart): CLI cartridges and built-in demo"
```

---

## Итог плана

- CRT-парсер поддерживает Normal 8K, Normal 16K и Ultimax, отвергает мусор.
- PLA и шина корректно отображают ROML/ROMH, open bus и запись под ROM.
- System грузит 8K/16K через CBM80 и Ultimax через вектор в ROMH.
- `--cart` для реальных образов и `--demo-cart` для ручной проверки.
- Банкованные картриджи, RAM/Flash и VIC-доступ к ROMH — вне M5.
