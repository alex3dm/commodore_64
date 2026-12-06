# M7b: запись D64, saves и формат — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Научить 1541 писать GCR-дорожки, сохранять изменения в рабочую копию D64, поддержать `SAVE`/формат через DOS ROM и не изменять исходный образ.

**Architecture:** `D64` становится изменяемым (`write_sector`, `to_bytes`, `blank`). `gcr::decode_track` разбирает записанную дорожку обратно в секторы; `Drive` хранит исходный `D64`, копит dirty-дорожки и при `commit` обновляет образ. `c64-app` копирует исходник в `saves/` или `--save-disk` и сохраняет рабочую копию при выходе. Смена диска — M7c.

**Tech Stack:** Rust 2021, `c64-core` без зависимостей, `c64-app` без новых крейтов.

**Spec:** `docs/superpowers/specs/2026-12-05-c64-emulator-design.md` (8.10, 9).

## Global Constraints

- `c64-core` без внешних зависимостей; `#![forbid(unsafe_code)]`.
- Исходный D64 **никогда** не изменяется; запись только в рабочую копию.
- Один дисковод, device 8; multi-disk/hot-swap — M7c.
- G64 и второй дисковод — не-цели.
- Комментарии/документация по-русски, идентификаторы по-английски.
- Каждый коммит оставляет `cargo test` зелёным.

## Review Focus

- **D64 write:** `write_sector` меняет только выбранный сектор, `to_bytes` сохраняет размер, `blank` даёт валидный BAM/каталог. Тесты Task 1.
- **GCR decode:** encode→decode возвращает те же 256 байт для всех секторов; плохой checksum/sync не портит образ. Тесты Task 2.
- **Drive write:** запись через VIA2 не ломает чтение; dirty-дорожка коммитится один раз; исходный D64 в памяти не меняется до commit. Тесты Task 3.
- **Saves:** при `--save-disk` пишется только рабочая копия; исходник побайтно не изменён; при ошибке записи — понятное сообщение. Тесты Task 4.
- **DOS SAVE/format:** KERNAL `SAVE"TEST",8` создаёт файл, `LOAD` его читает; `N:` очищает каталог; всё через реальный DOS ROM. Тесты Task 5.
- **Нет DOS ROM/места:** ошибки, не паника. Тесты Task 4–5.

---

### Task 1: Изменяемый D64 и пустой образ

**Files:**
- Modify: `crates/c64-core/src/d64.rs`
- Test: unit-тесты в `d64.rs`

**Interfaces:**
- Produces:
```rust
impl D64 {
    pub fn write_sector(&mut self, track: u8, sector: u8, data: &[u8; 256]) -> Result<(), D64Error>;
    pub fn to_bytes(&self) -> Vec<u8>;
    pub fn write_file(&self, path: &Path) -> Result<(), D64Error>;
    pub fn blank(name: &[u8; 16], id1: u8, id2: u8) -> Self;
}
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn write_sector_changes_only_target() {
    let mut disk = test_d64();
    let before = disk.sector(1, 1).copied().unwrap();
    let mut data = [0x5Au8; 256];
    disk.write_sector(1, 1, &data).unwrap();
    assert_eq!(disk.sector(1, 1), Some(&data));
    assert_eq!(disk.sector(1, 0), Some(&before));
    assert_eq!(disk.to_bytes().len(), 174_848);
}

#[test]
fn blank_disk_has_bam_and_empty_directory() {
    let disk = D64::blank(b"NEWDISK         ", b'A', b'B');
    assert!(disk.directory().is_empty());
    assert_eq!(disk.sector(18, 0).unwrap()[0], 18);
    assert_eq!(disk.sector(18, 0).unwrap()[1], 1);
    assert_eq!(disk.sector(18, 0).unwrap()[0xA2], b'A');
    assert_eq!(disk.sector(18, 0).unwrap()[0xA3], b'B');
}

#[test]
fn write_sector_rejects_bad_address() {
    let mut disk = test_d64();
    assert!(disk.write_sector(99, 0, &[0; 256]).is_err());
    assert!(disk.write_sector(1, 99, &[0; 256]).is_err());
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --lib d64`
Expected: FAIL — нет методов.

- [ ] **Step 3: Реализовать**

- `write_sector`: проверить track/sector, скопировать 256 байт, не менять `tracks`.
- `to_bytes`: клон `bytes`; `write_file`: `std::fs::write`.
- `blank`: 174848 нулей; BAM 18/0:
  - link 18/1, DOS version 0x41;
  - имя 16 байт (0xA0 pad), ID в 0xA2/0xA3, 0xA0 в 0xA0/0xA1/0xA4/0xA7..0xAA,
    DOS type "2A" в 0xA5/0xA6;
  - BAM entries для 1..35: свободные секторы (кроме 18/0 и 18/1); bitmap 3 байта,
    несуществующие секторы — нули; count = число единичных битов;
  - каталог 18/1: link 0/0xFF, entries нули.
- `validate` для blank проходит.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core --lib d64`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/d64.rs
git commit -m "feat(d64): writable sectors and blank images"
```

---

### Task 2: GCR decode и commit дорожки

**Files:**
- Modify: `crates/c64-core/src/gcr.rs`, `crates/c64-core/src/d64.rs`
- Test: unit-тесты в `gcr.rs`

**Interfaces:**
- Produces:
```rust
pub fn decode_track(stream: &[u8], track: u8) -> Vec<(u8, [u8; 256])>;
pub fn commit_track(d64: &mut D64, stream: &[u8], track: u8) -> Result<usize, D64Error>;
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn gcr_round_trip_returns_same_sectors() {
    let disk = test_d64();
    let stream = encode_track(&disk, 1, 0x41, 0x42);
    let sectors = decode_track(&stream, 1);
    assert_eq!(sectors.len(), 21);
    assert_eq!(sectors[0].0, 0);
    assert_eq!(sectors[0].1, *disk.sector(1, 0).unwrap());
}

#[test]
fn commit_track_updates_only_written_sector() {
    let mut disk = test_d64();
    let mut stream = encode_track(&disk, 1, 0x41, 0x42);
    // ... изменить GCR-байт data-блока сектора 0 на известное значение ...
    let count = commit_track(&mut disk, &stream, 1).unwrap();
    assert!(count >= 1);
}
```

Для изменения GCR-байта тест использует helper `replace_data_byte(stream, sector, offset, value)` или пишет сектор через encode после `write_sector`; второй тест может просто проверить, что commit не меняет нетронутые секторы.

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --lib gcr`
Expected: FAIL.

- [ ] **Step 3: Реализовать**

- `decode_track`: сканировать биты, искать sync (10+ единиц), собирать GCR-байты; заголовок `08`, проверить checksum/sector/track; затем data sync и `07` + 256 байт + checksum; пропускать gap; повторять до конца потока; невалидные блоки пропускать.
- `commit_track`: для каждого декодированного сектора с валидным checksum вызвать `write_sector`; вернуть число записанных.
- Не менять D64 при ошибке checksum.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core --lib gcr`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/gcr.rs crates/c64-core/src/d64.rs
git commit -m "feat(gcr): decode tracks and commit sectors"
```

---

### Task 3: Запись через VIA2 в Drive

**Files:**
- Modify: `crates/c64-core/src/drive.rs`
- Test: unit-тесты в `drive.rs`

**Interfaces:**
- Produces:
```rust
impl Drive {
    pub fn image(&self) -> Option<&D64>;
    pub fn image_mut(&mut self) -> Option<&mut D64>;
    pub fn commit(&mut self) -> Result<usize, D64Error>;
}
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn drive_keeps_image_and_commits_dirty_track() {
    let mut drive = test_drive_with_disk();
    assert!(drive.image().is_some());
    // Записать байт в GCR-дорожку через тестовый helper write_gcr_byte,
    // затем commit и проверить, что сектор изменился.
    let changed = drive.commit().unwrap();
    assert!(changed >= 1);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --lib drive`
Expected: FAIL.

- [ ] **Step 3: Реализовать**

- `Drive` хранит `image: Option<D64>` (клон при `insert`), `dirty_tracks: [bool; 35]`, `last_written: u8`.
- `insert`: сохранить образ; построить GCR.
- VIA2 write mode: `PCR & $E0 == $C0` и DDRA=$FF; запись PA запоминает байт; на каждом byte-ready сдвигать биты в текущую GCR-дорожку, помечать dirty.
- `commit`: для dirty-дорожек `gcr::commit_track(&mut image, &tracks[i], track)`; сбросить dirty.
- `image`/`image_mut`.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-core --lib drive`
Expected: PASS.

- [ ] **Step 5: Коммит**

```bash
git add crates/c64-core/src/drive.rs
git commit -m "feat(1541): write GCR tracks and commit to D64"
```

---

### Task 4: Рабочие копии и `--save-disk`

**Files:**
- Modify: `crates/c64-app/src/cli.rs`, `crates/c64-app/src/main.rs`, `crates/c64-app/src/window.rs`, `crates/c64-app/src/headless.rs`, `crates/c64-app/src/monitor.rs`
- Test: `cli.rs`, unit-тест в `main.rs` (helper)

**Interfaces:**
- Produces:
```rust
pub save_disk: Option<PathBuf>;

fn prepare_work_disk(source: &Path, save: Option<&Path>) -> Result<(PathBuf, D64), String>;
fn flush_disk(system: &mut System, path: &Path) -> Result<(), String>;
```

- [ ] **Step 1: Написать падающие тесты**

```rust
#[test]
fn save_disk_path_is_parsed() {
    let cfg = parse_args([String::from("--save-disk"), String::from("work.d64")]).unwrap();
    assert_eq!(cfg.save_disk, Some(PathBuf::from("work.d64")));
}

#[test]
fn source_d64_is_not_modified() {
    let dir = temp_dir();
    let source = dir.join("source.d64");
    std::fs::write(&source, test_d64_bytes()).unwrap();
    let before = std::fs::read(&source).unwrap();
    let (path, mut disk) = prepare_work_disk(&source, None).unwrap();
    disk.write_sector(1, 0, &[0x42; 256]).unwrap();
    disk.write_file(&path).unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_ne!(std::fs::read(&path).unwrap(), before);
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-app save_disk`
Expected: FAIL.

- [ ] **Step 3: Реализовать**

- `CliConfig.save_disk: Option<PathBuf>`; `--save-disk FILE`.
- `prepare_work_disk`: если save задан — использовать его; иначе `saves/<stem>.d64`; создать `saves/`; скопировать исходник, если рабочего нет; вернуть путь и D64 рабочей копии.
- `main`: заменить прямое `D64::from_file` на `prepare_work_disk`; `system.attach_drive(work_disk)`; сохранить `work_path` для flush.
- Flush:
  - window: при закрытии окна / Esc перед выходом `system.drive().commit()` + `image.write_file(work_path)`;
  - headless: после кадров;
  - monitor: при `q`.
- Ошибки flush — `eprintln!`, exit failure.
- README: `--save-disk`, `saves/`, исходник не меняется.

- [ ] **Step 4: Запустить тесты**

Run: `cargo test -p c64-app`
Expected: PASS.

- [ ] **Step 5: Ручная проверка**

Run:
```bash
cargo run -p c64-app -- --roms roms --disk /tmp/test.d64 --save-disk /tmp/work.d64
```
Expected: `LOAD"$",8` работает; после `SAVE` файл появляется в `/tmp/work.d64`, `/tmp/test.d64` не изменён.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-app README.md
git commit -m "feat(disk): save working copies"
```

---

### Task 5: DOS SAVE, формат и приёмка

**Files:**
- Create: `crates/c64-core/tests/disk_write.rs`
- Modify: `README.md`

**Interfaces:**
- Consumes: Drive write/commit, System attach.
- Produces: подтверждённый `SAVE`/`LOAD` и `N:`.

- [ ] **Step 1: Написать падающий тест**

```rust
#[test]
fn kernal_saves_and_reloads_prg() {
    let mut system = boot_with_work_disk();
    type_text(&mut system, "10 PRINT 42\r");
    type_text(&mut system, "SAVE\"TEST\",8\r");
    // Проверить, что в рабочем D64 появился TEST.
    system.drive_mut().unwrap().commit().unwrap();
    assert!(system.drive().unwrap().image().unwrap().file("TEST").is_some());
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --test disk_write`
Expected: FAIL.

- [ ] **Step 3: Довести до прохода**

- Исправить write-режим/тайминги GCR, byte-ready и VIA2, не подменяя SAVE.
- Для формата: выполнить `OPEN 15,8,15,"N:NEW,ID":CLOSE 15`; проверить, что каталог пуст.
- Не менять исходный образ.

- [ ] **Step 4: Запустить тест**

Run: `cargo test -p c64-core --test disk_write -- --nocapture`
Expected: PASS.

- [ ] **Step 5: Полный suite и ручная проверка**

Run: `cargo test --locked`
Run: `cargo run -p c64-app -- --roms roms --disk /tmp/test.d64 --save-disk /tmp/work.d64`
Expected: `SAVE`/`LOAD` работают; формат `N:` очищает каталог; исходник не изменён.

- [ ] **Step 6: README**

- `--save-disk`, `saves/`, запись только в копию.
- Ограничения: multi-disk/hot-swap — M7c; G64/второй дисковод — нет.

- [ ] **Step 7: Коммит**

```bash
git add crates/c64-core/tests/disk_write.rs README.md
git commit -m "test(1541): DOS save and format"
```

---

## Итог плана

- D64 и GCR умеют писать; Drive коммитит dirty-дорожки.
- `--save-disk`/`saves/` защищают исходный образ.
- KERNAL `SAVE`, `LOAD` и `N:` проверяются через реальный DOS ROM.
- Смена диска и multi-disk — M7c.
